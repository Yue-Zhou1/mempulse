use anyhow::Result;
use async_trait::async_trait;

#[async_trait]
/// Signing abstraction used by local and remote signer backends.
pub trait Signer: Send + Sync {
    async fn sign(&self, digest: [u8; 32]) -> Result<Vec<u8>>;
}

/// Local development signer used by submission transports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalSigner {
    key_id: String,
}

impl Default for LocalSigner {
    fn default() -> Self {
        Self {
            key_id: "dev-signer".to_owned(),
        }
    }
}

impl LocalSigner {
    pub fn new(key_id: impl Into<String>) -> Self {
        Self {
            key_id: key_id.into(),
        }
    }

    pub fn sign_strategy(&self, strategy: &str) -> String {
        format!("sig:{}:{strategy}", self.key_id)
    }
}

#[async_trait]
impl Signer for LocalSigner {
    async fn sign(&self, digest: [u8; 32]) -> Result<Vec<u8>> {
        let mut signature = self.key_id.as_bytes().to_vec();
        signature.extend_from_slice(b":");
        signature.extend_from_slice(&digest);
        Ok(signature)
    }
}
