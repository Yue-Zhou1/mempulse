#![forbid(unsafe_code)]

use crate::strategies::StrategyKind;
use serde::{Deserialize, Serialize};

/// Tunable strategy and value-model parameters for searcher ranking.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StrategyConfig {
    pub sandwich_bonus: u32,
    pub backrun_bonus: u32,
    pub arb_bonus: u32,
    pub bundle_bonus: u32,
    pub wei_per_score_point: u128,
    pub default_gas_price_wei: u128,
}

impl Default for StrategyConfig {
    fn default() -> Self {
        Self {
            sandwich_bonus: 500,
            backrun_bonus: 300,
            arb_bonus: 200,
            bundle_bonus: 400,
            wei_per_score_point: 5_000_000_000_000,
            default_gas_price_wei: 40_000_000_000,
        }
    }
}

impl StrategyConfig {
    /// Returns the configured static bonus for one strategy family.
    pub const fn strategy_bonus(&self, kind: StrategyKind) -> u32 {
        match kind {
            StrategyKind::SandwichCandidate => self.sandwich_bonus,
            StrategyKind::BackrunCandidate => self.backrun_bonus,
            StrategyKind::ArbCandidate => self.arb_bonus,
            StrategyKind::BundleCandidate => self.bundle_bonus,
        }
    }
}
