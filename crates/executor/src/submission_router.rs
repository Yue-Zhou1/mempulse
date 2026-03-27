use crate::{private_bundle::PrivateBundleTransport, public_tx::PublicTxTransport};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutionRequest {
    pub strategy: String,
}

impl ExecutionRequest {
    pub fn new(strategy: impl Into<String>) -> Self {
        Self {
            strategy: strategy.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteKind {
    PublicTx,
    PrivateBundle,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubmissionOutcome {
    pub route: String,
}

impl SubmissionOutcome {
    pub fn new(route: impl Into<String>) -> Self {
        Self { route: route.into() }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SubmissionError {
    Transport(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubmissionRouter {
    public_tx: PublicTxTransport,
    private_bundle: PrivateBundleTransport,
}

impl Default for SubmissionRouter {
    fn default() -> Self {
        Self {
            public_tx: PublicTxTransport::default(),
            private_bundle: PrivateBundleTransport::default(),
        }
    }
}

impl SubmissionRouter {
    pub fn new(public_tx: PublicTxTransport, private_bundle: PrivateBundleTransport) -> Self {
        Self {
            public_tx,
            private_bundle,
        }
    }

    pub async fn submit(
        &self,
        execution: ExecutionRequest,
        route: RouteKind,
    ) -> Result<SubmissionOutcome, SubmissionError> {
        match route {
            RouteKind::PublicTx => self.public_tx.submit(&execution).await,
            RouteKind::PrivateBundle => self.private_bundle.submit(&execution).await,
        }
    }
}
