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
use std::time::{Duration, Instant};

use serux_types::secret::WriteBytes;
use time::OffsetDateTime;
use tokio::sync::broadcast;

use super::error::{from_io, is_idle};
use crate::link::{ByteLink, LinkError, LinkState, RxChunk, RX_CHANNEL_CAPACITY};

/// How long one read waits before the loop looks at the stop flag. A read
/// returns as soon as a byte arrives, so this is not how fast data is seen.
///
/// On Windows it is also the longest a keystroke can wait to be sent. A port is
/// opened for blocking I/O, and Windows runs the blocking calls on one port one
/// at a time: a write waits until the read that is waiting for data gives up.
/// With 50 ms every key waited between 0 and 50 ms, which is felt as uneven
/// typing. 5 ms keeps that wait below what a person notices, at the cost of 200
/// idle wake-ups a second per open port. Linux has no such wait and keeps 50 ms.
#[cfg(windows)]
pub const READ_POLL: Duration = Duration::from_millis(5);
#[cfg(not(windows))]
pub const READ_POLL: Duration = Duration::from_millis(50);

/// Longest a write keeps trying while the port takes nothing (flow control held
/// by the device, or a write time-out that is as short as `READ_POLL`). Any
/// progress starts the wait again, so a slow port is never cut off.
pub const WRITE_PATIENCE: Duration = Duration::from_secs(2);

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
        // TEMP-LATENCY: timing only, no bytes. Remove after the cause is found.
        let asked = Instant::now();
        let result = {
            let mut writer = lock(&self.writer);
            let locked = asked.elapsed();
            let r = write_patiently(&mut *writer, bytes.as_slice(), WRITE_PATIENCE);
            eprintln!(
                "[srx-latency] serial write: {} bytes, lock wait {:?}, write {:?}",
                bytes.as_slice().len(),
                locked,
                asked.elapsed() - locked
            );
            r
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

/// What a port can say without reading: how many bytes are ready.
pub trait Pending {
    fn pending(&self) -> std::io::Result<usize>;
}

impl Pending for Box<dyn serialport::SerialPort> {
    fn pending(&self) -> std::io::Result<usize> {
        self.bytes_to_read()
            .map(|n| n as usize)
            .map_err(std::io::Error::from)
    }
}

/// A reader that looks before it reads. On Windows one blocking call on a port
/// handle runs at a time, so a read that waits for data keeps a write waiting.
/// Looking at the count is instant; with nothing ready this sleeps a moment and
/// answers `TimedOut`, which the read loop treats as idle, and no call is left
/// holding the handle when a keystroke is written.
pub struct PollingReader<R> {
    inner: R,
}

impl<R> PollingReader<R> {
    pub fn new(inner: R) -> Self {
        Self { inner }
    }
}

impl<R: Read + Pending> Read for PollingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.inner.pending()? == 0 {
            std::thread::sleep(Duration::from_millis(1));
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.inner.read(buf)
    }
}

