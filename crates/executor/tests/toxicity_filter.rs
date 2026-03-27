use executor::toxicity_filter::{ExecutionCandidate, toxicity_filter};

#[test]
fn toxicity_filter_rejects_stale_or_toxic_candidates() {
    let verdict = toxicity_filter().evaluate(sample_candidate());
    assert_eq!(verdict.status, "blocked");
}

fn sample_candidate() -> ExecutionCandidate {
    ExecutionCandidate {
        age_blocks: 3,
        adverse_selection_score: 0.9,
    }
}
