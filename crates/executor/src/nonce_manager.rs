use std::collections::HashMap;

/// Minimal nonce manager state used by the execution boundary.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NonceManager {
    next_nonce_by_domain: HashMap<String, u64>,
}

impl NonceManager {
    /// Returns the next nonce that should be used for a wallet, if known.
    pub fn next_nonce(&self, wallet: &str) -> Option<u64> {
        self.next_nonce_in_pool("default", wallet)
    }

    /// Returns the next nonce for a wallet within a strategy pool.
    pub fn next_nonce_in_pool(&self, pool: &str, wallet: &str) -> Option<u64> {
        self.next_nonce_by_domain
            .get(&domain_key(pool, wallet))
            .copied()
    }

    /// Reserves and returns the next nonce for a wallet.
    pub fn reserve(&mut self, wallet: impl Into<String>) -> u64 {
        self.reserve_in_pool("default", wallet)
    }

    /// Reserves and returns the next nonce for a wallet in a pool-scoped nonce domain.
    pub fn reserve_in_pool(
        &mut self,
        pool: impl Into<String>,
        wallet: impl Into<String>,
    ) -> u64 {
        let pool = pool.into();
        let wallet = wallet.into();
        let domain_key = domain_key(&pool, &wallet);
        let nonce = self
            .next_nonce_by_domain
            .get(&domain_key)
            .copied()
            .unwrap_or(0);
        self.next_nonce_by_domain
            .insert(domain_key, nonce.saturating_add(1));
        nonce
    }

    /// Applies a persisted nonce reservation observed from the execution journal.
    pub fn observe_reserved_nonce(&mut self, wallet: impl Into<String>, nonce: u64) {
        self.observe_reserved_nonce_in_pool("default", wallet, nonce);
    }

    /// Applies a persisted nonce reservation for a pool-scoped nonce domain.
    pub fn observe_reserved_nonce_in_pool(
        &mut self,
        pool: impl Into<String>,
        wallet: impl Into<String>,
        nonce: u64,
    ) {
        let pool = pool.into();
        let wallet = wallet.into();
        let domain_key = domain_key(&pool, &wallet);
        let next = nonce.saturating_add(1);
        self.next_nonce_by_domain
            .entry(domain_key)
            .and_modify(|current| *current = (*current).max(next))
            .or_insert(next);
    }
}

fn domain_key(pool: &str, wallet: &str) -> String {
    format!("{pool}:{wallet}")
}
