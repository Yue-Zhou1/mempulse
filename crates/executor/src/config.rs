use crate::CanaryPolicy;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionMode {
    Disabled,
    Shadow,
    Live,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionConfig {
    pub mode: ExecutionMode,
    pub canary_policy: CanaryPolicy,
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self {
            mode: ExecutionMode::Disabled,
            canary_policy: CanaryPolicy::default(),
        }
    }
}

impl ExecutionConfig {
    /// Returns whether the strategy is executable under the current mode and canary allowlist.
    pub fn allows_strategy(&self, strategy: &str) -> bool {
        match self.mode {
            ExecutionMode::Disabled => false,
            ExecutionMode::Shadow | ExecutionMode::Live => self.canary_policy.allows(strategy),
        }
    }
}
