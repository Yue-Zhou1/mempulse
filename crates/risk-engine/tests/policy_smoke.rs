#[test]
fn risk_policy_denies_live_execution_by_default() {
    let verdict = risk_engine::RiskPolicy::default().allows_live_execution();
    assert!(!verdict);
}
