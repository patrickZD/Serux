//! SSH authentication against an in-process `russh` server (T30, F-SSH-01).
//!
//! Unlike `ssh_server.rs`, this server checks the credentials and counts how
//! many attempts of each method it saw. F-CRED-03 says a refusal is reported
//! and never retried with another credential, so the counts are part of what
//! is asserted. Test names start with `ssh_auth` so `cargo test ssh_auth`
//! selects them.

use std::borrow::Cow;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::keys::ssh_key::{self, EcdsaCurve, LineEnding};
use russh::keys::{Algorithm, PrivateKey};
use russh::server::{self, Auth, Msg, Response, Server as _, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, Pty};
use serux_transport::ssh::{
    HostKeyDecision, HostKeyVerifier, HostKeys, KnownHosts, SshAuth, SshError, SshLink, SshSettings,
};
use serux_types::secret::WriteBytes;
use tokio::net::TcpListener;

/// How many attempts of each method the server saw, and whether a shell began.
#[derive(Default)]
struct Attempts {
    password: usize,
    public_key: usize,
    keyboard: usize,
    shells: usize,
}

/// What the server accepts. A method left as `None` is always refused.
#[derive(Clone, Default)]
struct Accepts {
    password: Option<String>,
    public_key: Option<ssh_key::PublicKey>,
    keyboard_answer: Option<String>,
}

struct AuthServer {
    addr: SocketAddr,
    attempts: Arc<Mutex<Attempts>>,
    shutdown: Arc<tokio::sync::Notify>,
}

#[derive(Clone)]
struct Handler {
    attempts: Arc<Mutex<Attempts>>,
    accepts: Accepts,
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

    // The client probes with `none` first in some flows; refuse it so the
    // counts below only reflect real attempts.
    async fn auth_none(&mut self, _user: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::reject())
    }

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<Auth, Self::Error> {
        lock(&self.attempts).password += 1;
        match &self.accepts.password {
            Some(expected) if expected == password => Ok(Auth::Accept),
            _ => Ok(Auth::reject()),
        }
    }

    async fn auth_publickey(
        &mut self,
        _user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        lock(&self.attempts).public_key += 1;
        match &self.accepts.public_key {
            Some(expected) if expected.key_data() == key.public_key.key_data() => Ok(Auth::Accept),
            _ => Ok(Auth::reject()),
        }
    }

    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _user: &str,
        _submethods: &str,
        response: Option<Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        let Some(mut response) = response else {
            // First round: ask one question, without echo.
            return Ok(Auth::Partial {
                name: Cow::Borrowed("test"),
                instructions: Cow::Borrowed(""),
                prompts: Cow::Owned(vec![(Cow::Borrowed("Answer: "), false)]),
            });
        };
        lock(&self.attempts).keyboard += 1;
        let given = response
            .next()
            .map(|b| String::from_utf8_lossy(&b).into_owned());
        match (&self.accepts.keyboard_answer, given) {
            (Some(expected), Some(given)) if *expected == given => Ok(Auth::Accept),
            _ => Ok(Auth::reject()),
        }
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
        lock(&self.attempts).shells += 1;
        session.channel_success(channel)?;
        Ok(())
    }
}

impl AuthServer {
    async fn start(accepts: Accepts) -> Self {
        let mut rng = rand::rng();
        let host_key = PrivateKey::random(&mut rng, Algorithm::Ed25519).expect("a host key");
        let config = Arc::new(server::Config {
            keys: vec![host_key],
            auth_rejection_time: Duration::from_millis(0),
            auth_rejection_time_initial: Some(Duration::from_millis(0)),
            inactivity_timeout: Some(Duration::from_secs(60)),
            ..Default::default()
        });
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind loopback");
        let addr = listener.local_addr().expect("local address");
        let attempts = Arc::new(Mutex::new(Attempts::default()));
        let shutdown = Arc::new(tokio::sync::Notify::new());
        let mut handler = Handler {
            attempts: attempts.clone(),
            accepts,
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
            attempts,
            shutdown,
        }
    }
}

