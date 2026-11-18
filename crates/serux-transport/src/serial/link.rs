//! A `ByteLink` over a pair of byte streams, with one blocking read thread
//! (DESIGN.md 4.4, 4.15, T23, AC-51).
//!
//! `PortLink` knows nothing about serial ports: it takes anything that reads and
//! anything that writes. `SerialLink` (in `mod.rs`) is a `PortLink` over a real
//! port. Keeping the two apart lets the read loop be tested with in-memory pipes
//! on any machine.
//!
//! The read thread never waits for a consumer. Each chunk is handed to a
//! `broadcast` channel, which drops the oldest chunk for a subscriber that has
//! fallen behind, so a stalled UI or a slow log writer cannot stop the port
//! from being drained.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serux_types::secret::WriteBytes;
use time::OffsetDateTime;
use tokio::sync::broadcast;

use super::error::{from_io, is_idle};
use crate::link::{ByteLink, LinkError, LinkState, RxChunk, RX_CHANNEL_CAPACITY};

/// How long one read waits before the loop looks at the stop flag. It sets how
/// quickly `close` and `drop` take effect, not how fast data is seen: a read
/// returns as soon as a byte arrives.
pub const READ_POLL: Duration = Duration::from_millis(50);

/// Largest piece read in one call.
const READ_BUFFER: usize = 16 * 1024;

pub struct PortLink<W: Write + Send + 'static> {
    tx: broadcast::Sender<RxChunk>,
    writer: Mutex<W>,
    open: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    reader: Mutex<Option<JoinHandle<()>>>,
    /// Why the link closed, if it closed because of a failure.
    failure: Arc<Mutex<Option<crate::serial::SerialError>>>,
}

impl<W: Write + Send + 'static> PortLink<W> {
    /// Start the read thread over `reader` and send writes to `writer`.
    /// `reader` must give up a pending read within `READ_POLL`, by returning
    /// `TimedOut` or `WouldBlock`, so the thread can notice a stop request.
    pub fn new<R: Read + Send + 'static>(reader: R, writer: W) -> Self {
        let (tx, _) = broadcast::channel(RX_CHANNEL_CAPACITY);
        let open = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let failure = Arc::new(Mutex::new(None));

        let handle = {
            let (tx, open, stop, failure) =
                (tx.clone(), open.clone(), stop.clone(), failure.clone());
            std::thread::Builder::new()
                .name("serial-read".into())
                .spawn(move || read_loop(reader, &tx, &open, &stop, &failure))
        };
        // Thread creation fails only when the system is out of resources. The
        // link then starts closed, and `failure` says so, instead of panicking.
        let reader_thread = match handle {
            Ok(h) => Some(h),
            Err(e) => {
                open.store(false, Ordering::SeqCst);
                *lock(&failure) = Some(crate::serial::SerialError::Other(e.to_string()));
                None
            }
        };
        Self {
            tx,
            writer: Mutex::new(writer),
            open,
            stop,
            reader: Mutex::new(reader_thread),
            failure,
        }
    }

    /// Stop reading and mark the link closed. Safe to call twice.
    pub fn close(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.open.store(false, Ordering::SeqCst);
        // The thread wakes within `READ_POLL`. Joining makes sure the reader is
        // released before this returns. Taking the handle out of the mutex
        // first means a second call finds nothing to join.
        let handle = lock(&self.reader).take();
        if let Some(handle) = handle {
            // Never join the thread from itself: `drop` can run on it if the
            // last reference is released there.
            if handle.thread().id() != std::thread::current().id() {
                let _ = handle.join();
            }
        }
    }

    /// Why the link closed, when a failure caused it. `None` while open and
    /// after a normal `close`.
    pub fn failure(&self) -> Option<crate::serial::SerialError> {
        lock(&self.failure).clone()
    }
}

impl<W: Write + Send + 'static> ByteLink for PortLink<W> {
    fn write(&self, bytes: WriteBytes) -> Result<(), LinkError> {
        if !self.open.load(Ordering::SeqCst) {
            return Err(LinkError::Closed);
        }
        // A credential goes out like any bytes. The link never copies it into
        // the receive stream or keeps it (RL-03).
        let result = {
            let mut writer = lock(&self.writer);
            writer
                .write_all(bytes.as_slice())
                .and_then(|()| writer.flush())
        };
        match result {
            Ok(()) => Ok(()),
            Err(e) => {
                let mapped = from_io(e.kind(), &e.to_string());
                // Only a port that is gone or refused ends the link. A timeout
                // on one write is the caller's to retry.
                if matches!(
                    mapped,
                    crate::serial::SerialError::Gone | crate::serial::SerialError::PermissionDenied
                ) {
                    fail(&self.open, &self.failure, mapped.clone());
                }
                Err(LinkError::Io(mapped.to_string()))
            }
        }
    }

    fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
        self.tx.subscribe()
    }

    fn state(&self) -> LinkState {
        if self.open.load(Ordering::SeqCst) {
            LinkState::Open
        } else {
            LinkState::Closed
        }
    }
}

impl<W: Write + Send + 'static> Drop for PortLink<W> {
    fn drop(&mut self) {
        self.close();
    }
}

/// Lock a mutex, recovering the data if another thread panicked while holding it.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Record a failure once and close the link. The first reason wins, so a later
/// follow-up error cannot hide the real cause.
fn fail(
    open: &AtomicBool,
    failure: &Mutex<Option<crate::serial::SerialError>>,
    why: crate::serial::SerialError,
) {
    let mut slot = lock(failure);
    if slot.is_none() {
        *slot = Some(why);
    }
    open.store(false, Ordering::SeqCst);
}

fn read_loop<R: Read>(
    mut reader: R,
    tx: &broadcast::Sender<RxChunk>,
    open: &AtomicBool,
    stop: &AtomicBool,
    failure: &Mutex<Option<crate::serial::SerialError>>,
) {
    let mut buffer = vec![0u8; READ_BUFFER];
    while !stop.load(Ordering::SeqCst) {
        match reader.read(&mut buffer) {
            // A zero-length read is the end of the stream on a pipe. A serial
            // port with a timeout reports idleness as an error, not as Ok(0).
            Ok(0) => {
                fail(open, failure, crate::serial::SerialError::Gone);
                return;
            }
            Ok(n) => {
                // `send` fails only with no subscribers, which is fine, and it
                // never waits for one: a slow subscriber loses old chunks.
                let _ = tx.send(RxChunk {
                    ts: OffsetDateTime::now_utc(),
                    bytes: Arc::from(&buffer[..n]),
                });
            }
            Err(e) if is_idle(e.kind()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => {
                // Anything else, including the cable being pulled, ends the
                // link with the reason. Stop requests are not failures.
                if !stop.load(Ordering::SeqCst) {
                    fail(open, failure, from_io(e.kind(), &e.to_string()));
                }
                return;
            }
        }
    }
}