/// Write all of `bytes`, then flush. A write that takes nothing, or times out,
/// is tried again until `patience` has passed with no progress. `write_all`
/// would give up on the first such write and lose the rest of the input.
pub fn write_patiently<W: Write + ?Sized>(
    writer: &mut W,
    mut bytes: &[u8],
    patience: Duration,
) -> std::io::Result<()> {
    let mut last_progress = Instant::now();
    while !bytes.is_empty() {
        match writer.write(bytes) {
            Ok(n) if n > 0 => {
                bytes = &bytes[n..];
                last_progress = Instant::now();
                continue;
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) if is_idle(e.kind()) => {}
            Err(e) => return Err(e),
        }
        if last_progress.elapsed() >= patience {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "the port took no data",
            ));
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    // TEMP-LATENCY: separates the flush from the write. Remove with the other marker.
    let flushing = Instant::now();
    let r = writer.flush();
    eprintln!("[srx-latency] flush {:?}", flushing.elapsed());
    r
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    /// Takes nothing for the first `stalls` writes, then at most `chunk` bytes a write.
    struct Stubborn {
        stalls: usize,
        chunk: usize,
        timeout_instead_of_zero: bool,
        out: Vec<u8>,
        flushed: bool,
    }

    impl Write for Stubborn {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.stalls > 0 {
                self.stalls -= 1;
                return if self.timeout_instead_of_zero {
                    Err(io::Error::new(io::ErrorKind::TimedOut, "timed out"))
                } else {
                    Ok(0)
                };
            }
            let n = buf.len().min(self.chunk);
            self.out.extend_from_slice(&buf[..n]);
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.flushed = true;
            Ok(())
        }
    }

    /// A port stand-in: `waiting` bytes are ready; `reads` counts calls into `read`.
    struct Fake {
        waiting: io::Result<usize>,
        reads: usize,
    }

    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.reads += 1;
            buf[0] = b'x';
            Ok(1)
        }
    }

    impl Pending for Fake {
        fn pending(&self) -> io::Result<usize> {
            match &self.waiting {
                Ok(n) => Ok(*n),
                Err(e) => Err(io::Error::new(e.kind(), "gone")),
            }
        }
    }

    #[test]
    fn polling_reader_does_not_enter_a_blocking_read_when_nothing_waits() {
        // A blocking read holds the port handle, and a write queues behind it.
        let mut r = PollingReader::new(Fake {
            waiting: Ok(0),
            reads: 0,
        });
        let mut buf = [0u8; 4];

        let result = r.read(&mut buf);

        assert_eq!(result.map_err(|e| e.kind()), Err(io::ErrorKind::TimedOut));
        assert_eq!(r.inner.reads, 0);
    }

    #[test]
    fn polling_reader_reads_when_bytes_wait() {
        let mut r = PollingReader::new(Fake {
            waiting: Ok(3),
            reads: 0,
        });
        let mut buf = [0u8; 4];

        assert_eq!(r.read(&mut buf).expect("bytes were waiting"), 1);
        assert_eq!(r.inner.reads, 1);
    }

    #[test]
    fn polling_reader_passes_a_port_error_on() {
        // A pulled cable must still end the link with its reason.
        let gone = Err(io::Error::new(io::ErrorKind::BrokenPipe, "gone"));
        let mut r = PollingReader::new(Fake {
            waiting: gone,
            reads: 0,
        });

        let result = r.read(&mut [0u8; 4]);

        assert_eq!(result.map_err(|e| e.kind()), Err(io::ErrorKind::BrokenPipe));
    }

    fn stubborn(stalls: usize, chunk: usize, timeout: bool) -> Stubborn {
        Stubborn {
            stalls,
            chunk,
            timeout_instead_of_zero: timeout,
            out: vec![],
            flushed: false,
        }
    }

    #[test]
    fn a_write_that_takes_nothing_at_first_still_sends_everything() {
        let mut w = stubborn(3, 1024, false);

        write_patiently(&mut w, b"hello", Duration::from_secs(1)).expect("write");

        assert_eq!(w.out, b"hello");
        assert!(w.flushed);
    }

    #[test]
    fn a_write_that_times_out_at_first_still_sends_everything() {
        let mut w = stubborn(3, 1024, true);

        write_patiently(&mut w, b"hello", Duration::from_secs(1)).expect("write");

        assert_eq!(w.out, b"hello");
    }

    #[test]
    fn a_port_that_takes_a_little_at_a_time_gets_all_of_it_in_order() {
        let mut w = stubborn(0, 2, false);

        write_patiently(&mut w, b"abcdefg", Duration::from_secs(1)).expect("write");

        assert_eq!(w.out, b"abcdefg");
    }

    #[test]
    fn a_port_that_never_takes_anything_gives_up_after_the_patience() {
        let mut w = stubborn(usize::MAX, 1024, false);
        let started = Instant::now();

        let result = write_patiently(&mut w, b"x", Duration::from_millis(30));

        assert_eq!(result.map_err(|e| e.kind()), Err(io::ErrorKind::TimedOut));
        assert!(started.elapsed() >= Duration::from_millis(30));
        assert!(!w.flushed, "nothing was sent, so there is nothing to flush");
    }

    #[test]
    fn a_real_failure_is_returned_at_once() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::BrokenPipe, "gone"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let result = write_patiently(&mut Broken, b"x", Duration::from_secs(5));

        assert_eq!(result.map_err(|e| e.kind()), Err(io::ErrorKind::BrokenPipe));
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_a_keystroke_waits_at_most_a_few_milliseconds_behind_a_read() {
        assert!(READ_POLL <= Duration::from_millis(10), "{READ_POLL:?}");
    }
}
