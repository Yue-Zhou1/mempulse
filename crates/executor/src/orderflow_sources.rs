use crate::submission_router::RouteKind;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrderflowSourceKind {
    PublicMempool,
    PrivateRelay,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OrderflowSource {
    pub name: String,
    pub kind: OrderflowSourceKind,
    pub preferred_builder: Option<String>,
}

impl OrderflowSource {
    pub fn new(name: impl Into<String>, kind: OrderflowSourceKind) -> Self {
        Self {
            name: name.into(),
            kind,
            preferred_builder: None,
        }
    }

    pub fn with_builder(mut self, builder: impl Into<String>) -> Self {
        self.preferred_builder = Some(builder.into());
        self
    }

    pub fn route_kind(&self) -> RouteKind {
        match self.kind {
            OrderflowSourceKind::PublicMempool => RouteKind::PublicTx,
            OrderflowSourceKind::PrivateRelay => RouteKind::PrivateBundle,
        }
    }
}
