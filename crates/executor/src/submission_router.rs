/// Minimal route classification for future bundle/tx submission paths.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubmissionRoute {
    Disabled,
    Shadow,
    Live,
}
