use std::collections::HashSet;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RiskPolicy {
    allowed_canary_strategies: HashSet<String>,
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
}
