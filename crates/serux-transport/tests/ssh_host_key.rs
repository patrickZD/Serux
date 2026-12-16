//! Host key checking against an in-process `russh` server (T31, F-SSH-02,
//! RL-07, AC-11). Test names start with `host_key` so `cargo test host_key`
//! selects them.
//!
//! The server counts every authentication request of any method. The point of
//! the check is that none arrives before the FAE has accepted the key, so
//! "zero requests seen" is asserted, not assumed.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::{Algorithm, HashAlg, PrivateKey, PublicKey};
use russh::server::{self, Auth, Msg, Server as _, Session};
use russh::{Channel, ChannelId, Pty};
use serux_transport::ssh::{
    HostKeyChallenge, HostKeyDecision, HostKeyKind, HostKeyVerifier, HostKeys, KnownHosts, SshAuth,
    SshError, SshLink, SshSettings,
};
use serux_types::secret::WriteBytes;
use tokio::net::TcpListener;

struct HostServer {
    addr: SocketAddr,
    public: PublicKey,
    auth_requests: Arc<AtomicUsize>,
    shutdown: Arc<tokio::sync::Notify>,
}

#[derive(Clone)]
struct Handler {
    auth_requests: Arc<AtomicUsize>,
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
        self.auth_requests.fetch_add(1, Ordering::SeqCst);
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
}

impl HostServer {
    async fn start() -> Self {
        let mut rng = rand::rng();
        let key = PrivateKey::random(&mut rng, Algorithm::Ed25519).expect("a host key");
        let public = key.public_key().clone();
        let config = Arc::new(server::Config {
            keys: vec![key],
            auth_rejection_time: Duration::from_millis(0),
            auth_rejection_time_initial: Some(Duration::from_millis(0)),
            inactivity_timeout: Some(Duration::from_secs(60)),
            ..Default::default()
        });
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let addr = listener.local_addr().expect("local address");
        let auth_requests = Arc::new(AtomicUsize::new(0));
        let shutdown = Arc::new(tokio::sync::Notify::new());
        let mut handler = Handler {
            auth_requests: auth_requests.clone(),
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
            public,
            auth_requests,
            shutdown,
        }
    }

    fn auth_requests(&self) -> usize {
        self.auth_requests.load(Ordering::SeqCst)
    }

    /// The `known_hosts` host field OpenSSH would write for this server.
    fn host_field(&self) -> String {
        format!("[{}]:{}", self.addr.ip(), self.addr.port())
    }
}

impl Drop for HostServer {
    fn drop(&mut self) {
        self.shutdown.notify_waiters();
    }
}

/// A scratch directory that is removed afterwards.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("serux-hk-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        Self(dir)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Answers every question the same way and keeps what it was asked.
struct Answers {
    asked: Arc<Mutex<Vec<HostKeyChallenge>>>,
    verifier: HostKeyVerifier,
}

fn answering(decision: HostKeyDecision) -> Answers {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    let verifier: HostKeyVerifier = Arc::new(move |challenge| {
        log.lock().expect("log").push(challenge);
        Box::pin(async move { decision })
    });
    Answers { asked, verifier }
}

fn settings(server: &HostServer, host_keys: HostKeys) -> SshSettings {
    SshSettings::new(
        server.addr,
        "tester",
        SshAuth::password(WriteBytes::secret(b"pw".to_vec())),
        host_keys,
        serux_transport::ssh::EgressGuard::allow_all(),
    )
}

fn sha256(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

fn other_key() -> PublicKey {
    let mut rng = rand::rng();
    PrivateKey::random(&mut rng, Algorithm::Ed25519)
        .expect("a key")
        .public_key()
        .clone()
}

fn write_record(path: &PathBuf, host_field: &str, key: &PublicKey) {
    let line = format!("{host_field} {}\n", key.to_openssh().expect("openssh text"));
    std::fs::write(path, line).expect("write known_hosts");
}

// ---------------------------------------------------------------------------

#[tokio::test]
async fn host_key_an_unknown_host_asks_once_then_is_remembered() {
    let server = HostServer::start().await;
    let dir = Scratch::new("unknown");
    let known = dir.file("known_hosts");
    let first = answering(HostKeyDecision::Trust);

    let link = SshLink::connect(
        &settings(
            &server,
            HostKeys::new(KnownHosts::at(&known), first.verifier.clone()),
        ),
        80,
        24,
    )
    .await;

    assert!(link.is_ok(), "{:?}", link.err());
    let asked = first.asked.lock().expect("log").clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].kind, HostKeyKind::Unknown);
    assert_eq!(asked[0].fingerprint, sha256(&server.public));
    assert!(asked[0].fingerprint.starts_with("SHA256:"));
    assert!(asked[0].recorded.is_empty());
    assert_eq!(asked[0].algorithm, "ssh-ed25519");
    let text = std::fs::read_to_string(&known).expect("recorded");
    assert!(text.starts_with(&server.host_field()), "{text}");

    // A second connection finds the record and does not ask again.
    let second = answering(HostKeyDecision::Reject);
    let again = SshLink::connect(
        &settings(
            &server,
            HostKeys::new(KnownHosts::at(&known), second.verifier.clone()),
        ),
        80,
        24,
    )
    .await;
    assert!(again.is_ok(), "{:?}", again.err());
    assert!(second.asked.lock().expect("log").is_empty());
}

