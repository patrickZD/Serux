//! `session_open_serial` and `session_close` (T35a part 3). Wiring only: the
//! steps are in `open_serial`, the log in `device_session`, the pump in
//! `recording_pump`, the screen stream in `terminal`.
//!
//! A real port opens off the async runtime, because the driver can block.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serux_store::meta::ConnectionConfig;
use serux_transport::serial::hotplug::{Reopener, HOTPLUG_POLL};
use serux_transport::serial::supervisor::{Supervisor, SystemPorts};
use serux_transport::serial::{send_paced, SerialError, SerialLink, SerialSettings};
use serux_transport::{Batcher, ByteLink, LinkError};
use serux_types::ids::{ConnectionId, ConnectionKind};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, State};
use time::OffsetDateTime;

use crate::catalog::CatalogState;
use crate::device_session::DeviceSessions;
use crate::open_serial::{self, Close, ClosingOpener, OpenError, Opened, Request};
use crate::recording_pump::{self, Target};
use crate::serial_monitor::{self, Monitor, StatusChange, Supervised, SwitchLink};
use crate::serial_session::{settings_from, LineForm, SendForm};
use crate::terminal::{stream_to_ui, Sessions};

/// What `NewSerialDialog` submits, camelCase as in `ui/src/serial/api.ts`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenForm {
    pub device_id: String,
    pub connection_name: String,
    pub port: String,
    pub line: LineForm,
    pub send: SendForm,
}

/// What the UI gets back.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Opened_ {
    pub connection_id: String,
    pub token: u64,
}

/// Why opening failed. `kind` is stable and the UI words it in the user's
/// language (kinds: `nameTaken`, `portInUse`, `accessDenied`, `portGone`,
/// `portUnavailable`, `invalidSetting`, `invalidName`, `recordFailed`, `error`).
/// `message` is English text for logs; the UI never shows it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenFailure {
    pub kind: &'static str,
    pub message: String,
    /// The connection name in the way, for `kind = "nameTaken"`.
    pub blocked_by: Option<String>,
}

impl OpenFailure {
    fn plain(message: impl Into<String>) -> Self {
        Self::of("error", message)
    }

    pub(crate) fn of(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            blocked_by: None,
        }
    }
}

/// The connection id of a serial connection: `com:<name>`, where the name is the
/// connection name the user chose (ADR-0038).
pub fn serial_id(name: &str) -> Result<ConnectionId, OpenFailure> {
    ConnectionId::new(ConnectionKind::Com, name)
        .map_err(|e| OpenFailure::of("invalidName", format!("invalid connection name: {e}")))
}

/// Event the UI listens to for status changes of a connection (F-DEV-03).
pub const CONNECTION_STATE_EVENT: &str = "connection-state";

/// Payload of `CONNECTION_STATE_EVENT`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StateEvent {
    pub connection_id: String,
    pub status: &'static str,
    pub reason: Option<String>,
}

impl StateEvent {
    pub fn of(id: &ConnectionId, change: &StatusChange) -> Self {
        Self {
            connection_id: id.to_string(),
            status: change.status.as_str(),
            reason: change.reason.clone(),
        }
    }
}

/// Opens a real port with `SerialLink` and puts it under a monitor, so a replug
/// is handled for the life of the connection (T35b).
struct SystemOpener {
    settings: SerialSettings,
    /// Where the monitor goes once the port is open. The opener's trait returns
    /// only a link and a closer, so the caller collects the rest here.
    monitor: Arc<Mutex<Option<Arc<dyn Supervised>>>>,
}

impl ClosingOpener for SystemOpener {
    fn open(&self, port: &str) -> Result<Opened, SerialError> {
        let mut settings = self.settings.clone();
        settings.port = port.to_owned();
        let link = SerialLink::open(&settings)?;
        // A port without a USB fingerprint cannot be found again, so it is
        // simply not reopened (F-DEV-04).
        let fingerprint = serux_transport::serial::list_ports()
            .ok()
            .and_then(|ports| ports.into_iter().find(|p| p.name == port))
            .and_then(|p| p.fingerprint());
        let switch = SwitchLink::new();
        switch.set_inner(Some(Arc::clone(&link) as Arc<dyn ByteLink>));
        let supervisor = Supervisor::new(
            SystemPorts,
            SystemPorts,
            settings,
            Reopener::new(fingerprint, true),
            link,
        );
        let monitor: Arc<dyn Supervised> = Arc::new(Monitor::new(supervisor, Arc::clone(&switch)));
        *self.monitor.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&monitor));
        let closer_monitor = Arc::clone(&monitor);
        Ok(Opened {
            link: switch,
            close: Box::new(move || closer_monitor.user_close()),
        })
    }
}

