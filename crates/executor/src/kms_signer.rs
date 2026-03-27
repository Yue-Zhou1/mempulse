use anyhow::Result;
use async_trait::async_trait;

use crate::signer::Signer;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KmsSigner {
    key_id: String,
}

impl KmsSigner {
    pub fn new(key_id: impl Into<String>) -> Self {
        Self {
            key_id: key_id.into(),
        }
    }
}

#[async_trait]
impl Signer for KmsSigner {
    async fn sign(&self, digest: [u8; 32]) -> Result<Vec<u8>> {
        let mut signature = format!("kms:{}:", self.key_id).into_bytes();
        signature.extend_from_slice(&digest);
        Ok(signature)
    }
}

pub fn kms_test_signer() -> KmsSigner {
    KmsSigner::new("test-kms-key")
}
