//! Config, device profiles, sessions, audit, credential store wrapper. See DESIGN.md section 4.2.

pub mod action_output;
pub mod attach;
pub mod attach_image;
mod attach_io;
pub mod chat;
pub mod checkpoint;
pub mod config;
pub mod conversation;
pub mod conversation_events;
pub mod conversation_list;
pub mod credential;
pub mod device;
pub mod endpoints;
pub mod error;
pub mod events;
pub mod export_files;
pub mod export_log;
pub mod feedback;
pub mod frame_codec;
pub mod frame_writer;
pub mod hash_chain;
pub mod home;
pub mod json_file;
pub mod keymap;
pub mod login_password;
pub mod meta;
pub mod recent;
pub mod recorder;
pub mod recover;
pub mod retention;
pub mod rules;
pub mod screen_log;
pub mod screen_row;
pub mod search;
pub mod search_log;
pub mod session_dir;
pub mod ssh_password;
pub mod tags;
pub mod timeline;

#[cfg(any(test, feature = "testing"))]
pub mod testutil;

pub use error::{PatternProblem, StoreError};
