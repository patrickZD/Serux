//! Config, device profiles, sessions, audit, credential store wrapper. See DESIGN.md section 4.2.

pub mod error;
pub mod frame_codec;
pub mod frame_writer;
pub mod home;
pub mod session_dir;

#[cfg(test)]
mod testutil;

pub use error::StoreError;
