use crate::{ClickHouseConfig, ClickHouseEventRow, ClickHouseMetrics, InMemoryStorage};
use parking_lot::RwLock;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub struct HydrationService {
    query_url: String,
    client: reqwest::Client,
    metrics: Arc<ClickHouseMetrics>,
    ttl_hours: u16,
}

impl HydrationService {
    pub fn new(config: &ClickHouseConfig, metrics: Arc<ClickHouseMetrics>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(config.request_timeout_ms.max(1)))
            .build()
            .unwrap_or_else(|err| {
                tracing::warn!(error = %err, "failed to build hydration http client; using reqwest default client");
                reqwest::Client::new()
            });

        Self {
            query_url: format!(
                "{}/?database={}",
                config.url.trim_end_matches('/'),
                config.database
            ),
            client,
            metrics,
            ttl_hours: config.ttl_hours.max(1),
        }
    }

    pub async fn run(&self, storage: Arc<RwLock<InMemoryStorage>>) -> u64 {
        let started = Instant::now();
        let cutoff_ms = self.cutoff_ms(current_unix_ms());
        let query = self.build_query(cutoff_ms);
        let mut url = match reqwest::Url::parse(&self.query_url) {
            Ok(url) => url,
            Err(err) => {
                self.record_duration(started);
                tracing::warn!(error = %err, processed_events = 0_u64, "failed to parse hydration query url");
                return 0;
            }
        };
        url.query_pairs_mut().append_pair("query", &query);

        let mut response = match self.client.get(url).send().await {
            Ok(response) => match response.error_for_status() {
                Ok(ok) => ok,
                Err(err) => {
                    self.record_duration(started);
                    tracing::warn!(
                        error = %err,
                        processed_events = 0_u64,
                        "ClickHouse hydration query returned error status"
                    );
                    return 0;
                }
            },
            Err(err) => {
                self.record_duration(started);
                tracing::warn!(
                    error = %err,
                    processed_events = 0_u64,
                    "failed to execute ClickHouse hydration query"
                );
                return 0;
            }
        };

        let mut events = Vec::new();
        let mut processed_events = 0_u64;
        let mut line_buffer = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    for byte in chunk {
                        if byte == b'\n' {
                            self.process_line(&line_buffer, &mut events, &mut processed_events);
                            line_buffer.clear();
                        } else {
                            line_buffer.push(byte);
                        }
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        processed_events,
                        "failed to stream ClickHouse hydration response body"
                    );
                    break;
                }
            }
        }
        if !line_buffer.is_empty() {
            self.process_line(&line_buffer, &mut events, &mut processed_events);
        }

        let max_seq_id = storage.write().apply_event_envelopes(&events);
        self.metrics
            .hydration_events_total
            .fetch_add(processed_events, Ordering::Relaxed);
        self.record_duration(started);
        max_seq_id
    }

    fn cutoff_ms(&self, now_ms: i64) -> i64 {
        now_ms.saturating_sub(i64::from(self.ttl_hours).saturating_mul(3_600_000))
    }

    fn build_query(&self, cutoff_ms: i64) -> String {
        format!(
            "SELECT seq_id, ingest_ts_unix_ms, ingest_ts_mono_ns, source_id, payload_json FROM events WHERE ingest_ts_unix_ms >= {cutoff_ms} ORDER BY seq_id FORMAT JSONEachRow"
        )
    }

    fn process_line(
        &self,
        line: &[u8],
        events: &mut Vec<event_log::EventEnvelope>,
        processed_events: &mut u64,
    ) {
        let text = match std::str::from_utf8(line) {
            Ok(text) => text.trim(),
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    processed_events = *processed_events,
                    "failed to decode ClickHouse hydration row bytes as utf-8"
                );
                return;
            }
        };
        if text.is_empty() {
            return;
        }

        let row: ClickHouseEventRow = match serde_json::from_str(text) {
            Ok(row) => row,
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    processed_events = *processed_events,
                    "failed to decode ClickHouse hydration row"
                );
                return;
            }
        };
        let event = match row.into_event() {
            Ok(event) => event,
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    processed_events = *processed_events,
                    "failed to convert ClickHouse hydration row into event"
                );
                return;
            }
        };
        events.push(event);
        *processed_events = (*processed_events).saturating_add(1);
    }

    fn record_duration(&self, started: Instant) {
        self.metrics.hydration_duration_ms.store(
            started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64,
            Ordering::Relaxed,
        );
    }
}

fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

