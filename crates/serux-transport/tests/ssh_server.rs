//! `SshLink` against an in-process `russh` server (T29, F-SSH-03).
//!
//! The server lives in this process and listens on a loopback port that the
//! operating system picks, so the test needs no network, no OpenSSH and no
//! fixed port. It records what the client did (the PTY request, each window
//! size, every byte received) so the test can check the client's behaviour
//! and not only what the client printed.
//!
//! Authentication here is "accept anything": T30 tests the authentication
//! methods and T31 tests host keys. This file is about the channel.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use russh::keys::{ssh_key, Algorithm, PrivateKey};
use russh::server::{self, Auth, Msg, Server as _, Session};
use russh::{Channel, ChannelId, Pty};
use serux_transport::ssh::{
    HostKeyDecision, HostKeyVerifier, HostKeys, KnownHosts, SshAuth, SshError, SshLink, SshSettings,
};
use serux_transport::{ByteLink, LinkState};
use serux_types::secret::WriteBytes;
use tokio::net::TcpListener;
use tokio::sync::broadcast::error::TryRecvError;

/// What the server saw. Shared with the test through an `Arc`.
#[derive(Default)]
pub struct Seen {
    /// Every byte the client sent on the shell channel, in order.
    pub received: Vec<u8>,
    /// `(term, cols, rows)` of each PTY request.
    pub pty_requests: Vec<(String, u32, u32)>,
    /// `(cols, rows)` of each window-change request, in order.
    pub window_changes: Vec<(u32, u32)>,
    pub shell_requests: usize,
    pub connections: usize,
}

/// What the server does with the shell channel.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Behaviour {
    /// Send every received byte back.
    Echo,
    /// Say nothing. Tests push output with `TestServer::say`.
    Silent,
}

pub struct TestServer {
    pub addr: SocketAddr,
    pub seen: Arc<Mutex<Seen>>,
    /// The first shell channel, once the client has opened one.
    channel: Arc<Mutex<Option<(ChannelId, server::Handle)>>>,
    runtime: tokio::runtime::Handle,
    shutdown: Arc<tokio::sync::Notify>,
}

#[derive(Clone)]
struct Handler {
    seen: Arc<Mutex<Seen>>,
    channel: Arc<Mutex<Option<(ChannelId, server::Handle)>>>,
    behaviour: Behaviour,
}

impl server::Server for Handler {
    type Handler = Self;
    fn new_client(&mut self, _peer: Option<SocketAddr>) -> Self {
        lock(&self.seen).connections += 1;
        self.clone()
    }
}

impl server::Handler for Handler {
    type Error = russh::Error;

    async fn auth_none(&mut self, _user: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }

    async fn auth_password(&mut self, _user: &str, _password: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        *lock(&self.channel) = Some((channel.id(), session.handle()));
        reply.accept().await;
        Ok(())
    }

