use std::cmp::Ordering;

const MIN_HEALTHY_SUCCESS_RATE: f64 = 0.95;

#[derive(Clone, Debug, PartialEq)]
pub struct BuilderHealth {
    pub name: String,
    pub success_rate: f64,
    pub median_latency_ms: u64,
}

impl BuilderHealth {
    fn is_healthy(&self) -> bool {
        self.success_rate.is_finite() && self.success_rate >= MIN_HEALTHY_SUCCESS_RATE
    }
}

/// Selects the healthiest builder while preferring lower latency on ties.
pub fn select_builder(builders: impl IntoIterator<Item = BuilderHealth>) -> Option<BuilderHealth> {
    builders
        .into_iter()
        .filter(BuilderHealth::is_healthy)
        .max_by(compare_builder_health)
}

fn compare_builder_health(left: &BuilderHealth, right: &BuilderHealth) -> Ordering {
    left.success_rate
        .partial_cmp(&right.success_rate)
        .unwrap_or(Ordering::Equal)
        .then_with(|| right.median_latency_ms.cmp(&left.median_latency_ms))
        .then_with(|| right.name.cmp(&left.name))
}
