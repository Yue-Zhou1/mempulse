/// Minimal nonce manager state used by the execution boundary.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NonceManager {
    pub next_nonce: Option<u64>,
}
