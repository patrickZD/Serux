//! Keepalive, disconnection and manual reconnect (T33, F-SSH-05, AC-59).
//!
//! A link that stops hearing from the server must notice within a bounded time
//! and say so. Serux never reconnects by itself: reconnecting resends
//! credentials, and a device that rebooted may have a different host key, so a
//! person decides. Test names start with `ssh_reconnect` so
//! `cargo test ssh_reconnect` selects them.
//!
//! "The server went away" is tested two ways, because they fail differently:
//! a clean disconnect (the server says goodbye) and silence (the server stops
//! answering but the TCP connection stays open, as when a cable is pulled).
//! Only keepalive can detect the second.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, Msg, Server as _, Session};
use russh::{Channel, ChannelId, Pty};
use serux_transport::ssh::{
    HostKeyDecision, HostKeyVerifier, HostKeys, KnownHosts, SshAuth, SshError, SshKeepalive,
    SshLink, SshSettings,
};
use serux_transport::{ByteLink, LinkState};
use serux_types::event::connection_state_payload;
use serux_types::secret::WriteBytes;
use serux_types::status::ConnectionStatus;
use tokio::net::TcpListener;
use tokio::sync::Notify;

/// How the test server treats the connection after login.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    /// Read nothing and answer nothing, but keep the socket open.
    Frozen,
}

struct Server {
    addr: SocketAddr,
    connections: Arc<AtomicUsize>,
    auth_requests: Arc<AtomicUsize>,
    handle: Arc<Mutex<Option<server::Handle>>>,
    frozen: Arc<Notify>,
    mode: Arc<Mutex<Mode>>,
    shutdown: Arc<Notify>,
    key: PrivateKey,
}

#[derive(Clone)]
struct Handler {
    connections: Arc<AtomicUsize>,
    auth_requests: Arc<AtomicUsize>,
    handle: Arc<Mutex<Option<server::Handle>>>,
    frozen: Arc<Notify>,
    mode: Arc<Mutex<Mode>>,
}

impl server::Server for Handler {
    type Handler = Self;
    fn new_client(&mut self, _peer: Option<SocketAddr>) -> Self {
        self.connections.fetch_add(1, Ordering::SeqCst);
        self.clone()
    }
}

impl server::Handler for Handler {
    type Error = russh::Error;

    async fn auth_none(&mut self, _user: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::reject())
    }

    async fn auth_password(&mut self, _user: &str, _password: &str) -> Result<Auth, Self::Error> {
        self.auth_requests.fetch_add(1, Ordering::SeqCst);
        Ok(Auth::Accept)
    }

    async fn channel_open_session(
        &mut self,
        _channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        *self.handle.lock().expect("handle") = Some(session.handle());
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

    // Once frozen, a request from the client is held here forever, so the
    // server never answers a keepalive while the socket stays open.
    async fn data(
        &mut self,
        _channel: ChannelId,
        _data: &[u8],
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if *self.mode.lock().expect("mode") == Mode::Frozen {
            self.frozen.notified().await;
        }
        Ok(())
    }
}

impl Server {
    async fn start_on(listener: TcpListener, key: PrivateKey) -> Self {
        let config = Arc::new(server::Config {
            keys: vec![key.clone()],
            auth_rejection_time: Duration::from_millis(0),
            auth_rejection_time_initial: Some(Duration::from_millis(0)),
            inactivity_timeout: Some(Duration::from_secs(60)),
            ..Default::default()
        });
        let addr = listener.local_addr().expect("local address");
        let connections = Arc::new(AtomicUsize::new(0));
        let auth_requests = Arc::new(AtomicUsize::new(0));
        let handle = Arc::new(Mutex::new(None));
        let frozen = Arc::new(Notify::new());
        let shutdown = Arc::new(Notify::new());
        let mode = Arc::new(Mutex::new(Mode::Normal));
        let mut handler = Handler {
            connections: connections.clone(),
            auth_requests: auth_requests.clone(),
            handle: handle.clone(),
            frozen: frozen.clone(),
            mode: mode.clone(),
        };
        let stop = shutdown.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = handler.run_on_socket(config, &listener) => {}
                () = stop.notified() => {}
            }
        });
        Self {
            addr,
            connections,
            auth_requests,
            handle,
            frozen,
            mode,
            shutdown,
            key,
        }
    }

    async fn start() -> Self {
        let mut rng = rand::rng();
        let key = PrivateKey::random(&mut rng, Algorithm::Ed25519).expect("host key");
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        Self::start_on(listener, key).await
    }

    /// From now on the server swallows what the client sends and never replies,
    /// but the TCP connection stays up: a pulled cable, not a closed door.
    fn freeze(&self) {
        *self.mode.lock().expect("mode") = Mode::Frozen;
    }

    /// The server process dies: the listener closes and so does the session.
    async fn kill(&self) {
        let handle = self.handle.lock().expect("handle").clone();
        if let Some(h) = handle {
            let _ = h
                .disconnect(russh::Disconnect::ByApplication, "bye".into(), "en".into())
                .await;
        }
        self.shutdown.notify_waiters();
    }

    /// A new server on the same address, with the same or a different key.
    async fn restart(&self, key: PrivateKey) -> Server {
        let listener = bind_again(self.addr).await;
        Server::start_on(listener, key).await
    }
}

