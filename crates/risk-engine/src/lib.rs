#![forbid(unsafe_code)]

mod kill_switch;
mod policy;

pub use kill_switch::KillSwitch;
pub use policy::RiskPolicy;
