//! Local terminal PTY (DESIGN.md 4.17, ADR-0049).
//!
//! `PtyLink` runs a shell on a pseudo terminal and implements `ByteLink`, so
//! the window reuses the same byte stream path as serial and SSH. Nothing here
//! writes to disk, and only `serux-app` may depend on this crate (RL-20).

mod error;
mod launch;
mod link;

pub use error::PtyError;
pub use launch::{launch_items, LaunchEnv, LaunchItem, Os, SystemEnv};
pub use link::{PtyExit, PtyLink, PtySpec};
