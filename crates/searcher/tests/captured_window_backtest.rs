use common::SourceId;
use event_log::{EventEnvelope, EventPayload, TxConfirmed, TxDecoded};
use replay::run_captured_window_backtest;

fn sample_window() -> Vec<EventEnvelope> {
    vec![
        EventEnvelope {
            seq_id: 1,
            ingest_ts_unix_ms: 1_700_000_000_000,
            ingest_ts_mono_ns: 10,
            source_id: SourceId::new("rpc-mainnet"),
            payload: EventPayload::TxDecoded(TxDecoded {
                hash: [0x91; 32],
                tx_type: 2,
                sender: [0xaa; 20],
                nonce: 7,
                chain_id: Some(1),
                to: Some([0xbb; 20]),
                value_wei: Some(1_000_000_000_000_000),
                gas_limit: Some(210_000),
                gas_price_wei: None,
                max_fee_per_gas_wei: Some(45_000_000_000),
                max_priority_fee_per_gas_wei: Some(2_000_000_000),
                max_fee_per_blob_gas_wei: None,
                calldata_len: Some(4),
            }),
        },
        EventEnvelope {
            seq_id: 2,
            ingest_ts_unix_ms: 1_700_000_000_100,
            ingest_ts_mono_ns: 20,
            source_id: SourceId::new("rpc-mainnet"),
            payload: EventPayload::TxConfirmedFinal(TxConfirmed {
                hash: [0x91; 32],
                block_number: 20_000_001,
                block_hash: [0xcc; 32],
            }),
        },
    ]
}

#[test]
fn captured_window_backtest_emits_realized_outcome_summary() {
    let report = run_captured_window_backtest(&sample_window()).unwrap();
    assert!(report.realized_outcomes > 0);
    assert!(report.simulation_parity_ratio > 0.0);
}
