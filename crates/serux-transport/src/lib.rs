//! Serial and SSH byte links, connection lifecycle. See DESIGN.md section 4.2.

pub mod link;
pub mod mem_link;

pub use link::{ByteLink, LinkError, LinkState, RxChunk, RX_CHANNEL_CAPACITY};
pub use mem_link::MemLink;
