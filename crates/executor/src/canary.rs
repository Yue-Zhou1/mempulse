use std::collections::HashSet;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CanaryPolicy {
    allowed: HashSet<String>,
}

impl CanaryPolicy {
    pub fn new(allowed: impl IntoIterator<Item = String>) -> Self {
        Self {
            allowed: allowed.into_iter().collect(),
        }
    }

    pub fn allows(&self, strategy: &str) -> bool {
        self.allowed.contains(strategy)
    }
}
