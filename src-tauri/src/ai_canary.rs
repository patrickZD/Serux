//! T67, AC-04 (subset), AC-65, RL-03: a canary password and a canary endpoint
//! key go through an SSH login, an endpoint set-up and one conversation in which
//! the model reads a terminal that echoed both. Nothing the app writes, sends or
//! shows may hold either of them, in plain text, lower case, hex or base64.
//!
//! The model is `ScriptedAdapter`; the request bodies it records are the
//! requests the endpoint would receive, before the wire encoding. Everything
//! else is the real app: files, audit, redactor, vault, terminal model, export.
//! Each scan has a control that plants the canary and must find it, so a zero
//! count cannot come from a scan that looks in the wrong place.
//!
//! This module is a child of `ai_commands::tests` so it reuses the rig.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use serux_llm::{Reply, StopReason, StreamEvent};
use serux_store::frame_writer::FrameWriter;
use serux_store::meta::{read_meta, write_meta, CredentialRef};
use serux_store::session_dir::conn_log_file_name;
use serux_transport::mem_link::ConsoleMode;
use serux_transport::{ByteLink, MemLink};
use serux_types::frame::Direction;
use serux_types::ids::ConnectionId;
use serux_types::secret::WriteBytes;
use time::macros::datetime;

use super::{answer, completed_turns, private_endpoint, rig, Rig};
use crate::ai_commands::Env;
use crate::endpoint_commands::{save_in, EndpointInput, KeyChange};
use crate::export_commands::{copy_dir_in, write_log_in};
use crate::settings::{get_in, set_in};
use crate::term_model::{run, TermModel};

/// Made-up. The password is stored under the SSH login reference of the device;
/// the key is stored as the credential of the endpoint.
const PASSWORD: &str = "CANARY-t67-Pa55w0rd-8c2e";
const KEY: &str = "CANARY-t67-K3y-91ab-7d40";
const CONNECTION: &str = "ssh:10-0-0-1";
const LOGIN_REF: &str = "cred://thor-a/ssh-login";

// ---- spellings and scanning ------------------------------------------------

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 without padding. Written here because the app has no base64
/// dependency and the test must not add one.
fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |a, b| (a << 8) | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            out.push(char::from(B64[((n >> (18 - 6 * i)) & 63) as usize]));
        }
    }
    out
}

/// The part of the base64 of `bytes` that does not depend on what comes before
/// or after it in a larger text. Base64 groups three bytes, so there are three
/// alignments; each is encoded with a prefix and trimmed to whole groups.
fn base64_alignments(bytes: &[u8]) -> Vec<String> {
    let skip = [0usize, 2, 3];
    (0..3)
        .map(|pad| {
            let mut padded = vec![0u8; pad];
            padded.extend_from_slice(bytes);
            let text = base64(&padded);
            let end = text.len().saturating_sub(4);
            text[skip[pad]..end].to_owned()
        })
        .collect()
}

/// Every spelling of `secret` a file could hold it in.
pub(super) fn spellings(secret: &str) -> Vec<String> {
    let hex: String = secret.bytes().map(|b| format!("{b:02x}")).collect();
    let mut out = vec![
        secret.to_owned(),
        secret.to_lowercase(),
        secret.to_uppercase(),
        hex.to_uppercase(),
        hex,
    ];
    out.extend(base64_alignments(secret.as_bytes()));
    out.extend(base64_alignments(secret.to_lowercase().as_bytes()));
    out
}

/// One piece of text that was sent, shown or written, with a name for failures.
pub(super) struct Item {
    pub(super) name: String,
    pub(super) text: String,
}

pub(super) fn files_under(root: &Path) -> Vec<Item> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                let name = path.strip_prefix(root).unwrap_or(&path);
                let text = String::from_utf8_lossy(&bytes).into_owned();
                out.push(Item {
                    name: name.display().to_string().replace('\\', "/"),
                    text,
                });
            }
        }
    }
    out
}

/// Names of the items that hold either canary, with the spelling found.
fn hits(items: &[Item]) -> Vec<String> {
    hits_of(&[PASSWORD, KEY], items)
}

