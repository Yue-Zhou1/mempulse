/// Minimal paper-trading outcome report.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PaperTradingReport {
    pub predicted_value_wei: i128,
    pub realized_value_wei: i128,
}
