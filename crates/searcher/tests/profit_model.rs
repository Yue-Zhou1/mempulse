use common::{Address, TxHash};
use event_log::TxDecoded;
use searcher::{SearcherInputTx, rank_with_profit_model};

fn hash(v: u8) -> TxHash {
    [v; 32]
}

fn address(v: u8) -> Address {
    [v; 20]
}

fn sample_batch() -> Vec<SearcherInputTx<'static>> {
    let uniswap_v2 = [
        0x7a, 0x25, 0x0d, 0x56, 0x30, 0xb4, 0xcf, 0x53, 0x97, 0x39, 0xdf, 0x2c, 0x5d, 0xac, 0xb4,
        0xc6, 0x59, 0xf2, 0x48, 0x8d,
    ];

    vec![
        SearcherInputTx::owned(
            TxDecoded {
                hash: hash(0x81),
                tx_type: 2,
                sender: address(0x81),
                nonce: 1,
                chain_id: Some(1),
                to: Some(uniswap_v2),
                value_wei: Some(1_000_000_000_000_000),
                gas_limit: Some(250_000),
                gas_price_wei: None,
                max_fee_per_gas_wei: Some(50_000_000_000),
                max_priority_fee_per_gas_wei: Some(7_000_000_000),
                max_fee_per_blob_gas_wei: None,
                calldata_len: Some(256),
            },
            vec![0x38, 0xed, 0x17, 0x39, 1, 2, 3, 4, 5, 6, 7, 8],
        ),
        SearcherInputTx::owned(
            TxDecoded {
                hash: hash(0x82),
                tx_type: 2,
                sender: address(0x82),
                nonce: 2,
                chain_id: Some(1),
                to: Some(uniswap_v2),
                value_wei: Some(1_000_000_000_000_000),
                gas_limit: Some(450_000),
                gas_price_wei: None,
                max_fee_per_gas_wei: Some(70_000_000_000),
                max_priority_fee_per_gas_wei: Some(3_000_000_000),
                max_fee_per_blob_gas_wei: None,
                calldata_len: Some(256),
            },
            vec![0x38, 0xed, 0x17, 0x39, 8, 7, 6, 5, 4, 3, 2, 1],
        ),
    ]
}

#[test]
fn profit_model_ranks_candidates_by_expected_value_after_gas() {
    let top = rank_with_profit_model(&sample_batch()).remove(0);
    assert!(top.breakdown.strategy_bonus > 0);
    assert!(top.expected_value_wei > 0);
}
