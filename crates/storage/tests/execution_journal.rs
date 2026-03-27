use common::SourceId;
use event_log::{EventEnvelope, EventPayload, ExecutionIntentCreated};
use storage::{EventStore, ExecutionJournalRecord, InMemoryStorage};

fn run_shadow_mode_once() -> Vec<ExecutionJournalRecord> {
    let mut store = InMemoryStorage::default();
    store.append_event(EventEnvelope {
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

    store.execution_journal().iter().cloned().collect()
}

#[test]
fn execution_journal_shadow_mode_records_execution_intents_without_submission() {
    let rows = run_shadow_mode_once();
    assert!(
        rows.iter().any(|row| row.kind == "ExecutionIntentCreated"),
        "shadow mode should emit execution intents"
    );
    assert!(
        rows.iter().all(|row| row.kind != "ExecutionSubmitted"),
        "shadow mode must not emit submitted rows"
    );
}
