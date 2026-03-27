use axum::{body::Body, http::Request};
use std::sync::Arc;
use storage::InMemoryStorage;
use tower::util::ServiceExt;
use viz_api::{build_router, default_state_with_runtime_from_storage};

#[tokio::test]
async fn paper_trading_report_exposes_realized_vs_predicted_outcomes() {
    let storage = Arc::new(parking_lot::RwLock::new(InMemoryStorage::default()));
    let (state, _bootstrap) = default_state_with_runtime_from_storage(storage);
    let app = build_router(state);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/execution/paper-trading/report")
                .body(Body::empty())
                .expect("build request"),
        )
        .await
        .expect("paper trading report response");

    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("read body");
    let body_text = std::str::from_utf8(&body).expect("utf8 body");
    assert!(body_text.contains("predicted_value_wei"));
    assert!(body_text.contains("realized_value_wei"));
}
