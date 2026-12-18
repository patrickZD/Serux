//! T150, AC-04 (v0.3), RL-03: one canary password goes through an SSH login, a
//! serial `login` the model asks for, and `sudo` on an SSH exec channel, in one
//! session; in between the model reads the serial terminal and runs a command
//! over SSH. Each connection is talked to in its own tab's conversation
//! (ADR-0062 B2): the serial tab logs in and reads, the SSH tab runs. Afterwards no model request body, no file of
//! the session directory or of the conversation directory, and nothing the
//! window was told or can load holds the canary in any spelling (plain, case,
//! hex, base64; `ai_canary::spellings`).
//!
//! What this cannot run (T150 record in `tasks/v0.3/todo.md`): sudo on a serial
//! console does not exist yet, and the app does not fill the sudo password of a
//! model's command (`run_ssh_exec` gets `None`, DESIGN.md 4.9.2 T137 notes). The
//! sudo step drives the executor the app would call, `run_ssh_exec` with
//! `SudoSupport`, into the same session's audit and record.
//!
//! A child of `ai_exec_e2e`, so it reuses its rig, consoles and SSH set-up.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serux_console::testkit::FakeConsole;
use serux_console::{
    password_line, run_ssh_exec, Channel as WireChannel, ConsoleState, ExecReport, SendPlan,
    SudoSupport,
};
use serux_llm::Reply;
use serux_policy::{
    AiAction, ApprovalBook, Approved, ConsoleAccepts, Context, Nonce, Outcome, Source, LINUX_SHELL,
};
use serux_store::meta::{read_meta, write_meta, CredentialRef};
use serux_transport::ssh::{ExecLimits, SecretFuture, SshLink};
use serux_types::ids::ConnectionId;
use serux_types::permission::Mode;
use serux_types::secret::WriteBytes;
use serux_types::status::ActionStatus;
use time::OffsetDateTime;

use super::super::ai_canary::{files_under, hits_of, Item};
use super::super::{answer, completed_turns, private_endpoint, rig_with, Rig};
use super::audit_e2e::{action_log, desk, open_serial_line, wait, Desk, Way};
use super::login_e2e::{give, login_call};
use super::{calls, register_ssh, tool_results, CONSOLE, SSH_ID};
use crate::ai_commands::Env;
use crate::audit_queue::ActionAudit;
use crate::exec_e2e::{login_settings, start_server, Server, SUDO_PASSWORD};
use crate::term_model::TermModel;

/// The test server's sudo takes this password, so it is the canary of every step.
const CANARY: &str = SUDO_PASSWORD;
const LOGIN_REF: &str = "cred://thor-a/ssh-login";
const SUDO: &str = "sudo systemctl restart ssh";

fn read_call(id: &'static str) -> Reply {
    let input = serde_json::json!({"connection": CONSOLE, "view": "lines", "last_n": 20});
    calls(&[(id, "read_terminal", input.to_string())])
}

fn ssh_call(id: &'static str, command: &str) -> Reply {
    super::audit_e2e::command_call(Way::Exec, id, command)
}

/// The SSH login: the password is kept in the credential store under the
/// device's login reference and logs in to the test server.
fn ssh_login(r: &Rig) -> (Server, Arc<SshLink>) {
    let reference = CredentialRef::parse(LOGIN_REF).expect("reference");
    let secret = WriteBytes::secret(CANARY.as_bytes().to_vec());
    r.env.vault.save(&reference, &secret).expect("save");
    let mut meta = read_meta(&r.session).expect("meta");
    for c in &mut meta.connections {
        if c.id.to_string() == SSH_ID {
            c.credential_ref = Some(reference.clone());
        }
    }
    write_meta(&r.session, &meta).expect("meta");
    let server = r.rt.block_on(start_server());
    let hosts = r.env.home().join("known_hosts");
    let settings = login_settings(server.addr, hosts, CANARY);
    let link =
        r.rt.block_on(SshLink::connect(&settings, 80, 24))
            .expect("connect");
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-a", SSH_ID));
    register_ssh(r, Arc::clone(&link));
    (server, link)
}

