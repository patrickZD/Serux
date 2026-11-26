//! `SshLink::exec` against an in-process `russh` server (T127, AC-163, RL-06,
//! RL-09). The server picks what to do from the command text, so each case is
//! one command: exit codes, a signal, a huge output, a hang, a dropped
//! connection, and a shell channel that stays usable meanwhile.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, Msg, Server as _, Session};
use russh::{Channel, ChannelId, Pty, Sig};
use serux_transport::ssh::{
    EgressGuard, ExecControl, ExecLimits, ExecOutcome, HostKeyDecision, HostKeyVerifier, HostKeys,
    KnownHosts, SecretFuture, SshAuth, SshLink, SshSettings,
};
use serux_transport::ByteLink;
use serux_types::frame::Stream;
use serux_types::secret::WriteBytes;
use tokio::net::TcpListener;

const CHUNK: usize = 1024 * 1024;

#[derive(Default)]
struct Seen {
    /// `(command, pty was requested before it)` of every exec request.
    exec_requests: Vec<(String, bool)>,
    pty_requests: usize,
    /// Channels opened for a command; what they receive is stdin, not shell input.
    exec_channels: Vec<ChannelId>,
    /// Everything the client wrote to those channels.
    stdin: Vec<u8>,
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
        _modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        lock(&self.seen).pty_requests += 1;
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

    // The shell channel echoes, so a test can see it still works. A command's
    // channel keeps what it receives as stdin.
    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let mut seen = lock(&self.seen);
        if seen.exec_channels.contains(&channel) {
            seen.stdin.extend_from_slice(data);
        } else {
            session.data(channel, data.to_vec())?;
        }
        Ok(())
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let command = String::from_utf8_lossy(data).into_owned();
        {
            let mut seen = lock(&self.seen);
            let had_pty = seen.pty_requests > 0;
            seen.exec_requests.push((command.clone(), had_pty));
            seen.exec_channels.push(channel);
        }
        session.channel_success(channel)?;
        let handle = session.handle();
        let seen = self.seen.clone();
        tokio::spawn(async move { script(&command, channel, handle, seen).await });
        Ok(())
    }
}

