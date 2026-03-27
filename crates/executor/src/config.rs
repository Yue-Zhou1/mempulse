#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionMode {
    Disabled,
    Shadow,
    Live,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionConfig {
    pub mode: ExecutionMode,
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self {
            mode: ExecutionMode::Disabled,
        }
    }
}