/// The person's approval of `command`, as a click on its card would give it.
fn approved(command: &str) -> Approved<AiAction> {
    let ctx = Context {
        mode: Mode::Ask,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: "act-sudo".into(),
        connection: SSH_ID.into(),
        command: command.into(),
    };
    let mut book = ApprovalBook::default();
    let (_, outcome) = book
        .submit(action, Source::Ai, &ctx, Nonce::from_random([7; 16]))
        .expect("submit");
    match outcome {
        Outcome::Pending(card) => book
            .redeem(&card.action.id, card.nonce.as_str(), true, &ctx)
            .expect("the person approves"),
        Outcome::Approved(a) => a,
        other => panic!("{command}: {other:?}"),
    }
}

/// `sudo` on the exec channel with the canary as its password, into the
/// session's audit and record, as `AiExec::run_exec` would run it with
/// `SudoSupport`.
fn exec_sudo(r: &Rig, link: &SshLink) -> ExecReport {
    let audit = ActionAudit {
        sink: &r.env.sessions,
        device: "thor-a",
        conversation: None,
        linked: false,
    };
    let id: ConnectionId = SSH_ID.parse().expect("id");
    let sessions = &r.env.sessions;
    let mut on_output = |stream, bytes: &[u8]| {
        let now = OffsetDateTime::now_utc();
        sessions.record_exec("thor-a", &id, "act-sudo", stream, now, bytes);
    };
    let mut ask = || -> SecretFuture { Box::pin(async { Some(password_line(CANARY.as_bytes())) }) };
    let plan = SendPlan {
        channel: WireChannel::Exec,
        wire: SUDO.as_bytes().to_vec(),
        sent_text: SUDO.to_owned(),
        write_owner: "ai".into(),
    };
    let limits = ExecLimits {
        timeout: Duration::from_secs(20),
        max_output: 4096,
    };
    let sudo = SudoSupport {
        nonce: "n0nce1",
        password: &mut ask,
    };
    let run = run_ssh_exec(
        approved(SUDO),
        plan,
        link,
        &audit,
        limits,
        &mut on_output,
        Some(sudo),
    );
    r.rt.block_on(run).expect("run")
}

struct Flow {
    r: Rig,
    desk: Desk,
    console: Arc<FakeConsole>,
    server: Server,
    sudo: ExecReport,
}

/// SSH login, then the serial tab's turn (`login`, a read of the serial
/// terminal), the SSH tab's turn (a command over SSH exec), then sudo on SSH
/// exec.
fn run_flow() -> Flow {
    let desk = desk();
    let replies = vec![
        login_call("l1"),
        read_call("r1"),
        answer(),
        ssh_call("c1", "uname -a"),
        answer(),
    ];
    let r = rig_with(replies, desk.desk.clone());
    private_endpoint(&r);
    let console = FakeConsole::new()
        .with_login(CANARY)
        .with_command("uname -a", "Linux thor 6.1.0 aarch64\r\n");
    let session = open_serial_line(&r, &console);
    wait(&r, "the login prompt", || {
        session.console_state() == ConsoleState::LoginPrompt
    });
    give(&r, CANARY, Arc::new(Mutex::new(None)));
    let (server, link) = ssh_login(&r);

    r.bind(CONSOLE);
    r.send("log in to the board and look around").unwrap();
    let card = desk.approve(&r, 0, false);
    assert_eq!(
        (card.channel.as_str(), card.risk.as_str()),
        ("serial", "R1")
    );
    assert!(r.until(|e| completed_turns(e) == 1), "the serial turn");
    r.bind(SSH_ID);
    r.send("and what kernel does it run?").unwrap();
    assert!(r.until(|e| completed_turns(e) == 2), "the SSH turn");
    let sudo = exec_sudo(&r, &link);
    Flow {
        r,
        desk,
        console,
        server,
        sudo,
    }
}