/// Names of the items that hold any of `secrets`, with the spelling found.
pub(super) fn hits_of(secrets: &[&str], items: &[Item]) -> Vec<String> {
    let mut found = Vec::new();
    for item in items {
        for secret in secrets {
            for s in spellings(secret) {
                if item.text.contains(&s) {
                    found.push(format!("{} holds {s}", item.name));
                }
            }
        }
    }
    found
}

// ---- the flow --------------------------------------------------------------

fn read_call() -> Reply {
    let json = format!(r#"{{"connection":"{CONNECTION}","view":"lines","last_n":20}}"#);
    Reply::Events(vec![
        Ok(StreamEvent::ToolCallStart {
            id: "t1".into(),
            name: "read_terminal".into(),
        }),
        Ok(StreamEvent::ToolCallInputDelta {
            id: "t1".into(),
            json_fragment: json,
        }),
        Ok(StreamEvent::Stop {
            reason: StopReason::ToolUse,
            usage: None,
            refusal: None,
        }),
    ])
}

/// What the login looks like on the device: the password typed at a shell
/// prompt is echoed in an error, and another line prints the endpoint key. The
/// lines hold no `Password:` or `KEY=` pattern, so only the exact-value
/// redaction can find them.
fn device_output() -> Vec<u8> {
    let lines = [
        "thor login: nvidia".to_owned(),
        format!("bash: {PASSWORD}: command not found"),
        "Last login: Fri Nov 20 08:30:00".to_owned(),
        format!("curl: bad header for {KEY}"),
        "nvidia@thor:~$ ".to_owned(),
    ];
    lines.join("\r\n").into_bytes()
}

/// Everything the flow leaves, ready to scan.
struct Flow {
    r: Rig,
    /// The requests the endpoint received, as text.
    requests: Vec<Item>,
    /// What the window received: every event and the conversation snapshot.
    window: Vec<Item>,
    /// The raw text the terminal model held, to prove the device echoed both.
    on_screen: String,
    session_name: String,
}

fn input_for_main() -> EndpointInput {
    EndpointInput {
        id: Some("main".into()),
        name: "Cloud".into(),
        protocol: "anthropic".into(),
        base_url: "https://example.invalid".into(),
        model: "m1".into(),
        location: "private".into(),
        effort: None,
        proxy: None,
        context_tokens: None,
        max_output_tokens: None,
        vision: false,
        key: KeyChange::Set(KEY.into()),
    }
}

/// The set-up a person does: an endpoint with a key, a changed setting, and an
/// SSH login whose password is kept in the credential store.
fn configure(r: &Rig) {
    let home = r.env.home().to_path_buf();
    save_in(&home, Some(&r.env.vault), input_for_main()).unwrap();
    let mut settings = get_in(&home).unwrap().settings;
    settings.font_size = 15;
    set_in(&home, settings).unwrap();
    let reference = CredentialRef::parse(LOGIN_REF).unwrap();
    let secret = WriteBytes::secret(PASSWORD.as_bytes().to_vec());
    r.env.vault.save(&reference, &secret).unwrap();
    let mut meta = read_meta(&r.session).unwrap();
    meta.connections[0].credential_ref = Some(reference);
    write_meta(&r.session, &meta).unwrap();
}

/// A console that shows the device output, read by the terminal model.
fn play_device(r: &Rig) {
    let link = MemLink::new(ConsoleMode::Silent);
    let model = TermModel::new("thor-a", CONNECTION);
    r.env.sessions.models().insert(Arc::clone(&model));
    let as_link: Arc<dyn ByteLink> = link.clone();
    r.rt.spawn(run(as_link, model, Arc::new(AtomicBool::new(false))));
    r.rt.block_on(async { tokio::time::sleep(Duration::from_millis(60)).await });
    link.push_rx(&device_output());
    let models = r.env.sessions.models();
    let ready = r.rt.block_on(async {
        for _ in 0..300 {
            let read = models.recent_lines("thor-a", CONNECTION, 20);
            if read.is_ok_and(|l| l.lines.len() >= 5) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    });
    assert!(ready, "the model did not take in the device output");
}

/// The lines the terminal model holds, as the read tool would see them raw.
fn model_text(r: &Rig) -> String {
    let read = r
        .env
        .sessions
        .models()
        .recent_lines("thor-a", CONNECTION, 20);
    let lines = read.map(|l| l.lines).unwrap_or_default();
    let texts: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
    texts.join("\n")
}

/// The session record as the recorder writes it: what the device sent before
/// the password was typed, and the password as a credential, never in clear.
fn record_login(r: &Rig) {
    let conn: ConnectionId = CONNECTION.parse().unwrap();
    let mut frames = FrameWriter::open(&r.session.join(conn_log_file_name(&conn))).unwrap();
    let ts = datetime!(2026-11-23 04:00:00 UTC);
    let plain = |s: &str| WriteBytes::Plain(s.as_bytes().to_vec());
    frames
        .write_bytes(Direction::Rx, ts, &plain("Password: "))
        .unwrap();
    let secret = WriteBytes::secret(PASSWORD.as_bytes().to_vec());
    frames.write_bytes(Direction::Tx, ts, &secret).unwrap();
    let after = plain("\r\nLast login: Fri Nov 20 08:30:00\r\n");
    frames.write_bytes(Direction::Rx, ts, &after).unwrap();
}

fn run_flow() -> Flow {
    let r = rig(vec![read_call(), answer()]);
    private_endpoint(&r);
    configure(&r);
    record_login(&r);
    play_device(&r);
    let on_screen = model_text(&r);
    r.bind(CONNECTION);
    r.send("why does the login hang?").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1), "the turn completed");
    let requests = r.adapter.requests();
    let requests = requests
        .iter()
        .enumerate()
        .map(|(i, q)| Item {
            name: format!("request {i}"),
            text: format!("{q:?}"),
        })
        .collect();
    let mut window = Vec::new();
    for (i, e) in r.events.0.lock().unwrap().iter().enumerate() {
        let text = serde_json::to_string(e).unwrap();
        window.push(Item {
            name: format!("window event {i}"),
            text,
        });
    }
    let snapshot = serde_json::to_string(&r.conv().snapshot()).unwrap();
    window.push(Item {
        name: "window snapshot".into(),
        text: snapshot,
    });
    let session_name = r
        .session
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    Flow {
        r,
        requests,
        window,
        on_screen,
        session_name,
    }
}

