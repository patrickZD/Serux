//! Forwarding limits (T34, F-SSH-06). Test names start with `ssh_forwarding`
//! so `cargo test ssh_forwarding` selects them.
//!
//! Serux never asks for agent forwarding, X11 or port forwarding. A server can
//! still try to open those channels on its own, and `russh` accepts them by
//! default. That would hand a remote machine a path to the FAE's ssh-agent keys
//! or to the FAE's own network. These tests make the server try each one and
//! check the client refuses and stays usable.
//!
//! The channel types a server can open towards a client are `auth-agent@openssh.com`,
//! `x11`, `forwarded-tcpip`, `forwarded-streamlocal@openssh.com`, `direct-tcpip`,
//! `direct-streamlocal@openssh.com` and anything unknown.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, Msg, Server as _, Session};
use russh::{Channel, ChannelId, Pty};
use serux_transport::ssh::{
    HostKeyDecision, HostKeyVerifier, HostKeys, KnownHosts, SshAuth, SshLink, SshSettings,
};
use serux_transport::{ByteLink, LinkState};
use serux_types::secret::WriteBytes;
use tokio::net::TcpListener;
use tokio::sync::Notify;

struct Server {
    addr: SocketAddr,
    handle: Arc<Mutex<Option<server::Handle>>>,
    received: Arc<Mutex<Vec<u8>>>,
    shutdown: Arc<Notify>,
}

#[derive(Clone)]
struct Handler {
    handle: Arc<Mutex<Option<server::Handle>>>,
    received: Arc<Mutex<Vec<u8>>>,
}

impl server::Server for Handler {
    type Handler = Self;
    fn new_client(&mut self, _peer: Option<SocketAddr>) -> Self {
        self.clone()
    }
}

impl server::Handler for Handler {
    type Error = russh::Error;

    async fn auth_none(&mut self, _user: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::reject())
    }

    async fn auth_password(&mut self, _user: &str, _password: &str) -> Result<Auth, Self::Error> {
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

    async fn data(
        &mut self,
        _channel: ChannelId,
        data: &[u8],
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.received
            .lock()
            .expect("received")
            .extend_from_slice(data);
        Ok(())
    }
}

impl Server {
    async fn start() -> Self {
        let mut rng = rand::rng();
        let key = PrivateKey::random(&mut rng, Algorithm::Ed25519).expect("host key");
        let config = Arc::new(server::Config {
            keys: vec![key],
            auth_rejection_time: Duration::from_millis(0),
            auth_rejection_time_initial: Some(Duration::from_millis(0)),
            inactivity_timeout: Some(Duration::from_secs(60)),
            ..Default::default()
        });
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = Arc::new(Mutex::new(None));
        let received = Arc::new(Mutex::new(Vec::new()));
        let shutdown = Arc::new(Notify::new());
        let mut handler = Handler {
            handle: handle.clone(),
            received: received.clone(),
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
            handle,
            received,
            shutdown,
        }
    }

    fn handle(&self) -> server::Handle {
        self.handle
            .lock()
            .expect("handle")
            .clone()
            .expect("the client opened a shell")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shutdown.notify_waiters();
    }
}

struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("serux-fw-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch");
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn connect(server: &Server, dir: &Scratch) -> Arc<SshLink> {
    let verifier: HostKeyVerifier = Arc::new(|_| Box::pin(async { HostKeyDecision::Trust }));
    let host_keys = HostKeys::new(KnownHosts::at(dir.0.join("known_hosts")), verifier);
    let settings = SshSettings::new(
        server.addr,
        "tester",
        SshAuth::password(WriteBytes::secret(b"pw".to_vec())),
        host_keys,
        serux_transport::ssh::EgressGuard::allow_all(),
    );
    SshLink::connect(&settings, 80, 24).await.expect("connect")
}

async fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The link still carries bytes after the refused attempt.
async fn assert_still_usable(server: &Server, link: &Arc<SshLink>, marker: &[u8]) {
    link.write(WriteBytes::Plain(marker.to_vec()))
        .expect("write");
    eventually("the marker to arrive", || {
        server
            .received
            .lock()
            .expect("received")
            .windows(marker.len())
            .any(|w| w == marker)
    })
    .await;
    assert_eq!(link.state(), LinkState::Open);
}

// ---------------------------------------------------------------------------

#[tokio::test]
async fn ssh_forwarding_an_agent_channel_opened_by_the_server_is_refused() {
    let dir = Scratch::new("agent");
    let server = Server::start().await;
    let link = connect(&server, &dir).await;
    let handle = server.handle();

    let result = handle.channel_open_agent().await;

    assert!(
        result.is_err(),
        "the client must not accept an ssh-agent channel (F-SSH-06)"
    );
    assert_still_usable(&server, &link, b"after-agent").await;
}

#[tokio::test]
async fn ssh_forwarding_an_x11_channel_opened_by_the_server_is_refused() {
    let dir = Scratch::new("x11");
    let server = Server::start().await;
    let link = connect(&server, &dir).await;
    let handle = server.handle();

    let result = handle.channel_open_x11("127.0.0.1", 6000).await;

    assert!(result.is_err(), "the client must not accept an X11 channel");
    assert_still_usable(&server, &link, b"after-x11").await;
}

#[tokio::test]
async fn ssh_forwarding_a_forwarded_tcpip_channel_is_refused() {
    let dir = Scratch::new("forwarded-tcpip");
    let server = Server::start().await;
    let link = connect(&server, &dir).await;
    let handle = server.handle();

    // What a server sends after a `tcpip-forward` request, which Serux never makes.
    let result = handle
        .channel_open_forwarded_tcpip("127.0.0.1", 8080, "10.0.0.9", 40000)
        .await;

    assert!(result.is_err(), "no port forwarding is ever set up");
    assert_still_usable(&server, &link, b"after-forwarded").await;
}

#[tokio::test]
async fn ssh_forwarding_a_direct_tcpip_channel_is_refused() {
    let dir = Scratch::new("direct-tcpip");
    let server = Server::start().await;
    let link = connect(&server, &dir).await;
    let handle = server.handle();

    // The server asks the client to open a connection from the FAE's machine.
    let result = handle
        .channel_open_direct_tcpip("192.168.1.10", 22, "127.0.0.1", 40000)
        .await;

    assert!(
        result.is_err(),
        "a server must not be able to reach the FAE's network through the client"
    );
    assert_still_usable(&server, &link, b"after-direct").await;
}

#[tokio::test]
async fn ssh_forwarding_unix_socket_channels_are_refused() {
    let dir = Scratch::new("streamlocal");
    let server = Server::start().await;
    let link = connect(&server, &dir).await;
    let handle = server.handle();

    let forwarded = handle
        .channel_open_forwarded_streamlocal("/tmp/serux-test.sock")
        .await;
    let direct = handle
        .channel_open_direct_streamlocal("/tmp/serux-test.sock")
        .await;

    assert!(forwarded.is_err() && direct.is_err());
    assert_still_usable(&server, &link, b"after-streamlocal").await;
}

#[tokio::test]
async fn ssh_forwarding_a_second_session_channel_from_the_server_is_refused() {
    // Serux opens its own session channel. A server opening another towards the
    // client is not part of any flow and would only give it a second shell.
    let dir = Scratch::new("second-session");
    let server = Server::start().await;
    let link = connect(&server, &dir).await;
    let handle = server.handle();

    let result = handle.channel_open_session().await;

    assert!(result.is_err());
    assert_still_usable(&server, &link, b"after-session").await;
}
