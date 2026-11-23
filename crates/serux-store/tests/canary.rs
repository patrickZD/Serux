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
use serde_json::json;
use serux_store::chat::{ChatTurn, ChatWriter};
use serux_store::conversation::{
    self, title_from, write_meta as write_conversation_meta, CHAT_FILE,
};
use serux_store::conversation_events::ConversationEvents;
use serux_store::conversation_list::{self, Filter};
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

/// A conversation (T81, AC-91 to AC-99): the writers refuse a line that holds
/// the credential, and what is written, listed and read back holds none. The
/// app-level flow with a real redactor is in `conversation_e2e` in serux-app;
/// this covers the store's own guarantees.
#[test]
fn a_conversation_directory_and_its_list_hold_no_canary() {
    let home = Home::new("conversation");
    let ts = datetime!(2026-11-22 10:00:00 UTC);
    let dir = conversation::create(&home.0, ts).expect("create");
    let turn = ChatTurn {
        ts,
        turn: 0,
        endpoint: "main",
        model: "m1",
    };
    let mut chat = ChatWriter::open(&dir.path.join(CHAT_FILE)).expect("chat");
    let leaked = json!([{ "role": "user", "content": format!("my key is {CANARY}") }]);
    assert!(chat.append_out(&turn, "p1", &leaked, &[CANARY]).is_err());

    let text = "why does it hang? my key is [secret redacted]";
    let clean = json!([{ "role": "user", "content": text }]);
    assert_eq!(
        chat.append_out(&turn, "p1", &clean, &[CANARY])
            .expect("out"),
        0
    );
    let reply = json!([{ "type": "text", "text": "fine" }]);
    assert_eq!(
        chat.append_in(&turn, &reply, None, &[CANARY]).expect("in"),
        1
    );
    drop(chat);
    // The reopened writer continues the numbering in the same file.
    let mut chat = ChatWriter::open(&dir.path.join(CHAT_FILE)).expect("reopen");
    assert_eq!(
        chat.append_out(&turn, "p1", &clean, &[CANARY])
            .expect("out"),
        2
    );

    let mut events = ConversationEvents::open(&dir.path, &dir.id).expect("events");
    let draft = EventDraft {
        ts,
        event_type: EventType::ConversationStarted,
        actor: Actor::System,
        connection_id: None,
        action_id: None,
        payload: json!({}),
    };
    events.append(draft).expect("event");

    let mut meta = conversation::read_meta(&dir.path).expect("meta");
    meta.title = title_from(text);
    meta.turns = 1;
    write_conversation_meta(&dir.path, &meta).expect("write meta");

    let filter = Filter {
        device: None,
        limit: 20,
        cursor: None,
    };
    let page = conversation_list::list(&home.0, &filter).expect("list");
    let shown = format!("{page:?}{}", serde_json::to_string(&page).expect("json"));
    assert_clean("the conversation list", &shown);
    assert!(shown.contains("why does it hang"), "{shown}");

    let files = files_under(&dir.path);
    assert_eq!(files.len(), 3, "meta, chat and events");
    for (path, text) in &files {
        assert_clean(&path.display().to_string(), text);
    }
    let chat_text = fs::read_to_string(dir.path.join(CHAT_FILE)).expect("chat file");
    assert_eq!(
        chat_text.lines().count(),
        3,
        "the refused line left no trace"
    );
    assert!(chat_text.contains("why does it hang"));
}

/// T67, AC-65: an endpoint with a key. The key goes to the credential store
/// (the app-level flow in `ai_canary` covers that side); the endpoint list and
/// the settings file hold only the reference to it.
const ENDPOINT_KEY: &str = "CANARY-t67-K3y-91ab-7d40";