/// The exports a person can make of the session, under the home directory.
fn export_everything(flow: &Flow) -> PathBuf {
    let dest = flow.r.env.home().join("exports");
    std::fs::create_dir_all(&dest).unwrap();
    let home = flow.r.env.home();
    write_log_in(home, &flow.session_name, CONNECTION, &dest.join("t.log")).unwrap();
    copy_dir_in(home, &flow.session_name, &dest.join("copy")).unwrap();
    dest
}

// ---- what must hold --------------------------------------------------------

fn conversation_files(flow: &Flow) -> Vec<Item> {
    let all = files_under(flow.r.env.home());
    let under = |i: &Item| i.name.starts_with("conversations/");
    all.into_iter().filter(under).collect()
}

fn named<'a>(items: &'a [Item], file: &str) -> &'a Item {
    let found = items.iter().find(|i| i.name.ends_with(file));
    found.unwrap_or_else(|| panic!("{file} was not written"))
}

/// The flow really handled both canaries, so a zero count is not an empty flow.
fn assert_flow_was_real(flow: &Flow) {
    assert!(
        flow.on_screen.contains(PASSWORD),
        "the device echoed the password"
    );
    assert!(flow.on_screen.contains(KEY), "the device printed the key");
    assert_eq!(flow.requests.len(), 2, "one tool round, one answer");
    let second = &flow.requests[1].text;
    assert!(second.contains("Last login: Fri Nov 20"), "{second}");
    let chat = conversation_files(flow);
    assert!(named(&chat, "chat.jsonl")
        .text
        .contains("Last login: Fri Nov 20"));
    assert!(named(&chat, "events.jsonl")
        .text
        .contains("conversation.started"));
}

