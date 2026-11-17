//! Config, device profiles, sessions, audit, credential store wrapper. See DESIGN.md section 4.2.

pub mod error;
pub mod events;
pub mod frame_codec;
pub mod frame_writer;
pub mod hash_chain;
pub mod home;
pub mod meta;
pub mod recorder;
pub mod recover;
pub mod session_dir;

#[cfg(test)]
mod testutil;

pub use error::StoreError;
