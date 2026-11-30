//! One device workspace's session on disk (T35a, DESIGN.md 4.13, F-SER-10).
//!
//! A session starts when the first connection of a device opens and ends when
//! the last one closes. It owns the session directory: `meta.json`, one
//! `conn-<id>.jsonl` per connection and `events.jsonl`. This module is wiring
//! over `serux-store`; it holds no format knowledge of its own.
//!
//! Bytes reach the log through a `Recorder`, which never blocks the link: a
//! full queue drops bytes and a `log.gap` event says so (RL-05, AC-51).

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};

use serux_store::chat::{ChatTurn, ChatWriter};
use serux_store::events::{EventDraft, EventWriter};
use serux_store::frame_writer::FrameWriter;
use serux_store::meta::{
    write_meta, ConnectionConfig, ConnectionSnapshot, DeviceSnapshot, SessionMeta, SCHEMA_VERSION,
};
use serux_store::recorder::{Recorder, Submit};
use serux_store::session_dir::{self, SessionDir};
use serux_transport::ByteLink;
use serux_types::event::{connection_state_payload, Actor, EventType};
use serux_types::frame::{Direction, Stream};
use serux_types::ids::ConnectionId;
use serux_types::secret::WriteBytes;
use serux_types::status::ConnectionStatus;
use time::OffsetDateTime;

use crate::term_model::{self, TermModel, TermModels};

#[derive(Debug, PartialEq, Eq)]
pub enum SessionError {
    /// A connection with this name is already open. The connection id is made
    /// from the name, so two open connections cannot share one.
    ConnectionNameTaken {
        /// The name the user gave the connection already open, such as `n60-a1d1-com`.
        connection: String,
    },
    /// No connection with that id is open in this session.
    UnknownConnection(String),
    Store(String),
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionError::ConnectionNameTaken { connection } => {
                write!(f, "a connection named {connection} is already open")
            }
            SessionError::UnknownConnection(id) => write!(f, "connection {id} is not open"),
            SessionError::Store(why) => write!(f, "cannot record the session: {why}"),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<serux_store::StoreError> for SessionError {
    fn from(e: serux_store::StoreError) -> Self {
        SessionError::Store(e.to_string())
    }
}

/// What a connection looks like in `meta.json` and in the UI list.
pub struct NewConnection {
    pub id: ConnectionId,
    pub display_name: String,
    pub config: ConnectionConfig,
}

struct Open {
    snapshot: ConnectionSnapshot,
    recorder: Arc<Recorder>,
    frames: FrameWriter,
}

/// One device's session while at least one of its connections is open.
struct DeviceSession {
    dir: SessionDir,
    meta: SessionMeta,
    events: EventWriter<std::fs::File>,
    /// Opened on the first model turn; `chat.jsonl` is created then (T55).
    chat: Option<ChatWriter>,
    open: HashMap<String, Open>,
}

/// All device sessions of the running app, keyed by device id.
pub struct DeviceSessions {
    home: PathBuf,
    inner: Mutex<HashMap<String, DeviceSession>>,
    /// The line log and screen of each open connection (T62).
    models: TermModels,
    /// The actions of the running turn, seen from their audit events (T142).
    ledger: crate::action_ledger::ActionLedger,
    /// Told about action events, for checkpoints (T146).
    observer: Mutex<Option<Arc<dyn crate::checkpoint_state::ActionObserver>>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// No open connection of any device has this id.
fn name_free(
    sessions: &HashMap<String, DeviceSession>,
    id: &ConnectionId,
) -> Result<(), SessionError> {
    match sessions.values().find_map(|s| s.open.get(&id.to_string())) {
        Some(open) => Err(SessionError::ConnectionNameTaken {
            connection: open.snapshot.display_name.clone(),
        }),
        None => Ok(()),
    }
}

fn draft(
    ts: OffsetDateTime,
    event_type: EventType,
    connection: Option<ConnectionId>,
    payload: serde_json::Value,
) -> EventDraft {
    EventDraft {
        ts,
        event_type,
        actor: Actor::System,
        connection_id: connection,
        action_id: None,
        payload,
    }
}

impl DeviceSessions {
    /// `home` is `<SERUX_HOME>`. Nothing is created on disk until a connection opens.
    pub fn new(home: PathBuf) -> Self {
        Self {
            home,
            inner: Mutex::new(HashMap::new()),
            models: TermModels::default(),
            ledger: crate::action_ledger::ActionLedger::default(),
            observer: Mutex::new(None),
        }
    }

    /// Who hears the action events (T146). Set once at start-up.
    pub fn set_action_observer(&self, observer: Arc<dyn crate::checkpoint_state::ActionObserver>) {
        *lock(&self.observer) = Some(observer);
    }

    pub(crate) fn action_observer(
        &self,
    ) -> Option<Arc<dyn crate::checkpoint_state::ActionObserver>> {
        lock(&self.observer).clone()
    }

    /// The actions of the running turn, for Stop (T142).
    pub fn actions(&self) -> &crate::action_ledger::ActionLedger {
        &self.ledger
    }

