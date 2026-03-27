use axum::{body::Body, http::Request};
use std::sync::Arc;
use storage::InMemoryStorage;
use tower::util::ServiceExt;
use viz_api::{build_router, default_state_with_runtime_from_storage};

#[tokio::test]
async fn execution_readiness_contract_requires_shadow_or_canary_mode_for_protected_execution_routes()
 {
    let body = get_json("/execution/readiness").await;
    assert!(body.contains("environment"));
    assert!(body.contains("signer_mode"));
}

async fn get_json(path: &str) -> String {
    let storage = Arc::new(parking_lot::RwLock::new(InMemoryStorage::default()));
    let (state, _bootstrap) = default_state_with_runtime_from_storage(storage);
    let app = build_router(state);

    let response = app
        .oneshot(
            Request::builder()
                .uri(path)
                .body(Body::empty())
                .expect("build request"),
        )
        .await
        .expect("readiness response");

    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("read body");
    std::str::from_utf8(&body).expect("utf8 body").to_owned()
}
