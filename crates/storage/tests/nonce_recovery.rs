use common::{Address, SourceId};
use event_log::{EventEnvelope, EventPayload, NonceReserved};
use storage::recover_reserved_nonces;

fn wallet() -> Address {
    [0x11; 20]
}

fn sample_execution_journal() -> Vec<EventEnvelope> {
    vec![EventEnvelope {
        seq_id: 1,
        ingest_ts_unix_ms: 1_700_000_000_000,
        ingest_ts_mono_ns: 10,
        source_id: SourceId::new("runtime-core"),
        payload: EventPayload::NonceReserved(NonceReserved {
            hash: [0x22; 32],
            wallet: wallet(),
            nonce: 41,
        }),
    }]
}

#[test]
fn nonce_reservation_survives_restart_replay() {
    let recovered = recover_reserved_nonces(sample_execution_journal());
    assert_eq!(recovered.next_nonce(wallet()), 42);
}