/// Everything that stays open for one connection and is needed to close it.
pub struct Live {
    pub device: String,
    pub id: ConnectionId,
    /// The name the person typed, shown on the tab.
    pub name: String,
    /// The port it was opened on, to name it when another open finds the port taken.
    pub port: String,
    pub close: Mutex<Option<Close>>,
    pub stop: Arc<AtomicBool>,
    /// The link the screen and the paste path write through.
    pub link: Arc<dyn ByteLink>,
    pub monitor: Arc<dyn Supervised>,
    pub send: serux_transport::serial::SendOptions,
    /// What the settings window shows (F-SER-12). In memory only, no secret in it.
    pub settings: crate::session_settings::ConnectionSettings,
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
    /// The name of the open connection that holds `port`, if one of ours does.
    /// Port names are compared without case: Windows treats `com9` as `COM9`.
    pub fn holder_of(&self, port: &str) -> Option<String> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .find(|l| l.port.eq_ignore_ascii_case(port))
            .map(|l| l.name.clone())
    }

    /// The settings the connection `id` was opened with, if it is open.
    pub fn settings_of(&self, id: &str) -> Option<crate::session_settings::ConnectionSettings> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .map(|l| l.settings.clone())
    }

    /// The open serial connections as the window draws them.
    pub fn views(&self) -> Vec<crate::session_list::SessionView> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .map(|l| {
                crate::session_list::SessionView::new(
                    &l.id.to_string(),
                    &l.device,
                    crate::session_list::Kind::Serial,
                    &l.name,
                    &l.port,
                    &l.monitor.current(),
                )
            })
            .collect()
    }
    /// Register an already-built connection. Tests use it to stand one up
    /// without opening a port.
    #[cfg(test)]
    pub(crate) fn insert_for_test(&self, live: Arc<Live>) {
        self.put(live);
    }
    pub fn get(&self, id: &str) -> Option<Arc<Live>> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
    }
    fn take(&self, id: &str) -> Option<Arc<Live>> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id)
    }
}

/// `holder` is the open connection of ours that has the port, if any, so a
/// port that is taken can be said to be taken by whom.
pub fn failure_of(e: OpenError, holder: Option<String>) -> OpenFailure {
    match e {
        OpenError::NameTaken { connection } => OpenFailure {
            kind: "nameTaken",
            message: "a connection with this name is already open".to_owned(),
            blocked_by: Some(connection),
        },
        // The system says the port is open elsewhere: by one of our own
        // connections (named), or by another program (not named).
        OpenError::Port(SerialError::InUse) => OpenFailure {
            kind: "portInUse",
            message: SerialError::InUse.to_string(),
            blocked_by: holder,
        },
        OpenError::Port(why) => OpenFailure::of(port_kind(&why), why.to_string()),
        OpenError::Record(_) => {
            OpenFailure::of("recordFailed", "the session could not be recorded")
        }
    }
}

/// The stable kind of a port failure that is not "in use".
fn port_kind(e: &SerialError) -> &'static str {
    match e {
        SerialError::InUse => "portInUse",
        SerialError::PermissionDenied => "accessDenied",
        SerialError::Gone => "portGone",
        SerialError::Unavailable => "portUnavailable",
        SerialError::InvalidSetting(_) => "invalidSetting",
        SerialError::Other(_) => "error",
    }
}

