//! Headless terminal model, line log, ANSI stripping, search. See DESIGN.md section 4.2.

pub mod ansi;
pub mod emulator;
pub mod encoding;
pub mod line_log;
pub mod screen;

pub use screen::{new_emulator, Emulator, ScreenSnapshot, SizeError};