    /// What each open connection shows, read per device (T62).
    pub fn models(&self) -> &TermModels {
        &self.models
    }

    /// Start the model of an open connection: it subscribes to `link` on its
    /// own and ends with the link or when `stop` is set. The model is dropped
    /// from `models()` when the connection closes.
    pub fn start_term_model(
        &self,
        device: &str,
        connection: &ConnectionId,
        link: Arc<dyn ByteLink>,
        stop: Arc<AtomicBool>,
    ) -> Result<Arc<TermModel>, SessionError> {
        let id = connection.to_string();
        let is_open = lock(&self.inner)
            .get(device)
            .is_some_and(|s| s.open.contains_key(&id));
        if !is_open {
            return Err(SessionError::UnknownConnection(id));
        }
        let model = TermModel::new(device, &id);
        self.models.insert(Arc::clone(&model));
        tauri::async_runtime::spawn(term_model::run(link, Arc::clone(&model), stop));
        Ok(model)
    }

    /// True when no device has an open session.
    pub fn is_idle(&self) -> bool {
        lock(&self.inner).is_empty()
    }

    /// The directories of every open session, so the clean-up leaves them alone.
    pub fn dirs_in_use(&self) -> Vec<PathBuf> {
        lock(&self.inner)
            .values()
            .map(|s| s.dir.path.clone())
            .collect()
    }

    /// The directory of a device's open session.
    pub fn dir_of(&self, device: &str) -> Option<PathBuf> {
        lock(&self.inner).get(device).map(|s| s.dir.path.clone())
    }

    /// Whether a connection with this id could be opened now: no open connection
    /// of any device has it (F-SER-10). Asked before the port is touched, so a
    /// refusal never costs an open and a close of real hardware. `open` checks
    /// again under the same lock, which closes the gap between this question
    /// and the answer.
    pub fn check_name_free(&self, id: &ConnectionId) -> Result<(), SessionError> {
        name_free(&lock(&self.inner), id)
    }

    /// Open a connection of `device`. The first one of a device creates the
    /// session directory; later ones join it. Returns the directory.
    pub fn open(
        &self,
        device: &DeviceSnapshot,
        connection: NewConnection,
        now: OffsetDateTime,
    ) -> Result<PathBuf, SessionError> {
        let mut map = lock(&self.inner);
        name_free(&map, &connection.id)?;
        if let Some(session) = map.get_mut(device.id.as_str()) {
            return session.add(connection, now);
        }
        let mut session = DeviceSession::create(&self.home, device, now)?;
        let dir = session.add(connection, now)?;
        map.insert(device.id.as_str().to_owned(), session);
        Ok(dir)
    }

    fn is_open(&self, device: &str, connection: &ConnectionId) -> bool {
        lock(&self.inner)
            .get(device)
            .is_some_and(|s| s.open.contains_key(&connection.to_string()))
    }

    /// Close one connection. The session ends with its last connection.
    pub fn close(
        &self,
        device: &str,
        connection: &ConnectionId,
        now: OffsetDateTime,
    ) -> Result<(), SessionError> {
        // The tab bound to the connection ends while its session is still open,
        // so the stop it writes lands in the log. Never under the `inner` lock:
        // the stop path appends audit events and would deadlock on it.
        if self.is_open(device, connection) {
            if let Some(observer) = self.action_observer() {
                observer.connection_closed(&connection.to_string());
            }
        }
        self.models.remove(&connection.to_string());
        let mut map = lock(&self.inner);
        let session = map
            .get_mut(device)
            .ok_or_else(|| SessionError::UnknownConnection(connection.to_string()))?;
        if session.remove(connection, now)? {
            map.remove(device);
            // ADR-0062 B17: the owners of its actions go with the session.
            // Under the map (the ledger's lock is a leaf), so a new session
            // of the device cannot propose an action in between.
            self.ledger.session_ended(device);
        }
        Ok(())
    }

    /// Close every open connection of every device, so each session ends with a
    /// `session.ended` event. Called when the app quits: without it the next start
    /// reports a normal quit as an interrupted run. A connection that cannot be
    /// closed is skipped and counted, so one bad file does not leave the others open.
    pub fn close_all(&self, now: OffsetDateTime) -> usize {
        let open: Vec<(String, ConnectionId)> = lock(&self.inner)
            .iter()
            .flat_map(|(device, s)| {
                s.open
                    .values()
                    .map(|o| (device.clone(), o.snapshot.id.clone()))
            })
            .collect();
        open.iter()
            .filter(|(device, id)| self.close(device, id, now).is_err())
            .count()
    }

