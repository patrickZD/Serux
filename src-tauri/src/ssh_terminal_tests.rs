//! The AI runs a command in the PTY shell the person is using over SSH (T135, spec
//! Q1): the same state machine, markers and write lease as a serial line, with the
//! SSH shell channel as the byte link. The test server puts a fake Linux console
//! behind its shell channel.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, Msg, Server as _, Session as ServerSession};
use russh::{Channel as SshChannel, ChannelId, Pty};
use serux_console::testkit::FakeConsole;
use serux_console::{run_serial, Channel, ConsoleState, Profile, SerialReport, SerialRun};
use serux_policy::{
    AiAction, ApprovalBook, Approved, ConsoleAccepts, Context, Nonce, Outcome, Source, LINUX_SHELL,
};
use serux_transport::ssh::{
    EgressGuard, HostKeyDecision, HostKeyVerifier, HostKeys, KnownHosts, SshAuth, SshLink,
    SshSettings,
};
use serux_transport::ByteLink;
use serux_types::permission::Mode;
use serux_types::secret::WriteBytes;
use serux_types::status::ActionStatus;
use tokio::net::TcpListener;

use super::*;

#[derive(Clone)]
struct Handler {
    console: Arc<FakeConsole>,
}

impl server::Server for Handler {
    type Handler = Self;
    fn new_client(&mut self, _peer: Option<SocketAddr>) -> Self {
        self.clone()
    }
}

impl server::Handler for Handler {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, _password: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        _channel: SshChannel<Msg>,
        reply: server::ChannelOpenHandle,
        _session: &mut ServerSession,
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
        _modes: &[(Pty, u32)],
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        Ok(())
    }

    // The shell: what the console prints is sent to the client as it comes.
    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        let handle = session.handle();
        let mut rx = self.console.subscribe();
        tokio::spawn(async move {
            while let Ok(chunk) = rx.recv().await {
                if handle.data(channel, chunk.bytes.to_vec()).await.is_err() {
                    break;
                }
            }
        });
        self.console.show_entry_prompt();
        Ok(())
    }

    // What the client types goes to the console, as a keyboard would.
    async fn data(
        &mut self,
        _channel: ChannelId,
        data: &[u8],
        _session: &mut ServerSession,
    ) -> Result<(), Self::Error> {
        let _ = self.console.write(WriteBytes::Plain(data.to_vec()));
        Ok(())
    }
}

async fn start(console: Arc<FakeConsole>) -> SocketAddr {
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
    let mut handler = Handler { console };
    tokio::spawn(async move {
        let _ = handler.run_on_socket(config, &listener).await;
    });
    addr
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

fn approved(command: &str) -> Approved<AiAction> {
    let ctx = Context {
        mode: Mode::Auto,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: "act-1".into(),
        connection: "ssh:thor".into(),
        command: command.into(),
    };
    let mut book = ApprovalBook::default();
    let (_, outcome) = book
        .submit(action, Source::Ai, &ctx, Nonce::from_random([6; 16]))
        .expect("submit");
    match outcome {
        Outcome::Approved(a) => a,
        Outcome::Pending(card) => book
            .redeem(&card.action.id, card.nonce.as_str(), true, &ctx)
            .expect("redeem"),
        other => panic!("unexpected {other:?}"),
    }
}

struct NullLog;

impl serux_console::ActionLog for NullLog {
    fn append(&self, _e: serux_console::ActionEvent) -> Result<(), serux_console::AuditFailure> {
        Ok(())
    }
}

/// A session over a real SSH link to the test server, with what the shell prints
/// fed to its state machine, as `stream_to_sink` does for a window.
async fn connected(console: &Arc<FakeConsole>) -> (Sessions, Arc<Session>, std::path::PathBuf) {
    let addr = start(console.clone()).await;
    let dir = std::env::temp_dir().join(format!("serux-ssh-terminal-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let link = SshLink::connect(&settings(addr, dir.join(format!("kh-{addr}"))), 80, 24)
        .await
        .expect("connect");
    let sessions = Sessions::default();
    let as_link: Arc<dyn ByteLink> = link;
    sessions
        .attach("ssh:thor", as_link, Box::new(|| {}))
        .expect("attach");
    let session = sessions.get("ssh:thor").expect("session");
    let mut rx = session.link.subscribe();
    let feed = session.clone();
    tokio::spawn(async move {
        while let Ok(chunk) = rx.recv().await {
            feed.note_output(&chunk.bytes);
        }
    });
    (sessions, session, dir)
}

async fn until_idle(session: &Session) {
    for _ in 0..200 {
        if session.console_state() == ConsoleState::ShellIdle {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!(
        "the shell never reached its prompt: {:?}",
        session.console_state()
    );
}

async fn run_in_terminal(sessions: &Sessions, session: &Session, command: &str) -> SerialReport {
    until_idle(session).await;
    let flag = sessions
        .acquire_ai("ssh:thor", "act-1", command)
        .expect("lease");
    let profile = Profile::linux_posix().expect("profile");
    let report = run_serial(
        approved(command),
        command,
        session.console_state(),
        &*session.link,
        &NullLog,
        SerialRun {
            profile: &profile,
            nonce: "ab12cd34",
            timeout: Duration::from_secs(10),
            grace: Duration::from_secs(1),
            takeover: Some(flag),
            channel: Channel::Terminal,
            sudo: None,
        },
    )
    .await
    .expect("run");
    assert!(sessions.release_ai("ssh:thor", "act-1"));
    report
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
}

#[test]
fn ssh_terminal_channel_exit_codes_zero_one_and_127_come_back_over_the_shell() {
    runtime().block_on(async {
        let console = FakeConsole::new()
            .with_command("uname -a", "Linux thor 6.1.0 aarch64\r\n")
            .with_status("true", "", 0)
            .with_status("false", "", 1);
        let (sessions, session, _dir) = connected(&console).await;

        for (command, status, code) in [
            ("true", ActionStatus::Succeeded, 0),
            ("false", ActionStatus::Failed, 1),
            ("no-such-command", ActionStatus::Failed, 127),
        ] {
            let report = run_in_terminal(&sessions, &session, command).await;
            assert_eq!(report.status, status, "{command}");
            assert_eq!(report.exit_code, Some(code), "{command}");
            assert_eq!(report.channel, Channel::Terminal, "{command}");
        }
    });
}

#[test]
fn ssh_terminal_channel_output_is_clean_and_the_result_names_the_channel() {
    runtime().block_on(async {
        let console = FakeConsole::new().with_command("uname -a", "Linux thor 6.1.0 aarch64\r\n");
        let (sessions, session, _dir) = connected(&console).await;

        let report = run_in_terminal(&sessions, &session, "uname -a").await;

        assert_eq!(report.output, "Linux thor 6.1.0 aarch64\n");
        assert_eq!(report.channel, Channel::Terminal);
    });
}

#[test]
fn ssh_terminal_channel_a_key_of_the_person_is_refused_while_the_ai_holds_the_shell() {
    runtime().block_on(async {
        let console = FakeConsole::new();
        let (sessions, session, _dir) = connected(&console).await;
        until_idle(&session).await;
        let sent_before = console.written().len();

        sessions
            .acquire_ai("ssh:thor", "act-1", "uname -a")
            .expect("lease");
        let kept = sessions
            .write_input("ssh:thor", b"ls".to_vec())
            .expect("input");

        assert!(
            matches!(kept, InputOutcome::Rejected(_)),
            "the key is refused: {kept:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            console.written().len(),
            sent_before,
            "nothing reached the shell"
        );
        assert!(sessions.release_ai("ssh:thor", "act-1"));
    });
}
