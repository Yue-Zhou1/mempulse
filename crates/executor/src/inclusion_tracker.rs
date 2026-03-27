/// Latest durable inclusion status derived from submission updates.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InclusionState {
    pub status: String,
}

/// Minimal in-memory inclusion tracker used by executor control flow.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct InclusionTracker {
    latest: Option<InclusionState>,
}

impl InclusionTracker {
    pub fn observe(&mut self, status: impl Into<String>) {
        self.latest = Some(InclusionState {
            status: status.into(),
        });
    }

    pub fn latest(&self) -> Option<&InclusionState> {
        self.latest.as_ref()
    }
}
