//! `session_open_serial` and `session_close` (T35a part 3). Wiring only: the
//! steps are in `open_serial`, the log in `device_session`, the pump in
//! `recording_pump`, the screen stream in `terminal`.
//!
//! A real port opens off the async runtime, because the driver can block.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serux_store::meta::ConnectionConfig;
use serux_transport::serial::SerialLink;
use serux_transport::{Batcher, ByteLink};
use serux_types::ids::{ConnectionId, ConnectionKind};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::State;
use time::OffsetDateTime;

use crate::catalog::CatalogState;
use crate::device_session::DeviceSessions;
use crate::open_serial::{self, Close, ClosingOpener, OpenError, Opened, Request};
use crate::recording_pump::{self, Target};
use crate::serial_session::{settings_from, LineForm};
use crate::terminal::{stream_to_ui, Sessions};

/// What `NewSerialDialog` submits, camelCase as in `ui/src/serial/api.ts`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenForm {
    pub device_id: String,
    pub connection_name: String,
    pub port: String,
    pub line: LineForm,
}

/// What the UI gets back.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Opened_ {
    pub connection_id: String,
    pub token: u64,
}

/// Why opening failed, in words for the dialog. `kind` lets the UI show the
/// busy notice instead of a plain error.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenFailure {
    pub kind: &'static str,
    pub message: String,
    /// The connection name in the way, for `kind = "deviceBusy"`.
    pub blocked_by: Option<String>,
}

impl OpenFailure {
    fn plain(message: impl Into<String>) -> Self {
        Self {
            kind: "error",
            message: message.into(),
            blocked_by: None,
        }
    }
}

/// The connection id of a serial connection: `com:<name>`, where the name is the
/// connection name the user chose (ADR-0038).
pub fn serial_id(name: &str) -> Result<ConnectionId, OpenFailure> {
    ConnectionId::new(ConnectionKind::Com, name)
        .map_err(|e| OpenFailure::plain(format!("invalid connection name: {e}")))
}

/// Opens a real port with `SerialLink`.
struct SystemOpener {
    settings: serux_transport::serial::SerialSettings,
}

impl ClosingOpener for SystemOpener {
    fn open(&self, port: &str) -> Result<Opened, String> {
        let mut settings = self.settings.clone();
        settings.port = port.to_owned();
        let link = SerialLink::open(&settings).map_err(|e| e.to_string())?;
        let closing = Arc::clone(&link);
        Ok(Opened {
            link,
            close: Box::new(move || closing.close()),
        })
    }
}

/// Everything that stays open for one connection and is needed to close it.
pub struct Live {
    pub device: String,
    pub id: ConnectionId,
    pub close: Mutex<Option<Close>>,
    pub stop: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct LiveConnections {
    inner: Mutex<std::collections::HashMap<String, Arc<Live>>>,
}

impl LiveConnections {
    fn put(&self, live: Arc<Live>) {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(live.id.to_string(), live);
    }
    fn take(&self, id: &str) -> Option<Arc<Live>> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id)
    }
}

pub fn failure_of(e: OpenError) -> OpenFailure {
    match e {
        OpenError::DeviceBusy { connection, .. } => OpenFailure {
            kind: "deviceBusy",
            message: "this device already has a serial port in use".to_owned(),
            blocked_by: Some(connection),
        },
        OpenError::Port(why) => OpenFailure::plain(why),
        OpenError::Record(_) => OpenFailure::plain("the session could not be recorded"),
    }
}

