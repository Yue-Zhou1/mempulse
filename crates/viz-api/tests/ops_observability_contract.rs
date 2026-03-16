use axum::body::{Body, to_bytes};
use axum::http::Request;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use tower::util::ServiceExt;
use viz_api::{build_router, default_state_with_runtime};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root path")
}

fn exported_metric_names(payload: &str) -> BTreeSet<String> {
    payload
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split_whitespace().next())
        .map(|series| {
            if let Some((metric, _)) = series.split_once('{') {
                metric
            } else {
                series
            }
        })
        .map(ToOwned::to_owned)
        .collect()
}

fn collect_mempulse_metrics(input: &str) -> BTreeSet<String> {
    input
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .filter(|token| token.starts_with("mempulse_"))
        .map(ToOwned::to_owned)
        .collect()
}

fn strip_quoted_segments(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut quote = None::<char>;
    for ch in input.chars() {
        match quote {
            Some(current_quote) if ch == current_quote => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None => output.push(ch),
        }
    }
    output
}

fn promql_identifiers(expr: &str) -> BTreeSet<String> {
    strip_quoted_segments(expr)
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .filter(|token| !token.is_empty())
        .filter(|token| {
            token
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphabetic())
        })
        .map(ToOwned::to_owned)
        .collect()
}

fn is_promql_reserved_word(token: &str) -> bool {
    matches!(
        token,
        "sum"
            | "avg"
            | "min"
            | "max"
            | "rate"
            | "increase"
            | "clamp_min"
            | "by"
            | "without"
            | "on"
            | "ignoring"
            | "group_left"
            | "group_right"
            | "and"
            | "or"
            | "unless"
    )
}

fn likely_metric_identifier(token: &str) -> bool {
    token.contains('_') && !is_promql_reserved_word(token)
}

async fn current_exported_metrics() -> BTreeSet<String> {
    let (state, bootstrap) = default_state_with_runtime();
    let app = build_router(state);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .body(Body::empty())
                .expect("build metrics request"),
        )
        .await
        .expect("run metrics request");

    let body = to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("read metrics payload");
    let payload = String::from_utf8(body.to_vec()).expect("metrics payload is utf8");
    bootstrap.abort_background_tasks();
    exported_metric_names(&payload)
}

#[tokio::test]
async fn prometheus_alert_rules_reference_only_exported_metrics() {
    let exported = current_exported_metrics().await;
    let alerts_path = workspace_root().join("ops/prometheus/alerts.yml");
    let alerts = fs::read_to_string(alerts_path).expect("read alerts rule file");
    let referenced = collect_mempulse_metrics(&alerts);

    assert!(
        !referenced.is_empty(),
        "expected at least one mempulse metric in alerts.yml"
    );
    for metric in referenced {
        assert!(
            exported.contains(&metric),
            "alerts.yml references `{metric}` but /metrics does not export it"
        );
    }
}

#[tokio::test]
async fn grafana_dashboard_queries_use_exported_prefixed_metrics() {
    let exported = current_exported_metrics().await;
    let dashboard_path = workspace_root().join("ops/grafana/dashboards/v2_overview.json");
    let dashboard = fs::read_to_string(dashboard_path).expect("read grafana dashboard");
    let json: serde_json::Value = serde_json::from_str(&dashboard).expect("valid grafana json");

    for panel in json
        .get("panels")
        .and_then(serde_json::Value::as_array)
        .expect("dashboard has panels")
    {
        let panel_title = panel
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("<unnamed-panel>");

        let targets = panel
            .get("targets")
            .and_then(serde_json::Value::as_array)
            .map(|values| values.as_slice())
            .unwrap_or(&[]);
        for target in targets {
            let expr = target
                .get("expr")
                .and_then(serde_json::Value::as_str)
                .expect("target has expr");
            for identifier in promql_identifiers(expr) {
                if !likely_metric_identifier(&identifier) {
                    continue;
                }
                assert!(
                    identifier.starts_with("mempulse_"),
                    "panel `{panel_title}` expression `{expr}` uses non-prefixed metric `{identifier}`"
                );
                assert!(
                    exported.contains(&identifier),
                    "panel `{panel_title}` expression `{expr}` references `{identifier}` but /metrics does not export it"
                );
            }
        }
    }
}

#[tokio::test]
async fn clickhouse_metrics_are_exported_by_prometheus_endpoint() {
    let exported = current_exported_metrics().await;

    for metric in [
        "mempulse_clickhouse_batch_drop_total",
        "mempulse_clickhouse_batch_insert_total",
        "mempulse_clickhouse_last_batch_duration_ms",
        "mempulse_clickhouse_hydration_events_total",
        "mempulse_clickhouse_hydration_duration_ms",
    ] {
        assert!(
            exported.contains(metric),
            "/metrics should export `{metric}`"
        );
    }
}
