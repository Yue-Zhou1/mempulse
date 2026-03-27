#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExecutionCandidate {
    pub age_blocks: u64,
    pub adverse_selection_score: f64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToxicityVerdict {
    pub status: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToxicityFilter {
    max_candidate_age_blocks: u64,
    max_adverse_selection_score: f64,
}

impl ToxicityFilter {
    pub fn new(max_candidate_age_blocks: u64, max_adverse_selection_score: f64) -> Self {
        Self {
            max_candidate_age_blocks,
            max_adverse_selection_score,
        }
    }

    pub fn evaluate(&self, candidate: ExecutionCandidate) -> ToxicityVerdict {
        let blocked = candidate.age_blocks > self.max_candidate_age_blocks
            || !candidate.adverse_selection_score.is_finite()
            || candidate.adverse_selection_score > self.max_adverse_selection_score;

        ToxicityVerdict {
            status: if blocked {
                "blocked".to_string()
            } else {
                "allowed".to_string()
            },
        }
    }
}

pub fn toxicity_filter() -> ToxicityFilter {
    ToxicityFilter::new(1, 0.5)
}