#[tokio::test]
async fn host_key_a_matching_record_does_not_ask() {
    let server = HostServer::start().await;
    let dir = Scratch::new("match");
    let known = dir.file("known_hosts");
    write_record(&known, &server.host_field(), &server.public);
    let answers = answering(HostKeyDecision::Reject);

    let link = SshLink::connect(
        &settings(
            &server,
            HostKeys::new(KnownHosts::at(&known), answers.verifier.clone()),
        ),
        80,
        24,
    )
    .await;

    assert!(link.is_ok(), "{:?}", link.err());
    assert!(answers.asked.lock().expect("log").is_empty());
}

#[tokio::test]
async fn host_key_a_changed_key_is_blocked_and_no_authentication_is_sent() {
    let server = HostServer::start().await;
    let dir = Scratch::new("changed");
    let known = dir.file("known_hosts");
    let old = other_key();
    write_record(&known, &server.host_field(), &old);
    let answers = answering(HostKeyDecision::Reject);

    let result = SshLink::connect(
        &settings(
            &server,
            HostKeys::new(KnownHosts::at(&known), answers.verifier.clone()),
        ),
        80,
        24,
    )
    .await;

    assert_eq!(result.err(), Some(SshError::HostKeyChanged));
    assert_eq!(
        server.auth_requests(),
        0,
        "no credential may reach a server whose key changed (RL-07)"
    );
    let asked = answers.asked.lock().expect("log").clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].kind, HostKeyKind::Changed);
    assert_eq!(asked[0].fingerprint, sha256(&server.public));
    assert_eq!(
        asked[0].recorded,
        vec![sha256(&old)],
        "old and new are shown"
    );
    let text = std::fs::read_to_string(&known).expect("still there");
    assert!(
        text.contains(&old.to_openssh().expect("text")),
        "record kept"
    );
}

#[tokio::test]
async fn host_key_an_unknown_host_that_is_refused_sends_no_authentication() {
    let server = HostServer::start().await;
    let dir = Scratch::new("refused");
    let known = dir.file("known_hosts");
    let answers = answering(HostKeyDecision::Reject);

    let result = SshLink::connect(
        &settings(
            &server,
            HostKeys::new(KnownHosts::at(&known), answers.verifier.clone()),
        ),
        80,
        24,
    )
    .await;

    assert_eq!(result.err(), Some(SshError::HostKeyRejected));
    assert_eq!(server.auth_requests(), 0);
    assert!(!known.exists(), "a refused key is not recorded");
}

#[tokio::test]
async fn host_key_a_changed_key_the_fae_accepts_replaces_the_old_record() {
    let server = HostServer::start().await;
    let dir = Scratch::new("replace");
    let known = dir.file("known_hosts");
    write_record(&known, &server.host_field(), &other_key());
    let answers = answering(HostKeyDecision::Trust);

    let link = SshLink::connect(
        &settings(
            &server,
            HostKeys::new(KnownHosts::at(&known), answers.verifier.clone()),
        ),
        80,
        24,
    )
    .await;

    assert!(link.is_ok(), "{:?}", link.err());
    assert_eq!(server.auth_requests(), 1);
    let text = std::fs::read_to_string(&known).expect("file");
    assert_eq!(text.lines().count(), 1, "the old key is gone: {text}");
    assert!(text.contains(&server.public.to_openssh().expect("text")));
}

#[tokio::test]
async fn host_key_authentication_waits_for_the_answer() {
    let server = HostServer::start().await;
    let dir = Scratch::new("waits");
    let (answer_tx, answer_rx) = tokio::sync::oneshot::channel::<HostKeyDecision>();
    let slot = Arc::new(Mutex::new(Some(answer_rx)));
    let verifier: HostKeyVerifier = Arc::new(move |_| {
        let rx = slot.lock().expect("slot").take().expect("asked once");
        Box::pin(async move { rx.await.unwrap_or(HostKeyDecision::Reject) })
    });
    let host_keys = HostKeys::new(KnownHosts::at(dir.file("known_hosts")), verifier);
    let settings = settings(&server, host_keys);
    let connecting = tokio::spawn(async move { SshLink::connect(&settings, 80, 24).await });

    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        server.auth_requests(),
        0,
        "nothing is sent while the FAE has not answered"
    );
    assert!(!connecting.is_finished(), "still waiting for the answer");

    answer_tx.send(HostKeyDecision::Trust).expect("answer");
    let link = connecting.await.expect("task");
    assert!(link.is_ok(), "{:?}", link.err());
    assert_eq!(server.auth_requests(), 1);
}

