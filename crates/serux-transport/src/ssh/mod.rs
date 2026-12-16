//! SSH links (DESIGN.md 4.4, ADR-0008, T29). The only module that names the
//! `russh` crate, so the rest of the workspace sees `SshLink`.

pub mod auth;
pub mod egress;
pub mod error;
pub mod exec;
mod forwarding;
pub mod host_key;
pub mod keepalive;
pub mod link;
mod pause;

pub use auth::SshAuth;
pub use egress::EgressGuard;
pub use error::SshError;
pub use exec::{Captured, ExecControl, ExecLimits, ExecOutcome, ExecResult, SecretFuture};
pub use host_key::{
    HostKeyChallenge, HostKeyDecision, HostKeyKind, HostKeyVerifier, HostKeys, KnownHosts,
};
pub use keepalive::SshKeepalive;
pub use link::{SshLink, SshSettings};
