use std::collections::HashSet;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RiskPolicy {
    allowed_canary_strategies: HashSet<String>,
    allowed_capital_pools: HashSet<String>,
    rebid_replace_threshold_bps: u16,
}

impl Default for RiskPolicy {
    fn default() -> Self {
        Self {
            allowed_canary_strategies: HashSet::default(),
            allowed_capital_pools: HashSet::from(["pool-a".to_string()]),
            rebid_replace_threshold_bps: 2_000,
        }
    }
}

impl RiskPolicy {
    /// Returns whether policy permits live capital execution.
    pub fn allows_live_execution(&self) -> bool {
        false
    }

    /// Returns whether a strategy is allowlisted for canary execution.
    pub fn allows_canary_strategy(&self, strategy: &str) -> bool {
        self.allowed_canary_strategies.contains(strategy)
    }

    /// Returns whether a capital pool is allowed for live execution.
    pub fn allows_capital_pool(&self, pool: &str) -> bool {
        self.allowed_capital_pools.contains(pool)
    }

    /// Returns the rebid replace threshold represented as a probability delta.
    pub fn rebid_replace_threshold(&self) -> f64 {
        self.rebid_replace_threshold_bps as f64 / 10_000.0
    }
}
