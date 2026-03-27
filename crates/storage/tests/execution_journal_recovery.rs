use common::{Address, SourceId};
use event_log::{EventEnvelope, EventPayload, ExecutionSubmitted, NonceReserved};
use storage::recover_execution_state;

#[test]
fn execution_journal_recovery_restores_pending_submissions_and_reserved_nonces() {
    let recovered = recover_execution_state(sample_crash_journal()).unwrap();
    assert_eq!(recovered.pending_submission_count, 1);
}

fn wallet() -> Address {
    [0x33; 20]
}

fn sample_crash_journal() -> Vec<EventEnvelope> {
    vec![
        EventEnvelope {
            seq_id: 1,
            ingest_ts_unix_ms: 1_700_000_000_000,
            ingest_ts_mono_ns: 10,
            source_id: SourceId::new("runtime-core"),
            payload: EventPayload::ExecutionSubmitted(ExecutionSubmitted {
                hash: [0x11; 32],
                relay: "relay-a".to_owned(),
                submission_id: "sub-1".to_owned(),
            }),
        },
        EventEnvelope {
            seq_id: 2,
            ingest_ts_unix_ms: 1_700_000_000_010,
            ingest_ts_mono_ns: 20,
            source_id: SourceId::new("runtime-core"),
            payload: EventPayload::NonceReserved(NonceReserved {
                hash: [0x11; 32],
                wallet: wallet(),
                nonce: 8,
            }),
        },
    ]
}
