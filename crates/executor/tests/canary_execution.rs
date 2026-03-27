#[test]
fn canary_execution_mode_rejects_non_allowlisted_strategies() {
    let policy = executor::CanaryPolicy::new(["backrun".to_owned()]);
    assert!(policy.allows("backrun"));
    assert!(!policy.allows("sandwich"));
}
