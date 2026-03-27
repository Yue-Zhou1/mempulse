use std::collections::HashMap;

/// Minimal nonce manager state used by the execution boundary.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NonceManager {
    next_nonce_by_wallet: HashMap<String, u64>,
}

impl NonceManager {
    /// Returns the next nonce that should be used for a wallet, if known.
    pub fn next_nonce(&self, wallet: &str) -> Option<u64> {
        self.next_nonce_by_wallet.get(wallet).copied()
    }

    /// Reserves and returns the next nonce for a wallet.
    pub fn reserve(&mut self, wallet: impl Into<String>) -> u64 {
        let wallet = wallet.into();
        let nonce = self.next_nonce_by_wallet.get(&wallet).copied().unwrap_or(0);
        self.next_nonce_by_wallet
            .insert(wallet, nonce.saturating_add(1));
        nonce
    }

    /// Applies a persisted nonce reservation observed from the execution journal.
    pub fn observe_reserved_nonce(&mut self, wallet: impl Into<String>, nonce: u64) {
        let wallet = wallet.into();
        let next = nonce.saturating_add(1);
        self.next_nonce_by_wallet
            .entry(wallet)
            .and_modify(|current| *current = (*current).max(next))
            .or_insert(next);
    }
}
