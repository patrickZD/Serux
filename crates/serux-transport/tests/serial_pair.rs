//! `SerialLink` over a real serial port pair (T23). Linux only: it needs a
//! virtual port pair, which a pseudo terminal gives. On Windows the same
//! behaviour is covered by `port_link.rs` (in-memory pipes) and the contract in
//! `link_contract.rs`; a real COM port needs hardware or a driver such as
//! com0com, neither of which is assumed here.
//!
//! The pair comes from the kernel through `openpty`, so no `socat` is needed.
#![cfg(target_os = "linux")]

use std::ffi::CStr;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serux_transport::serial::{Level, LineParams, SerialError, SerialLink, SerialSettings};
use serux_transport::{ByteLink, LinkError, LinkState};
use serux_types::secret::WriteBytes;
use tokio::sync::broadcast::error::TryRecvError;

extern "C" {
    fn openpty(
        master: *mut i32,
        slave: *mut i32,
        name: *mut std::os::raw::c_char,
        termp: *const std::ffi::c_void,
        winp: *const std::ffi::c_void,
    ) -> i32;
    fn close(fd: i32) -> i32;
}

/// A pseudo terminal pair. The slave end has a path like `/dev/pts/7` that
/// `SerialLink` opens as a port. The test holds the master end and plays the device.
struct VirtualPair {
    master: File,
    slave_path: String,
    /// Keeps the slave end open, so the pair survives while no link has it open.
    slave_keepalive: i32,
}

