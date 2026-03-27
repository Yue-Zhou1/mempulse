#![forbid(unsafe_code)]

pub mod accounting;
pub mod builder_selection;
mod canary;
mod config;
pub mod inclusion_tracker;
pub mod kms_signer;
pub mod nonce_manager;
pub mod orderflow_sources;
pub mod paper_trading;
pub mod private_bundle;
pub mod public_tx;
pub mod rebid_policy;
pub mod reconciliation;
pub mod relay_auth;
pub mod signer;
pub mod submission_router;
pub mod toxicity_filter;
pub mod wallet_allocator;
pub mod wallet_state;

pub use canary::CanaryPolicy;
pub use config::{ExecutionConfig, ExecutionMode};
pub use orderflow_sources::{OrderflowSource, OrderflowSourceKind};
pub use submission_router::{
    ExecutionRequest, RouteKind, SubmissionError, SubmissionOutcome, SubmissionRouter,
};
pub use wallet_allocator::{WalletAssignment, WalletAllocator};