/// Every step really handled the canary, so a zero count is not an empty run.
fn assert_flow_was_real(f: &Flow) {
    let seen = f.server.seen.lock().unwrap();
    assert_eq!(seen.login_passwords, [CANARY], "the SSH login used it");
    assert!(seen
        .exec_requests
        .iter()
        .any(|c| c.starts_with("sudo -S -p ")));
    drop(seen);
    let typed = String::from_utf8_lossy(&f.console.written()).into_owned();
    assert!(typed.contains(CANARY), "the serial login typed it");
    assert_eq!(f.sudo.status, ActionStatus::Succeeded, "sudo took it");
    let requests = f.r.adapter.requests().len();
    assert_eq!(requests, 5, "login, read, answer; run, answer");
    let login = &tool_results(&f.r, 1)[0].1;
    assert!(login.contains("状态：succeeded"), "{login}");
    let read = &tool_results(&f.r, 2)[0].1;
    assert!(
        read.contains("root@thor"),
        "the model read the shell: {read}"
    );
    let ran = &tool_results(&f.r, 4)[0].1;
    assert!(ran.contains("Linux thor 6.1.0"), "{ran}");
    let kinds: Vec<String> = action_log(&f.r)
        .iter()
        .filter_map(|e| e["payload"]["kind"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(kinds, ["login", "run_command"], "{kinds:?}");
    let events = std::fs::read_to_string(f.r.session.join("events.jsonl")).expect("events");
    assert!(
        events.contains("credential.filled"),
        "the login fill is audited"
    );
    assert!(
        events.contains("rewritten_from"),
        "the sudo rewrite is audited"
    );
}

/// What the window was told and can load: the AI events, the snapshots of
/// both tabs' conversations, the approval cards, and the serial terminal's
/// screen.
fn window(f: &Flow) -> Vec<Item> {
    let events = f.r.events.0.lock().unwrap().clone();
    let mut out: Vec<Item> = events
        .iter()
        .enumerate()
        .map(|(i, e)| Item {
            name: format!("window event {i}"),
            text: serde_json::to_string(e).expect("event"),
        })
        .collect();
    let snapshot = |id: &str| {
        let conversation = f.r.ai.conversation_for(&Some(id.to_owned()));
        let snapshot = conversation.expect("the tab is open").snapshot();
        serde_json::to_string(&snapshot).expect("snapshot")
    };
    let screen = f.r.env.sessions.models().screen("thor-a", CONSOLE);
    let screen = screen.map(|s| s.snapshot.text()).unwrap_or_default();
    for (name, text) in [
        ("serial tab snapshot", snapshot(CONSOLE)),
        ("SSH tab snapshot", snapshot(SSH_ID)),
        ("approval cards", f.desk.window_text()),
        ("serial screen", screen),
    ] {
        out.push(Item {
            name: name.into(),
            text,
        });
    }
    out
}

#[test]
fn canary_e2e_a_password_through_ssh_login_serial_login_and_sudo_is_in_no_request_file_or_window() {
    let f = run_flow();
    f.r.env
        .sessions
        .flush("thor-a", OffsetDateTime::now_utc())
        .expect("flush");
    assert_flow_was_real(&f);
    let planted = [Item {
        name: "planted".into(),
        text: format!("x{CANARY}y"),
    }];
    assert!(
        !hits_of(&[CANARY], &planted).is_empty(),
        "the scan finds it"
    );

    let requests: Vec<Item> = (f.r.adapter.requests().iter().enumerate())
        .map(|(i, q)| Item {
            name: format!("request {i}"),
            text: format!("{q:?}"),
        })
        .collect();
    let session = files_under(&f.r.session);
    let holds = |file: &str, text: &str| {
        let found = session.iter().find(|i| i.name.starts_with(file));
        found.is_some_and(|i| i.text.contains(text))
    };
    assert!(
        holds("conn-com-", "Password:"),
        "the serial record is scanned"
    );
    assert!(
        holds("conn-ssh-", "restarted"),
        "the sudo output is scanned"
    );
    let groups = [
        ("requests", requests),
        ("session", session),
        (
            "conversations",
            files_under(&f.r.env.home().join("conversations")),
        ),
        ("window", window(&f)),
    ];
    for (what, items) in &groups {
        assert!(!items.is_empty(), "{what} has items");
        assert_eq!(hits_of(&[CANARY], items), Vec::<String>::new(), "{what}");
    }
}