#[cfg(test)]
mod tests {
    use super::HydrationService;
    use crate::{ClickHouseConfig, ClickHouseMetrics, EventStore, InMemoryStorage};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Clone, Debug)]
    struct TestHttpResponse {
        status_code: u16,
        body: String,
        content_type: &'static str,
    }

    #[derive(Clone, Debug)]
    struct CapturedRequest {
        path: String,
    }

    async fn spawn_http_test_server(
        responses: Vec<TestHttpResponse>,
    ) -> (
        String,
        Arc<parking_lot::RwLock<Vec<CapturedRequest>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test listener");
        let address = listener.local_addr().expect("listener local addr");
        let captured = Arc::new(parking_lot::RwLock::new(Vec::new()));
        let captured_handle = captured.clone();
        let responses = Arc::new(parking_lot::RwLock::new(std::collections::VecDeque::from(
            responses,
        )));
        let responses_handle = responses.clone();
        let join = tokio::spawn(async move {
            loop {
                let response = {
                    let mut guard = responses_handle.write();
                    guard.pop_front()
                };
                let Some(response) = response else {
                    break;
                };

                let (mut socket, _) = listener.accept().await.expect("accept test request");
                let request = read_request(&mut socket).await.expect("read request");
                captured_handle.write().push(request);
                let status_text = match response.status_code {
                    200 => "OK",
                    500 => "Internal Server Error",
                    _ => "Test Response",
                };
                let reply = format!(
                    "HTTP/1.1 {} {}\r\ncontent-length: {}\r\ncontent-type: {}\r\nconnection: close\r\n\r\n{}",
                    response.status_code,
                    status_text,
                    response.body.len(),
                    response.content_type,
                    response.body
                );
                socket
                    .write_all(reply.as_bytes())
                    .await
                    .expect("write response");
            }
        });

        (format!("http://{address}"), captured, join)
    }

    async fn read_request(socket: &mut tokio::net::TcpStream) -> std::io::Result<CapturedRequest> {
        let mut buffer = Vec::new();
        let mut chunk = [0_u8; 1024];
        loop {
            let bytes_read = socket.read(&mut chunk).await?;
            if bytes_read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..bytes_read]);
            if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }
        let request = String::from_utf8_lossy(&buffer).into_owned();
        let path = request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or_default()
            .to_owned();
        Ok(CapturedRequest { path })
    }

    fn json_each_row_body() -> String {
        let row_one = serde_json::json!({
            "seq_id": 1,
            "ingest_ts_unix_ms": 1700000000001_i64,
            "ingest_ts_mono_ns": 10_u64,
            "source_id": "rpc-mainnet",
            "payload_json": serde_json::to_string(&serde_json::json!({
                "type": "TxDecoded",
                "data": {
                    "hash": vec![1_u8; 32],
                    "tx_type": 2,
                    "sender": vec![9_u8; 20],
                    "nonce": 1,
                    "chain_id": 1,
                    "to": null,
                    "value_wei": null,
                    "gas_limit": null,
                    "gas_price_wei": null,
                    "max_fee_per_gas_wei": null,
                    "max_priority_fee_per_gas_wei": null,
                    "max_fee_per_blob_gas_wei": null,
                    "calldata_len": null
                }
            }))
            .expect("serialize payload one"),
        });
        let row_two = serde_json::json!({
            "seq_id": 2,
            "ingest_ts_unix_ms": 1700000000002_i64,
            "ingest_ts_mono_ns": 20_u64,
            "source_id": "rpc-mainnet",
            "payload_json": serde_json::to_string(&serde_json::json!({
                "type": "TxSeen",
                "data": {
                    "hash": vec![2_u8; 32],
                    "peer_id": "peer-2",
                    "seen_at_unix_ms": 1700000000002_i64,
                    "seen_at_mono_ns": 20_u64
                }
            }))
            .expect("serialize payload two"),
        });

        format!(
            "{}\n{}\n",
            serde_json::to_string(&row_one).expect("serialize row one"),
            serde_json::to_string(&row_two).expect("serialize row two"),
        )
    }

    fn json_each_row_body_with_invalid_payload() -> String {
        let row_one = serde_json::json!({
            "seq_id": 1,
            "ingest_ts_unix_ms": 1700000000001_i64,
            "ingest_ts_mono_ns": 10_u64,
            "source_id": "rpc-mainnet",
            "payload_json": serde_json::to_string(&serde_json::json!({
                "type": "TxDecoded",
                "data": {
                    "hash": vec![1_u8; 32],
                    "tx_type": 2,
                    "sender": vec![9_u8; 20],
                    "nonce": 1,
                    "chain_id": 1,
                    "to": null,
                    "value_wei": null,
                    "gas_limit": null,
                    "gas_price_wei": null,
                    "max_fee_per_gas_wei": null,
                    "max_priority_fee_per_gas_wei": null,
                    "max_fee_per_blob_gas_wei": null,
                    "calldata_len": null
                }
            }))
            .expect("serialize payload one"),
        });
        let row_bad = serde_json::json!({
            "seq_id": 99,
            "ingest_ts_unix_ms": 1700000000009_i64,
            "ingest_ts_mono_ns": 99_u64,
            "source_id": "rpc-mainnet",
            "payload_json": "not-json",
        });
        let row_two = serde_json::json!({
            "seq_id": 2,
            "ingest_ts_unix_ms": 1700000000002_i64,
            "ingest_ts_mono_ns": 20_u64,
            "source_id": "rpc-mainnet",
            "payload_json": serde_json::to_string(&serde_json::json!({
                "type": "TxSeen",
                "data": {
                    "hash": vec![2_u8; 32],
                    "peer_id": "peer-2",
                    "seen_at_unix_ms": 1700000000002_i64,
                    "seen_at_mono_ns": 20_u64
                }
            }))
            .expect("serialize payload two"),
        });

        format!(
            "{}\n{}\n{}\n",
            serde_json::to_string(&row_one).expect("serialize row one"),
            serde_json::to_string(&row_bad).expect("serialize bad row"),
            serde_json::to_string(&row_two).expect("serialize row two"),
        )
    }

    fn decoded_query_value(path: &str) -> String {
        let request_url =
            reqwest::Url::parse(&format!("http://127.0.0.1{path}")).expect("parse request url");
        request_url
            .query_pairs()
            .find_map(|(key, value)| (key == "query").then(|| value.into_owned()))
            .expect("query parameter present")
    }

    #[tokio::test]
    async fn hydration_service_returns_zero_on_unreachable_server() {
        let service = HydrationService::new(
            &ClickHouseConfig {
                url: "http://127.0.0.1:19999".to_owned(),
                ..ClickHouseConfig::default()
            },
            Arc::new(ClickHouseMetrics::default()),
        );
        let storage = Arc::new(parking_lot::RwLock::new(InMemoryStorage::default()));

        let max_seq_id = service.run(storage).await;

        assert_eq!(max_seq_id, 0);
    }

    #[tokio::test]
    async fn hydration_service_advances_seq_id_from_replayed_events() {
        let (url, requests, server) = spawn_http_test_server(vec![TestHttpResponse {
            status_code: 200,
            body: json_each_row_body(),
            content_type: "application/x-ndjson",
        }])
        .await;
        let metrics = Arc::new(ClickHouseMetrics::default());
        let service = HydrationService::new(
            &ClickHouseConfig {
                url,
                database: "analytics".to_owned(),
                ttl_hours: 4,
                ..ClickHouseConfig::default()
            },
            metrics.clone(),
        );
        let storage = Arc::new(parking_lot::RwLock::new(InMemoryStorage::default()));
        let before = super::current_unix_ms();

        let max_seq_id = service.run(storage.clone()).await;
        let after = super::current_unix_ms();

        assert_eq!(max_seq_id, 2);
        assert_eq!(storage.read().recent_transactions(10).len(), 1);
        assert_eq!(
            metrics
                .hydration_events_total
                .load(std::sync::atomic::Ordering::Relaxed),
            2
        );
        let captured = requests.read().clone();
        assert_eq!(captured.len(), 1);
        assert!(captured[0].path.contains("database=analytics"));
        assert!(captured[0].path.contains("FORMAT+JSONEachRow"));
        assert_eq!(service.ttl_hours, 4);
        let query = decoded_query_value(&captured[0].path);
        let cutoff_ms = query
            .split("ingest_ts_unix_ms >= ")
            .nth(1)
            .and_then(|suffix| suffix.split_whitespace().next())
            .expect("query cutoff should be present")
            .parse::<i64>()
            .expect("cutoff should parse");
        let ttl_window_ms = i64::from(4_u16) * 3_600_000;
        assert!(cutoff_ms >= before - ttl_window_ms);
        assert!(cutoff_ms <= after - ttl_window_ms);
        server.abort();
    }

    #[tokio::test]
    async fn hydration_service_skips_invalid_rows_and_keeps_valid_events() {
        let (url, _requests, server) = spawn_http_test_server(vec![TestHttpResponse {
            status_code: 200,
            body: json_each_row_body_with_invalid_payload(),
            content_type: "application/x-ndjson",
        }])
        .await;
        let metrics = Arc::new(ClickHouseMetrics::default());
        let service = HydrationService::new(
            &ClickHouseConfig {
                url,
                database: "analytics".to_owned(),
                ttl_hours: 4,
                ..ClickHouseConfig::default()
            },
            metrics.clone(),
        );
        let storage = Arc::new(parking_lot::RwLock::new(InMemoryStorage::default()));

        let max_seq_id = service.run(storage.clone()).await;

        assert_eq!(max_seq_id, 2);
        assert_eq!(storage.read().latest_seq_id(), Some(2));
        assert_eq!(storage.read().recent_transactions(10).len(), 1);
        assert_eq!(
            metrics
                .hydration_events_total
                .load(std::sync::atomic::Ordering::Relaxed),
            2
        );

        server.abort();
    }
}
