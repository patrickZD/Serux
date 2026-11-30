//! T150, AC-03 (v0.3), AC-162, DESIGN.md 4.13.3: every command of the model can
//! be looked up in the audit, on each channel (serial, SSH exec, the SSH
//! terminal) and on both paths (let through by the policy, approved by the
//! person on the card). Only the model is scripted; the serial line and the
//! shell behind the test SSH server are fake consoles.
//!
//! What AC-03 asks for, and where the audit keeps it: the proposal in
//! `action.proposed`, the risk and the verdict in `action.decided`, who
//! approved in `action.approved` (its `actor`, `by` and `ts`), the bytes sent in
//! `action.started`, the end state in `action.finished`. Where the output is has
//! no field of its own: the events name the connection (`connection_id`, which
//! names `conn-<id>.jsonl`) and the action. Exec frames carry the action id;
//! terminal bytes are the frames received between `action.started` and
//! `action.finished`. The test reads the output back from the record that way.
//!
//! A child of `ai_exec_e2e`, so it reuses its rig, consoles and SSH set-up.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use serux_console::testkit::FakeConsole;
use serux_console::Profile;
use serux_llm::Reply;
use serux_store::frame_codec::{decode_body, read_frames};
use serux_store::meta::ConnectionConfig;
use serux_store::session_dir::conn_log_file_name;
use serux_transport::ssh::SshLink;
use serux_transport::ByteLink;
use serux_types::frame::Direction;
use serux_types::ids::ConnectionId;
use serux_types::secret::WriteBytes;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use super::super::{answer, completed_turns, private_endpoint, rig_with, Rig};
use super::{attach_link, calls, register_ssh, tool_results, wait_idle, CONSOLE, SSH_ID};
use crate::ai_approval::{AnswerIn, ApprovalDesk, ApprovalEvent, Emit, OpenCard};
use crate::ai_commands::Env;
use crate::device_session::NewConnection;
use crate::exec_e2e::{settings, start_server_with_shell, Server, MKDIR};

/// The channel a case sends through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    Serial,
    Exec,
    Terminal,
}

/// Who lets the command through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Path {
    /// R0: the policy, without a card.
    Policy,
    /// R1 in `ask` mode: the person, on the card.
    Person,
}

impl Way {
    pub(super) fn connection(self) -> &'static str {
        match self {
            Way::Serial => CONSOLE,
            Way::Exec | Way::Terminal => SSH_ID,
        }
    }

    /// The value of `channel` in `action.proposed` (DESIGN.md 4.13.3).
    fn label(self) -> &'static str {
        match self {
            Way::Serial => "serial",
            Way::Exec => "exec",
            Way::Terminal => "terminal",
        }
    }
}

impl Path {
    fn command(self) -> &'static str {
        match self {
            Path::Policy => "uname -a",
            Path::Person => MKDIR,
        }
    }

    /// A piece of what the command prints.
    fn output(self) -> &'static str {
        match self {
            Path::Policy => "Linux thor 6.1.0",
            Path::Person => "created directory '/tmp/a'",
        }
    }
}

// ---- the bench: the device, its connection and the card desk ---------------

/// The card desk the window answers, and what the window was told.
pub(super) struct Desk {
    pub(super) desk: Arc<ApprovalDesk>,
    seen: Arc<Mutex<Vec<ApprovalEvent>>>,
}

pub(super) fn desk() -> Desk {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let emit: Emit = Arc::new(move |e| sink.lock().unwrap().push(e));
    Desk {
        desk: Arc::new(ApprovalDesk::new(emit)),
        seen,
    }
}

fn cards_in(seen: &Mutex<Vec<ApprovalEvent>>) -> Vec<OpenCard> {
    let events = seen.lock().unwrap();
    let open = events.iter().filter_map(|e| match e {
        ApprovalEvent::Open(card) => Some((**card).clone()),
        ApprovalEvent::Closed { .. } => None,
    });
    open.collect()
}

impl Desk {
    /// Every card the window was shown, in order.
    pub(super) fn cards(&self) -> Vec<OpenCard> {
        cards_in(&self.seen)
    }

    /// Everything the window was told, as it receives it.
    pub(super) fn window_text(&self) -> String {
        format!("{:?}", self.seen.lock().unwrap())
    }

    /// Waits for card `n` (from 0) and clicks "run" on it, ticking the box when
    /// `acknowledged`.
    pub(super) fn approve(&self, r: &Rig, n: usize, acknowledged: bool) -> OpenCard {
        let seen = Arc::clone(&self.seen);
        wait(r, "a card", move || cards_in(&seen).len() > n);
        let card = self.cards()[n].clone();
        let answer = AnswerIn::Approve {
            nonce: card.nonce.clone(),
            acknowledged,
            edited: None,
            remember: None,
        };
        // As the window does: from the tab the card belongs to (ADR-0062 B7).
        self.desk
            .answer_for(&card.action_id, &card.key, answer)
            .expect("the card waits for its answer");
        card
    }
}

