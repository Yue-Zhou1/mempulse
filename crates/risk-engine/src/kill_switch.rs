use std::sync::atomic::{AtomicBool, Ordering};

/// Central kill switch gate for execution safety checks.
#[derive(Debug, Default)]
pub struct KillSwitch {
    blocked: AtomicBool,
}

impl KillSwitch {
    /// Enables the kill switch, blocking execution.
    pub fn trip(&self) {
        self.blocked.store(true, Ordering::SeqCst);
    }

    /// Returns whether execution is currently blocked.
    pub fn is_blocked(&self) -> bool {
        self.blocked.load(Ordering::SeqCst)
    }
}
