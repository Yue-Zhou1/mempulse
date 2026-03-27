use crate::{
    signer::LocalSigner,
    submission_router::{ExecutionRequest, SubmissionError, SubmissionOutcome},
};

/// Public mempool submission transport.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PublicTxTransport {
    signer: LocalSigner,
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
