//! Canary test for AC-50 (RL-03), storage and export side (T43).
//!
//! A login runs with a canary password through the writers, and then everything
//! that can leave the session is produced: the session directory, the copy of it,
//! the text log, and what the record search and the window return. None of them
//! may hold the canary, in plain text, base64 or hex. A marker that is not a
//! credential goes through the same paths and must be found in them, so a zero
//! count cannot come from a flow that produced nothing.

use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use serux_store::events::{EventDraft, EventWriter};
use serux_store::export_files::{export_dir, export_text, record_window, search_record};
use serux_store::export_log::BEIJING;
use serux_store::frame_writer::FrameWriter;
use serux_store::meta::{
    write_meta, ConnectionConfig, ConnectionSnapshot, CredentialRef, DeviceSnapshot, SessionMeta,
    SCHEMA_VERSION,
};
use serux_store::session_dir::{conn_log_file_name, create};
use serux_types::event::{Actor, EventType};
use serux_types::frame::Direction;
use serux_types::ids::{DeviceId, SessionId};
use serux_types::secret::WriteBytes;
use time::macros::datetime;

const CANARY: &str = "CANARY-t43-Pa55w0rd-8c2e";
const MARKER: &str = "Last login: Fri Nov 20";

struct Home(PathBuf);
impl Home {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("serux-canary-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).expect("home");
        Home(p)
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Every spelling a byte string could take in a file.
fn needles() -> Vec<String> {
    let hex: String = CANARY.bytes().map(|b| format!("{b:02x}")).collect();
    let upper = hex.to_uppercase();
    let escaped: String = CANARY.bytes().map(|b| format!("\\x{b:02X}")).collect();
    vec![
        CANARY.to_owned(),
        CANARY.to_lowercase(),
        STANDARD.encode(CANARY),
        URL_SAFE_NO_PAD.encode(CANARY),
        hex,
        upper,
        escaped,
    ]
}

fn assert_clean(what: &str, text: &str) {
    for needle in needles() {
        assert!(!text.contains(&needle), "{what} holds {needle}");
    }
}

/// Every file under `root`, read as text (lossy, so a binary file cannot hide it).
fn files_under(root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("read_dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let text = String::from_utf8_lossy(&fs::read(&path).expect("read")).into_owned();
                out.push((path, text));
            }
        }
    }
    out
}

/// A session with one SSH connection that logged in with `CANARY`.
fn login_session(home: &Path) -> (String, PathBuf) {
    let ts = datetime!(2026-11-20 08:30:00 UTC);
    let device = DeviceId::new("thor-a").expect("device");
    let dir = create(home, &device, ts).expect("create");
    let conn: serux_types::ids::ConnectionId = "ssh:thor-a".parse().expect("conn");

    let mut frames =
        FrameWriter::open(&dir.path.join(conn_log_file_name(&conn))).expect("frame writer");
    let plain = |s: &str| WriteBytes::Plain(s.as_bytes().to_vec());
    frames
        .write_bytes(Direction::Rx, ts, &plain("thor login: "))
        .expect("w");
    frames
        .write_bytes(Direction::Tx, ts, &plain("nvidia\n"))
        .expect("w");
    frames
        .write_bytes(Direction::Rx, ts, &plain("Password: "))
        .expect("w");
    frames
        .write_bytes(
            Direction::Tx,
            ts,
            &WriteBytes::secret(CANARY.as_bytes().to_vec()),
        )
        .expect("w");
    frames
        .write_bytes(Direction::Rx, ts, &plain(&format!("\r\n{MARKER}\r\n")))
        .expect("w");

    let session_id = SessionId::new(dir.name.id().as_str()).expect("sid");
    let mut events =
        EventWriter::open(&dir.path.join("events.jsonl"), session_id.clone()).expect("events");
    events
        .append(EventDraft {
            ts,
            event_type: EventType::CredentialFilled,
            actor: Actor::System,
            connection_id: Some(conn.clone()),
            action_id: None,
            payload: serde_json::json!({ "credential_ref": "cred://thor-a/ssh-login" }),
        })
        .expect("event");

    write_meta(
        &dir.path,
        &SessionMeta {
            schema_version: SCHEMA_VERSION,
            serux_version: "0.1.0".into(),
            session_id,
            started_at: ts,
            device: DeviceSnapshot {
                id: device,
                name: "Thor A".into(),
                model_no: None,
                software_version: None,
                tags: vec![],
            },
            connections: vec![ConnectionSnapshot {
                id: conn,
                display_name: "10.0.0.5".into(),
                config: ConnectionConfig::Ssh {
                    host: "10.0.0.5".into(),
                    port: 22,
                    user: "nvidia".into(),
                    auth: "password".into(),
                },
                credential_ref: Some(CredentialRef::parse("cred://thor-a/ssh-login").expect("ref")),
            }],
        },
    )
    .expect("meta");
    (dir.name.to_string(), dir.path)
}

#[test]
fn the_session_directory_holds_no_canary() {
    let home = Home::new("dir");
    let (_, dir) = login_session(&home.0);

    let files = files_under(&dir);

    assert_eq!(files.len(), 3, "meta, events and one connection log");
    for (path, text) in &files {
        assert_clean(&path.display().to_string(), text);
    }
    // Not vacuous: the ordinary lines are there.
    let log = files.iter().map(|(_, t)| t.as_str()).collect::<String>();
    assert!(log.contains(MARKER) && log.contains("secret_redacted"));
}

#[test]
fn the_exported_text_log_holds_no_canary() {
    let home = Home::new("text");
    let (session, _) = login_session(&home.0);
    let dest = home.0.join("out.log");

    export_text(&home.0, &session, "ssh:thor-a", &dest, BEIJING).expect("export");

    let text = fs::read_to_string(&dest).expect("read");
    assert_clean("the text log", &text);
    // Not vacuous: the marker and the credential line are both in it.
    assert!(text.contains(MARKER), "{text}");
    assert!(text.contains("> [secret redacted]"), "{text}");
}

#[test]
fn the_copied_session_directory_holds_no_canary() {
    let home = Home::new("copy");
    let (session, _) = login_session(&home.0);
    let dest = home.0.join("copy");

    export_dir(&home.0, &session, &dest).expect("copy");

    let files = files_under(&dest);
    assert_eq!(files.len(), 3);
    for (path, text) in &files {
        assert_clean(&path.display().to_string(), text);
    }
}

#[test]
fn searching_the_record_cannot_find_the_canary_or_return_it() {
    let home = Home::new("search");
    let (session, _) = login_session(&home.0);

    // Searching for the canary itself finds nothing.
    let by_secret = search_record(&home.0, &session, "ssh:thor-a", CANARY, 200).expect("search");
    assert!(by_secret.hits.is_empty());

    // What a search returns around the credential line holds no canary either.
    let found =
        search_record(&home.0, &session, "ssh:thor-a", "secret redacted", 200).expect("search");
    assert_eq!(found.hits.len(), 1);
    let window = record_window(&home.0, &session, "ssh:thor-a", 0, 200).expect("window");
    let shown = format!("{found:?} {window:?}");
    assert_clean("a search result", &shown);
    // Not vacuous: the ordinary lines come back.
    assert!(shown.contains(MARKER));
}