/// Open a serial connection: port, session record, screen stream and recording.
#[tauri::command]
pub async fn session_open_serial(
    form: OpenForm,
    on_data: Channel<InvokeResponseBody>,
    app: AppHandle,
    catalog: State<'_, CatalogState>,
    device_sessions: State<'_, Arc<DeviceSessions>>,
    terminals: State<'_, Sessions>,
    live: State<'_, LiveConnections>,
) -> Result<Opened_, OpenFailure> {
    let id = serial_id(&form.connection_name)?;
    let device = catalog
        .snapshot_of(&form.device_id)
        .map_err(|e| OpenFailure::plain(e.message))?;
    let settings = settings_from(&form.port, &form.line)
        .map_err(|e| OpenFailure::of("invalidSetting", e.0))?;
    let send = form
        .send
        .to_options()
        .map_err(|e| OpenFailure::of("invalidSetting", e.0))?;
    let config = ConnectionConfig::Serial {
        port: form.port.clone(),
        baud: form.line.baud_rate,
        data_bits: form.line.data_bits,
        parity: format!("{:?}", form.line.parity).to_lowercase(),
        stop_bits: form.line.stop_bits.to_string(),
        flow: format!("{:?}", form.line.flow_control).to_lowercase(),
    };

    let settings_view =
        crate::session_settings::ConnectionSettings::of_serial(&form.port, &form.line, &form.send);
    let sessions = Arc::clone(&device_sessions);
    let monitor_slot: Arc<Mutex<Option<Arc<dyn Supervised>>>> = Arc::new(Mutex::new(None));
    // The open can block on the driver, so it runs off the async runtime.
    let result = tauri::async_runtime::spawn_blocking({
        let sessions = Arc::clone(&sessions);
        let device = device.clone();
        let (id, name, port) = (id.clone(), form.connection_name.clone(), form.port.clone());
        let slot = Arc::clone(&monitor_slot);
        move || {
            let request = Request {
                device: &device,
                id,
                display_name: name,
                config,
                port,
            };
            let opener = SystemOpener {
                settings,
                monitor: slot,
            };
            // The recorded variant: what the person types is recorded as TX (RL-16).
            open_serial::open_serial_recorded(
                &sessions,
                &opener,
                request,
                OffsetDateTime::now_utc(),
            )
        }
    })
    .await
    .map_err(|_| OpenFailure::plain("opening the port was interrupted"))?
    .map_err(|e| failure_of(e, live.holder_of(&form.port)))?;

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
    // The line log and screen model subscribe on their own too (T62). A model
    // that cannot start never stops the manual terminal (RL-06).
    let model = sessions
        .start_term_model(
            device.id.as_str(),
            &id,
            Arc::clone(&link),
            Arc::clone(&stop),
        )
        .ok();
    let batcher = Batcher::new(link.subscribe());
    let stop_terminal = terminals
        .attach(&id.to_string(), Arc::clone(&link), Box::new(|| {}))
        .map_err(|_| OpenFailure::plain("the terminal could not be attached"))?;
    if let Some(model) = model {
        terminals.bind_model(&id.to_string(), model);
    }
    let token = terminals.token_of(&id.to_string()).unwrap_or(0);
    stream_to_ui(
        batcher,
        terminals.get(&id.to_string()),
        stop_terminal,
        on_data,
    );

    let monitor = monitor_slot
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .ok_or_else(|| OpenFailure::plain("the port monitor did not start"))?;
    // One task drives the monitor every HOTPLUG_POLL. Each state change goes to
    // the audit log and to the UI.
    {
        let sessions = Arc::clone(&sessions);
        let device_id = device.id.as_str().to_owned();
        let id = id.clone();
        tauri::async_runtime::spawn(serial_monitor::run(
            Arc::clone(&monitor),
            HOTPLUG_POLL,
            Arc::clone(&stop),
            move |change| {
                // Best effort: a full disk must not hide the status from the screen.
                let _ = sessions.state_changed(
                    &device_id,
                    &id,
                    change.status,
                    change.reason.as_deref(),
                    OffsetDateTime::now_utc(),
                );
                let _ = app.emit(CONNECTION_STATE_EVENT, StateEvent::of(&id, &change));
            },
        ));
    }
    live.put(Arc::new(Live {
        device: device.id.as_str().to_owned(),
        id: id.clone(),
        name: form.connection_name.clone(),
        port: form.port.clone(),
        close: Mutex::new(Some(result.close)),
        stop,
        link: Arc::clone(&link),
        monitor,
        send,
        settings: settings_view,
    }));
    Ok(Opened_ {
        connection_id: id.to_string(),
        token,
    })
}

