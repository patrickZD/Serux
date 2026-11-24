//! The web tools `web_search` and `web_fetch` (DESIGN.md 4.9.14, ADR-0044).
//!
//! They sit beside the read tools and touch no device: no `serux-console`, no
//! `serux-transport`, no way to write a byte to a target (RL-01). What they bring
//! back is untrusted reference text (RL-04).

pub(crate) mod admit;
pub mod args;
#[cfg(test)]
mod args_tests;
pub mod ask;
pub mod env;
pub mod gate;
#[cfg(test)]
mod gate_tests;
pub(crate) mod run;
#[cfg(test)]
mod run_tests;
pub mod schema;
pub mod text;
#[cfg(test)]
mod wire_tests;

pub use env::{
    AuditFailed, BoxFuture, WebAudit, WebBackend, WebEnv, WebEventKind, WebSettings, WebTurn,
};
