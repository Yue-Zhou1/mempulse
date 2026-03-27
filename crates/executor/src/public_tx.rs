use crate::{
    signer::LocalSigner,
    submission_router::{ExecutionRequest, SubmissionError, SubmissionOutcome},
};

/// Public mempool submission transport.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicTxTransport {
    signer: LocalSigner,
}

impl Default for PublicTxTransport {
    fn default() -> Self {
        Self {
            signer: LocalSigner::default(),
        }
    }
}

impl PublicTxTransport {
    pub fn new(signer: LocalSigner) -> Self {
        Self { signer }
    }

    pub async fn submit(
        &self,
        execution: &ExecutionRequest,
    ) -> Result<SubmissionOutcome, SubmissionError> {
        let _signature = self.signer.sign_strategy(&execution.strategy);
        Ok(SubmissionOutcome::new("public_tx"))
    }
}
