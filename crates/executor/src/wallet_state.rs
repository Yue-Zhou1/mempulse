/// Wallet-level execution health projection surfaced to operators.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WalletHealthView {
    pub address: String,
    pub next_nonce: u64,
    pub kill_switch_active: bool,
}
