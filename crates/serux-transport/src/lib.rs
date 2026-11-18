//! Serial and SSH byte links, connection lifecycle. See DESIGN.md section 4.2.

pub mod batcher;
pub mod link;
pub mod mem_link;
pub mod serial;
pub mod ssh;

pub use batcher::{Batch, Batcher, UI_FLUSH_MS};
pub use link::{ByteLink, LinkError, LinkState, RxChunk, RX_CHANNEL_CAPACITY};
pub use mem_link::MemLink;
