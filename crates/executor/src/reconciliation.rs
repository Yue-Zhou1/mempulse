#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ReconciliationReport {
    pub realized_pnl_wei: i128,
    pub gas_spent_wei: u128,
    pub inventory_delta_wei: i128,
}