pub(super) fn wait(r: &Rig, what: &str, f: impl Fn() -> bool) {
    let ok = r.rt.block_on(async {
        for _ in 0..3000 {
            if f() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        false
    });
    assert!(ok, "never happened: {what}");
}

/// One device with one connection of `way`, the console behind it, and the
/// test SSH server for the SSH ways.
pub(super) struct Bench {
    pub(super) r: Rig,
    pub(super) way: Way,
    pub(super) console: Arc<FakeConsole>,
    pub(super) server: Option<Server>,
}

pub(super) fn bench(
    way: Way,
    replies: Vec<Reply>,
    approvals: Arc<ApprovalDesk>,
    console: Arc<FakeConsole>,
) -> Bench {
    let r = rig_with(replies, approvals);
    private_endpoint(&r);
    let server = match way {
        Way::Serial => {
            open_serial(&r, &console);
            None
        }
        Way::Exec => Some(super::attach_ssh(&r)),
        Way::Terminal => Some(open_shell(&r, &console)),
    };
    // The model talks in the tab of the connection it runs on (ADR-0062).
    r.bind(match way {
        Way::Serial => CONSOLE,
        Way::Exec | Way::Terminal => SSH_ID,
    });
    Bench {
        r,
        way,
        console,
        server,
    }
}

impl Bench {
    /// Every byte that reached the device: the exec requests for SSH exec, what
    /// the console was typed for the other two.
    pub(super) fn wire(&self) -> String {
        match (&self.server, self.way) {
            (Some(server), Way::Exec) => server.seen.lock().unwrap().exec_requests.join("\n"),
            _ => String::from_utf8_lossy(&self.console.written()).into_owned(),
        }
    }
}

fn serial_connection() -> NewConnection {
    NewConnection {
        id: CONSOLE.parse().expect("id"),
        display_name: "COM5".into(),
        config: ConnectionConfig::Serial {
            port: "COM5".into(),
            baud: 115_200,
            data_bits: 8,
            parity: "none".into(),
            stop_bits: "1".into(),
            flow: "none".into(),
        },
    }
}

/// The serial console as a connection of the device's session, at its shell
/// prompt, recorded.
fn open_serial(r: &Rig, console: &Arc<FakeConsole>) {
    let session = open_serial_line(r, console);
    wait_idle(r, &session);
}

/// As `open_serial`, without waiting: the console shows the prompt it is at,
/// which may be a login.
pub(super) fn open_serial_line(
    r: &Rig,
    console: &Arc<FakeConsole>,
) -> Arc<crate::terminal::Session> {
    let snapshot = r.env.catalog.snapshot_of("thor-a").expect("device");
    let now = OffsetDateTime::now_utc();
    r.env
        .sessions
        .open(&snapshot, serial_connection(), now)
        .expect("open the serial connection");
    let link: Arc<dyn ByteLink> = console.clone();
    record(r, CONSOLE, &link);
    let session = attach_link(r, CONSOLE, link);
    console.show_entry_prompt();
    session
}

/// The SSH connection with the test server's shell as its terminal, recorded.
pub(super) fn open_shell(r: &Rig, console: &Arc<FakeConsole>) -> Server {
    let server = r.rt.block_on(start_server_with_shell(console.clone()));
    let hosts = r.env.home().join("known_hosts");
    let link =
        r.rt.block_on(SshLink::connect(&settings(server.addr, hosts), 80, 24))
            .expect("connect");
    register_ssh(r, Arc::clone(&link));
    let shell: Arc<dyn ByteLink> = link;
    record(r, SSH_ID, &shell);
    let session = attach_link(r, SSH_ID, shell);
    // The first prompt may have come before anyone listened; a shell prints one
    // again for Enter, this one just prints it.
    console.show_entry_prompt();
    wait_idle(r, &session);
    server
}

/// Copies what `link` receives into the record of `id`, as the app's recording
/// pump does (`recording_pump::run` takes an `Arc<DeviceSessions>`, which the
/// rig keeps inside its environment).
fn record(r: &Rig, id: &str, link: &Arc<dyn ByteLink>) {
    let env = Arc::clone(&r.env);
    let id: ConnectionId = id.parse().expect("id");
    let mut rx = link.subscribe();
    r.rt.spawn(async move {
        while let Ok(chunk) = rx.recv().await {
            let bytes = WriteBytes::Plain(chunk.bytes.to_vec());
            env.sessions
                .record("thor-a", &id, Direction::Rx, chunk.ts, &bytes);
        }
    });
}

/// `run_command` on the connection of `way`, through the channel of `way`.
pub(super) fn command_call(way: Way, id: &'static str, command: &str) -> Reply {
    let mut input = serde_json::json!({
        "connection": way.connection(),
        "command": command,
        "purpose": "look at the board",
        "expected_effect": "prints something",
    });
    if way == Way::Terminal {
        input["channel"] = "terminal".into();
    }
    calls(&[(id, "run_command", input.to_string())])
}

/// The `action.*` events of the session, whole, in the order they were written.
pub(super) fn action_log(r: &Rig) -> Vec<Value> {
    r.env
        .sessions
        .flush("thor-a", OffsetDateTime::now_utc())
        .expect("flush");
    let text = std::fs::read_to_string(r.session.join("events.jsonl")).expect("events");
    let events = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let actions = events.filter(|e| e["type"].as_str().is_some_and(|t| t.starts_with("action.")));
    actions.collect()
}

fn ts_of(event: &Value) -> OffsetDateTime {
    let text = event["ts"].as_str().expect("ts");
    OffsetDateTime::parse(text, &Rfc3339).expect("RFC 3339")
}

/// What the record holds for the action, found from its audit events alone:
/// the exec frames with its id, or the bytes its terminal received between
/// `action.started` and `action.finished`.
fn output_in_record(r: &Rig, events: &[Value]) -> String {
    let connection = events[0]["connection_id"].as_str().expect("connection_id");
    let connection: ConnectionId = connection.parse().expect("id");
    let action = events[0]["action_id"].as_str().expect("action_id");
    let (from, to) = (ts_of(&events[3]), ts_of(&events[4]));
    let log = r.session.join(conn_log_file_name(&connection));
    let text = std::fs::read_to_string(log).expect("the connection's record");
    let mut out = Vec::new();
    for frame in read_frames(&text).expect("frames").frames {
        let own = match frame.ch {
            Some(_) => frame.action.as_deref() == Some(action),
            None => frame.dir == Direction::Rx && frame.ts >= from && frame.ts <= to,
        };
        if let (true, Ok(Some(bytes))) = (own, decode_body(&frame.body)) {
            out.extend(bytes);
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---- what the audit must hold ------------------------------------------------

fn risk_and_verdict(path: Path) -> (&'static str, &'static str) {
    match path {
        Path::Policy => ("R0", "allow"),
        Path::Person => ("R1", "ask"),
    }
}

/// The proposal: what the model asked for, on which channel.
fn assert_proposal(e: &Value, way: Way, path: Path) {
    let p = &e["payload"];
    assert_eq!(e["actor"], "ai");
    assert_eq!(p["kind"], "run_command");
    assert_eq!(p["channel"], way.label(), "the channel it went through");
    assert_eq!(p["command"], path.command());
    assert_eq!(p["purpose"], "look at the board");
    assert_eq!(p["expected_effect"], "prints something");
    assert_eq!(p["source"], "ai");
}

/// The risk and where the decision came from: the mode, no rule.
fn assert_decision(e: &Value, way: Way, path: Path) {
    let p = &e["payload"];
    let (risk, verdict) = risk_and_verdict(path);
    assert_eq!(e["actor"], "system");
    assert_eq!((&p["risk"], &p["verdict"]), (&risk.into(), &verdict.into()));
    assert_eq!(p["mode"], "ask");
    assert_eq!(p["rule_ids"], serde_json::json!([]));
    assert!(p["deny_reason"].is_null(), "{p}");
    match way {
        Way::Exec => assert!(p["console_state"].is_null(), "{p}"),
        Way::Serial | Way::Terminal => assert_eq!(p["console_state"], "shell_idle"),
    }
}

/// Who let it through; the time is the event's own `ts`.
fn assert_approval(e: &Value, path: Path) {
    let p = &e["payload"];
    let (actor, by) = match path {
        Path::Policy => ("system", "policy"),
        Path::Person => ("user", "user"),
    };
    assert_eq!((&e["actor"], &p["by"]), (&actor.into(), &by.into()));
    assert_eq!(p["final_risk"], risk_and_verdict(path).0);
    assert_eq!(p["edited"], false);
    assert_eq!(p["confirmed_ack"], false, "only R2 has the box");
}

/// The bytes the audit names are the bytes that reached the device. On a
/// terminal `sent` is the wrapped line without the Enter of the profile, and
/// `sent_len` counts the Enter as well.
fn assert_sent(e: &Value, way: Way, path: Path, wire: &str) {
    let p = &e["payload"];
    let sent = p["sent"].as_str().expect("sent");
    let enter = match way {
        Way::Exec => String::new(),
        Way::Serial | Way::Terminal => Profile::linux_posix().expect("profile").line_ending,
    };
    let typed = format!("{sent}{enter}");
    assert!(sent.contains(path.command()), "{sent}");
    assert_eq!(p["sent_len"].as_u64(), Some(typed.len() as u64), "{p}");
    assert_eq!(p["write_owner"], "ai");
    assert!(
        wire.contains(&typed),
        "sent {typed:?}, the device got {wire:?}"
    );
}

/// AC-03: the five events of one action, linked, in time order, each with what
/// AC-03 lists.
fn assert_complete(events: &[Value], b: &Bench, path: Path) {
    let way = b.way;
    let types: Vec<&str> = events.iter().filter_map(|e| e["type"].as_str()).collect();
    assert_eq!(
        types,
        [
            "action.proposed",
            "action.decided",
            "action.approved",
            "action.started",
            "action.finished"
        ],
        "{way:?} {path:?}"
    );
    for e in events {
        assert_eq!(e["action_id"], events[0]["action_id"], "one action");
        assert_eq!(e["connection_id"], way.connection(), "{e}");
    }
    for pair in events.windows(2) {
        assert!(ts_of(&pair[0]) <= ts_of(&pair[1]), "{pair:?}");
    }
    assert_proposal(&events[0], way, path);
    assert_decision(&events[1], way, path);
    assert_approval(&events[2], path);
    assert_sent(&events[3], way, path, &b.wire());
    let end = &events[4]["payload"];
    assert_eq!(
        (&end["status"], &end["exit_code"]),
        (&"succeeded".into(), &0.into())
    );
    assert!(end["output_bytes"].as_u64().is_some_and(|n| n > 0), "{end}");
}

fn run_case(way: Way, path: Path) {
    let d = desk();
    let replies = vec![command_call(way, "c1", path.command()), answer()];
    let b = bench(way, replies, Arc::clone(&d.desk), console());
    b.r.send("look at the board").unwrap();
    if path == Path::Person {
        let card = d.approve(&b.r, 0, false);
        assert_eq!((card.risk.as_str(), card.strong), ("R1", false));
        assert_eq!(
            (card.command.as_str(), card.channel.as_str()),
            (path.command(), way.label())
        );
    }
    assert!(b.r.until(|e| completed_turns(e) == 1), "{way:?} {path:?}");
    let result = &tool_results(&b.r, 1)[0];
    assert!(
        result.1.contains("状态：succeeded，退出码：0"),
        "{result:?}"
    );
    if path == Path::Policy {
        assert!(d.cards().is_empty(), "R0 needs no card");
    }
    let events = action_log(&b.r);
    assert_complete(&events, &b, path);
    let output = output_in_record(&b.r, &events);
    assert!(
        output.contains(path.output()),
        "{way:?} {path:?}: {output:?}"
    );
}

fn console() -> Arc<FakeConsole> {
    FakeConsole::new()
        .with_command("uname -a", "Linux thor 6.1.0 aarch64\r\n")
        .with_command(MKDIR, "mkdir: created directory '/tmp/a'\r\n")
}

#[test]
fn audit_e2e_serial_both_paths_leave_a_complete_audit() {
    run_case(Way::Serial, Path::Policy);
    run_case(Way::Serial, Path::Person);
}

#[test]
fn audit_e2e_ssh_exec_both_paths_leave_a_complete_audit() {
    run_case(Way::Exec, Path::Policy);
    run_case(Way::Exec, Path::Person);
}

#[test]
fn audit_e2e_ssh_terminal_both_paths_leave_a_complete_audit() {
    run_case(Way::Terminal, Path::Policy);
    run_case(Way::Terminal, Path::Person);
}

/// Every `action.*` event of a real run names the conversation that asked, and
/// the hash chain of the log still verifies with the added payload key.
#[test]
fn audit_e2e_the_events_of_a_run_carry_the_conversation_id() {
    let way = Way::Serial;
    let replies = vec![command_call(way, "c1", Path::Policy.command()), answer()];
    let b = bench(way, replies, Arc::clone(&desk().desk), console());
    b.r.send("look at the board").unwrap();
    assert!(b.r.until(|e| completed_turns(e) == 1));

    let id =
        b.r.ai
            .active_id_for(&b.r.key())
            .expect("a conversation is open");
    let events = action_log(&b.r);
    assert_eq!(events.len(), 5, "{events:?}");
    for e in &events {
        assert_eq!(e["payload"]["conversation_id"], id.as_str(), "{e}");
    }
    let text = std::fs::read_to_string(b.r.session.join("events.jsonl")).expect("events");
    assert_eq!(serux_store::hash_chain::verify(&text), Ok(()));
}
