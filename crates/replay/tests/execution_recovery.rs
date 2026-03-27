use common::SourceId;
use event_log::{EventEnvelope, EventPayload, ExecutionSubmitted};
use replay::recover_execution_state;

#[test]
fn execution_recovery_rebuilds_pending_submission_state_after_crash() {
    let recovered = recover_execution_state(sample_crash_journal()).unwrap();
    assert_eq!(recovered.pending_submission_count, 1);
}

fn sample_crash_journal() -> Vec<EventEnvelope> {
    vec![EventEnvelope {
        seq_id: 1,
        ingest_ts_unix_ms: 1_700_000_000_000,
        ingest_ts_mono_ns: 10,
        source_id: SourceId::new("runtime-core"),
        payload: EventPayload::ExecutionSubmitted(ExecutionSubmitted {
            hash: [0x99; 32],
            relay: "relay-a".to_owned(),
            submission_id: "sub-1".to_owned(),
        }),
    }]
}
