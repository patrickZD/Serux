//! The behaviour every `ByteLink` must show, whatever sits behind it (T23).
//!
//! A contract is written once against a `Peer`: the other end of the link. The
//! test writes into the peer and expects the link to receive it, and the other
//! way round. `MemLink` is the peer-less in-memory case. A real serial port is
//! tested the same way against a virtual port pair (see `serial_pair.rs`), so
//! the two cannot drift apart.

use std::sync::Arc;
use std::time::Duration;

use serux_transport::mem_link::ConsoleMode;
use serux_transport::{ByteLink, LinkError, LinkState, MemLink, RxChunk};
use serux_types::secret::WriteBytes;
use tokio::sync::broadcast::error::TryRecvError;
use tokio::sync::broadcast::Receiver;

/// The far end of a link under test.
pub trait Peer {
    /// Make the link receive these bytes, as if the device had sent them.
    fn send_to_link(&self, bytes: &[u8]);
    /// Everything the link has written to the device so far.
    fn received_from_link(&self) -> Vec<u8>;
    /// Cut the connection, as a pulled cable would.
    fn disconnect(&self);
}

/// Wait up to a second for `rx` to hold at least `want` bytes in total.
fn collect(rx: &mut Receiver<RxChunk>, want: usize) -> Vec<u8> {
    let mut got = Vec::new();
    let end = std::time::Instant::now() + Duration::from_secs(1);
    while got.len() < want && std::time::Instant::now() < end {
        match rx.try_recv() {
            Ok(chunk) => got.extend_from_slice(&chunk.bytes),
            Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(5)),
            Err(TryRecvError::Lagged(_)) => {}
            Err(TryRecvError::Closed) => break,
        }
    }
    got
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(2);
    while std::time::Instant::now() < end {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

/// Run every contract check. `make` builds a fresh link and its peer.
pub fn run_contract<L, P>(make: impl Fn() -> (Arc<L>, P))
where
    L: ByteLink + ?Sized + 'static,
    P: Peer,
{
    bytes_from_the_device_reach_every_subscriber(&make);
    bytes_written_arrive_at_the_device_in_order(&make);
    a_secret_reaches_the_device_but_is_never_reflected(&make);
    a_dropped_connection_closes_the_link_and_writes_fail(&make);
    reading_does_not_wait_for_a_slow_subscriber(&make);
}

fn bytes_from_the_device_reach_every_subscriber<L, P>(make: &impl Fn() -> (Arc<L>, P))
where
    L: ByteLink + ?Sized,
    P: Peer,
{
    let (link, peer) = make();
    let (mut a, mut b) = (link.subscribe(), link.subscribe());

    peer.send_to_link(b"login: ");

    assert_eq!(collect(&mut a, 7), b"login: ");
    assert_eq!(collect(&mut b, 7), b"login: ");
    assert_eq!(link.state(), LinkState::Open);
}

fn bytes_written_arrive_at_the_device_in_order<L, P>(make: &impl Fn() -> (Arc<L>, P))
where
    L: ByteLink + ?Sized,
    P: Peer,
{
    let (link, peer) = make();

    for part in [&b"ls"[..], b" -l", b"\r"] {
        link.write(WriteBytes::Plain(part.to_vec())).unwrap();
    }

    wait_until("the device to receive the writes", || {
        peer.received_from_link().len() >= 6
    });
    assert_eq!(peer.received_from_link(), b"ls -l\r");
}

fn a_secret_reaches_the_device_but_is_never_reflected<L, P>(make: &impl Fn() -> (Arc<L>, P))
where
    L: ByteLink + ?Sized,
    P: Peer,
{
    let (link, peer) = make();
    let mut rx = link.subscribe();

    link.write(WriteBytes::secret(b"hunter2\r".to_vec()))
        .unwrap();

    wait_until("the device to receive the secret", || {
        peer.received_from_link().len() >= 8
    });
    assert_eq!(peer.received_from_link(), b"hunter2\r");
    // The link itself must not put the secret into the receive stream (RL-03).
    std::thread::sleep(Duration::from_millis(50));
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
}

fn a_dropped_connection_closes_the_link_and_writes_fail<L, P>(make: &impl Fn() -> (Arc<L>, P))
where
    L: ByteLink + ?Sized,
    P: Peer,
{
    let (link, peer) = make();

    peer.disconnect();

    wait_until("the link to notice the loss", || {
        link.state() == LinkState::Closed
    });
    let result = link.write(WriteBytes::Plain(b"x".to_vec()));
    assert!(
        matches!(result, Err(LinkError::Closed | LinkError::Io(_))),
        "{result:?}"
    );
}

fn reading_does_not_wait_for_a_slow_subscriber<L, P>(make: &impl Fn() -> (Arc<L>, P))
where
    L: ByteLink + ?Sized,
    P: Peer,
{
    let (link, peer) = make();
    let _never_read = link.subscribe();
    let mut fast = link.subscribe();

    // Far more than one subscriber can hold. If the link waited for the one
    // that never reads, the fast one would stop receiving.
    let chunk = [b'z'; 64];
    for _ in 0..2000 {
        peer.send_to_link(&chunk);
    }
    peer.send_to_link(b"END");

    let mut tail = Vec::new();
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while !tail.ends_with(b"END") && std::time::Instant::now() < end {
        match fast.try_recv() {
            Ok(c) => {
                tail.extend_from_slice(&c.bytes);
                if tail.len() > 16 {
                    tail.drain(..tail.len() - 16);
                }
            }
            Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(2)),
            Err(TryRecvError::Lagged(_)) => {}
            Err(TryRecvError::Closed) => break,
        }
    }
    assert!(
        tail.ends_with(b"END"),
        "the fast reader never saw the end: {tail:?}"
    );
}