    /// Record a connection state change (F-DEV-03).
    pub fn state_changed(
        &self,
        device: &str,
        connection: &ConnectionId,
        status: ConnectionStatus,
        reason: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<(), SessionError> {
        let written = {
            let mut map = lock(&self.inner);
            let session = map
                .get_mut(device)
                .ok_or_else(|| SessionError::UnknownConnection(connection.to_string()))?;
            session.state(connection, status, reason, now)
        };
        if let Some(observer) = self.action_observer() {
            observer.connection_state(device);
        }
        written
    }

    /// Queue bytes for the log. Never blocks on the disk and never fails; a
    /// connection that is not open is ignored (RL-05).
    pub fn record(
        &self,
        device: &str,
        connection: &ConnectionId,
        dir: Direction,
        ts: OffsetDateTime,
        bytes: &WriteBytes,
    ) {
        let recorder = lock(&self.inner)
            .get(device)
            .and_then(|s| s.open.get(&connection.to_string()))
            .map(|o| Arc::clone(&o.recorder));
        if let Some(recorder) = recorder {
            recorder.submit(dir, ts, bytes);
        }
    }

    /// Queue a chunk of exec output for the connection's log (T128). Unlike
    /// terminal bytes it must not be lost to a burst: when the queue is full the
    /// queue is written out and the chunk is tried once more.
    pub fn record_exec(
        &self,
        device: &str,
        connection: &ConnectionId,
        action: &str,
        stream: Stream,
        ts: OffsetDateTime,
        bytes: &[u8],
    ) {
        let recorder = lock(&self.inner)
            .get(device)
            .and_then(|s| s.open.get(&connection.to_string()))
            .map(|o| Arc::clone(&o.recorder));
        let Some(recorder) = recorder else { return };
        if recorder.submit_exec(action, stream, ts, bytes) == Submit::Dropped {
            // A failed flush leaves the queue as it was; the retry then drops and
            // counts the chunk in a `log.gap` event, as for any other bytes.
            let _ = self.flush(device, ts);
            recorder.submit_exec(action, stream, ts, bytes);
        }
    }

    /// Append one audit event to the device's open session (T54: redaction
    /// change events). Fails when the device has no open session.
    pub fn append_event(
        &self,
        device: &str,
        entry: crate::audit_queue::AuditEntry,
    ) -> Result<(), crate::audit_queue::AuditError> {
        use crate::audit_queue::AuditError;
        let mut map = lock(&self.inner);
        let session = map.get_mut(device).ok_or(AuditError::NoSession)?;
        let mut payload = entry.payload;
        // An action event names its action in the payload; the log keeps it as a
        // field of its own so the events of one action can be found (T126).
        let action_id = take_string(&mut payload, "action_id");
        let connection_id =
            take_string(&mut payload, "connection").and_then(|c| c.parse::<ConnectionId>().ok());
        session
            .events
            .append(EventDraft {
                ts: entry.ts,
                event_type: entry.event_type,
                actor: entry.actor,
                connection_id,
                action_id,
                payload,
            })
            .map(|_| ())
            .map_err(|_| AuditError::Failed)
    }

    /// Append one `out` or `in` line to the device's `chat.jsonl` (T55). The
    /// writer refuses a line that holds one of `secrets` (RL-03).
    pub fn append_chat(
        &self,
        device: &str,
        turn: &ChatTurn<'_>,
        record: &crate::chat_log::ChatRecord<'_>,
        secrets: &[&str],
    ) -> Result<(), crate::chat_log::ChatWriteError> {
        use crate::chat_log::{ChatRecord, ChatWriteError};
        let mut map = lock(&self.inner);
        let session = map.get_mut(device).ok_or(ChatWriteError::NoSession)?;
        if session.chat.is_none() {
            let path = session.dir.path.join(session_dir::CHAT_FILE);
            session.chat = Some(ChatWriter::open(&path).map_err(|_| ChatWriteError::Failed)?);
        }
        let writer = session.chat.as_mut().ok_or(ChatWriteError::Failed)?;
        let done = match record {
            ChatRecord::Out {
                prompt_version,
                body,
            } => writer.append_out(turn, prompt_version, body, secrets),
            ChatRecord::In { body, usage } => writer.append_in(turn, body, *usage, secrets),
            ChatRecord::Tool { body } => writer.append_tool(turn, body, secrets),
            ChatRecord::Note { body } => writer.append_note(turn, body, secrets),
        };
        done.map(|_| ()).map_err(|e| match e {
            serux_store::StoreError::ChatLineHoldsCredential => ChatWriteError::Credential,
            _ => ChatWriteError::Failed,
        })
    }

    /// Write everything queued for a device to disk.
    pub fn flush(&self, device: &str, now: OffsetDateTime) -> Result<(), SessionError> {
        match lock(&self.inner).get_mut(device) {
            Some(session) => session.flush(now),
            None => Ok(()),
        }
    }
}

/// Remove `key` from a JSON object and return it when it was a string.
fn take_string(payload: &mut serde_json::Value, key: &str) -> Option<String> {
    let removed = payload.as_object_mut()?.remove(key)?;
    removed.as_str().map(str::to_owned)
}

impl DeviceSession {
    fn create(
        home: &Path,
        device: &DeviceSnapshot,
        now: OffsetDateTime,
    ) -> Result<Self, SessionError> {
        let dir = session_dir::create(home, &device.id, now)?;
        let meta = SessionMeta {
            schema_version: SCHEMA_VERSION,
            serux_version: env!("CARGO_PKG_VERSION").to_owned(),
            session_id: dir.name.id().clone(),
            started_at: now,
            device: device.clone(),
            connections: Vec::new(),
        };
        write_meta(&dir.path, &meta)?;
        let mut events = EventWriter::open(
            &dir.path.join(serux_store::recover::EVENTS_FILE),
            dir.name.id().clone(),
        )?;
        events.append(draft(
            now,
            EventType::SessionStarted,
            None,
            serde_json::json!({ "device_id": device.id.as_str() }),
        ))?;
        Ok(Self {
            dir,
            meta,
            events,
            chat: None,
            open: HashMap::new(),
        })
    }