/// Open a serial connection: port, session record, screen stream and recording.
#[tauri::command]
pub async fn session_open_serial(
    form: OpenForm,
    on_data: Channel<InvokeResponseBody>,
    catalog: State<'_, CatalogState>,
    device_sessions: State<'_, Arc<DeviceSessions>>,
    terminals: State<'_, Sessions>,
    live: State<'_, LiveConnections>,
) -> Result<Opened_, OpenFailure> {
    let id = serial_id(&form.connection_name)?;
    let device = catalog
        .snapshot_of(&form.device_id)
        .map_err(|e| OpenFailure::plain(e.message))?;
    let settings = settings_from(&form.port, &form.line).map_err(|e| OpenFailure::plain(e.0))?;
    let config = ConnectionConfig::Serial {
        port: form.port.clone(),
        baud: form.line.baud_rate,
        data_bits: form.line.data_bits,
        parity: format!("{:?}", form.line.parity).to_lowercase(),
        stop_bits: form.line.stop_bits.to_string(),
        flow: format!("{:?}", form.line.flow_control).to_lowercase(),
    };

    let sessions = Arc::clone(&device_sessions);
    // The open can block on the driver, so it runs off the async runtime.
    let result = tauri::async_runtime::spawn_blocking({
        let sessions = Arc::clone(&sessions);
        let device = device.clone();
        let (id, name, port) = (id.clone(), form.connection_name.clone(), form.port.clone());
        move || {
            let request = Request {
                device: &device,
                id,
                display_name: name,
                config,
                port,
            };
            let opener = SystemOpener { settings };
            open_serial::open_serial(&sessions, &opener, request, OffsetDateTime::now_utc())
        }
    })
    .await
    .map_err(|_| OpenFailure::plain("opening the port was interrupted"))?
    .map_err(failure_of)?;

    let link: Arc<dyn ByteLink> = Arc::clone(&result.link);
    let stop = Arc::new(AtomicBool::new(false));
    // Recording and the screen each subscribe on their own (RL-05).
    tauri::async_runtime::spawn(recording_pump::run(
        Arc::clone(&link),
        Target {
            sessions: Arc::clone(&sessions),
            device: device.id.as_str().to_owned(),
            id: id.clone(),
        },
        Arc::clone(&stop),
    ));
    let batcher = Batcher::new(link.subscribe());
    let stop_terminal = terminals
        .attach(&id.to_string(), link, Box::new(|| {}))
        .map_err(|_| OpenFailure::plain("the terminal could not be attached"))?;
    let token = terminals.token_of(&id.to_string()).unwrap_or(0);
    stream_to_ui(
        batcher,
        terminals.get(&id.to_string()),
        stop_terminal,
        on_data,
    );

    live.put(Arc::new(Live {
        device: device.id.as_str().to_owned(),
        id: id.clone(),
        close: Mutex::new(Some(result.close)),
        stop,
    }));
    Ok(Opened_ {
        connection_id: id.to_string(),
        token,
    })
}

/// Close a serial connection the user closed. Queued bytes are written first.
#[tauri::command]
pub async fn session_close(
    connection_id: String,
    device_sessions: State<'_, Arc<DeviceSessions>>,
    terminals: State<'_, Sessions>,
    live: State<'_, LiveConnections>,
) -> Result<(), OpenFailure> {
    let Some(entry) = live.take(&connection_id) else {
        return Ok(());
    };
    entry.stop.store(true, Ordering::Relaxed);
    if let Some(token) = terminals.token_of(&connection_id) {
        terminals.remove_if_current(&connection_id, token);
    }
    let close = entry
        .close
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(close) = close {
        open_serial::close_serial(
            &device_sessions,
            &entry.device,
            &entry.id,
            close,
            OffsetDateTime::now_utc(),
        )
        .map_err(|e| OpenFailure::plain(e.to_string()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_device_is_reported_with_the_connection_in_the_way() {
        let f = failure_of(OpenError::DeviceBusy {
            port: "COM5".into(),
            connection: "n60-a1d1-com".into(),
        });

        assert_eq!(f.kind, "deviceBusy");
        assert_eq!(f.blocked_by.as_deref(), Some("n60-a1d1-com"));
    }

    #[test]
    fn a_port_failure_is_a_plain_error_without_a_blocker() {
        let f = failure_of(OpenError::Port(
            "the port is in use by another program".into(),
        ));

        assert_eq!(f.kind, "error");
        assert_eq!(f.blocked_by, None);
        assert!(f.message.contains("in use"));
    }

    #[test]
    fn a_record_failure_does_not_pass_on_the_internal_text() {
        let f = failure_of(OpenError::Record(
            r"C:\Users\someone\.serux\sessions: denied".into(),
        ));

        assert!(
            !f.message.contains("Users"),
            "a path must not reach the dialog"
        );
    }

    #[test]
    fn the_connection_id_follows_the_name_rule() {
        assert_eq!(
            serial_id("n60-a1d1-com").unwrap().to_string(),
            "com:n60-a1d1-com"
        );
        assert!(serial_id("Has Space").is_err());
        assert!(serial_id("").is_err());
    }

    #[test]
    fn the_failure_serialises_in_camel_case_for_the_ui() {
        let f = failure_of(OpenError::DeviceBusy {
            port: "COM5".into(),
            connection: "n60-a1d1-com".into(),
        });

        let v = serde_json::to_value(&f).unwrap();

        assert_eq!(v["kind"], "deviceBusy");
        assert_eq!(v["blockedBy"], "n60-a1d1-com");
    }
}
