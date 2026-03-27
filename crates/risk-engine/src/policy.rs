#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RiskPolicy;

impl RiskPolicy {
    /// Returns whether policy permits live capital execution.
    pub fn allows_live_execution(&self) -> bool {
        false
    }
}