    fn add(&mut self, c: NewConnection, now: OffsetDateTime) -> Result<PathBuf, SessionError> {
        let frames =
            FrameWriter::open(&self.dir.path.join(session_dir::conn_log_file_name(&c.id)))?;
        let snapshot = ConnectionSnapshot {
            id: c.id.clone(),
            display_name: c.display_name,
            config: c.config,
            credential_ref: None,
        };
        self.meta.connections.push(snapshot.clone());
        write_meta(&self.dir.path, &self.meta)?;
        self.open.insert(
            c.id.to_string(),
            Open {
                snapshot,
                recorder: Arc::new(Recorder::new(c.id.clone())),
                frames,
            },
        );
        self.state(&c.id, ConnectionStatus::Connected, None, now)?;
        Ok(self.dir.path.clone())
    }

    fn state(
        &mut self,
        connection: &ConnectionId,
        status: ConnectionStatus,
        reason: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<(), SessionError> {
        self.events.append(draft(
            now,
            EventType::ConnectionState,
            Some(connection.clone()),
            connection_state_payload(status, reason),
        ))?;
        Ok(())
    }

    fn flush(&mut self, now: OffsetDateTime) -> Result<(), SessionError> {
        for open in self.open.values_mut() {
            open.recorder
                .drain(&mut open.frames, &mut self.events, now)?;
        }
        Ok(())
    }

    /// Close one connection. Returns true when it was the last one and the
    /// session has ended.
    fn remove(
        &mut self,
        connection: &ConnectionId,
        now: OffsetDateTime,
    ) -> Result<bool, SessionError> {
        let key = connection.to_string();
        if !self.open.contains_key(&key) {
            return Err(SessionError::UnknownConnection(key));
        }
        // What was queued is written before the connection goes away.
        self.flush(now)?;
        self.state(connection, ConnectionStatus::Disconnected, None, now)?;
        self.open.remove(&key);
        if !self.open.is_empty() {
            return Ok(false);
        }
        self.events.append(draft(
            now,
            EventType::SessionEnded,
            None,
            serde_json::json!({ "reason": "closed" }),
        ))?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_store::recover::EVENTS_FILE;
    use serux_types::event::AuditEvent;
    use serux_types::ids::DeviceId;
    use time::macros::datetime;

    /// A throwaway data directory under the OS temp dir, removed on drop.
    struct Home(PathBuf);

    impl Home {
        fn new(tag: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("serux-dsess-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Home(path)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn at(second: i64) -> OffsetDateTime {
        datetime!(2026-11-19 10:00:00 UTC) + time::Duration::seconds(second)
    }

    fn device() -> DeviceSnapshot {
        DeviceSnapshot {
            id: DeviceId::new("thor-a").unwrap(),
            name: "Thor A".into(),
            model_no: Some("T80".into()),
            software_version: None,
            tags: vec![],
        }
    }

    fn serial(port: &str) -> NewConnection {
        NewConnection {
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
        }
    }

    fn ssh(host: &str) -> NewConnection {
        NewConnection {
            id: format!("ssh:{}", host.replace('.', "-")).parse().unwrap(),
            display_name: host.into(),
            config: ConnectionConfig::Ssh {
                host: host.into(),
                port: 22,
                user: "root".into(),
                auth: "password".into(),
            },
        }
    }

    fn events(dir: &Path) -> Vec<AuditEvent> {
        std::fs::read_to_string(dir.join(EVENTS_FILE))
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn kinds(dir: &Path) -> Vec<EventType> {
        events(dir).iter().map(|e| e.event_type).collect()
    }

    /// Prove-It: quitting the app with a serial or SSH tab open left the session
    /// without `session.ended`, so the next start said "last run did not close
    /// properly" after a normal quit.
    #[test]
    fn closing_all_ends_every_open_session_so_the_next_start_finds_none_interrupted() {
        let home = Home::new("close-all");
        let sessions = DeviceSessions::new(home.0.clone());
        let dir = sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        sessions.open(&device(), ssh("10.0.0.5"), at(1)).unwrap();

        let failed = sessions.close_all(at(5));

        assert_eq!(failed, 0);
        assert!(sessions.is_idle());
        assert_eq!(kinds(&dir).last(), Some(&EventType::SessionEnded));
        let report = serux_store::recover::recover_all(&home.0, at(10)).unwrap();
        assert!(report.newly_interrupted.is_empty());
    }

    #[test]
    fn closing_all_with_nothing_open_does_nothing() {
        let home = Home::new("close-all-idle");
        let sessions = DeviceSessions::new(home.0.clone());

        assert_eq!(sessions.close_all(at(1)), 0);
        assert!(!home.0.join("sessions").exists());
    }

    #[test]
    fn nothing_is_created_until_a_connection_opens() {
        let home = Home::new("lazy");

        let sessions = DeviceSessions::new(home.0.clone());

        assert!(sessions.is_idle());
        assert!(!home.0.join("sessions").exists());
    }

    #[test]
    fn a_started_model_is_read_per_device_and_goes_with_its_connection() {
        use serux_transport::mem_link::ConsoleMode;
        let home = Home::new("term-model");
        let sessions = DeviceSessions::new(home.0.clone());
        sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        let id: ConnectionId = "com:com5".parse().unwrap();
        let link = serux_transport::MemLink::new(ConsoleMode::Silent);
        let stop = Arc::new(AtomicBool::new(false));

        sessions
            .start_term_model("thor-a", &id, link.clone(), stop.clone())
            .unwrap();

        assert_eq!(sessions.models().list("thor-a").len(), 1);
        assert!(sessions.models().list("other").is_empty());
        assert!(sessions.models().screen("other", "com:com5").is_err());
        sessions.close("thor-a", &id, at(5)).unwrap();
        assert!(sessions.models().list("thor-a").is_empty());
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    #[test]
    fn a_model_is_not_started_for_a_connection_that_is_not_open() {
        use serux_transport::mem_link::ConsoleMode;
        let home = Home::new("term-model-closed");
        let sessions = DeviceSessions::new(home.0.clone());
        sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        let other: ConnectionId = "com:com9".parse().unwrap();
        let link = serux_transport::MemLink::new(ConsoleMode::Silent);

        let wrong_connection =
            sessions.start_term_model("thor-a", &other, link.clone(), Arc::default());
        let wrong_device =
            sessions.start_term_model("other", &"com:com5".parse().unwrap(), link, Arc::default());

        assert!(wrong_connection.is_err() && wrong_device.is_err());
        assert!(sessions.models().list("thor-a").is_empty());
    }

    #[test]
    fn the_first_connection_creates_the_directory_and_writes_meta_and_started() {
        let home = Home::new("first");
        let sessions = DeviceSessions::new(home.0.clone());

        let dir = sessions.open(&device(), serial("COM5"), at(0)).unwrap();

        let meta = serux_store::meta::read_meta(&dir).unwrap();
        assert_eq!(meta.device.id.as_str(), "thor-a");
        assert_eq!(meta.connections.len(), 1);
        assert_eq!(meta.connections[0].display_name, "COM5");
        assert_eq!(
            kinds(&dir),
            [EventType::SessionStarted, EventType::ConnectionState]
        );
        assert_eq!(events(&dir)[1].payload["state"], "connected");
    }

    #[test]
    fn an_appended_event_lands_in_the_open_session_and_fails_without_one() {
        use crate::audit_queue::{AuditEntry, AuditError};
        use serux_types::event::Actor;
        let home = Home::new("append");
        let sessions = DeviceSessions::new(home.0.clone());
        let entry = || AuditEntry {
            ts: at(1),
            event_type: EventType::RedactionChanged,
            actor: Actor::User,
            payload: serde_json::json!({"endpoint_id": "c1", "allowed": true}),
        };
        assert_eq!(
            sessions.append_event("thor-a", entry()),
            Err(AuditError::NoSession)
        );

        let dir = sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        sessions.append_event("thor-a", entry()).unwrap();

        let last = events(&dir).pop().unwrap();
        assert_eq!(last.event_type, EventType::RedactionChanged);
        assert_eq!(last.actor, Actor::User);
    }

    #[test]
    fn a_second_connection_of_the_device_joins_the_same_session() {
        let home = Home::new("join");
        let sessions = DeviceSessions::new(home.0.clone());
        let first = sessions.open(&device(), serial("COM5"), at(0)).unwrap();

        let second = sessions.open(&device(), ssh("10.0.0.5"), at(1)).unwrap();

        assert_eq!(first, second, "one device workspace is one session");
        let meta = serux_store::meta::read_meta(&second).unwrap();
        assert_eq!(meta.connections.len(), 2);
        assert_eq!(
            std::fs::read_dir(home.0.join("sessions")).unwrap().count(),
            1
        );
        let started = kinds(&second)
            .iter()
            .filter(|k| **k == EventType::SessionStarted)
            .count();
        assert_eq!(started, 1);
    }

    #[test]
    fn a_device_can_have_several_serial_connections_with_different_names() {
        let home = Home::new("many-serial");
        let sessions = DeviceSessions::new(home.0.clone());
        sessions.open(&device(), serial("COM5"), at(0)).unwrap();

        sessions.open(&device(), serial("COM6"), at(1)).unwrap();

        let dir = sessions.dir_of("thor-a").unwrap();
        assert_eq!(
            serux_store::meta::read_meta(&dir)
                .unwrap()
                .connections
                .len(),
            2
        );
        assert!(dir.join("conn-com-com6.jsonl").exists());
    }

    #[test]
    fn a_connection_name_already_open_is_refused_and_leaves_no_trace() {
        let home = Home::new("name-taken");
        let sessions = DeviceSessions::new(home.0.clone());
        sessions.open(&device(), serial("COM5"), at(0)).unwrap();

        let refused = sessions.open(&device(), serial("COM5"), at(1));

        assert_eq!(
            refused.unwrap_err(),
            SessionError::ConnectionNameTaken {
                connection: "COM5".into()
            }
        );
        let dir = sessions.dir_of("thor-a").unwrap();
        assert_eq!(
            serux_store::meta::read_meta(&dir)
                .unwrap()
                .connections
                .len(),
            1
        );
    }

    #[test]
    fn a_connection_name_is_unique_across_devices_too() {
        let home = Home::new("name-taken-other");
        let sessions = DeviceSessions::new(home.0.clone());
        let mut other = device();
        other.id = DeviceId::new("thor-b").unwrap();
        sessions.open(&device(), serial("COM5"), at(0)).unwrap();

        let refused = sessions.open(&other, serial("COM5"), at(1));

        assert_eq!(
            refused.unwrap_err(),
            SessionError::ConnectionNameTaken {
                connection: "COM5".into()
            }
        );
        // The refusal created no session directory for the second device.
        assert!(sessions.dir_of("thor-b").is_none());
    }

    #[test]
    fn the_folders_in_use_are_those_of_the_open_sessions_and_nothing_else() {
        let home = Home::new("in-use");
        let sessions = DeviceSessions::new(home.0.clone());
        assert!(sessions.dirs_in_use().is_empty());

        sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        let dir = sessions.dir_of("thor-a").unwrap();

        assert_eq!(sessions.dirs_in_use(), vec![dir]);
    }

    #[test]
    fn a_serial_port_can_be_opened_again_after_the_first_is_closed() {
        let home = Home::new("reopen");
        let sessions = DeviceSessions::new(home.0.clone());
        sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        sessions.open(&device(), ssh("10.0.0.5"), at(1)).unwrap();
        sessions.close("thor-a", &serial("COM5").id, at(2)).unwrap();

        assert!(sessions.open(&device(), serial("COM6"), at(3)).is_ok());
    }

    #[test]
    fn the_session_ends_only_when_the_last_connection_closes() {
        let home = Home::new("end");
        let sessions = DeviceSessions::new(home.0.clone());
        let dir = sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        sessions.open(&device(), ssh("10.0.0.5"), at(1)).unwrap();

        sessions.close("thor-a", &serial("COM5").id, at(2)).unwrap();
        assert!(
            !kinds(&dir).contains(&EventType::SessionEnded),
            "one connection is still open"
        );
        assert!(!sessions.is_idle());

        sessions
            .close("thor-a", &ssh("10.0.0.5").id, at(3))
            .unwrap();
        let all = events(&dir);
        let last = all.last().unwrap();
        assert_eq!(last.event_type, EventType::SessionEnded);
        assert_eq!(last.payload["reason"], "closed");
        assert!(sessions.is_idle());
    }

    // ADR-0062 B17: who proposed an action is kept while the app runs; the end
    // of the device's session (not of one connection) lets it go.
    #[test]
    fn the_end_of_a_session_forgets_who_proposed_its_actions() {
        let home = Home::new("owners");
        let sessions = DeviceSessions::new(home.0.clone());
        sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        sessions.open(&device(), ssh("10.0.0.5"), at(1)).unwrap();
        let proposed = serde_json::json!({
            "action_id": "act-1",
            "connection": "com:com5",
            "conversation_id": "c1",
        });
        let ledger = sessions.actions();
        ledger.observe_entry("thor-a", EventType::ActionProposed, &proposed);

        sessions.close("thor-a", &serial("COM5").id, at(2)).unwrap();
        assert!(
            ledger.proposed_by("act-1", "c1"),
            "the session is still open"
        );
        sessions
            .close("thor-a", &ssh("10.0.0.5").id, at(3))
            .unwrap();
        assert!(!ledger.proposed_by("act-1", "c1"));
    }

    #[test]
    fn closing_an_unknown_connection_is_an_error_and_writes_nothing() {
        let home = Home::new("unknown");
        let sessions = DeviceSessions::new(home.0.clone());
        let dir = sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        let before = events(&dir).len();

        let result = sessions.close("thor-a", &ssh("10.0.0.9").id, at(1));

        assert!(matches!(result, Err(SessionError::UnknownConnection(_))));
        assert_eq!(events(&dir).len(), before);
    }

    #[test]
    fn a_closed_device_can_start_a_new_session() {
        let home = Home::new("again");
        let sessions = DeviceSessions::new(home.0.clone());
        let first = sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        sessions.close("thor-a", &serial("COM5").id, at(1)).unwrap();

        let second = sessions.open(&device(), serial("COM5"), at(2)).unwrap();

        assert_ne!(first, second, "an ended session is never reopened");
    }

    #[test]
    fn the_event_chain_stays_valid_across_a_whole_session() {
        let home = Home::new("chain");
        let sessions = DeviceSessions::new(home.0.clone());
        let dir = sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        sessions
            .state_changed(
                "thor-a",
                &serial("COM5").id,
                ConnectionStatus::Reconnecting,
                None,
                at(1),
            )
            .unwrap();
        sessions.close("thor-a", &serial("COM5").id, at(2)).unwrap();

        let text = std::fs::read_to_string(dir.join(EVENTS_FILE)).unwrap();

        assert_eq!(serux_store::hash_chain::verify(&text), Ok(()));
        // Closing a connection records its disconnect before the session ends.
        assert_eq!(
            kinds(&dir),
            [
                EventType::SessionStarted,
                EventType::ConnectionState, // connected
                EventType::ConnectionState, // reconnecting
                EventType::ConnectionState, // disconnected, on close
                EventType::SessionEnded,
            ]
        );
    }

    #[test]
    fn a_state_change_is_recorded_with_its_reason() {
        let home = Home::new("state");
        let sessions = DeviceSessions::new(home.0.clone());
        let dir = sessions.open(&device(), ssh("10.0.0.5"), at(0)).unwrap();

        sessions
            .state_changed(
                "thor-a",
                &ssh("10.0.0.5").id,
                ConnectionStatus::Disconnected,
                Some("the connection was closed"),
                at(1),
            )
            .unwrap();

        let last = events(&dir).pop().unwrap();
        assert_eq!(last.event_type, EventType::ConnectionState);
        assert_eq!(last.payload["state"], "disconnected");
        assert_eq!(last.payload["reason"], "the connection was closed");
        assert_eq!(last.connection_id.unwrap().to_string(), "ssh:10-0-0-5");
        assert_eq!(last.actor, Actor::System);
    }

    #[test]
    fn a_name_can_be_checked_without_registering_anything() {
        let home = Home::new("check");
        let sessions = DeviceSessions::new(home.0.clone());
        let id = serial("COM5").id;

        // Nothing is open: the check passes and creates no directory.
        assert_eq!(sessions.check_name_free(&id), Ok(()));
        assert!(!home.0.join("sessions").exists());

        sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        assert_eq!(
            sessions.check_name_free(&id),
            Err(SessionError::ConnectionNameTaken {
                connection: "COM5".into()
            })
        );
        assert_eq!(sessions.check_name_free(&serial("COM6").id), Ok(()));
    }

    #[test]
    fn bytes_reach_the_connection_log_once_flushed() {
        let home = Home::new("bytes");
        let sessions = DeviceSessions::new(home.0.clone());
        let dir = sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        let id = serial("COM5").id;

        sessions.record(
            "thor-a",
            &id,
            Direction::Rx,
            at(1),
            &WriteBytes::Plain(b"login: ".to_vec()),
        );
        sessions.record(
            "thor-a",
            &id,
            Direction::Tx,
            at(2),
            &WriteBytes::Plain(b"root\n".to_vec()),
        );
        sessions.flush("thor-a", at(3)).unwrap();

        let log = std::fs::read_to_string(dir.join("conn-com-com5.jsonl")).unwrap();
        assert_eq!(log.lines().count(), 2);
        assert!(log.contains("\"rx\"") && log.contains("\"tx\""));
    }

    #[test]
    fn a_credential_never_reaches_any_file_of_the_session() {
        const CANARY: &str = "CANARY-ssh-passw0rd-4f81";
        let home = Home::new("canary");
        let sessions = DeviceSessions::new(home.0.clone());
        let dir = sessions.open(&device(), ssh("10.0.0.5"), at(0)).unwrap();
        let id = ssh("10.0.0.5").id;

        sessions.record(
            "thor-a",
            &id,
            Direction::Rx,
            at(1),
            &WriteBytes::Plain(b"Password: ".to_vec()),
        );
        sessions.record(
            "thor-a",
            &id,
            Direction::Tx,
            at(2),
            &WriteBytes::secret(CANARY.as_bytes().to_vec()),
        );
        sessions.flush("thor-a", at(3)).unwrap();
        sessions.close("thor-a", &id, at(4)).unwrap();

        let hex: String = CANARY.bytes().map(|b| format!("{b:02x}")).collect();
        let mut searched = 0;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
            searched += 1;
            assert!(!text.contains(CANARY), "plain text in a session file");
            assert!(!text.contains(&hex), "hex in a session file");
        }
        assert_eq!(searched, 3, "meta, events and one connection log");
    }

    #[test]
    fn exec_output_lands_in_the_connection_log_and_can_be_read_back() {
        let home = Home::new("exec-output");
        let sessions = DeviceSessions::new(home.0.clone());
        let dir = sessions.open(&device(), ssh("10.0.0.5"), at(0)).unwrap();
        let id = ssh("10.0.0.5").id;

        sessions.record_exec("thor-a", &id, "act-1", Stream::Stdout, at(1), b"hello ");
        sessions.record_exec("thor-a", &id, "act-1", Stream::Stderr, at(2), b"world");
        sessions.flush("thor-a", at(3)).unwrap();

        let log = std::fs::read(dir.join("conn-ssh-10-0-0-5.jsonl")).unwrap();
        let got = serux_store::action_output::read_action_output(log.as_slice(), "act-1", 0, 100)
            .unwrap();
        assert_eq!(got.bytes, b"hello world");
    }

    #[test]
    fn a_full_queue_is_written_out_so_exec_output_is_not_lost_in_a_burst() {
        let home = Home::new("exec-burst");
        let sessions = DeviceSessions::new(home.0.clone());
        let dir = sessions.open(&device(), ssh("10.0.0.5"), at(0)).unwrap();
        let id = ssh("10.0.0.5").id;
        let chunk = vec![b'x'; 1024 * 1024];

        for _ in 0..20 {
            sessions.record_exec("thor-a", &id, "act-1", Stream::Stdout, at(1), &chunk);
        }
        sessions.flush("thor-a", at(2)).unwrap();

        let log = std::fs::read(dir.join("conn-ssh-10-0-0-5.jsonl")).unwrap();
        let got =
            serux_store::action_output::read_action_output(log.as_slice(), "act-1", 0, 1).unwrap();
        assert_eq!(got.total_bytes, 20 * 1024 * 1024);
    }

    /// Remembers what it was told, in order, as `before:` and `after:` entries.
    #[derive(Default)]
    struct Heard(Mutex<Vec<String>>);

    impl crate::checkpoint_state::ActionObserver for Heard {
        fn before(&self, t: EventType, _: &serde_json::Value) {
            self.0.lock().unwrap().push(format!("before:{t:?}"));
        }
        fn after(&self, t: EventType, _: &serde_json::Value) {
            self.0.lock().unwrap().push(format!("after:{t:?}"));
        }
    }

    fn entry(t: EventType) -> crate::audit_queue::AuditEntry {
        crate::audit_queue::AuditEntry {
            ts: at(1),
            event_type: t,
            actor: serux_types::event::Actor::System,
            payload: serde_json::json!({"action_id": "act-1"}),
        }
    }

    #[test]
    fn checkpoint_the_observer_hears_an_action_event_before_and_after_it_is_written() {
        use crate::audit_queue::AuditSink;
        let home = Home::new("observer");
        let sessions = DeviceSessions::new(home.0.clone());
        let seen = Arc::new(Heard::default());
        sessions.set_action_observer(seen.clone());
        sessions.open(&device(), ssh("10.0.0.5"), at(0)).unwrap();

        sessions
            .append("thor-a", entry(EventType::ActionDecided))
            .unwrap();
        // No open session for this device: the event is not written, so no "after".
        assert!(sessions
            .append("nobody", entry(EventType::ActionStarted))
            .is_err());

        assert_eq!(
            *seen.0.lock().unwrap(),
            [
                "before:ActionDecided",
                "after:ActionDecided",
                "before:ActionStarted"
            ]
        );
    }

    #[test]
    fn an_action_event_keeps_its_action_id_as_a_field_of_the_log() {
        use crate::audit_queue::AuditEntry;
        let home = Home::new("action-field");
        let sessions = DeviceSessions::new(home.0.clone());
        let dir = sessions.open(&device(), ssh("10.0.0.5"), at(0)).unwrap();

        sessions
            .append_event(
                "thor-a",
                AuditEntry {
                    ts: at(1),
                    event_type: EventType::ActionStarted,
                    actor: serux_types::event::Actor::System,
                    payload: serde_json::json!({"action_id": "act-1", "connection": "ssh:10.0.0.5", "sent": "ls"}),
                },
            )
            .unwrap();

        let events = std::fs::read_to_string(dir.join("events.jsonl")).unwrap();
        let line = events
            .lines()
            .find(|l| l.contains("action.started"))
            .unwrap();
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        assert_eq!(v["action_id"], "act-1");
        assert!(v["payload"].get("action_id").is_none());
        assert_eq!(v["payload"]["sent"], "ls");
    }

    #[test]
    fn recording_for_an_unknown_connection_is_ignored_and_does_not_panic() {
        let home = Home::new("ignored");
        let sessions = DeviceSessions::new(home.0.clone());

        sessions.record(
            "thor-a",
            &serial("COM5").id,
            Direction::Rx,
            at(0),
            &WriteBytes::Plain(b"x".to_vec()),
        );

        assert!(sessions.is_idle());
    }

    #[test]
    fn closing_a_connection_flushes_what_was_queued() {
        let home = Home::new("flush-on-close");
        let sessions = DeviceSessions::new(home.0.clone());
        let dir = sessions.open(&device(), serial("COM5"), at(0)).unwrap();
        let id = serial("COM5").id;
        sessions.record(
            "thor-a",
            &id,
            Direction::Rx,
            at(1),
            &WriteBytes::Plain(b"last words".to_vec()),
        );

        sessions.close("thor-a", &id, at(2)).unwrap();

        let log = std::fs::read_to_string(dir.join("conn-com-com5.jsonl")).unwrap();
        assert!(log.contains("last words"));
    }
}
