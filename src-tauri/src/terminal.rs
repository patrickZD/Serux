//! Terminal sessions wiring (T19, DESIGN.md 4.14, 4.15, ADR-0013).
//!
//! The Tauri commands here hold no business logic. In v0.1 each open terminal
//! is a `MemLink` with a fake console. Its bytes go to the WebView through a
//! channel in `UI_FLUSH_MS` batches, and input and resize come back through
//! commands. A real serial or SSH link slots in behind `ByteLink` later without
//! changing what the UI speaks.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use serux_transport::mem_link::ConsoleMode;
use serux_transport::{Batcher, ByteLink, LinkError, MemLink, UI_FLUSH_MS};
use serux_types::secret::WriteBytes;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{command, State};

/// Largest single IPC message. At the 2 MB/s target a 16 ms interval holds
/// about 32 KB, so this only bites after a stall.
const MAX_BATCH_BYTES: usize = 256 * 1024;

/// One terminal that the UI has open.
struct Session {
    link: Arc<MemLink>,
    stop: Arc<AtomicBool>,
}

/// Registry of open sessions, kept in Tauri `State`.
#[derive(Default)]
pub struct Sessions {
    inner: Mutex<HashMap<String, Arc<Session>>>,
}

impl Sessions {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Arc<Session>>> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, id: &str) -> Option<Arc<Session>> {
        self.lock().get(id).cloned()
    }

    /// Register a new demo session. Returns its link and the stop flag, or an
    /// error when the id is empty or already open.
    fn register(&self, id: &str) -> Result<(Arc<MemLink>, Arc<AtomicBool>), TerminalError> {
        if id.is_empty() {
            return Err(TerminalError::new("connection_id must not be empty"));
        }
        let link = MemLink::new(ConsoleMode::Echo);
        let stop = Arc::new(AtomicBool::new(false));
        // Check and insert under one lock, so two opens cannot both pass.
        let mut map = self.lock();
        if map.contains_key(id) {
            return Err(TerminalError::new("session is already open"));
        }
        map.insert(
            id.to_owned(),
            Arc::new(Session {
                link: link.clone(),
                stop: stop.clone(),
            }),
        );
        Ok((link, stop))
    }

    fn write_input(&self, id: &str, bytes: Vec<u8>) -> Result<(), TerminalError> {
        let session = self
            .get(id)
            .ok_or_else(|| TerminalError::new("session is not open"))?;
        // Typed input is plain. Credentials never come through here: they go
        // from the keyring to the link as `WriteBytes::Secret` (RL-03).
        session.link.write(WriteBytes::Plain(bytes))?;
        Ok(())
    }

    fn check_resize(&self, id: &str, rows: u16, cols: u16) -> Result<(), TerminalError> {
        if self.get(id).is_none() {
            return Err(TerminalError::new("session is not open"));
        }
        if rows == 0 || cols == 0 {
            return Err(TerminalError::new("rows and cols must be at least 1"));
        }
        Ok(())
    }

    fn remove(&self, id: &str) {
        let removed = self.lock().remove(id);
        if let Some(session) = removed {
            session.stop.store(true, Ordering::Relaxed);
            session.link.disconnect();
        }
    }
}

/// Error sent to the UI. Only a message: no paths, no internals.
#[derive(Debug, Serialize)]
pub struct TerminalError {
    message: String,
}

impl TerminalError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl From<LinkError> for TerminalError {
    fn from(e: LinkError) -> Self {
        Self::new(e.to_string())
    }
}

