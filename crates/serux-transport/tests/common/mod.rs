//! An in-memory pair of byte pipes that behaves like the two ends of a serial
//! cable, for testing `PortLink` without a port. Shared by the test files in
//! this folder.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Pipe {
    data: VecDeque<u8>,
    /// The writing side is gone: reads see the end once the data is used up.
    closed: bool,
}

/// One direction of a cable.
#[derive(Clone, Default)]
pub struct Wire {
    inner: Arc<(Mutex<Pipe>, Condvar)>,
}

impl Wire {
    pub fn push(&self, bytes: &[u8]) {
        let (lock, cv) = &*self.inner;
        lock.lock().unwrap().data.extend(bytes);
        cv.notify_all();
    }

    pub fn close(&self) {
        let (lock, cv) = &*self.inner;
        lock.lock().unwrap().closed = true;
        cv.notify_all();
    }

    pub fn take_all(&self) -> Vec<u8> {
        let (lock, _) = &*self.inner;
        lock.lock().unwrap().data.drain(..).collect()
    }

    pub fn len(&self) -> usize {
        self.inner.0.lock().unwrap().data.len()
    }
}

/// The reading half of a wire. A read waits up to `poll` for data and then
/// returns `TimedOut`, like a serial port with a read timeout set.
pub struct WireReader {
    wire: Wire,
    poll: Duration,
    /// How reads fail once the cable is cut. `UnexpectedEof` is what a closed
    /// pipe gives; `BrokenPipe` and `NotFound` are what ports give.
    after_close: io::ErrorKind,
}

impl WireReader {
    pub fn new(wire: Wire, poll: Duration, after_close: io::ErrorKind) -> Self {
        Self {
            wire,
            poll,
            after_close,
        }
    }
}

impl Read for WireReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let (lock, cv) = &*self.wire.inner;
        let mut pipe = lock.lock().unwrap();
        if pipe.data.is_empty() && !pipe.closed {
            let (guard, _) = cv.wait_timeout(pipe, self.poll).unwrap();
            pipe = guard;
        }
        if !pipe.data.is_empty() {
            let n = buf.len().min(pipe.data.len());
            for slot in buf.iter_mut().take(n) {
                *slot = pipe.data.pop_front().unwrap_or(0);
            }
            return Ok(n);
        }
        if pipe.closed {
            return Err(io::Error::new(self.after_close, "the cable was cut"));
        }
        Err(io::Error::new(io::ErrorKind::TimedOut, "no data yet"))
    }
}

/// The writing half of a wire.
pub struct WireWriter {
    wire: Wire,
    /// Set to make every write fail, like a port that vanished.
    broken: Arc<Mutex<Option<io::ErrorKind>>>,
}

impl WireWriter {
    pub fn new(wire: Wire) -> (Self, Arc<Mutex<Option<io::ErrorKind>>>) {
        let broken = Arc::new(Mutex::new(None));
        (
            Self {
                wire,
                broken: broken.clone(),
            },
            broken,
        )
    }
}

impl Write for WireWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(kind) = *self.broken.lock().unwrap() {
            return Err(io::Error::new(kind, "the port is gone"));
        }
        self.wire.push(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
