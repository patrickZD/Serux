//! Opening a serial connection end to end (T35a part 3, F-SER-10, RL-05, RL-16).
//!
//! The steps and their order are the point of this module, so they are tested
//! with fake links and no hardware:
//!
//! 1. Ask the device session whether a serial port is already up. Nothing is
//!    opened if it is.
//! 2. Open the port. A failure here leaves nothing behind.
//! 3. Register the connection in the device session (creates the directory on
//!    the first connection). A failure here closes the port again.
//! 4. Attach the link to the terminal sessions and start recording.
//!
//! Closing runs the other way and never leaves the log without its last bytes.

use std::sync::Arc;

use serux_store::meta::{ConnectionConfig, DeviceSnapshot};
use serux_transport::ByteLink;
use serux_types::frame::Direction;
use serux_types::ids::ConnectionId;
use serux_types::secret::WriteBytes;
use time::OffsetDateTime;

use crate::device_session::{DeviceSessions, NewConnection, SessionError};

/// What ends a link, run once.
pub type Close = Box<dyn FnOnce() + Send>;

/// A link and the way to end it.
pub struct Opened {
    pub link: Arc<dyn ByteLink>,
    pub close: Close,
}

/// Something that opens a port. The real one opens a serial port; tests pass
/// one that counts opens and closes and can be told to fail. The error text is
/// for the user.
pub trait ClosingOpener {
    fn open(&self, port: &str) -> Result<Opened, String>;
}

/// The reasons a serial connection was not opened.
#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    /// F-SER-10: a connection with this name is already open. Nothing was opened.
    NameTaken { connection: String },
    /// The port could not be opened. The text is for the user.
    Port(String),
    /// The session could not be recorded; the port was closed again.
    Record(String),
}

pub struct Request<'a> {
    pub device: &'a DeviceSnapshot,
    pub id: ConnectionId,
    pub display_name: String,
    pub config: ConnectionConfig,
    pub port: String,
}

/// Open the port and register the connection. Returns the link and what closes it.
pub fn open_serial(
    sessions: &DeviceSessions,
    opener: &dyn ClosingOpener,
    req: Request<'_>,
    now: OffsetDateTime,
) -> Result<Opened, OpenError> {
    // Step 1: ask before touching hardware.
    if let Err(SessionError::ConnectionNameTaken { connection }) = sessions.check_name_free(&req.id)
    {
        return Err(OpenError::NameTaken { connection });
    }
    // Step 2.
    let opened = opener.open(&req.port).map_err(OpenError::Port)?;
    // Step 3: a refusal here (another window won the race) closes the port again.
    let registered = sessions.open(
        req.device,
        NewConnection {
            id: req.id,
            display_name: req.display_name,
            config: req.config,
        },
        now,
    );
    match registered {
        Ok(_) => Ok(opened),
        Err(e) => {
            (opened.close)();
            Err(match e {
                SessionError::ConnectionNameTaken { connection } => {
                    OpenError::NameTaken { connection }
                }
                other => OpenError::Record(other.to_string()),
            })
        }
    }
}

/// Close a connection: queued bytes are written first, the session records the
/// disconnect, then the link is closed.
pub fn close_serial(
    sessions: &DeviceSessions,
    device: &str,
    id: &ConnectionId,
    close: Close,
    now: OffsetDateTime,
) -> Result<(), SessionError> {
    let result = sessions.close(device, id, now);
    // The link is closed whether or not the record could be finished.
    close();
    result
}

