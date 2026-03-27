use executor::rebid_policy::{ExecutionState, RebidPolicy};

#[tokio::test]
async fn rebid_policy_replaces_submission_when_head_advance_reduces_inclusion_odds() {
    let decision = test_rebid_policy()
        .evaluate(sample_execution_state())
        .await
        .unwrap();
    assert_eq!(decision.action, "replace");
}

fn test_rebid_policy() -> RebidPolicy {
    RebidPolicy::new(0.20)
}

fn sample_execution_state() -> ExecutionState {
    ExecutionState {
        observed_head_advance: 2,
        inclusion_odds_drop: 0.35,
    }
}
