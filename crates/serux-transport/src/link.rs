//! The byte-link abstraction shared by serial and SSH (DESIGN.md 4.4).

use std::fmt;
use std::sync::Arc;

use serux_types::secret::WriteBytes;
use time::OffsetDateTime;
use tokio::sync::broadcast;

/// Chunks a subscriber may fall behind before it starts losing the oldest.
/// A slow consumer loses data. It never slows the read loop (RL-05, AC-51).
pub const RX_CHANNEL_CAPACITY: usize = 1024;

/// Bytes read from the device, stamped with the host time of the read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RxChunk {
    pub ts: OffsetDateTime,
    pub bytes: Arc<[u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    Open,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// The link is closed, so nothing can be written.
    Closed,
    /// The operating system or the peer refused the write.
    Io(String),
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkError::Closed => write!(f, "link is closed"),
            LinkError::Io(why) => write!(f, "link write failed: {why}"),
        }
    }
}

impl std::error::Error for LinkError {}

/// One serial port or one SSH shell channel.
pub trait ByteLink: Send + Sync {
    /// Send bytes to the device. A `Secret` goes on the wire like any other
    /// bytes, but must never be echoed or logged by the link (RL-03).
    fn write(&self, bytes: WriteBytes) -> Result<(), LinkError>;
    /// A new receiver of everything read from now on.
    fn subscribe(&self) -> broadcast::Receiver<RxChunk>;
    fn state(&self) -> LinkState;
}