/// What the server does for each command text.
async fn script(command: &str, id: ChannelId, handle: server::Handle, seen: Arc<Mutex<Seen>>) {
    let say = |text: &'static str| handle.data(id, text.as_bytes().to_vec());
    match command {
        "ok" | "code1" | "code127" => {
            let _ = say("out\n").await;
            let _ = handle.extended_data(id, 1, b"err\n".to_vec()).await;
            let code = match command {
                "ok" => 0,
                "code1" => 1,
                _ => 127,
            };
            let _ = handle.exit_status_request(id, code).await;
            let _ = handle.eof(id).await;
            let _ = handle.close(id).await;
        }
        "signal" => {
            let _ = say("started\n").await;
            let _ = handle
                .exit_signal_request(id, Sig::KILL, false, String::new(), String::new())
                .await;
            let _ = handle.eof(id).await;
            let _ = handle.close(id).await;
        }
        "noexit" => {
            let _ = say("no status\n").await;
            let _ = handle.eof(id).await;
            let _ = handle.close(id).await;
        }
        "big" => {
            for i in 0..10u8 {
                let _ = handle.data(id, vec![b'a' + i; CHUNK]).await;
            }
            let _ = handle.exit_status_request(id, 0).await;
            let _ = handle.eof(id).await;
            let _ = handle.close(id).await;
        }
        "ask" => {
            // Like `sudo -S -p`: a prompt on stderr, then a line on stdin.
            let _ = handle.extended_data(id, 1, PROMPT.to_vec()).await;
            let line = wait_for_stdin_line(&seen).await;
            if line.as_deref() == Some(b"right\n".as_slice()) {
                let _ = say("granted\n").await;
                let _ = handle.exit_status_request(id, 0).await;
            } else {
                // A wrong password: ask again, as sudo does.
                let _ = handle.extended_data(id, 1, PROMPT.to_vec()).await;
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            let _ = handle.eof(id).await;
            let _ = handle.close(id).await;
        }
        "hang" => {
            let _ = say("partial").await;
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
        "drop" => {
            let _ = say("half").await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            let _ = handle
                .disconnect(russh::Disconnect::ByApplication, "bye".into(), "en".into())
                .await;
        }
        _ => {}
    }
}

const PROMPT: &[u8] = b"<SRX_SUDO_t1>";

/// The first complete line the client wrote as stdin, within three seconds.
async fn wait_for_stdin_line(seen: &Arc<Mutex<Seen>>) -> Option<Vec<u8>> {
    for _ in 0..150 {
        let stdin = lock(seen).stdin.clone();
        if let Some(end) = stdin.iter().position(|b| *b == b'\n') {
            return Some(stdin[..=end].to_vec());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    None
}

struct Rig {
    addr: SocketAddr,
    seen: Arc<Mutex<Seen>>,
}

async fn start() -> Rig {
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
    Rig { addr, seen }
}

fn settings(addr: SocketAddr) -> SshSettings {
    let verifier: HostKeyVerifier = Arc::new(|_| Box::pin(async { HostKeyDecision::Trust }));
    let path = std::env::temp_dir().join(format!(
        "serux-test-known-hosts-exec-{}-{}",
        std::process::id(),
        std::thread::current()
            .name()
            .unwrap_or("t")
            .replace("::", "-")
    ));
    let _ = std::fs::remove_file(&path);
    SshSettings::new(
        addr,
        "tester",
        SshAuth::password(WriteBytes::secret(b"not-a-real-password".to_vec())),
        HostKeys::new(KnownHosts::at(path), verifier),
        EgressGuard::allow_all(),
    )
}

fn limits() -> ExecLimits {
    ExecLimits {
        timeout: Duration::from_secs(8),
        max_output: 64 * 1024,
    }
}

async fn connect(rig: &Rig) -> Arc<SshLink> {
    SshLink::connect(&settings(rig.addr), 80, 24)
        .await
        .expect("connect")
}

#[tokio::test]
async fn ssh_exec_exit_code_zero_with_stdout_and_stderr_apart() {
    let rig = start().await;
    let link = connect(&rig).await;
    let r = link.exec("ok", limits()).await.expect("exec");
    assert_eq!(r.outcome, ExecOutcome::Exited(0));
    assert_eq!(r.stdout.head, b"out\n");
    assert_eq!(r.stderr.head, b"err\n");
    assert_eq!(r.stdout.omitted, 0);
}

#[tokio::test]
async fn ssh_exec_non_zero_exit_codes_are_reported_as_they_are() {
    let rig = start().await;
    let link = connect(&rig).await;
    for (command, code) in [("code1", 1), ("code127", 127)] {
        let r = link.exec(command, limits()).await.expect("exec");
        assert_eq!(r.outcome, ExecOutcome::Exited(code), "{command}");
    }
}

#[tokio::test]
async fn ssh_exec_ending_by_signal_is_not_an_exit_code() {
    let rig = start().await;
    let link = connect(&rig).await;
    let r = link.exec("signal", limits()).await.expect("exec");
    assert!(
        matches!(r.outcome, ExecOutcome::Signaled(ref name) if name.contains("KILL")),
        "{:?}",
        r.outcome
    );
}

#[tokio::test]
async fn ssh_exec_without_exit_status_is_unknown_never_zero() {
    let rig = start().await;
    let link = connect(&rig).await;
    let r = link.exec("noexit", limits()).await.expect("exec");
    assert_eq!(r.outcome, ExecOutcome::Unknown);
    assert_eq!(r.stdout.head, b"no status\n");
}

#[tokio::test]
async fn ssh_exec_asks_for_no_pty() {
    let rig = start().await;
    let link = connect(&rig).await;
    // The shell channel asked for its PTY first; the exec channel must not add one.
    // The shell's request has no reply, so wait until the server has seen it.
    for _ in 0..200 {
        if lock(&rig.seen).pty_requests > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let before = lock(&rig.seen).pty_requests;
    assert_eq!(before, 1);
    link.exec("ok", limits()).await.expect("exec");
    let seen = lock(&rig.seen);
    assert_eq!(seen.pty_requests, before);
    assert_eq!(seen.exec_requests, vec![("ok".to_owned(), true)]);
}

#[tokio::test]
async fn ssh_exec_ten_megabytes_keeps_head_and_tail_and_counts_the_rest() {
    let rig = start().await;
    let link = connect(&rig).await;
    let r = link.exec("big", limits()).await.expect("exec");
    assert_eq!(r.outcome, ExecOutcome::Exited(0));
    let kept = (r.stdout.head.len() + r.stdout.tail.len()) as u64;
    assert!(kept <= 64 * 1024, "kept {kept}");
    assert_eq!(kept + r.stdout.omitted, 10 * CHUNK as u64);
    assert!(r.stdout.head.iter().all(|b| *b == b'a'));
    assert!(r.stdout.tail.iter().all(|b| *b == b'j'));
}

#[tokio::test]
async fn ssh_exec_with_hands_over_every_chunk_while_the_result_keeps_the_ends() {
    let rig = start().await;
    let link = connect(&rig).await;
    let mut seen = Vec::new();
    let r = link
        .exec_with("big", limits(), &mut |stream, bytes| {
            seen.push((stream, bytes.len()));
        })
        .await
        .expect("exec");
    let delivered: usize = seen.iter().map(|(_, n)| n).sum();
    assert_eq!(delivered, 10 * CHUNK);
    assert!(seen.iter().all(|(s, _)| *s == Stream::Stdout));
    assert!(r.stdout.head.len() + r.stdout.tail.len() <= 64 * 1024);
}

#[tokio::test]
async fn ssh_exec_timeout_is_timed_out_and_keeps_what_arrived() {
    let rig = start().await;
    let link = connect(&rig).await;
    let short = ExecLimits {
        timeout: Duration::from_millis(400),
        max_output: 1024,
    };
    let r = link.exec("hang", short).await.expect("exec");
    assert_eq!(r.outcome, ExecOutcome::TimedOut);
    assert_eq!(r.stdout.head, b"partial");
}

#[tokio::test]
async fn ssh_exec_connection_lost_midway_is_unknown() {
    let rig = start().await;
    let link = connect(&rig).await;
    let r = link.exec("drop", limits()).await.expect("exec");
    assert_eq!(r.outcome, ExecOutcome::Unknown);
    assert_eq!(r.stdout.head, b"half");
}

#[tokio::test]
async fn ssh_exec_leaves_the_shell_channel_working() {
    let rig = start().await;
    let link = connect(&rig).await;
    let mut rx = link.subscribe();
    link.exec("ok", limits()).await.expect("exec");
    link.write(WriteBytes::Plain(b"ls\n".to_vec()))
        .expect("write");
    let chunk = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("the shell echoes in time")
        .expect("a chunk");
    assert_eq!(&chunk.bytes[..], b"ls\n");
}

#[tokio::test]
async fn ssh_exec_on_a_closed_link_is_refused() {
    let rig = start().await;
    let link = connect(&rig).await;
    link.close().await;
    assert!(link.exec("ok", limits()).await.is_err());
}

/// Asks for the secret at the first prompt and stops at the second one.
fn answer_first_prompt_only(
    prompts: &mut u32,
) -> impl FnMut(Stream, &[u8]) -> ExecControl + Send + '_ {
    move |stream, bytes| {
        if stream != Stream::Stderr || !bytes.windows(PROMPT.len()).any(|w| w == PROMPT) {
            return ExecControl::Continue;
        }
        *prompts += 1;
        if *prompts == 1 {
            ExecControl::NeedSecret
        } else {
            ExecControl::Stop
        }
    }
}

fn secret_after(delay: Duration, text: &'static [u8]) -> impl FnMut() -> SecretFuture + Send {
    move || {
        Box::pin(async move {
            tokio::time::sleep(delay).await;
            Some(WriteBytes::secret(text.to_vec()))
        })
    }
}

#[tokio::test]
async fn ssh_exec_driven_writes_the_secret_to_stdin_when_asked() {
    let rig = start().await;
    let link = connect(&rig).await;
    let mut prompts = 0;
    let r = link
        .exec_driven(
            "ask",
            limits(),
            &mut answer_first_prompt_only(&mut prompts),
            &mut secret_after(Duration::ZERO, b"right\n"),
        )
        .await
        .expect("exec");
    assert_eq!(r.outcome, ExecOutcome::Exited(0));
    assert_eq!(r.stdout.head, b"granted\n");
    assert_eq!(lock(&rig.seen).stdin, b"right\n");
}

#[tokio::test]
async fn ssh_exec_driven_stop_closes_the_channel_and_says_it_was_stopped() {
    let rig = start().await;
    let link = connect(&rig).await;
    let mut prompts = 0;
    let r = link
        .exec_driven(
            "ask",
            limits(),
            &mut answer_first_prompt_only(&mut prompts),
            &mut secret_after(Duration::ZERO, b"wrong\n"),
        )
        .await
        .expect("exec");
    assert_eq!(r.outcome, ExecOutcome::Stopped);
    assert_eq!(prompts, 2);
}

#[tokio::test]
async fn ssh_exec_driven_without_a_secret_stops_and_writes_nothing() {
    let rig = start().await;
    let link = connect(&rig).await;
    let mut prompts = 0;
    let r = link
        .exec_driven(
            "ask",
            limits(),
            &mut answer_first_prompt_only(&mut prompts),
            &mut || Box::pin(async { None }),
        )
        .await
        .expect("exec");
    assert_eq!(r.outcome, ExecOutcome::Stopped);
    assert!(lock(&rig.seen).stdin.is_empty());
}

#[tokio::test]
async fn ssh_exec_driven_time_spent_waiting_for_the_secret_does_not_count_against_the_timeout() {
    let rig = start().await;
    let link = connect(&rig).await;
    let short = ExecLimits {
        timeout: Duration::from_millis(400),
        max_output: 1024,
    };
    let mut prompts = 0;
    let r = link
        .exec_driven(
            "ask",
            short,
            &mut answer_first_prompt_only(&mut prompts),
            &mut secret_after(Duration::from_millis(700), b"right\n"),
        )
        .await
        .expect("exec");
    assert_eq!(r.outcome, ExecOutcome::Exited(0));
}