#[test]
fn ai_canary_the_ssh_password_is_in_no_request_chat_session_or_window() {
    let flow = run_flow();
    assert_flow_was_real(&flow);
    let session = files_under(&flow.r.session);
    assert!(session.iter().any(|i| i.text.contains("Last login")));
    let conversations = conversation_files(&flow);
    let groups = [
        ("requests", &flow.requests),
        ("window", &flow.window),
        ("conversations", &conversations),
        ("session", &session),
    ];
    for (what, items) in groups {
        assert!(!items.is_empty(), "{what} has items");
        assert_eq!(hits(items), Vec::<String>::new(), "{what}");
    }
}

#[test]
fn ai_canary_the_endpoint_key_is_in_no_config_profile_chat_event_export_or_window() {
    let flow = run_flow();
    assert_flow_was_real(&flow);
    export_everything(&flow);
    let home = files_under(flow.r.env.home());
    for file in [
        "config.toml",
        "endpoints.toml",
        "chat.jsonl",
        "events.jsonl",
    ] {
        assert!(home.iter().any(|i| i.name.ends_with(file)), "{file} exists");
    }
    assert!(
        home.iter().any(|i| i.name == "devices.json"),
        "a device profile"
    );
    assert!(
        home.iter().any(|i| i.name.starts_with("exports/copy/")),
        "an export copy"
    );
    assert!(
        named(&home, "t.log").text.contains("Last login"),
        "an export log"
    );
    assert!(named(&home, "endpoints.toml")
        .text
        .contains("cred://endpoint/main"));
    assert_eq!(hits(&home), Vec::<String>::new(), "home directory");
    assert_eq!(hits(&flow.window), Vec::<String>::new(), "window");
    assert_eq!(hits(&flow.requests), Vec::<String>::new(), "requests");
}

#[test]
fn ai_canary_control_the_scan_finds_every_spelling_of_both_secrets() {
    let mut count = 0;
    for secret in [PASSWORD, KEY] {
        for spelling in spellings(secret) {
            let item = Item {
                name: "planted".into(),
                text: format!("before {spelling} after"),
            };
            assert!(!hits(&[item]).is_empty(), "{spelling}");
            count += 1;
        }
    }
    assert!(count >= 14, "plain, lower, upper, hex and base64 for each");
    // The base64 of a canary inside a longer base64 text, at every alignment.
    for pad in 0..3 {
        let mut bytes = vec![b'x'; pad];
        bytes.extend_from_slice(PASSWORD.as_bytes());
        bytes.extend_from_slice(b"yz");
        let item = Item {
            name: "planted".into(),
            text: base64(&bytes),
        };
        assert!(!hits(&[item]).is_empty(), "alignment {pad}");
    }
    let clean = Item {
        name: "clean".into(),
        text: "Last login: Fri Nov 20 [secret redacted]".into(),
    };
    assert!(hits(&[clean]).is_empty());
}

#[test]
fn ai_canary_control_a_canary_put_in_a_file_or_a_request_is_found_in_the_flow() {
    let flow = run_flow();
    assert!(hits(&files_under(flow.r.env.home())).is_empty());
    let home = flow.r.env.home().to_path_buf();
    let endpoints = home.join("endpoints.toml");
    let mut text = std::fs::read_to_string(&endpoints).unwrap();
    text.push_str(&format!("key = \"{KEY}\"\n"));
    std::fs::write(&endpoints, text).unwrap();
    let chat = flow.r.conversation_dir().unwrap().join("chat.jsonl");
    let mut line = std::fs::read_to_string(&chat).unwrap();
    line.push_str(&format!("{}\n", base64(PASSWORD.as_bytes())));
    std::fs::write(&chat, line).unwrap();

    let found = hits(&files_under(&home));

    assert!(
        found.iter().any(|h| h.starts_with("endpoints.toml holds")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|h| h.contains("chat.jsonl holds")),
        "{found:?}"
    );
    let leaked = Item {
        name: "request".into(),
        text: format!("{:?}", flow.r.adapter.requests()) + PASSWORD,
    };
    assert!(!hits(&[leaked]).is_empty());
}
