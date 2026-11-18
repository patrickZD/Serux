//! SSH links (DESIGN.md 4.4, ADR-0008, T29). The only module that names the
//! `russh` crate, so the rest of the workspace sees `SshLink`.

pub mod auth;
pub mod error;
pub mod host_key;
pub mod link;

pub use auth::SshAuth;
pub use error::SshError;
pub use host_key::{
    HostKeyChallenge, HostKeyDecision, HostKeyKind, HostKeyVerifier, HostKeys, KnownHosts,
};
pub use link::{SshLink, SshSettings};