impl Drop for AuthServer {
    fn drop(&mut self) {
        self.shutdown.notify_waiters();
    }
}

/// A key pair of `algorithm` as an OpenSSH private key file, plus its public half.
/// With a `passphrase` the private key is encrypted the way `ssh-keygen` does.
fn make_key(algorithm: Algorithm, passphrase: Option<&str>) -> (String, ssh_key::PublicKey) {
    let mut rng = rand::rng();
    let key = PrivateKey::random(&mut rng, algorithm).expect("a key");
    let public = key.public_key().clone();
    let key = match passphrase {
        Some(p) => key.encrypt(&mut rng, p).expect("encrypt the key"),
        None => key,
    };
    let text = key.to_openssh(LineEnding::LF).expect("openssh text");
    (text.to_string(), public)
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

fn settings(server: &AuthServer, auth: SshAuth) -> SshSettings {
    SshSettings::new(
        server.addr,
        "tester",
        auth,
        trusting(),
        serux_transport::ssh::EgressGuard::allow_all(),
    )
}

// ---------------------------------------------------------------------------

#[tokio::test]
async fn ssh_auth_password_logs_in() {
    let server = AuthServer::start(Accepts {
        password: Some("right-password".into()),
        ..Default::default()
    })
    .await;

    let link = SshLink::connect(
        &settings(&server, SshAuth::password(secret("right-password"))),
        80,
        24,
    )
    .await
    .expect("connect");

    assert!(link.failure().is_none());
    assert_eq!(lock(&server.attempts).password, 1);
}

#[tokio::test]
async fn ssh_auth_wrong_password_is_auth_failed_after_one_attempt() {
    let server = AuthServer::start(Accepts {
        password: Some("right-password".into()),
        public_key: None,
        keyboard_answer: Some("never-tried".into()),
    })
    .await;

    let result = SshLink::connect(
        &settings(&server, SshAuth::password(secret("wrong-password"))),
        80,
        24,
    )
    .await;

    assert_eq!(result.err(), Some(SshError::AuthFailed));
    let seen = lock(&server.attempts);
    assert_eq!(seen.password, 1, "one attempt, no retry (F-CRED-03)");
    assert_eq!(seen.public_key, 0, "no other credential is tried");
    assert_eq!(seen.keyboard, 0, "no other method is tried");
    assert_eq!(seen.shells, 0);
}

#[tokio::test]
async fn ssh_auth_public_key_logs_in_for_each_algorithm() {
    let algorithms = [
        Algorithm::Ed25519,
        Algorithm::Ecdsa {
            curve: EcdsaCurve::NistP256,
        },
        Algorithm::Rsa { hash: None },
    ];
    for algorithm in algorithms {
        let (text, public) = make_key(algorithm.clone(), None);
        let server = AuthServer::start(Accepts {
            public_key: Some(public),
            ..Default::default()
        })
        .await;

        let auth = SshAuth::public_key(&text, None).expect("a usable key");
        let link = SshLink::connect(&settings(&server, auth), 80, 24).await;

        assert!(link.is_ok(), "{algorithm:?}: {:?}", link.err());
        assert_eq!(lock(&server.attempts).public_key, 1, "{algorithm:?}");
    }
}

#[tokio::test]
async fn ssh_auth_public_key_with_a_passphrase_logs_in() {
    let (text, public) = make_key(Algorithm::Ed25519, Some("key-passphrase"));
    let server = AuthServer::start(Accepts {
        public_key: Some(public),
        ..Default::default()
    })
    .await;

    let auth = SshAuth::public_key(&text, Some(secret("key-passphrase"))).expect("decrypts");
    let link = SshLink::connect(&settings(&server, auth), 80, 24).await;

    assert!(link.is_ok(), "{:?}", link.err());
}

#[tokio::test]
async fn ssh_auth_a_wrong_passphrase_is_refused_before_any_connection() {
    let (text, _) = make_key(Algorithm::Ed25519, Some("key-passphrase"));

    let result = SshAuth::public_key(&text, Some(secret("wrong")));

    assert!(matches!(result, Err(SshError::InvalidSetting(_))));
}

#[tokio::test]
async fn ssh_auth_an_encrypted_key_without_a_passphrase_is_refused() {
    let (text, _) = make_key(Algorithm::Ed25519, Some("key-passphrase"));

    let result = SshAuth::public_key(&text, None);

    assert!(matches!(result, Err(SshError::InvalidSetting(_))));
}

#[tokio::test]
async fn ssh_auth_a_key_the_server_does_not_know_is_auth_failed_after_one_attempt() {
    let (_, someone_else) = make_key(Algorithm::Ed25519, None);
    let (text, _) = make_key(Algorithm::Ed25519, None);
    let server = AuthServer::start(Accepts {
        public_key: Some(someone_else),
        password: Some("pw".into()),
        ..Default::default()
    })
    .await;

    let auth = SshAuth::public_key(&text, None).expect("a usable key");
    let result = SshLink::connect(&settings(&server, auth), 80, 24).await;

    assert_eq!(result.err(), Some(SshError::AuthFailed));
    let seen = lock(&server.attempts);
    assert_eq!(seen.password, 0, "no fallback to a password (F-CRED-03)");
    assert!(seen.public_key <= 1, "no retry with another key");
}

#[tokio::test]
async fn ssh_auth_keyboard_interactive_answers_every_prompt_with_the_password() {
    let server = AuthServer::start(Accepts {
        keyboard_answer: Some("right-password".into()),
        ..Default::default()
    })
    .await;

    let link = SshLink::connect(
        &settings(
            &server,
            SshAuth::keyboard_interactive(secret("right-password")),
        ),
        80,
        24,
    )
    .await;

    assert!(link.is_ok(), "{:?}", link.err());
    assert_eq!(lock(&server.attempts).keyboard, 1);
}

#[tokio::test]
async fn ssh_auth_keyboard_interactive_wrong_answer_is_auth_failed_after_one_attempt() {
    let server = AuthServer::start(Accepts {
        keyboard_answer: Some("right-password".into()),
        password: Some("right-password".into()),
        ..Default::default()
    })
    .await;

    let result = SshLink::connect(
        &settings(&server, SshAuth::keyboard_interactive(secret("wrong"))),
        80,
        24,
    )
    .await;

    assert_eq!(result.err(), Some(SshError::AuthFailed));
    let seen = lock(&server.attempts);
    assert_eq!(seen.keyboard, 1, "one round of answers, no retry");
    assert_eq!(seen.password, 0, "no fallback to the password method");
}

#[tokio::test]
async fn ssh_auth_the_settings_never_print_a_credential() {
    // RL-03: a password, a passphrase or a private key must not reach a log.
    let (text, _) = make_key(Algorithm::Ed25519, Some("canary-passphrase-5521"));
    let addr: SocketAddr = "127.0.0.1:22".parse().expect("address");
    let key_auth =
        SshAuth::public_key(&text, Some(secret("canary-passphrase-5521"))).expect("decrypts");
    let all = [
        SshAuth::password(secret("canary-password-7731")),
        SshAuth::keyboard_interactive(secret("canary-password-7731")),
        key_auth,
    ];

    for auth in all {
        let shown = format!(
            "{:?}",
            SshSettings::new(
                addr,
                "tester",
                auth,
                trusting(),
                serux_transport::ssh::EgressGuard::allow_all()
            )
        );

        assert!(!shown.contains("canary"), "{shown}");
        assert!(!shown.contains("OPENSSH"), "{shown}");
        assert!(shown.contains("tester"), "{shown}");
    }
}