async fn bind_again(addr: SocketAddr) -> TcpListener {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        match TcpListener::bind(addr).await {
            Ok(l) => return l,
            Err(e) => {
                assert!(Instant::now() < deadline, "cannot rebind {addr}: {e}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shutdown.notify_waiters();
        self.frozen.notify_waiters();
    }
}

fn trusting(known: std::path::PathBuf) -> HostKeys {
    let verifier: HostKeyVerifier = Arc::new(|_| Box::pin(async { HostKeyDecision::Trust }));
    HostKeys::new(KnownHosts::at(known), verifier)
}

fn declining(known: std::path::PathBuf) -> (HostKeys, Arc<AtomicUsize>) {
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = asked.clone();
    let verifier: HostKeyVerifier = Arc::new(move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { HostKeyDecision::Reject })
    });
    (HostKeys::new(KnownHosts::at(known), verifier), asked)
}

fn settings(addr: SocketAddr, host_keys: HostKeys, keepalive: SshKeepalive) -> SshSettings {
    SshSettings::new(
        addr,
        "tester",
        SshAuth::password(WriteBytes::secret(b"pw".to_vec())),
        host_keys,
        serux_transport::ssh::EgressGuard::allow_all(),
    )
    .with_keepalive(keepalive)
}

/// Quick enough for a test, with the same shape as the real default.
fn fast() -> SshKeepalive {
    SshKeepalive::try_new(Duration::from_millis(150), 2).expect("valid keepalive")
}

async fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("serux-rc-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch");
        Self(dir)
    }
    fn known_hosts(&self) -> std::path::PathBuf {
        self.0.join("known_hosts")
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------------------------------------------------------------------------

#[test]
fn ssh_reconnect_the_default_keepalive_detects_a_dead_link_in_about_a_minute() {
    let k = SshKeepalive::default();

    // F-SSH-05 gives no number. 15 s between probes and 3 unanswered probes is
    // the usual OpenSSH-style choice: a dead link is reported inside a minute.
    assert_eq!(k.interval(), Duration::from_secs(15));
    assert_eq!(k.max_missed(), 3);
    assert!(k.worst_case_detection() <= Duration::from_secs(60), "{k:?}");
}

#[test]
fn ssh_reconnect_a_keepalive_that_never_fires_is_refused() {
    // A zero interval or zero allowance would disable detection or fire at once.
    assert!(SshKeepalive::try_new(Duration::ZERO, 3).is_err());
    assert!(SshKeepalive::try_new(Duration::from_secs(15), 0).is_err());
}

#[tokio::test]
async fn ssh_reconnect_a_silent_server_is_noticed_and_the_link_is_disconnected() {
    let dir = Scratch::new("silent");
    let server = Server::start().await;
    let link = SshLink::connect(
        &settings(server.addr, trusting(dir.known_hosts()), fast()),
        80,
        24,
    )
    .await
    .expect("connect");
    assert_eq!(link.state(), LinkState::Open);

    // Make the server stop answering while keeping the socket open.
    server.freeze();
    link.write(WriteBytes::Plain(b"x".to_vec())).expect("write");

    eventually("keepalive to give up", || link.state() == LinkState::Closed).await;
    assert_eq!(link.failure(), Some(SshError::Disconnected));
    assert!(link.write(WriteBytes::Plain(b"y".to_vec())).is_err());
}

#[tokio::test]
async fn ssh_reconnect_a_clean_disconnect_is_reported_the_same_way() {
    let dir = Scratch::new("clean");
    let server = Server::start().await;
    let link = SshLink::connect(
        &settings(server.addr, trusting(dir.known_hosts()), fast()),
        80,
        24,
    )
    .await
    .expect("connect");

    server.kill().await;

    eventually("the link to notice", || link.state() == LinkState::Closed).await;
    assert_eq!(link.failure(), Some(SshError::Disconnected));
}

#[tokio::test]
async fn ssh_reconnect_nothing_connects_again_by_itself() {
    let dir = Scratch::new("no-auto");
    let server = Server::start().await;
    let link = SshLink::connect(
        &settings(server.addr, trusting(dir.known_hosts()), fast()),
        80,
        24,
    )
    .await
    .expect("connect");
    assert_eq!(server.connections.load(Ordering::SeqCst), 1);

    let revived = {
        server.kill().await;
        eventually("the link to notice", || link.state() == LinkState::Closed).await;
        // A server is listening again on the same address. If the client
        // reconnected on its own, it would show up here.
        server.restart(server.key.clone()).await
    };
    tokio::time::sleep(Duration::from_millis(1500)).await;

    assert_eq!(
        revived.connections.load(Ordering::SeqCst),
        0,
        "no new connection attempt may be made (F-SSH-05)"
    );
    assert_eq!(revived.auth_requests.load(Ordering::SeqCst), 0);
    assert_eq!(link.state(), LinkState::Closed);
}

#[tokio::test]
async fn ssh_reconnect_a_manual_reconnect_works_after_the_server_comes_back() {
    let dir = Scratch::new("manual");
    let server = Server::start().await;
    let host_keys = trusting(dir.known_hosts());
    let s = settings(server.addr, host_keys, fast());
    let link = SshLink::connect(&s, 80, 24).await.expect("connect");
    server.kill().await;
    eventually("the link to notice", || link.state() == LinkState::Closed).await;
    let revived = server.restart(server.key.clone()).await;

    // The same settings, used again by an explicit call.
    let again = SshLink::connect(&s, 80, 24).await;

    assert!(again.is_ok(), "{:?}", again.err());
    assert_eq!(again.expect("link").state(), LinkState::Open);
    assert_eq!(revived.connections.load(Ordering::SeqCst), 1);
    assert_eq!(link.state(), LinkState::Closed, "the old link stays closed");
}

#[tokio::test]
async fn ssh_reconnect_a_changed_host_key_blocks_the_reconnect_and_sends_no_credential() {
    let dir = Scratch::new("changed-key");
    let server = Server::start().await;
    // The first connection trusts the key and records it.
    let first = settings(server.addr, trusting(dir.known_hosts()), fast());
    let link = SshLink::connect(&first, 80, 24).await.expect("connect");
    server.kill().await;
    eventually("the link to notice", || link.state() == LinkState::Closed).await;

    // The device was reflashed: same address, new key. The FAE declines.
    let mut rng = rand::rng();
    let new_key = PrivateKey::random(&mut rng, Algorithm::Ed25519).expect("key");
    let revived = server.restart(new_key).await;
    let (host_keys, asked) = declining(dir.known_hosts());

    let result = SshLink::connect(&settings(server.addr, host_keys, fast()), 80, 24).await;

    assert_eq!(result.err(), Some(SshError::HostKeyChanged));
    assert_eq!(asked.load(Ordering::SeqCst), 1, "the FAE was asked");
    assert_eq!(
        revived.auth_requests.load(Ordering::SeqCst),
        0,
        "no credential reaches a host whose key changed (AC-59, RL-07)"
    );
}

#[tokio::test]
async fn ssh_reconnect_status_is_connected_then_disconnected_with_a_reason() {
    let dir = Scratch::new("status");
    let server = Server::start().await;
    let link = SshLink::connect(
        &settings(server.addr, trusting(dir.known_hosts()), fast()),
        80,
        24,
    )
    .await
    .expect("connect");
    assert_eq!(link.status(), ConnectionStatus::Connected);
    assert_eq!(link.status_reason(), None);

    server.kill().await;

    eventually("the link to notice", || {
        link.status() == ConnectionStatus::Disconnected
    })
    .await;
    assert_eq!(
        link.status_reason().as_deref(),
        Some("the connection was closed")
    );
}

#[tokio::test]
async fn ssh_reconnect_a_link_the_user_closed_is_disconnected_without_a_reason() {
    let dir = Scratch::new("user-close");
    let server = Server::start().await;
    let link = SshLink::connect(
        &settings(server.addr, trusting(dir.known_hosts()), fast()),
        80,
        24,
    )
    .await
    .expect("connect");

    link.close().await;

    assert_eq!(link.status(), ConnectionStatus::Disconnected);
    assert_eq!(
        link.status_reason(),
        None,
        "a normal close is not a failure"
    );
}

#[tokio::test]
async fn ssh_reconnect_the_state_event_payload_carries_no_secret() {
    let dir = Scratch::new("payload");
    let server = Server::start().await;
    let link = SshLink::connect(
        &settings(server.addr, trusting(dir.known_hosts()), fast()),
        80,
        24,
    )
    .await
    .expect("connect");
    server.kill().await;
    eventually("the link to notice", || {
        link.status() == ConnectionStatus::Disconnected
    })
    .await;

    let payload = connection_state_payload(link.status(), link.status_reason().as_deref());

    let text = payload.to_string();
    assert_eq!(payload["state"], "disconnected");
    assert!(!text.contains("pw"), "the password: {text}");
    assert!(!text.contains("tester"), "the user name: {text}");
    assert!(!text.contains("ssh-ed25519"), "a host key: {text}");
}