    async fn pty_request(
        &mut self,
        channel: ChannelId,
        term: &str,
        col_width: u32,
        row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _modes: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        lock(&self.seen)
            .pty_requests
            .push((term.to_owned(), col_width, row_height));
        session.channel_success(channel)?;
        Ok(())
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        lock(&self.seen).shell_requests += 1;
        session.channel_success(channel)?;
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        _channel: ChannelId,
        col_width: u32,
        row_height: u32,
        _pix_width: u32,
        _pix_height: u32,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        lock(&self.seen)
            .window_changes
            .push((col_width, row_height));
        Ok(())
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        lock(&self.seen).received.extend_from_slice(data);
        if self.behaviour == Behaviour::Echo {
            session.data(channel, data.to_vec())?;
        }
        Ok(())
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl TestServer {
    /// Start a server on a free loopback port.
    pub async fn start(behaviour: Behaviour) -> Self {
        let mut rng = rand::rng();
        let key = PrivateKey::random(&mut rng, Algorithm::Ed25519).expect("a host key");
        let config = Arc::new(server::Config {
            keys: vec![key],
            auth_rejection_time: Duration::from_millis(0),
            auth_rejection_time_initial: Some(Duration::from_millis(0)),
            inactivity_timeout: Some(Duration::from_secs(60)),
            ..Default::default()
        });
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local address");
        let seen = Arc::new(Mutex::new(Seen::default()));
        let channel = Arc::new(Mutex::new(None));
        let shutdown = Arc::new(tokio::sync::Notify::new());
        let mut handler = Handler {
            seen: seen.clone(),
            channel: channel.clone(),
            behaviour,
        };
        let stop = shutdown.clone();
        tokio::spawn(async move {
            let running = handler.run_on_socket(config, &listener);
            tokio::select! {
                _ = running => {}
                () = stop.notified() => {}
            }
        });
        Self {
            addr,
            seen,
            channel,
            runtime: tokio::runtime::Handle::current(),
            shutdown,
        }
    }

    /// Send bytes to the client on the shell channel, as the device would.
    pub async fn say(&self, bytes: &[u8]) {
        let target = lock(&self.channel).clone();
        let (id, handle) = target.expect("the client opened a shell channel");
        handle
            .data(id, bytes.to_vec())
            .await
            .expect("send to client");
    }

    pub fn stop(&self) {
        self.shutdown.notify_waiters();
        let _ = &self.runtime;
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn secret(text: &str) -> WriteBytes {
    WriteBytes::secret(text.as_bytes().to_vec())
}

/// These files test the channel and authentication, not host keys: trust every
/// key and keep nothing on disk. `ssh_host_key.rs` tests the real check.
fn trusting() -> HostKeys {
    let verifier: HostKeyVerifier = Arc::new(|_| Box::pin(async { HostKeyDecision::Trust }));
    let path = std::env::temp_dir().join(format!(
        "serux-test-known-hosts-{}-{}",
        std::process::id(),
        std::thread::current()
            .name()
            .unwrap_or("t")
            .replace("::", "-")
    ));
    let _ = std::fs::remove_file(&path);
    HostKeys::new(KnownHosts::at(path), verifier)
}

fn settings(server: &TestServer) -> SshSettings {
    SshSettings::new(
        server.addr,
        "tester",
        SshAuth::password(secret("not-a-real-password")),
        trusting(),
        serux_transport::ssh::EgressGuard::allow_all(),
    )
}

/// Wait until `condition` holds, or fail after a few seconds with `what`.
async fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Everything the link has received so far, as one string.
fn drain(rx: &mut tokio::sync::broadcast::Receiver<serux_transport::RxChunk>) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        match rx.try_recv() {
            Ok(chunk) => out.extend_from_slice(&chunk.bytes),
            Err(TryRecvError::Lagged(_)) => continue,
            Err(TryRecvError::Empty | TryRecvError::Closed) => return out,
        }
    }
}

const _: fn() = || {
    let _ = ssh_key::Algorithm::Ed25519;
};

// ---------------------------------------------------------------------------

#[tokio::test]
async fn connecting_opens_a_pty_and_a_shell_on_one_tcp_connection() {
    let server = TestServer::start(Behaviour::Silent).await;

    let link = SshLink::connect(&settings(&server), 80, 24)
        .await
        .expect("connect");

    eventually("the shell request", || {
        lock(&server.seen).shell_requests == 1
    })
    .await;
    let seen = lock(&server.seen);
    assert_eq!(seen.connections, 1, "one TCP connection per SSH connection");
    assert_eq!(seen.pty_requests.len(), 1);
    assert_eq!(seen.pty_requests[0].1, 80);
    assert_eq!(seen.pty_requests[0].2, 24);
    drop(seen);
    assert_eq!(link.state(), LinkState::Open);
}

#[tokio::test]
async fn the_pty_asks_for_a_terminal_type_xterm_understands() {
    let server = TestServer::start(Behaviour::Silent).await;

    let _link = SshLink::connect(&settings(&server), 100, 30)
        .await
        .expect("connect");

    eventually("the pty request", || {
        !lock(&server.seen).pty_requests.is_empty()
    })
    .await;
    assert_eq!(lock(&server.seen).pty_requests[0].0, "xterm-256color");
}

#[tokio::test]
async fn bytes_written_reach_the_server_in_order() {
    let server = TestServer::start(Behaviour::Silent).await;
    let link = SshLink::connect(&settings(&server), 80, 24)
        .await
        .expect("connect");

    link.write(WriteBytes::Plain(b"ls -l\r".to_vec()))
        .expect("write");
    link.write(WriteBytes::Plain(b"pwd\r".to_vec()))
        .expect("write");

    eventually("both writes", || lock(&server.seen).received.len() >= 10).await;
    assert_eq!(lock(&server.seen).received, b"ls -l\rpwd\r");
}

#[tokio::test]
async fn what_the_server_sends_reaches_a_subscriber() {
    let server = TestServer::start(Behaviour::Silent).await;
    let link = SshLink::connect(&settings(&server), 80, 24)
        .await
        .expect("connect");
    let mut rx = link.subscribe();
    eventually("the shell request", || {
        lock(&server.seen).shell_requests == 1
    })
    .await;

    server.say(b"login: ").await;

    let mut got = Vec::new();
    eventually("the prompt", || {
        got.extend(drain(&mut rx));
        got == b"login: "
    })
    .await;
}

#[tokio::test]
async fn an_echo_round_trip_returns_the_same_bytes() {
    let server = TestServer::start(Behaviour::Echo).await;
    let link = SshLink::connect(&settings(&server), 80, 24)
        .await
        .expect("connect");
    let mut rx = link.subscribe();

    link.write(WriteBytes::Plain(b"hello serux\r".to_vec()))
        .expect("write");

    let mut got = Vec::new();
    eventually("the echo", || {
        got.extend(drain(&mut rx));
        got == b"hello serux\r"
    })
    .await;
}

#[tokio::test]
async fn every_byte_value_passes_through_unchanged() {
    let server = TestServer::start(Behaviour::Echo).await;
    let link = SshLink::connect(&settings(&server), 80, 24)
        .await
        .expect("connect");
    let mut rx = link.subscribe();
    let all: Vec<u8> = (0..=255).collect();

    link.write(WriteBytes::Plain(all.clone())).expect("write");

    let mut got = Vec::new();
    eventually("all 256 values back", || {
        got.extend(drain(&mut rx));
        got.len() >= all.len()
    })
    .await;
    assert_eq!(got, all);
}

#[tokio::test]
async fn a_secret_reaches_the_server_and_is_not_reflected_to_subscribers() {
    // RL-03: a credential is sent like any bytes, never echoed into the stream.
    let server = TestServer::start(Behaviour::Silent).await;
    let link = SshLink::connect(&settings(&server), 80, 24)
        .await
        .expect("connect");
    let mut rx = link.subscribe();

    link.write(WriteBytes::secret(b"s3cret\r".to_vec()))
        .expect("write");

    eventually("the secret on the wire", || {
        lock(&server.seen).received == b"s3cret\r"
    })
    .await;
    assert!(
        drain(&mut rx).is_empty(),
        "a secret must not appear in the receive stream"
    );
}

#[tokio::test]
async fn resizing_sends_a_window_change_with_the_new_size() {
    let server = TestServer::start(Behaviour::Silent).await;
    let link = SshLink::connect(&settings(&server), 80, 24)
        .await
        .expect("connect");

    link.resize(132, 43).await.expect("resize");
    link.resize(90, 50).await.expect("resize");

    eventually("two window changes", || {
        lock(&server.seen).window_changes.len() == 2
    })
    .await;
    assert_eq!(lock(&server.seen).window_changes, vec![(132, 43), (90, 50)]);
}

#[tokio::test]
async fn a_zero_sized_window_is_refused_and_nothing_is_sent() {
    let server = TestServer::start(Behaviour::Silent).await;
    let link = SshLink::connect(&settings(&server), 80, 24)
        .await
        .expect("connect");

    assert!(link.resize(0, 24).await.is_err());
    assert!(link.resize(80, 0).await.is_err());

    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(lock(&server.seen).window_changes.is_empty());
}

#[tokio::test]
async fn closing_the_link_ends_it_and_further_writes_fail() {
    let server = TestServer::start(Behaviour::Silent).await;
    let link = SshLink::connect(&settings(&server), 80, 24)
        .await
        .expect("connect");

    link.close().await;

    assert_eq!(link.state(), LinkState::Closed);
    assert!(link.write(WriteBytes::Plain(b"x".to_vec())).is_err());
}

#[tokio::test]
async fn closing_twice_is_harmless() {
    let server = TestServer::start(Behaviour::Silent).await;
    let link = SshLink::connect(&settings(&server), 80, 24)
        .await
        .expect("connect");

    link.close().await;
    link.close().await;

    assert_eq!(link.state(), LinkState::Closed);
}

#[tokio::test]
async fn the_link_closes_when_the_server_goes_away() {
    let server = TestServer::start(Behaviour::Silent).await;
    let link = SshLink::connect(&settings(&server), 80, 24)
        .await
        .expect("connect");
    eventually("the shell request", || {
        lock(&server.seen).shell_requests == 1
    })
    .await;

    server.stop();
    // Dropping the listener does not end a session that is already open, so the
    // server side of this connection is closed by sending a disconnect.
    let target = lock(&server.channel).clone();
    if let Some((_, handle)) = target {
        let _ = handle
            .disconnect(russh::Disconnect::ByApplication, "test".into(), "en".into())
            .await;
    }

    eventually("the link to notice", || link.state() == LinkState::Closed).await;
    assert!(link.failure().is_some() || link.state() == LinkState::Closed);
}

#[tokio::test]
async fn nothing_listening_is_reported_as_unreachable_and_not_a_panic() {
    // Bind and drop a listener to get a port that is free right now.
    let free = {
        let l = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        l.local_addr().expect("addr")
    };
    let nowhere = SshSettings::new(
        free,
        "tester",
        SshAuth::password(secret("x")),
        trusting(),
        serux_transport::ssh::EgressGuard::allow_all(),
    );

    let result = SshLink::connect(&nowhere, 80, 24).await;

    assert!(matches!(result.err(), Some(SshError::Unreachable(_))));
}

#[tokio::test]
async fn the_port_a_connection_uses_is_the_one_in_the_settings() {
    let server = TestServer::start(Behaviour::Silent).await;
    let settings = settings(&server);

    assert_eq!(settings.address().port(), server.addr.port());
}

#[test]
fn the_settings_never_print_the_password() {
    // RL-03: a credential must not reach a log through `{:?}`.
    let addr: SocketAddr = "127.0.0.1:22".parse().expect("address");
    let settings = SshSettings::new(
        addr,
        "tester",
        SshAuth::password(secret("canary-password-7731")),
        trusting(),
        serux_transport::ssh::EgressGuard::allow_all(),
    );

    let shown = format!("{settings:?}");

    assert!(!shown.contains("canary-password-7731"), "{shown}");
    assert!(shown.contains("redacted"), "{shown}");
    assert!(
        shown.contains("tester"),
        "the user name is not a secret: {shown}"
    );
}
