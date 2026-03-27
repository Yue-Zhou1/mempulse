use axum::{body::Body, http::Request};
use common::SourceId;
use event_log::{EventEnvelope, EventPayload, ExecutionIntentCreated};
use std::sync::Arc;
use storage::{EventStore, InMemoryStorage};
use tower::util::ServiceExt;
use viz_api::{build_router, default_state_with_runtime_from_storage};

#[tokio::test]
async fn execution_shadow_mode_events_surface_execution_intents_without_submission() {
    let storage = Arc::new(parking_lot::RwLock::new(InMemoryStorage::default()));
    storage.write().append_event(EventEnvelope {
        seq_id: 1,
        ingest_ts_unix_ms: 1_700_000_000_000,
        ingest_ts_mono_ns: 10,
        source_id: SourceId::new("runtime-core"),
        payload: EventPayload::ExecutionIntentCreated(ExecutionIntentCreated {
            hash: [0x11; 32],
            mode: "shadow".to_owned(),
            block_number: 20_000_000,
        }),
    });

    let (state, _bootstrap) = default_state_with_runtime_from_storage(storage);
    let app = build_router(state);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/events?types=ExecutionIntentCreated&limit=10")
                .body(Body::empty())
                .expect("build request"),
        )
        .await
        .expect("events response");

    assert_eq!(response.status(), axum::http::StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("read body");
    let payload: Vec<EventEnvelope> = serde_json::from_slice(&body).expect("decode events");

    assert!(
        payload
            .iter()
            .any(|event| matches!(event.payload, EventPayload::ExecutionIntentCreated(_)))
    );
    assert!(
        payload
            .iter()
            .all(|event| !matches!(event.payload, EventPayload::ExecutionSubmitted(_)))
    );
}