/// Record bytes that travelled over a link. A credential becomes a marker.
pub fn record(
    sessions: &DeviceSessions,
    device: &str,
    id: &ConnectionId,
    direction: Direction,
    ts: OffsetDateTime,
    bytes: &WriteBytes,
) {
    sessions.record(device, id, direction, ts, bytes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_store::meta::{ConnectionConfig, DeviceSnapshot};
    use serux_transport::{LinkError, LinkState, RxChunk};
    use serux_types::ids::DeviceId;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use time::macros::datetime;
    use tokio::sync::broadcast;

    struct Home(PathBuf);
    impl Home {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("serux-open-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Home(p)
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct Fake {
        tx: broadcast::Sender<RxChunk>,
    }
    impl ByteLink for Fake {
        fn write(&self, _b: WriteBytes) -> Result<(), LinkError> {
            Ok(())
        }
        fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
            self.tx.subscribe()
        }
        fn state(&self) -> LinkState {
            LinkState::Open
        }
    }

    /// Counts opens and closes, and can be told to fail.
    struct Opener {
        opens: Arc<AtomicUsize>,
        closes: Arc<AtomicUsize>,
        fail: Mutex<Option<String>>,
    }
    impl Opener {
        fn new() -> Self {
            Self {
                opens: Arc::new(AtomicUsize::new(0)),
                closes: Arc::new(AtomicUsize::new(0)),
                fail: Mutex::new(None),
            }
        }
        fn failing(why: &str) -> Self {
            let o = Self::new();
            *o.fail.lock().unwrap() = Some(why.to_owned());
            o
        }
    }
    impl ClosingOpener for Opener {
        fn open(&self, _port: &str) -> Result<Opened, String> {
            if let Some(why) = self.fail.lock().unwrap().clone() {
                return Err(why);
            }
            self.opens.fetch_add(1, Ordering::SeqCst);
            let closes = Arc::clone(&self.closes);
            let (tx, _) = broadcast::channel(4);
            Ok(Opened {
                link: Arc::new(Fake { tx }),
                close: Box::new(move || {
                    closes.fetch_add(1, Ordering::SeqCst);
                }),
            })
        }
    }

    fn device() -> DeviceSnapshot {
        DeviceSnapshot {
            id: DeviceId::new("thor-a").unwrap(),
            name: "Thor A".into(),
            model_no: None,
            software_version: None,
            tags: vec![],
        }
    }

    fn request<'a>(d: &'a DeviceSnapshot, port: &str) -> Request<'a> {
        Request {
            device: d,
            id: format!("com:{}", port.to_lowercase()).parse().unwrap(),
            display_name: port.into(),
            config: ConnectionConfig::Serial {
                port: port.into(),
                baud: 115_200,
                data_bits: 8,
                parity: "none".into(),
                stop_bits: "1".into(),
                flow: "none".into(),
            },
            port: port.into(),
        }
    }

    fn now() -> OffsetDateTime {
        datetime!(2026-11-19 10:00:00 UTC)
    }

    #[test]
    fn a_free_device_opens_the_port_once_and_registers_the_connection() {
        let home = Home::new("ok");
        let sessions = DeviceSessions::new(home.0.clone());
        let opener = Opener::new();
        let d = device();

        let opened = open_serial(&sessions, &opener, request(&d, "COM5"), now()).unwrap();

        assert_eq!(opener.opens.load(Ordering::SeqCst), 1);
        assert_eq!(opener.closes.load(Ordering::SeqCst), 0);
        assert!(sessions.dir_of("thor-a").is_some());
        drop(opened);
    }

    #[test]
    fn a_name_in_use_never_touches_the_hardware() {
        let home = Home::new("busy");
        let sessions = DeviceSessions::new(home.0.clone());
        let opener = Opener::new();
        let d = device();
        open_serial(&sessions, &opener, request(&d, "COM5"), now()).unwrap();

        let refused = open_serial(&sessions, &opener, request(&d, "COM5"), now());

        assert!(matches!(
            refused,
            Err(OpenError::NameTaken { ref connection }) if connection == "COM5"
        ));
        assert_eq!(
            opener.opens.load(Ordering::SeqCst),
            1,
            "the second port was never opened"
        );
        assert_eq!(opener.closes.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_second_connection_of_the_same_device_opens_when_its_name_differs() {
        let home = Home::new("two-ports");
        let sessions = DeviceSessions::new(home.0.clone());
        let opener = Opener::new();
        let d = device();
        open_serial(&sessions, &opener, request(&d, "COM5"), now()).unwrap();

        let second = open_serial(&sessions, &opener, request(&d, "COM6"), now());

        assert!(second.is_ok());
        assert_eq!(opener.opens.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_port_that_will_not_open_leaves_no_session_and_no_directory() {
        let home = Home::new("port-fails");
        let sessions = DeviceSessions::new(home.0.clone());
        let opener = Opener::failing("the port is in use by another program");
        let d = device();

        let result = open_serial(&sessions, &opener, request(&d, "COM5"), now());

        assert_eq!(
            result.err(),
            Some(OpenError::Port(
                "the port is in use by another program".into()
            ))
        );
        assert!(sessions.is_idle());
        assert!(!home.0.join("sessions").exists(), "no half-made session");
    }

    #[test]
    fn closing_runs_the_closer_once_and_ends_the_session() {
        let home = Home::new("close");
        let sessions = DeviceSessions::new(home.0.clone());
        let opener = Opener::new();
        let d = device();
        let opened = open_serial(&sessions, &opener, request(&d, "COM5"), now()).unwrap();
        let id: ConnectionId = "com:com5".parse().unwrap();

        close_serial(&sessions, "thor-a", &id, opened.close, now()).unwrap();

        assert_eq!(opener.closes.load(Ordering::SeqCst), 1);
        assert!(sessions.is_idle());
    }

    #[test]
    fn the_port_is_closed_even_when_the_record_cannot_be_finished() {
        let home = Home::new("close-unknown");
        let sessions = DeviceSessions::new(home.0.clone());
        let opener = Opener::new();
        let d = device();
        let opened = open_serial(&sessions, &opener, request(&d, "COM5"), now()).unwrap();
        // A connection that was never registered: the record call fails.
        let wrong: ConnectionId = "com:com9".parse().unwrap();

        let result = close_serial(&sessions, "thor-a", &wrong, opened.close, now());

        assert!(result.is_err());
        assert_eq!(
            opener.closes.load(Ordering::SeqCst),
            1,
            "hardware is released whatever happened to the log"
        );
    }
}