#[tokio::test]
async fn host_key_an_imported_file_is_read_and_never_written() {
    let server = HostServer::start().await;
    let dir = Scratch::new("import");
    let ours = dir.file("known_hosts");
    let theirs = dir.file("ssh_known_hosts");
    write_record(&theirs, &server.host_field(), &server.public);
    let before = std::fs::read(&theirs).expect("read");
    let answers = answering(HostKeyDecision::Reject);

    let link = SshLink::connect(
        &settings(
            &server,
            HostKeys::new(
                KnownHosts::at(&ours).importing(&theirs),
                answers.verifier.clone(),
            ),
        ),
        80,
        24,
    )
    .await;

    assert!(link.is_ok(), "{:?}", link.err());
    assert!(answers.asked.lock().expect("log").is_empty());
    assert_eq!(std::fs::read(&theirs).expect("read"), before);
    assert!(!ours.exists(), "nothing needed recording");
}

#[tokio::test]
async fn host_key_a_changed_key_in_the_imported_file_also_blocks() {
    let server = HostServer::start().await;
    let dir = Scratch::new("import-changed");
    let theirs = dir.file("ssh_known_hosts");
    write_record(&theirs, &server.host_field(), &other_key());
    let answers = answering(HostKeyDecision::Reject);

    let result = SshLink::connect(
        &settings(
            &server,
            HostKeys::new(
                KnownHosts::at(dir.file("known_hosts")).importing(&theirs),
                answers.verifier.clone(),
            ),
        ),
        80,
        24,
    )
    .await;

    assert_eq!(result.err(), Some(SshError::HostKeyChanged));
    assert_eq!(server.auth_requests(), 0);
}

#[tokio::test]
async fn host_key_a_damaged_record_is_not_trusted_and_nothing_is_sent() {
    let server = HostServer::start().await;
    let dir = Scratch::new("damaged");
    let known = dir.file("known_hosts");
    std::fs::write(
        &known,
        format!("{} ssh-ed25519 !!!not-base64!!!\n", server.host_field()),
    )
    .expect("write");
    let answers = answering(HostKeyDecision::Trust);

    let result = SshLink::connect(
        &settings(
            &server,
            HostKeys::new(KnownHosts::at(&known), answers.verifier.clone()),
        ),
        80,
        24,
    )
    .await;

    assert!(matches!(result.err(), Some(SshError::InvalidSetting(_))));
    assert_eq!(server.auth_requests(), 0);
}

#[tokio::test]
async fn host_key_another_hosts_record_does_not_count() {
    let server = HostServer::start().await;
    let dir = Scratch::new("other-host");
    let known = dir.file("known_hosts");
    write_record(&known, "[10.9.9.9]:2222", &other_key());
    let answers = answering(HostKeyDecision::Trust);

    let link = SshLink::connect(
        &settings(
            &server,
            HostKeys::new(KnownHosts::at(&known), answers.verifier.clone()),
        ),
        80,
        24,
    )
    .await;

    assert!(link.is_ok(), "{:?}", link.err());
    let asked = answers.asked.lock().expect("log").clone();
    assert_eq!(asked[0].kind, HostKeyKind::Unknown, "not a change");
    let text = std::fs::read_to_string(&known).expect("file");
    assert!(text.contains("[10.9.9.9]:2222"), "the other host is kept");
}

// ---------------------------------------------------------------------------
// The time the person takes to answer the host key question is not network time.

/// Trusts the key, but only after `delay`, as a person reading the dialog would.
fn trusting_after(delay: Duration) -> HostKeyVerifier {
    Arc::new(move |_challenge| {
        Box::pin(async move {
            tokio::time::sleep(delay).await;
            HostKeyDecision::Trust
        })
    })
}

#[tokio::test]
async fn host_key_a_slow_answer_does_not_use_up_the_connect_timeout() {
    let server = HostServer::start().await;
    let dir = Scratch::new("slow-answer");
    let host_keys = HostKeys::new(
        KnownHosts::at(dir.file("known_hosts")),
        trusting_after(Duration::from_millis(800)),
    );

    let link = SshLink::connect(
        &settings(&server, host_keys).with_connect_timeout(Duration::from_millis(300)),
        80,
        24,
    )
    .await;

    assert!(link.is_ok(), "{:?}", link.err());
}

#[tokio::test]
async fn host_key_a_silent_server_still_times_out() {
    // Accepts the TCP connection and never speaks: the network phase limit applies.
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
    let addr = listener.local_addr().expect("local address");
    tokio::spawn(async move {
        let _held = listener.accept().await;
        tokio::time::sleep(Duration::from_secs(5)).await;
    });
    let dir = Scratch::new("silent");
    let host_keys = HostKeys::new(
        KnownHosts::at(dir.file("known_hosts")),
        trusting_after(Duration::ZERO),
    );
    let settings = SshSettings::new(
        addr,
        "tester",
        SshAuth::password(WriteBytes::secret(b"pw".to_vec())),
        host_keys,
        serux_transport::ssh::EgressGuard::allow_all(),
    )
    .with_connect_timeout(Duration::from_millis(300));

    let link = SshLink::connect(&settings, 80, 24).await;

    assert!(matches!(link, Err(SshError::TimedOut)), "{:?}", link.err());
}
