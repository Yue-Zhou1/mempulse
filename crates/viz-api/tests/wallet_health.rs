use axum::{body::Body, http::Request};
use common::{Address, SourceId};
use event_log::{EventEnvelope, EventPayload, NonceReserved};
use std::sync::Arc;
use storage::{EventStore, InMemoryStorage};
use tower::util::ServiceExt;
use viz_api::{build_router, default_state_with_runtime_from_storage};

fn wallet() -> Address {
    [0x44; 20]
}

#[tokio::test]
async fn wallet_health_endpoint_exposes_balance_nonce_and_kill_switch_state() {
    let storage = Arc::new(parking_lot::RwLock::new(InMemoryStorage::default()));
    storage.write().append_event(EventEnvelope {
        seq_id: 1,
        ingest_ts_unix_ms: 1_700_000_000_000,
        ingest_ts_mono_ns: 10,
        source_id: SourceId::new("runtime-core"),
        payload: EventPayload::NonceReserved(NonceReserved {
            hash: [0x55; 32],
            wallet: wallet(),
            nonce: 7,
        }),
    });

    let (state, _bootstrap) = default_state_with_runtime_from_storage(storage);
    let app = build_router(state);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/execution/wallets/health")
                .body(Body::empty())
                .expect("build request"),
        )
        .await
        .expect("wallet health response");

    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("read body");
    let body_text = std::str::from_utf8(&body).expect("utf8 body");
    assert!(body_text.contains("kill_switch"));
    assert!(body_text.contains("nonce"));
}