impl VirtualPair {
    fn new() -> Self {
        let mut master = -1;
        let mut slave = -1;
        let mut name = [0 as std::os::raw::c_char; 128];
        // SAFETY: `openpty` writes two file descriptors and a NUL-terminated name
        // into buffers that are big enough; the null pointers ask for defaults.
        let rc = unsafe {
            openpty(
                &mut master,
                &mut slave,
                name.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        assert_eq!(rc, 0, "openpty failed");
        // SAFETY: `name` was just filled with a NUL-terminated string by openpty.
        let slave_path = unsafe { CStr::from_ptr(name.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        // SAFETY: `master` is a valid descriptor owned by nobody else.
        let master = unsafe { File::from_raw_fd(master) };
        Self {
            master,
            slave_path,
            slave_keepalive: slave,
        }
    }

    /// What a device sends: bytes the port will read.
    fn device_says(&self, bytes: &[u8]) {
        (&self.master).write_all(bytes).unwrap();
    }

    /// What the device receives: bytes the link wrote.
    fn device_hears(&self, want: usize) -> Vec<u8> {
        set_nonblocking(self.master.as_raw_fd());
        let mut got = Vec::new();
        let end = Instant::now() + Duration::from_secs(2);
        while got.len() < want && Instant::now() < end {
            let mut buf = [0u8; 256];
            match (&self.master).read(&mut buf) {
                Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        got
    }
}

impl Drop for VirtualPair {
    fn drop(&mut self) {
        // SAFETY: the descriptor was returned by openpty and is closed once.
        unsafe { close(self.slave_keepalive) };
    }
}

fn set_nonblocking(fd: i32) {
    extern "C" {
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    }
    const F_GETFL: i32 = 3;
    const F_SETFL: i32 = 4;
    const O_NONBLOCK: i32 = 0o4000;
    // SAFETY: plain fcntl calls on a descriptor this test owns.
    unsafe {
        let flags = fcntl(fd, F_GETFL);
        fcntl(fd, F_SETFL, flags | O_NONBLOCK);
    }
}

fn open(pair: &VirtualPair) -> Arc<SerialLink> {
    SerialLink::open(&SerialSettings {
        port: pair.slave_path.clone(),
        line: LineParams::default(),
    })
    .expect("the virtual port should open")
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        if condition() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

fn read_n(
    rx: &mut tokio::sync::broadcast::Receiver<serux_transport::RxChunk>,
    n: usize,
) -> Vec<u8> {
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
fn bytes_the_device_sends_reach_a_subscriber() {
    let pair = VirtualPair::new();
    let link = open(&pair);
    let mut rx = link.subscribe();

    pair.device_says(b"U-Boot> ");

    assert_eq!(read_n(&mut rx, 8), b"U-Boot> ");
}

#[test]
fn bytes_written_reach_the_device_in_order() {
    let pair = VirtualPair::new();
    let link = open(&pair);

    link.write(WriteBytes::Plain(b"help".to_vec())).unwrap();
    link.write(WriteBytes::Plain(b"\r".to_vec())).unwrap();

    assert_eq!(pair.device_hears(5), b"help\r");
}

#[test]
fn a_secret_reaches_the_device_and_is_not_reflected() {
    let pair = VirtualPair::new();
    let link = open(&pair);
    let mut rx = link.subscribe();

    link.write(WriteBytes::secret(b"pw\r".to_vec())).unwrap();

    assert_eq!(pair.device_hears(3), b"pw\r");
    std::thread::sleep(Duration::from_millis(150));
    // The pseudo terminal echoes by default, so the "device" side sees an echo
    // only if the terminal does it. The link itself must add nothing of its own.
    while let Ok(chunk) = rx.try_recv() {
        assert!(
            !chunk.bytes.windows(2).any(|w| w == b"pw"),
            "the secret was reflected by the link"
        );
    }
}

#[test]
fn bytes_of_every_value_pass_through_unchanged() {
    // RL-16: nothing in the path may rewrite bytes. Sent as a device would.
    let pair = VirtualPair::new();
    let link = open(&pair);
    let mut rx = link.subscribe();
    let all: Vec<u8> = (0..=255u8).collect();

    pair.device_says(&all);

    assert_eq!(read_n(&mut rx, 256), all);
}

/// Regression for T25: a pty has no modem control lines, and setting RTS on
/// open used to make every open of it fail with ENOTTY.
#[test]
fn a_port_without_control_lines_still_opens_with_the_default_low_levels() {
    let pair = VirtualPair::new();

    let link = SerialLink::open(&SerialSettings {
        port: pair.slave_path.clone(),
        line: LineParams::default(),
    });

    assert!(link.is_ok(), "{:?}", link.err());
}

#[test]
fn asking_for_rts_high_on_a_port_that_cannot_do_it_is_reported_not_ignored() {
    let pair = VirtualPair::new();

    let result = SerialLink::open(&SerialSettings {
        port: pair.slave_path.clone(),
        line: LineParams {
            rts_on_open: Level::High,
            ..LineParams::default()
        },
    });

    assert!(matches!(result.err(), Some(SerialError::InvalidSetting(why)) if why.contains("RTS")));
}

#[test]
fn a_port_that_does_not_exist_is_reported_as_gone() {
    let result = SerialLink::open(&SerialSettings {
        port: "/dev/serux-no-such-port".into(),
        line: LineParams::default(),
    });

    assert!(matches!(result.err(), Some(SerialError::Gone)));
}

#[test]
fn a_port_without_permission_is_reported_as_denied() {
    // Root can open anything, so the check only means something for a normal user.
    // SAFETY: geteuid has no preconditions.
    extern "C" {
        fn geteuid() -> u32;
    }
    if unsafe { geteuid() } == 0 {
        eprintln!("skipped: running as root, which is never denied");
        return;
    }
    // /dev/mem is a character device that an ordinary user cannot open for the
    // serial path: the open fails with a permission error before any ioctl.
    let result = SerialLink::open(&SerialSettings {
        port: "/dev/mem".into(),
        line: LineParams::default(),
    });

    assert!(
        matches!(
            result.err(),
            Some(SerialError::PermissionDenied | SerialError::Gone)
        ),
        "an unprivileged open of /dev/mem must be refused"
    );
}

#[test]
fn the_same_port_cannot_be_opened_twice_and_the_second_open_says_in_use() {
    let pair = VirtualPair::new();
    let _first = open(&pair);

    let second = SerialLink::open(&SerialSettings {
        port: pair.slave_path.clone(),
        line: LineParams::default(),
    });

    assert!(
        matches!(second.err(), Some(SerialError::InUse)),
        "the port is exclusive"
    );
}

#[test]
fn closing_the_link_frees_the_port_for_the_next_open() {
    let pair = VirtualPair::new();
    let first = open(&pair);
    first.close();
    drop(first);

    let again = SerialLink::open(&SerialSettings {
        port: pair.slave_path.clone(),
        line: LineParams::default(),
    });

    assert!(again.is_ok(), "{:?}", again.err());
}

#[test]
fn a_device_that_goes_away_closes_the_link_with_a_reason() {
    let pair = VirtualPair::new();
    let link = open(&pair);
    assert_eq!(link.state(), LinkState::Open);

    drop(pair); // the "device" disappears: both ends are closed

    wait_until("the link to notice", || link.state() == LinkState::Closed);
    assert!(link.failure().is_some(), "the loss must carry a reason");
    assert!(matches!(
        link.write(WriteBytes::Plain(b"x".to_vec())),
        Err(LinkError::Closed | LinkError::Io(_))
    ));
}

#[test]
fn closing_stops_the_reader_quickly() {
    let pair = VirtualPair::new();
    let link = open(&pair);
    let start = Instant::now();

    link.close();

    assert!(
        start.elapsed() < Duration::from_secs(2),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(link.state(), LinkState::Closed);
    assert_eq!(link.failure(), None);
}
