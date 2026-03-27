use common::{Address, TxHash};
use event_log::TxDecoded;
use sim_engine::{
    AccountSeed, ChainContext, SimError, SimulationMode, SimulationTxInput, StateProvider,
    simulate_with_mode,
};
use std::sync::atomic::{AtomicUsize, Ordering};

fn hash(v: u8) -> TxHash {
    [v; 32]
}

fn address(v: u8) -> Address {
    [v; 20]
}

fn context() -> ChainContext {
    ChainContext {
        chain_id: 1,
        block_number: 20_000_001,
        block_timestamp: 1_710_000_100,
        gas_limit: 30_000_000,
        base_fee_wei: 1_000_000_000,
        coinbase: address(0x55),
        state_root: hash(0xaa),
    }
}

fn swap_input() -> SimulationTxInput {
    SimulationTxInput {
        decoded: TxDecoded {
            hash: hash(1),
            tx_type: 2,
            sender: address(0x11),
            nonce: 0,
            chain_id: Some(1),
            to: Some(address(0x22)),
            value_wei: Some(0),
            gas_limit: Some(120_000),
            gas_price_wei: None,
            max_fee_per_gas_wei: Some(30_000_000_000),
            max_priority_fee_per_gas_wei: Some(2_000_000_000),
            max_fee_per_blob_gas_wei: None,
            calldata_len: Some(4),
        },
        calldata: Some(vec![0xde, 0xad, 0xbe, 0xef]),
    }
}

#[derive(Default)]
struct MockFullStateProvider {
    code_calls: AtomicUsize,
    storage_calls: AtomicUsize,
}

impl MockFullStateProvider {
    fn code_requests(&self) -> usize {
        self.code_calls.load(Ordering::Relaxed)
    }

    fn storage_requests(&self) -> usize {
        self.storage_calls.load(Ordering::Relaxed)
    }
}

impl StateProvider for MockFullStateProvider {
    fn account_seed(&self, _address: Address) -> Result<Option<AccountSeed>, SimError> {
        Ok(Some(AccountSeed {
            balance_wei: 2_000_000_000_000_000_000_000_000_000_000,
            nonce: 0,
        }))
    }

    fn account_code(&self, _address: Address) -> Result<Option<Vec<u8>>, SimError> {
        self.code_calls.fetch_add(1, Ordering::Relaxed);
        Ok(None)
    }

    fn storage_slot(
        &self,
        _address: Address,
        _slot: [u8; 32],
    ) -> Result<Option<[u8; 32]>, SimError> {
        self.storage_calls.fetch_add(1, Ordering::Relaxed);
        Ok(None)
    }
}

#[test]
fn rpc_backed_full_state_mode_fetches_code_and_storage_for_touched_accounts() {
    let provider = MockFullStateProvider::default();
    let result = simulate_with_mode(
        &context(),
        &[swap_input()],
        SimulationMode::RpcBackedFullState(&provider),
    )
    .expect("full-state simulation result");

    assert_eq!(result.tx_results.len(), 1);
    assert!(provider.code_requests() > 0);
    assert!(provider.storage_requests() > 0);
}