/// Names of the files under `root` that hold `secret` in any spelling.
fn files_holding(root: &Path, secret: &str) -> Vec<String> {
    let hex: String = secret.bytes().map(|b| format!("{b:02x}")).collect();
    let spellings = [
        secret.to_owned(),
        secret.to_lowercase(),
        STANDARD.encode(secret),
        URL_SAFE_NO_PAD.encode(secret),
        hex.to_uppercase(),
        hex,
    ];
    let mut found = Vec::new();
    for (path, text) in files_under(root) {
        if spellings.iter().any(|s| text.contains(s)) {
            found.push(path.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    found.sort();
    found
}

fn configure_endpoint(home: &Path) {
    let text = r#"
schema_version = 1
default = "main"

[[endpoint]]
id = "main"
name = "Main"
protocol = "anthropic"
base_url = "https://api.anthropic.com"
model = "claude-opus-5-5"
location = "cloud"
key_ref = "cred://endpoint/main"
"#;
    fs::write(home.join(serux_store::endpoints::ENDPOINTS_FILE), text).expect("seed");
    let loaded = serux_store::endpoints::load(home).expect("load");
    assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
    serux_store::endpoints::save(home, &loaded.endpoints).expect("save endpoints");
    let config = serux_store::config::Config::default();
    serux_store::config::save(home, &config).expect("save config");
}

#[test]
fn an_endpoint_with_a_key_leaves_it_out_of_the_endpoint_list_and_the_settings() {
    let home = Home::new("endpoint");

    configure_endpoint(&home.0);

    assert_eq!(files_holding(&home.0, ENDPOINT_KEY), Vec::<String>::new());
    // Not vacuous: both files exist and the endpoint names its reference.
    let list = fs::read_to_string(home.0.join("endpoints.toml")).expect("list");
    assert!(list.contains("cred://endpoint/main"), "{list}");
    assert!(home.0.join("config.toml").is_file());
}

/// T90, AC-115: a search service with a key. `search.toml` and the device
/// profile (with its `web_consent` record) hold only the reference.
const SEARCH_KEY: &str = "CANARY-t90-S3arch-5e1c-b208";

fn configure_search(home: &Path) {
    let text = r#"
schema_version = 1
default = "brave-main"
allowed_domains = ["docs.kernel.org"]

[[provider]]
id = "brave-main"
name = "Brave"
kind = "brave"
key_ref = "cred://search/brave-main"
enabled = true
"#;
    fs::write(home.join(serux_store::search::SEARCH_FILE), text).expect("seed");
    let loaded = serux_store::search::load(home).expect("load");
    assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
    serux_store::search::save(home, &loaded.config).expect("save search");

    let mut book = serux_store::device::DeviceBook::default();
    let device = book
        .create(serux_store::device::DeviceInput {
            name: "Thor A".to_owned(),
            ..Default::default()
        })
        .expect("device")
        .id
        .clone();
    let provider = serux_types::ids::SearchId::new("brave-main").expect("id");
    book.record_web_consent(&device, &provider, "2026-11-24T08:00:00Z")
        .expect("consent");
    book.save(home).expect("save devices");
}

#[test]
fn a_search_service_with_a_key_leaves_it_out_of_the_search_file_and_the_profiles() {
    let home = Home::new("search-key");

    configure_search(&home.0);

    assert_eq!(files_holding(&home.0, SEARCH_KEY), Vec::<String>::new());
    // Not vacuous: the file names the reference, the profile names the consent.
    let list = fs::read_to_string(home.0.join("search.toml")).expect("list");
    assert!(list.contains("cred://search/brave-main"), "{list}");
    let devices = fs::read_to_string(home.0.join("devices.json")).expect("devices");
    assert!(devices.contains("web_consent"), "{devices}");
}

#[test]
fn control_a_key_put_in_the_search_file_or_the_profiles_is_found_in_any_spelling() {
    let home = Home::new("search-control");
    configure_search(&home.0);
    let b64 = STANDARD.encode(SEARCH_KEY);
    for (file, planted) in [
        ("search.toml", SEARCH_KEY.to_owned()),
        ("devices.json", b64),
    ] {
        let path = home.0.join(file);
        let old = fs::read_to_string(&path).unwrap_or_default();
        fs::write(&path, format!("{old}\n# {planted}\n")).expect("plant");
    }

    assert_eq!(
        files_holding(&home.0, SEARCH_KEY),
        ["devices.json", "search.toml"]
    );
}

#[test]
fn control_a_key_put_in_the_endpoint_list_or_the_settings_is_found_in_any_spelling() {
    let home = Home::new("endpoint-control");
    configure_endpoint(&home.0);
    let b64 = STANDARD.encode(ENDPOINT_KEY);
    let hex: String = ENDPOINT_KEY.bytes().map(|b| format!("{b:02x}")).collect();
    for (file, planted) in [
        ("endpoints.toml", ENDPOINT_KEY.to_owned()),
        ("config.toml", b64),
        ("devices.json", hex.to_uppercase()),
        ("notes.txt", ENDPOINT_KEY.to_lowercase()),
    ] {
        let path = home.0.join(file);
        let old = fs::read_to_string(&path).unwrap_or_default();
        fs::write(&path, format!("{old}\n# {planted}\n")).expect("plant");
    }

    let found = files_holding(&home.0, ENDPOINT_KEY);

    assert_eq!(
        found,
        ["config.toml", "devices.json", "endpoints.toml", "notes.txt"]
    );
}