/// `MemLink` as a contract peer: the "device" is the test itself.
struct MemPeer(Arc<MemLink>);

impl Peer for MemPeer {
    fn send_to_link(&self, bytes: &[u8]) {
        self.0.push_rx(bytes);
    }

    fn received_from_link(&self) -> Vec<u8> {
        self.0.written()
    }

    fn disconnect(&self) {
        self.0.disconnect();
    }
}

#[test]
fn mem_link_meets_the_contract() {
    run_contract(|| {
        let link = MemLink::new(ConsoleMode::Silent);
        (link.clone(), MemPeer(link))
    });
}

/// A link that breaks the secret rule on purpose: it echoes everything it is
/// given into the receive stream, credentials included. The contract has to
/// catch it, or the check protects nothing.
struct LeakyLink(Arc<MemLink>);

impl ByteLink for LeakyLink {
    fn write(&self, bytes: WriteBytes) -> Result<(), LinkError> {
        self.0.push_rx(bytes.as_slice());
        self.0.write(bytes)
    }

    fn subscribe(&self) -> Receiver<RxChunk> {
        self.0.subscribe()
    }

    fn state(&self) -> LinkState {
        self.0.state()
    }
}

#[test]
#[should_panic(expected = "Empty")]
fn the_contract_catches_a_link_that_reflects_a_secret() {
    run_contract(|| {
        let mem = MemLink::new(ConsoleMode::Silent);
        (Arc::new(LeakyLink(mem.clone())), MemPeer(mem))
    });
}

/// A link whose writes never reach the device. The contract has to catch it too.
struct DeafLink(Arc<MemLink>);

impl ByteLink for DeafLink {
    fn write(&self, _bytes: WriteBytes) -> Result<(), LinkError> {
        Ok(())
    }

    fn subscribe(&self) -> Receiver<RxChunk> {
        self.0.subscribe()
    }

    fn state(&self) -> LinkState {
        self.0.state()
    }
}

#[test]
#[should_panic(expected = "timed out")]
fn the_contract_catches_a_link_that_drops_writes() {
    run_contract(|| {
        let mem = MemLink::new(ConsoleMode::Silent);
        (Arc::new(DeafLink(mem.clone())), MemPeer(mem))
    });
}
