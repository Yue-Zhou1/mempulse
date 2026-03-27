#![forbid(unsafe_code)]

use crate::{
    OpportunityCandidate, SearcherConfig, SearcherInputTx, StrategyConfig, StrategyKind,
    rank_opportunity_batch, scoring::gas_cost_wei,
};
use common::TxHash;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const DEFAULT_MAX_ADVERSE_SELECTION_SCORE: f64 = 0.85;

/// Explicit profit estimate for a ranked candidate.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProfitEstimate {
    pub gross_value_wei: u128,
    pub gas_cost_wei: u128,
    pub expected_value_wei: i128,
}

/// Candidate annotated with value-after-gas fields used for paper and shadow evaluation.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProfitRankedCandidate {
    pub tx_hash: TxHash,
    pub strategy: StrategyKind,
    pub score: u32,
    pub breakdown: crate::OpportunityScoreBreakdown,
    pub expected_value_wei: i128,
    pub gross_value_wei: u128,
    pub gas_cost_wei: u128,
}

/// Ranks opportunities by expected value after gas under the default strategy config.
pub fn rank_with_profit_model(batch: &[SearcherInputTx<'_>]) -> Vec<ProfitRankedCandidate> {
    let strategy_config = StrategyConfig::default();
    let score_ranked = rank_opportunity_batch(
        batch,
        SearcherConfig {
            min_score: 0,
            max_candidates: 1_024,
        },
    )
    .candidates;
    let tx_meta = index_tx_meta(batch);

    let mut out = score_ranked
        .into_iter()
        .map(|candidate| {
            let estimate = estimate_profit(&candidate, &strategy_config, &tx_meta);
            ProfitRankedCandidate {
                tx_hash: candidate.tx_hash,
                strategy: candidate.strategy,
                score: candidate.score,
                breakdown: candidate.breakdown,
                expected_value_wei: estimate.expected_value_wei,
                gross_value_wei: estimate.gross_value_wei,
                gas_cost_wei: estimate.gas_cost_wei,
            }
        })
        .collect::<Vec<_>>();

    out.sort_by(|left, right| {
        right
            .expected_value_wei
            .cmp(&left.expected_value_wei)
            .then_with(|| right.score.cmp(&left.score))
            .then_with(|| left.tx_hash.cmp(&right.tx_hash))
    });
    out
}

fn index_tx_meta(batch: &[SearcherInputTx<'_>]) -> HashMap<TxHash, (u64, u128)> {
    let mut out = HashMap::with_capacity(batch.len());
    for tx in batch {
        let gas_limit = tx.decoded.gas_limit.unwrap_or(200_000);
        let gas_price_wei = tx
            .decoded
            .max_fee_per_gas_wei
            .or(tx.decoded.gas_price_wei)
            .unwrap_or(40_000_000_000);
        out.insert(tx.decoded.hash, (gas_limit, gas_price_wei));
    }
    out
}

fn estimate_profit(
    candidate: &OpportunityCandidate,
    config: &StrategyConfig,
    tx_meta: &HashMap<TxHash, (u64, u128)>,
) -> ProfitEstimate {
    let gross_value_wei = (candidate.score as u128).saturating_mul(config.wei_per_score_point);
    let (gas_limit, gas_price_wei) = tx_meta
        .get(&candidate.tx_hash)
        .copied()
        .unwrap_or((200_000, config.default_gas_price_wei));
    let gas_cost_wei = gas_cost_wei(gas_limit, gas_price_wei);
    let expected_value_wei = (gross_value_wei as i128).saturating_sub(gas_cost_wei as i128);

    ProfitEstimate {
        gross_value_wei,
        gas_cost_wei,
        expected_value_wei,
    }
}

/// Converts a profit estimate into an adverse-selection score in [0.0, 1.0].
pub fn adverse_selection_score(estimate: &ProfitEstimate) -> f64 {
    if estimate.gross_value_wei == 0 {
        return 1.0;
    }

    let retained = (estimate.expected_value_wei.max(0) as f64) / estimate.gross_value_wei as f64;
    (1.0 - retained).clamp(0.0, 1.0)
}
