use executor::builder_selection::{BuilderHealth, select_builder};

#[test]
fn builder_selection_prefers_healthy_low_latency_target() {
    let selected = select_builder(sample_builder_set()).unwrap();
    assert_eq!(selected.name, "builder-a");
}

fn sample_builder_set() -> Vec<BuilderHealth> {
    vec![
        BuilderHealth {
            name: "builder-a".to_string(),
            success_rate: 0.99,
            median_latency_ms: 50,
        },
        BuilderHealth {
            name: "builder-b".to_string(),
            success_rate: 0.97,
            median_latency_ms: 35,
        },
        BuilderHealth {
            name: "builder-c".to_string(),
            success_rate: 0.80,
            median_latency_ms: 20,
        },
    ]
}
