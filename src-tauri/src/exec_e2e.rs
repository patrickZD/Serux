//! One approved command through the whole chain on an in-process SSH server
//! (T128, AC-162, AC-163 first half, AC-172): audit before the command starts,
//! exec channel, output in the connection log, the result for the model, and
//! `read_action_output` for the part that was left out.
//!
//! The server and the client share one single-threaded runtime.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, Msg, Server as _, Session};
use russh::{Channel, ChannelId};
use serux_agent::tools::{
    action_output_window, exec_output, ExecOutcome as ModelOutcome, OutputWindow, StreamEnds,
};
use serux_console::{run_ssh_exec, Channel as WireChannel, ExecReport, SendPlan};
use serux_llm::{RedactError, Redactor};
use serux_policy::{
    AiAction, ApprovalBook, ConsoleAccepts, Context, Nonce, Outcome, Source, LINUX_SHELL,
};
use serux_store::action_output::read_action_output;
use serux_store::meta::{ConnectionConfig, DeviceSnapshot};
use serux_transport::ssh::{
    EgressGuard, ExecLimits, HostKeyDecision, HostKeyVerifier, HostKeys, KnownHosts, SshAuth,
    SshLink, SshSettings,
};
use serux_types::ids::{ConnectionId, DeviceId};
use serux_types::permission::Mode;
use serux_types::secret::WriteBytes;
use serux_types::status::ActionStatus;
use time::macros::datetime;
use time::OffsetDateTime;
use tokio::net::TcpListener;

use crate::audit_queue::{ActionAudit, AuditError, AuditSink};
use crate::device_session::{DeviceSessions, NewConnection};

const CANARY: &str = "CANARY-exec-token-7c41";
/// 4000 lines of `LINE_BYTES` bytes, with the canary in the middle.
const LINES: usize = 4000;
const LINE_BYTES: usize = 19;

#[derive(Default)]
struct Seen {
    exec_requests: Vec<String>,
}

#[derive(Clone)]
struct Handler {
    seen: Arc<Mutex<Seen>>,
}

