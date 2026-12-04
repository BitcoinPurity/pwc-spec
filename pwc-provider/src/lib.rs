//! PWC Provider: PWC-CORE-001 v0.2.1 over PWC-TRANSPORT-LOCAL-001 v0.1.0 and PWC-TRANSPORT-REMOTE-001 v0.1.0.

pub mod backend;
pub mod balance;
pub mod error;
pub mod local;
pub mod memory;
pub mod message;
pub mod methods;
pub mod prompt;
pub mod provider;
pub mod psbt;
pub mod remote;
pub mod types;

/// The default provider identifier (LOCAL §3.1, REMOTE §4.3).
pub const PROVIDER_ID: &str = "pwc-provider";
