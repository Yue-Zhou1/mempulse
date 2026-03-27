use crate::{
    relay_auth::RelayAuth,
    signer::LocalSigner,
    submission_router::{ExecutionRequest, SubmissionError, SubmissionOutcome},
};

/// Private relay submission transport.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PrivateBundleTransport {
    signer: LocalSigner,
    relay_auth: RelayAuth,
}

impl Default for PrivateBundleTransport {
    fn default() -> Self {
        Self {
            signer: LocalSigner::default(),
            relay_auth: RelayAuth::default(),
        }
    }
}

impl PrivateBundleTransport {
    pub fn new(signer: LocalSigner, relay_auth: RelayAuth) -> Self {
        Self { signer, relay_auth }
    }

    pub async fn submit(
        &self,
        execution: &ExecutionRequest,
    ) -> Result<SubmissionOutcome, SubmissionError> {
        let _signature = self.signer.sign_strategy(&execution.strategy);
        let _auth_header = self.relay_auth.authorization_header();
        Ok(SubmissionOutcome::new("private_bundle"))
    }
}
