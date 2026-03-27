/// Minimal signer used by submission transports.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Signer {
    key_id: String,
}

impl Default for Signer {
    fn default() -> Self {
        Self {
            key_id: "dev-signer".to_owned(),
        }
    }
}

impl Signer {
    pub fn new(key_id: impl Into<String>) -> Self {
        Self {
            key_id: key_id.into(),
        }
    }

    pub fn sign_strategy(&self, strategy: &str) -> String {
        format!("sig:{}:{strategy}", self.key_id)
    }
}
