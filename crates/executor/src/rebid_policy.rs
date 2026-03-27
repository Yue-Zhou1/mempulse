#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExecutionState {
    pub observed_head_advance: u64,
    pub inclusion_odds_drop: f64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RebidDecision {
    pub action: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RebidPolicy {
    replace_threshold: f64,
}

impl RebidPolicy {
    pub fn new(replace_threshold: f64) -> Self {
        Self { replace_threshold }
    }

    pub async fn evaluate(&self, state: ExecutionState) -> Result<RebidDecision, RebidPolicyError> {
        if !self.replace_threshold.is_finite() || self.replace_threshold.is_sign_negative() {
            return Err(RebidPolicyError::InvalidThreshold);
        }

        let should_replace = state.observed_head_advance > 0
            && state.inclusion_odds_drop.is_finite()
            && state.inclusion_odds_drop >= self.replace_threshold;

        Ok(RebidDecision {
            action: if should_replace {
                "replace".to_string()
            } else {
                "keep".to_string()
            },
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RebidPolicyError {
    InvalidThreshold,
}
