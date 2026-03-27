#[test]
fn executor_defaults_to_disabled_mode() {
    let config = executor::ExecutionConfig::default();
    assert_eq!(config.mode, executor::ExecutionMode::Disabled);
}
