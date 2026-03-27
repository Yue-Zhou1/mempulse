/// Minimal relay authentication envelope for private bundle submission.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RelayAuth {
    token: String,
}

impl Default for RelayAuth {
    fn default() -> Self {
        Self {
            token: "dev-relay-token".to_owned(),
        }
    }
}

impl RelayAuth {
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
        }
    }

    pub fn authorization_header(&self) -> String {
        format!("Bearer {}", self.token)
    }
}