impl server::Server for Handler {
    type Handler = Self;
    fn new_client(&mut self, _peer: Option<SocketAddr>) -> Self {
        self.clone()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl server::Handler for Handler {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, _password: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _term: &str,
        _col_width: u32,
        _row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        Ok(())
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let command = String::from_utf8_lossy(data).into_owned();
        lock(&self.seen).exec_requests.push(command.clone());
        session.channel_success(channel)?;
        let handle = session.handle();
        tokio::spawn(async move {
            if command == "dump" {
                for i in 0..LINES {
                    let line = if i == LINES / 2 {
                        format!("token={CANARY}\n")
                    } else {
                        format!("line {i:05} of dump\n")
                    };
                    let _ = handle.data(channel, line.into_bytes()).await;
                }
                let _ = handle
                    .extended_data(channel, 1, b"warning: done\n".to_vec())
                    .await;
                let _ = handle.exit_status_request(channel, 0).await;
            }
            let _ = handle.eof(channel).await;
            let _ = handle.close(channel).await;
        });
        Ok(())
    }
}

struct Server {
    addr: SocketAddr,
    seen: Arc<Mutex<Seen>>,
}

async fn start_server() -> Server {
    let mut rng = rand::rng();
    let key = PrivateKey::random(&mut rng, Algorithm::Ed25519).expect("a host key");
    let config = Arc::new(server::Config {
        keys: vec![key],
        auth_rejection_time: Duration::from_millis(0),
        auth_rejection_time_initial: Some(Duration::from_millis(0)),
        inactivity_timeout: Some(Duration::from_secs(60)),
        ..Default::default()
    });
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
    let addr = listener.local_addr().expect("address");
    let seen = Arc::new(Mutex::new(Seen::default()));
    let mut handler = Handler { seen: seen.clone() };
    tokio::spawn(async move {
        let _ = handler.run_on_socket(config, &listener).await;
    });
    Server { addr, seen }
}

fn settings(addr: SocketAddr, known_hosts: PathBuf) -> SshSettings {
    let verifier: HostKeyVerifier = Arc::new(|_| Box::pin(async { HostKeyDecision::Trust }));
    SshSettings::new(
        addr,
        "tester",
        SshAuth::password(WriteBytes::secret(b"not-a-real-password".to_vec())),
        HostKeys::new(KnownHosts::at(known_hosts), verifier),
        EgressGuard::allow_all(),
    )
}

/// Replaces the canary, as the real redactor would replace a known value.
struct CanaryRedactor;

impl Redactor for CanaryRedactor {
    fn redact(&self, raw: &str) -> Result<String, RedactError> {
        Ok(raw.replace(CANARY, "[已脱敏]"))
    }
}

struct TempHome(PathBuf);

impl TempHome {
    fn new(tag: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("serux-exec-e2e-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("temp home");
        Self(path)
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn at(second: i64) -> OffsetDateTime {
    datetime!(2026-11-26 10:00:00 UTC) + time::Duration::seconds(second)
}

fn device() -> DeviceSnapshot {
    DeviceSnapshot {
        id: DeviceId::new("thor-a").expect("id"),
        name: "Thor A".into(),
        model_no: None,
        software_version: None,
        tags: vec![],
    }
}

fn connection() -> NewConnection {
    NewConnection {
        id: "ssh:127-0-0-1".parse().expect("id"),
        display_name: "127.0.0.1".into(),
        config: ConnectionConfig::Ssh {
            host: "127.0.0.1".into(),
            port: 22,
            user: "tester".into(),
            auth: "password".into(),
        },
    }
}

fn approved(command: &str) -> serux_policy::Approved<AiAction> {
    let ctx = Context {
        mode: Mode::Auto,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: "act-1".into(),
        connection: "ssh:127-0-0-1".into(),
        command: command.into(),
    };
    // `dump` is not in the table, so it asks; approve it as the person would.
    let mut book = ApprovalBook::default();
    let (_, outcome) = book
        .submit(action, Source::Ai, &ctx, Nonce::from_random([9; 16]))
        .expect("submit");
    match outcome {
        Outcome::Pending(card) => book
            .redeem(&card.action.id, card.nonce.as_str(), true, &ctx)
            .expect("redeem"),
        Outcome::Approved(a) => a,
        other => panic!("{command}: unexpected {other:?}"),
    }
}

fn plan(command: &str) -> SendPlan {
    SendPlan {
        channel: WireChannel::Exec,
        wire: command.as_bytes().to_vec(),
        sent_text: command.to_owned(),
        write_owner: "ai".into(),
    }
}

fn limits() -> ExecLimits {
    ExecLimits {
        timeout: Duration::from_secs(20),
        max_output: 4096,
    }
}

fn ends(c: &serux_transport::ssh::Captured) -> StreamEnds {
    StreamEnds {
        head: c.head.clone(),
        tail: c.tail.clone(),
        omitted: c.omitted,
    }
}

fn model_outcome(report: &ExecReport) -> ModelOutcome {
    let result = report.result.as_ref().expect("the channel ran");
    ModelOutcome {
        action_id: report.action_id.clone(),
        connection: "ssh:127-0-0-1".into(),
        status: report.status,
        exit_code: report.exit_code,
        reason: report.reason.clone(),
        stdout: ends(&result.stdout),
        stderr: ends(&result.stderr),
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
}

#[test]
fn exec_e2e_an_approved_command_is_audited_run_recorded_and_readable() {
    let home = TempHome::new("chain");
    let rt = runtime();
    rt.block_on(async {
        let server = start_server().await;
        let sessions = Arc::new(DeviceSessions::new(home.0.clone()));
        let dir = sessions.open(&device(), connection(), at(0)).expect("open");
        let id: ConnectionId = "ssh:127-0-0-1".parse().expect("id");
        let link = SshLink::connect(&settings(server.addr, home.0.join("kh")), 80, 24)
            .await
            .expect("connect");

        let audit = ActionAudit {
            sink: &*sessions,
            device: "thor-a",
        };
        let report = run_ssh_exec(
            approved("dump"),
            plan("dump"),
            &*link,
            &audit,
            limits(),
            &mut |stream, bytes| {
                sessions.record_exec("thor-a", &id, "act-1", stream, at(1), bytes);
            },
        )
        .await
        .expect("run");
        sessions.flush("thor-a", at(2)).expect("flush");

        assert_eq!(report.status, ActionStatus::Succeeded);
        assert_eq!(report.exit_code, Some(0));
        assert!(report.finish_audited);
        check_audit(&dir);
        check_recording(&dir);
        check_model_results(&dir, &report);
    });
}

fn check_audit(dir: &std::path::Path) {
    let text = std::fs::read_to_string(dir.join("events.jsonl")).expect("events");
    let kinds: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).expect("event"))
        .filter(|e: &serde_json::Value| {
            e["type"].as_str().is_some_and(|t| t.starts_with("action."))
        })
        .collect();
    let names: Vec<&str> = kinds.iter().map(|e| e["type"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["action.approved", "action.started", "action.finished"]
    );
    assert!(kinds.iter().all(|e| e["action_id"] == "act-1"));
    let finished = &kinds[2]["payload"];
    assert_eq!(finished["status"], "succeeded");
    assert_eq!(finished["exit_code"], 0);
    assert!(finished["output_bytes"].as_u64().unwrap() > 60_000);
    assert!(finished["truncated_bytes"].as_u64().unwrap() > 0);
    // The audit keeps the counts, not the output.
    assert!(!text.contains(CANARY));
    assert!(!text.contains("line 00001 of dump"));
}

fn check_recording(dir: &std::path::Path) {
    let log = std::fs::read(dir.join("conn-ssh-127-0-0-1.jsonl")).expect("log");
    let all = read_action_output(log.as_slice(), "act-1", 0, usize::MAX).expect("read");
    assert!(!all.has_more);
    let text = String::from_utf8(all.bytes).expect("utf8");
    assert!(text.starts_with("line 00000 of dump\n"));
    assert!(text.contains(CANARY), "the log keeps the raw bytes (RL-16)");
}

fn check_model_results(dir: &std::path::Path, report: &ExecReport) {
    let result = exec_output(&model_outcome(report), &CanaryRedactor, 16 * 1024);
    assert!(!result.is_error);
    assert!(result.text.contains("状态：succeeded，退出码：0"));
    assert!(result.text.contains("read_action_output"));
    assert!(result.truncated_bytes > 0);
    assert!(result.text.len() <= 16 * 1024);

    // The model reads the middle: the canary is there, redacted on the way out.
    let log = std::fs::read(dir.join("conn-ssh-127-0-0-1.jsonl")).expect("log");
    let middle = (LINES / 2 * LINE_BYTES - 100) as u64;
    let window = read_action_output(log.as_slice(), "act-1", middle, 400).expect("window");
    let shown = action_output_window(
        &OutputWindow {
            action_id: "act-1".into(),
            connection: "ssh:127-0-0-1".into(),
            bytes: window.bytes,
            offset: window.offset,
            total_bytes: window.total_bytes,
            has_more: window.has_more,
        },
        &CanaryRedactor,
        16 * 1024,
    );
    assert!(shown.text.contains("[已脱敏]"), "{}", shown.text);
    assert!(!shown.text.contains(CANARY));
}

/// An audit sink that cannot write.
struct BrokenSink;

impl AuditSink for BrokenSink {
    fn append(
        &self,
        _device: &str,
        _entry: crate::audit_queue::AuditEntry,
    ) -> Result<(), AuditError> {
        Err(AuditError::Failed)
    }
}

#[test]
fn exec_e2e_without_an_audit_record_the_server_gets_no_command() {
    let home = TempHome::new("no-audit");
    let rt = runtime();
    rt.block_on(async {
        let server = start_server().await;
        let link = SshLink::connect(&settings(server.addr, home.0.join("kh")), 80, 24)
            .await
            .expect("connect");
        let audit = ActionAudit {
            sink: &BrokenSink,
            device: "thor-a",
        };

        let outcome = run_ssh_exec(
            approved("dump"),
            plan("dump"),
            &*link,
            &audit,
            limits(),
            &mut |_, _| {},
        )
        .await;

        assert!(matches!(outcome, Err(serux_console::ExecError::Audit)));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(lock(&server.seen).exec_requests.is_empty());
    });
}