/// Close a connection the user closed, serial or SSH. Queued bytes are written first.
#[tauri::command]
pub async fn session_close(
    connection_id: String,
    device_sessions: State<'_, Arc<DeviceSessions>>,
    terminals: State<'_, Sessions>,
    live: State<'_, LiveConnections>,
    ssh: State<'_, crate::ssh_commands::SshConnections>,
    prompts: State<'_, Arc<crate::ssh_prompt::Prompts>>,
    local: State<'_, crate::local_shell::LocalShells>,
) -> Result<(), OpenFailure> {
    // A local terminal is not a connection: its shell and its stream end here.
    if local.close(&terminals, &connection_id) {
        return Ok(());
    }
    // An SSH connection ends its own way: its waiting questions are refused first.
    let was_ssh = crate::ssh_commands::close_ssh(&ssh, &prompts, &device_sessions, &connection_id)
        .map_err(|e| OpenFailure::plain(e.to_string()))?;
    if was_ssh {
        if let Some(token) = terminals.token_of(&connection_id) {
            terminals.remove_if_current(&connection_id, token);
        }
        return Ok(());
    }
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

/// Hold the line in break for `BREAK_HOLD` on the port underneath the switch
/// (F-SER-08). Fails without a message if the connection is already closed or the
/// port is away.
#[tauri::command]
pub async fn session_send_break(
    connection_id: String,
    live: State<'_, LiveConnections>,
) -> Result<(), OpenFailure> {
    let Some(entry) = live.get(&connection_id) else {
        return Err(OpenFailure::plain("no serial connection with this id"));
    };
    let monitor = Arc::clone(&entry.monitor);
    tauri::async_runtime::spawn_blocking(move || monitor.send_break())
        .await
        .map_err(|_| OpenFailure::plain("the break was interrupted"))?
        .map_err(OpenFailure::plain)
}

/// Write pasted text to the port with the connection's send options
/// (F-SER-06, F-TERM-03). The UI confirms a multi-line paste before it arrives
/// here. Returns `false` when the id is not a managed serial connection, so the
/// caller types the text the ordinary way instead.
#[tauri::command]
pub async fn session_paste(
    connection_id: String,
    text: String,
    live: State<'_, LiveConnections>,
) -> Result<bool, OpenFailure> {
    let Some(entry) = live.get(&connection_id) else {
        return Ok(false);
    };
    let link = Arc::clone(&entry.link);
    let send = entry.send.clone();
    tauri::async_runtime::spawn_blocking(move || {
        paste_to(&*link, &send, &text, &mut std::thread::sleep)
    })
    .await
    .map_err(|_| OpenFailure::plain("the paste was interrupted"))?
    .map_err(|e| OpenFailure::plain(e.to_string()))?;
    Ok(true)
}

/// Plan `text` with the send options and write it step by step. `sleep` gets each
/// pause, so a test runs the whole paste without waiting (F-SER-06).
pub fn paste_to(
    link: &dyn ByteLink,
    options: &serux_transport::serial::SendOptions,
    text: &str,
    sleep: &mut dyn FnMut(std::time::Duration),
) -> Result<(), LinkError> {
    send_paced(link, &options.plan(text.as_bytes()), sleep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_in_use_is_reported_with_the_connection_that_has_it() {
        let f = failure_of(
            OpenError::NameTaken {
                connection: "n60-a1d1-com".into(),
            },
            None,
        );

        assert_eq!(f.kind, "nameTaken");
        assert_eq!(f.blocked_by.as_deref(), Some("n60-a1d1-com"));
    }

    #[test]
    fn a_port_taken_by_one_of_our_connections_names_that_connection() {
        let f = failure_of(OpenError::Port(SerialError::InUse), Some("n100-com".into()));

        assert_eq!(f.kind, "portInUse");
        assert_eq!(f.blocked_by.as_deref(), Some("n100-com"));
    }

    #[test]
    fn a_port_taken_by_another_program_is_in_use_with_no_name() {
        let f = failure_of(OpenError::Port(SerialError::InUse), None);

        assert_eq!(f.kind, "portInUse");
        assert_eq!(f.blocked_by, None);
    }

    #[test]
    fn a_denied_port_is_not_reported_as_held_even_with_a_holder_known() {
        let f = failure_of(
            OpenError::Port(SerialError::PermissionDenied),
            Some("n100-com".into()),
        );

        assert_eq!(f.kind, "accessDenied");
        assert_eq!(f.blocked_by, None);
    }

    #[test]
    fn every_port_failure_has_its_own_stable_kind() {
        let kind = |e| failure_of(OpenError::Port(e), None).kind;

        assert_eq!(kind(SerialError::Gone), "portGone");
        assert_eq!(kind(SerialError::Unavailable), "portUnavailable");
        assert_eq!(
            kind(SerialError::InvalidSetting("x".into())),
            "invalidSetting"
        );
        assert_eq!(kind(SerialError::Other("x".into())), "error");
        assert_eq!(kind(SerialError::InUse), "portInUse");
    }

    #[test]
    fn a_record_failure_has_the_record_kind() {
        assert_eq!(
            failure_of(OpenError::Record("x".into()), None).kind,
            "recordFailed"
        );
    }

    #[test]
    fn a_record_failure_does_not_pass_on_the_internal_text() {
        let f = failure_of(
            OpenError::Record(r"C:\Users\someone\.serux\sessions: denied".into()),
            None,
        );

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
        let f = failure_of(
            OpenError::NameTaken {
                connection: "n60-a1d1-com".into(),
            },
            None,
        );

        let v = serde_json::to_value(&f).unwrap();

        assert_eq!(v["kind"], "nameTaken");
        assert_eq!(v["blockedBy"], "n60-a1d1-com");
    }

    use serux_transport::serial::{Newline, SendOptions};
    use serux_transport::{LinkState, RxChunk};
    use serux_types::secret::WriteBytes;
    use std::time::Duration;
    use tokio::sync::broadcast;

    /// Records each write on its own, so a test can tell one write from ten.
    struct Recording {
        writes: Mutex<Vec<Vec<u8>>>,
        tx: broadcast::Sender<RxChunk>,
    }

    impl Recording {
        fn new() -> Self {
            Self {
                writes: Mutex::new(Vec::new()),
                tx: broadcast::channel(4).0,
            }
        }
        fn writes(&self) -> Vec<Vec<u8>> {
            self.writes.lock().unwrap().clone()
        }
    }

    impl ByteLink for Recording {
        fn write(&self, b: WriteBytes) -> Result<(), LinkError> {
            self.writes.lock().unwrap().push(b.as_slice().to_vec());
            Ok(())
        }
        fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
            self.tx.subscribe()
        }
        fn state(&self) -> LinkState {
            LinkState::Open
        }
    }

    fn lines(n: usize) -> String {
        (1..=n).map(|i| format!("cmd{i}")).collect::<Vec<_>>().join(
            "
",
        )
    }

    fn options(newline: Newline, line_ms: u64) -> SendOptions {
        SendOptions {
            newline,
            local_echo: false,
            char_delay: Duration::ZERO,
            line_delay: Duration::from_millis(line_ms),
        }
    }

    #[test]
    fn ten_pasted_lines_go_out_one_per_write_with_the_line_delay_after_each() {
        let link = Recording::new();
        let mut slept = Vec::new();

        paste_to(&link, &options(Newline::Cr, 50), &lines(10), &mut |d| {
            slept.push(d)
        })
        .unwrap();

        let writes = link.writes();
        assert_eq!(
            writes.len(),
            10,
            "one write per line, not one for the paste"
        );
        assert_eq!(writes[0], b"cmd1\r");
        assert_eq!(writes[9], b"cmd10", "the last line has no ending to send");
        assert_eq!(slept, vec![Duration::from_millis(50); 9]);
    }

    #[test]
    fn without_a_delay_a_paste_is_a_single_write_with_the_chosen_ending() {
        let link = Recording::new();
        let mut slept = 0;

        paste_to(&link, &options(Newline::CrLf, 0), "a\nb\nc", &mut |_| {
            slept += 1
        })
        .unwrap();

        assert_eq!(link.writes(), vec![b"a\r\nb\r\nc".to_vec()]);
        assert_eq!(slept, 0);
    }

    #[test]
    fn a_paste_to_a_link_that_is_away_fails_and_sends_nothing() {
        let (gone, _keep) = (SwitchLink::new(), 0);

        let result = paste_to(&*gone, &options(Newline::Cr, 0), &lines(3), &mut |_| {});

        assert_eq!(result, Err(LinkError::Closed));
    }

    #[test]
    fn the_state_event_is_camel_case_and_carries_the_reason() {
        let id: ConnectionId = "com:n60-a1d1-com".parse().unwrap();
        let change = StatusChange {
            status: serux_types::status::ConnectionStatus::Reconnecting,
            reason: Some("the port was unplugged".into()),
        };

        let v = serde_json::to_value(StateEvent::of(&id, &change)).unwrap();

        assert_eq!(v["connectionId"], "com:n60-a1d1-com");
        assert_eq!(v["status"], "reconnecting");
        assert_eq!(v["reason"], "the port was unplugged");
    }
}