/// Open a terminal and start streaming its bytes into `on_data`.
#[command]
pub async fn terminal_open(
    connection_id: String,
    on_data: Channel<InvokeResponseBody>,
    sessions: State<'_, Sessions>,
) -> Result<(), TerminalError> {
    let (link, stop) = sessions.register(&connection_id)?;
    let mut batcher = Batcher::new(link.subscribe());
    // Greet after subscribing, so the first line is not missed.
    link.push_rx(
        b"Serux demo terminal (v0.1)
",
    );

    tauri::async_runtime::spawn(async move {
        let interval = Duration::from_millis(UI_FLUSH_MS);
        while !stop.load(Ordering::Relaxed) {
            tokio::time::sleep(interval).await;
            let batch = batcher.take(MAX_BATCH_BYTES);
            // Raw body skips JSON, the same path the T9 benchmark measured.
            if !batch.bytes.is_empty()
                && on_data.send(InvokeResponseBody::Raw(batch.bytes)).is_err()
            {
                break; // The webview went away.
            }
            if batch.closed {
                break;
            }
        }
    });
    Ok(())
}

/// Bytes the user typed in the terminal, to be written to the device.
#[command]
pub async fn terminal_input(
    connection_id: String,
    bytes: Vec<u8>,
    sessions: State<'_, Sessions>,
) -> Result<(), TerminalError> {
    sessions.write_input(&connection_id, bytes)
}

/// The on-screen terminal changed size. v0.1 only validates it, because the
/// demo link has no screen model yet.
#[command]
pub async fn terminal_resize(
    connection_id: String,
    rows: u16,
    cols: u16,
    sessions: State<'_, Sessions>,
) -> Result<(), TerminalError> {
    sessions.check_resize(&connection_id, rows, cols)
}

#[command]
pub async fn terminal_close(
    connection_id: String,
    sessions: State<'_, Sessions>,
) -> Result<(), TerminalError> {
    sessions.remove(&connection_id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_transport::LinkState;

    #[test]
    fn register_creates_an_open_echoing_link() {
        let s = Sessions::default();
        let (link, stop) = s.register("com:demo").unwrap();

        assert_eq!(link.state(), LinkState::Open);
        assert!(!stop.load(Ordering::Relaxed));
        assert!(s.get("com:demo").is_some());
    }

    #[test]
    fn an_empty_or_duplicate_id_is_refused() {
        let s = Sessions::default();
        assert!(s.register("").is_err());
        s.register("a").unwrap();

        assert!(s.register("a").is_err());
        assert!(s.register("b").is_ok());
    }

    #[test]
    fn input_reaches_the_link_as_plain_bytes_and_echoes_back() {
        let s = Sessions::default();
        let (link, _) = s.register("a").unwrap();
        let mut rx = link.subscribe();

        s.write_input("a", b"ls\r".to_vec()).unwrap();

        assert_eq!(link.written(), b"ls\r");
        assert_eq!(&*rx.try_recv().unwrap().bytes, b"ls\r");
    }

    #[test]
    fn input_to_an_unknown_session_is_an_error_not_a_panic() {
        let s = Sessions::default();

        assert!(s.write_input("nope", b"x".to_vec()).is_err());
    }

    #[test]
    fn resize_checks_the_session_and_refuses_a_zero_size() {
        let s = Sessions::default();
        s.register("a").unwrap();

        assert!(s.check_resize("a", 24, 80).is_ok());
        assert!(s.check_resize("a", 0, 80).is_err());
        assert!(s.check_resize("a", 24, 0).is_err());
        assert!(s.check_resize("nope", 24, 80).is_err());
    }

    #[test]
    fn remove_stops_the_stream_closes_the_link_and_frees_the_id() {
        let s = Sessions::default();
        let (link, stop) = s.register("a").unwrap();
        s.remove("a");

        assert!(stop.load(Ordering::Relaxed));
        assert_eq!(link.state(), LinkState::Closed);
        assert!(s.get("a").is_none());
        assert!(s.register("a").is_ok(), "the id can be used again");
    }

    #[test]
    fn removing_an_unknown_session_is_harmless() {
        Sessions::default().remove("never-opened");
    }

    #[test]
    fn input_after_close_is_an_error() {
        let s = Sessions::default();
        s.register("a").unwrap();
        s.remove("a");

        assert!(s.write_input("a", b"x".to_vec()).is_err());
    }
}
