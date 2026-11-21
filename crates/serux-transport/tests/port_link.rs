//! `PortLink` over in-memory pipes (T23). No serial port is needed, so this runs
//! on any machine. The same behaviour over a real port is checked in
//! `serial_pair.rs`.

mod common;

use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{Wire, WireReader, WireWriter};
use serux_transport::serial::{PortLink, SerialError};
use serux_transport::{ByteLink, LinkError, LinkState, RxChunk};
use serux_types::secret::WriteBytes;
use tokio::sync::broadcast::error::TryRecvError;
use tokio::sync::broadcast::Receiver;

const POLL: Duration = Duration::from_millis(10);

struct Rig {
    link: Arc<PortLink<WireWriter>>,
    to_link: Wire,
    from_link: Wire,
    break_writes: Arc<Mutex<Option<io::ErrorKind>>>,
}

fn rig(after_close: io::ErrorKind) -> Rig {
    let to_link = Wire::default();
    let from_link = Wire::default();
    let (writer, break_writes) = WireWriter::new(from_link.clone());
    let reader = WireReader::new(to_link.clone(), POLL, after_close);
    Rig {
        link: Arc::new(PortLink::new(reader, writer)),
        to_link,
        from_link,
        break_writes,
    }
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

fn read_n(rx: &mut Receiver<RxChunk>, n: usize) -> Vec<u8> {
    let mut got = Vec::new();
    let end = Instant::now() + Duration::from_secs(3);
    while got.len() < n && Instant::now() < end {
        match rx.try_recv() {
            Ok(c) => got.extend_from_slice(&c.bytes),
            Err(TryRecvError::Lagged(_)) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    got
}

#[test]
fn bytes_arriving_on_the_port_reach_a_subscriber() {
    let r = rig(io::ErrorKind::BrokenPipe);
    let mut rx = r.link.subscribe();

    r.to_link.push(b"U-Boot> ");

    assert_eq!(read_n(&mut rx, 8), b"U-Boot> ");
}

#[test]
fn every_chunk_carries_a_host_timestamp_that_does_not_go_backwards() {
    let r = rig(io::ErrorKind::BrokenPipe);
    let mut rx = r.link.subscribe();
    let before = time::OffsetDateTime::now_utc();

    r.to_link.push(b"a");
    wait_until("the first chunk", || !rx.is_empty());
    std::thread::sleep(Duration::from_millis(30));
    r.to_link.push(b"b");
    wait_until("the second chunk", || rx.len() > 1);

    let first = rx.try_recv().unwrap();
    let second = rx.try_recv().unwrap();
    assert!(first.ts >= before);
    assert!(second.ts >= first.ts);
}

#[test]
fn an_idle_port_does_not_close_the_link() {
    // Reads time out all the time on a quiet port. That is not a failure.
    let r = rig(io::ErrorKind::BrokenPipe);

    std::thread::sleep(POLL * 12);

    assert_eq!(r.link.state(), LinkState::Open);
    assert_eq!(r.link.failure(), None);
}

#[test]
fn writes_go_to_the_port_in_order() {
    let r = rig(io::ErrorKind::BrokenPipe);

    r.link.write(WriteBytes::Plain(b"ls".to_vec())).unwrap();
    r.link.write(WriteBytes::Plain(b" -l\r".to_vec())).unwrap();

    assert_eq!(r.from_link.take_all(), b"ls -l\r");
}

#[test]
fn a_secret_is_written_but_not_reflected_into_the_receive_stream() {
    let r = rig(io::ErrorKind::BrokenPipe);
    let mut rx = r.link.subscribe();

    r.link.write(WriteBytes::secret(b"pw\r".to_vec())).unwrap();

    assert_eq!(r.from_link.take_all(), b"pw\r");
    std::thread::sleep(POLL * 5);
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
}

#[test]
fn a_cable_pulled_while_reading_closes_the_link_and_says_why() {
    let r = rig(io::ErrorKind::BrokenPipe);

    r.to_link.close();

    wait_until("the link to close", || r.link.state() == LinkState::Closed);
    assert_eq!(r.link.failure(), Some(SerialError::Gone));
}

#[test]
fn a_port_that_reports_not_found_is_also_gone() {
    let r = rig(io::ErrorKind::NotFound);

    r.to_link.close();

    wait_until("the link to close", || r.link.state() == LinkState::Closed);
    assert_eq!(r.link.failure(), Some(SerialError::Gone));
}

#[test]
fn a_permission_failure_while_reading_is_reported_as_denied() {
    let r = rig(io::ErrorKind::PermissionDenied);

    r.to_link.close();

    wait_until("the link to close", || r.link.state() == LinkState::Closed);
    assert_eq!(r.link.failure(), Some(SerialError::PermissionDenied));
}

#[test]
fn writing_after_the_port_vanished_fails_and_closes_the_link() {
    let r = rig(io::ErrorKind::BrokenPipe);
    *r.break_writes.lock().unwrap() = Some(io::ErrorKind::BrokenPipe);

    let result = r.link.write(WriteBytes::Plain(b"x".to_vec()));

    assert!(matches!(result, Err(LinkError::Io(_))), "{result:?}");
    assert_eq!(r.link.state(), LinkState::Closed);
    assert_eq!(r.link.failure(), Some(SerialError::Gone));
}

#[test]
fn a_write_that_fails_for_another_reason_does_not_close_the_link() {
    // A port that keeps timing out fails the write once WRITE_PATIENCE has
    // passed with no progress. The port is still there, so the link stays open.
    let r = rig(io::ErrorKind::BrokenPipe);
    *r.break_writes.lock().unwrap() = Some(io::ErrorKind::TimedOut);

    assert!(r.link.write(WriteBytes::Plain(b"x".to_vec())).is_err());

    assert_eq!(r.link.state(), LinkState::Open);
}

#[test]
fn writing_to_a_closed_link_is_refused_without_touching_the_port() {
    let r = rig(io::ErrorKind::BrokenPipe);
    r.link.close();

    let result = r.link.write(WriteBytes::Plain(b"x".to_vec()));

    assert_eq!(result, Err(LinkError::Closed));
    assert!(r.from_link.take_all().is_empty());
}

#[test]
fn close_is_quick_and_can_be_repeated() {
    let r = rig(io::ErrorKind::BrokenPipe);
    let start = Instant::now();

    r.link.close();
    r.link.close();

    assert_eq!(r.link.state(), LinkState::Closed);
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(r.link.failure(), None, "a normal close is not a failure");
}

#[test]
fn bytes_that_arrived_before_the_cable_was_cut_are_still_delivered() {
    let r = rig(io::ErrorKind::BrokenPipe);
    let mut rx = r.link.subscribe();

    r.to_link.push(b"last words");
    r.to_link.close();

    assert_eq!(read_n(&mut rx, 10), b"last words");
    wait_until("the link to close", || r.link.state() == LinkState::Closed);
}

/// A reader that records when it is dropped. The read thread owns the reader, so
/// the reader can only be dropped once that thread has ended.
struct DropFlag<R>(R, Arc<std::sync::atomic::AtomicBool>);

impl<R: io::Read> io::Read for DropFlag<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl<R> Drop for DropFlag<R> {
    fn drop(&mut self) {
        self.1.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[test]
fn close_returns_only_after_the_read_thread_has_ended() {
    // No waiting here on purpose. If `close` did not join the thread, the reader
    // would still be alive for a moment after it returns, and this would see it.
    let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader = DropFlag(
        WireReader::new(Wire::default(), POLL, io::ErrorKind::BrokenPipe),
        dropped.clone(),
    );
    let (writer, _) = WireWriter::new(Wire::default());
    let link = PortLink::new(reader, writer);
    assert!(
        !dropped.load(std::sync::atomic::Ordering::SeqCst),
        "the thread is reading"
    );

    link.close();

    assert!(
        dropped.load(std::sync::atomic::Ordering::SeqCst),
        "close returned while the read thread still held the reader"
    );
}

#[test]
fn dropping_the_link_also_waits_for_the_read_thread() {
    let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader = DropFlag(
        WireReader::new(Wire::default(), POLL, io::ErrorKind::BrokenPipe),
        dropped.clone(),
    );
    let (writer, _) = WireWriter::new(Wire::default());

    drop(PortLink::new(reader, writer));

    assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
}

/// A reader whose read is in progress when `close` is called, and which then
/// fails the way a closing port does. The stop flag is set while the read is
/// running, which is the only moment the "not a failure" rule matters: a check
/// made before the read would never reach it.
struct FailsDuringRead {
    /// Set by the reader once it is inside a read, so the test knows when to close.
    inside: Arc<std::sync::atomic::AtomicBool>,
}

impl io::Read for FailsDuringRead {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        self.inside.store(true, std::sync::atomic::Ordering::SeqCst);
        // Long enough for `close` to run and set the stop flag while this waits.
        std::thread::sleep(Duration::from_millis(150));
        Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed under us"))
    }
}

#[test]
fn an_error_that_arrives_because_we_are_closing_is_not_recorded_as_a_failure() {
    let inside = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (writer, _) = WireWriter::new(Wire::default());
    let link = Arc::new(PortLink::new(
        FailsDuringRead {
            inside: inside.clone(),
        },
        writer,
    ));
    wait_until("the reader to be inside a read", || {
        inside.load(std::sync::atomic::Ordering::SeqCst)
    });

    // The read is now sleeping. Closing sets the stop flag, then the read fails.
    link.close();

    assert_eq!(
        link.failure(),
        None,
        "a close-induced error is not a port failure"
    );
}

#[test]
fn an_error_with_no_close_in_progress_is_recorded_as_a_failure() {
    // The counterpart: the same error, but nobody asked to stop.
    let inside = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (writer, _) = WireWriter::new(Wire::default());
    let link = PortLink::new(
        FailsDuringRead {
            inside: inside.clone(),
        },
        writer,
    );

    wait_until("the link to close by itself", || {
        link.state() == LinkState::Closed
    });

    assert_eq!(link.failure(), Some(SerialError::Gone));
}

#[test]
fn a_flood_does_not_block_the_reader_when_nobody_listens_fast_enough() {
    let r = rig(io::ErrorKind::BrokenPipe);
    let _never_read = r.link.subscribe();
    let mut fast = r.link.subscribe();

    for _ in 0..3000 {
        r.to_link.push(&[b'z'; 64]);
    }
    r.to_link.push(b"END");

    let mut tail = Vec::new();
    let end = Instant::now() + Duration::from_secs(5);
    while !tail.ends_with(b"END") && Instant::now() < end {
        match fast.try_recv() {
            Ok(c) => {
                tail.extend_from_slice(&c.bytes);
                if tail.len() > 16 {
                    tail.drain(..tail.len() - 16);
                }
            }
            Err(TryRecvError::Lagged(_)) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    assert!(tail.ends_with(b"END"), "the reader stalled: {tail:?}");
    assert_eq!(r.to_link.len(), 0, "everything was drained from the port");
}
