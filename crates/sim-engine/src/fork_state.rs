//! Helpers for block-pinned, RPC-backed full-state simulation mode.

use crate::{Result, SimulationTxInput, StateProvider};
use common::Address;
use std::collections::BTreeSet;

const DEFAULT_TOUCHED_SLOT: [u8; 32] = [0_u8; 32];

pub fn prefetch_touched_full_state(
    provider: &dyn StateProvider,
    txs: &[SimulationTxInput],
) -> Result<()> {
    let mut touched_accounts = BTreeSet::<Address>::new();
    for tx in txs {
        touched_accounts.insert(tx.decoded.sender);
        if let Some(to) = tx.decoded.to {
            touched_accounts.insert(to);
        }
    }

    for address in touched_accounts {
        let _ = provider.account_code(address)?;
        let _ = provider.storage_slot(address, DEFAULT_TOUCHED_SLOT)?;
    }

    Ok(())
}
