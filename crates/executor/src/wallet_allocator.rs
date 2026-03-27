use std::collections::HashMap;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalletAssignment {
    pub address: String,
    pub pool: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalletAllocator {
    strategy_pool_prefixes: Vec<(String, String)>,
    wallet_by_pool: HashMap<String, String>,
}

impl WalletAllocator {
    pub fn assign(&self, strategy: &str) -> Option<WalletAssignment> {
        let pool = self
            .strategy_pool_prefixes
            .iter()
            .find(|(prefix, _)| strategy.starts_with(prefix))
            .map(|(_, pool)| pool.as_str())
            .or_else(|| {
                self.strategy_pool_prefixes
                    .iter()
                    .find(|(prefix, _)| prefix == "default")
                    .map(|(_, pool)| pool.as_str())
            })?;

        let address = self.wallet_by_pool.get(pool)?;
        Some(WalletAssignment {
            address: address.clone(),
            pool: pool.to_string(),
        })
    }
}

pub fn wallet_allocator() -> WalletAllocator {
    WalletAllocator {
        strategy_pool_prefixes: vec![
            ("canary-".to_string(), "pool-a".to_string()),
            ("default".to_string(), "pool-b".to_string()),
        ],
        wallet_by_pool: HashMap::from([
            (
                "pool-a".to_string(),
                "0x00000000000000000000000000000000000000a1".to_string(),
            ),
            (
                "pool-b".to_string(),
                "0x00000000000000000000000000000000000000b1".to_string(),
            ),
        ]),
    }
}
