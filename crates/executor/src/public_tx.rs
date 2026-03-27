use crate::{
    signer::Signer,
    submission_router::{ExecutionRequest, SubmissionError, SubmissionOutcome},
};

/// Public mempool submission transport.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicTxTransport {
    signer: Signer,
}

impl Default for PublicTxTransport {
    fn default() -> Self {
        Self {
            signer: Signer::default(),
        }
    }
}

impl PublicTxTransport {
    pub fn new(signer: Signer) -> Self {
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
