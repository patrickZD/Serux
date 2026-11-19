//! The life of one SSH connection: connect, ask the person what is needed,
//! notice a drop, reconnect by hand (T35c, DESIGN.md 4.14.2, F-SSH-02, F-SSH-05,
//! RL-03, RL-07).
//!
//! The real connect is behind `Dialer`, so the order of questions and the
//! reconnect rules are tested without a server. What is fixed here and not left
//! to the dialer:
//!
//! - Where the secret comes from: a saved credential is read in the backend and
//!   never sent to the UI; only when there is none, or the store holds nothing
//!   under that name, is the person asked.
//! - A failed read of the saved credential stops the connection. It does not
//!   fall back to asking, so a locked store is not mistaken for "no credential".
//! - A cancelled question ends the connection with no other method tried
//!   (F-CRED-03).

use std::fmt;
use std::sync::Arc;

use serux_transport::ssh::SshError;
use serux_transport::ByteLink;
use serux_types::secret::WriteBytes;

/// How the person proves who they are, as the form says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthChoice {
    Password,
    KeyboardInteractive,
    /// An OpenSSH private key. Its passphrase, if it has one, is a secret to
    /// fetch or ask for like a password.
    PublicKey {
        key_text: String,
        has_passphrase: bool,
    },
}

impl AuthChoice {
    /// The label shown with a secret question. A name, never a value.
    pub fn secret_label(&self) -> Option<&'static str> {
        match self {
            AuthChoice::Password => Some("password"),
            AuthChoice::KeyboardInteractive => Some("keyboard-interactive"),
            AuthChoice::PublicKey {
                has_passphrase: true,
                ..
            } => Some("passphrase"),
            AuthChoice::PublicKey { .. } => None,
        }
    }
}

/// Reads a saved credential. `Ok(None)` means nothing is saved under that
/// name. `Err` means the store is there but failed, which is not the same as
/// "no credential" and must not fall back to asking.
pub type SavedLoader = Box<dyn Fn() -> Result<Option<WriteBytes>, String> + Send + Sync>;

/// Why a connection could not start. The text is for the person.
#[derive(Debug, PartialEq, Eq)]
pub enum ConnectError {
    /// The person cancelled a question. Nothing else was tried.
    Cancelled,
    /// A saved credential was chosen but the store could not give it.
    SavedCredential(String),
    Ssh(SshError),
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConnectError::Cancelled => write!(f, "cancelled"),
            ConnectError::SavedCredential(why) => {
                write!(f, "cannot read the saved credential: {why}")
            }
            ConnectError::Ssh(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ConnectError {}

impl From<SshError> for ConnectError {
    fn from(e: SshError) -> Self {
        ConnectError::Ssh(e)
    }
}

pub type SecretFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Option<WriteBytes>> + Send>>;

/// Asks the person for a secret and waits. `None` means they cancelled.
pub trait SecretAsker: Send + Sync {
    fn ask(&self, label: &'static str) -> SecretFuture;
}

/// A connection that is up: the link to read and write, and the view the
/// monitor uses to see whether it is still up.
pub struct Dialed {
    pub link: Arc<dyn ByteLink>,
    pub watch: Arc<dyn crate::ssh_monitor::Observed>,
}

pub type DialFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<Dialed, SshError>> + Send>>;

/// Makes the real connection once the secret is known. The host key question
/// happens inside it, during the key exchange.
pub trait Dialer: Send + Sync {
    fn dial(&self, auth: AuthChoice, secret: Option<WriteBytes>) -> DialFuture;
}

/// Decide where the secret comes from, then connect.
///
/// `saved` reads a saved credential; pass `None` when none was chosen. A read
/// that returns `Ok(None)` is the same as none chosen; a read that returns
/// `Err` stops here and does not ask (DESIGN.md 4.14.2, F-CRED-03).
pub async fn connect(
    dialer: &dyn Dialer,
    asker: &dyn SecretAsker,
    saved: Option<&SavedLoader>,
    auth: &AuthChoice,
) -> Result<Dialed, ConnectError> {
    let secret = match auth.secret_label() {
        None => None,
        Some(label) => Some(secret_for(asker, saved, label).await?),
    };
    Ok(dialer.dial(auth.clone(), secret).await?)
}

async fn secret_for(
    asker: &dyn SecretAsker,
    saved: Option<&SavedLoader>,
    label: &'static str,
) -> Result<WriteBytes, ConnectError> {
    if let Some(load) = saved {
        match load() {
            Ok(Some(secret)) => return Ok(secret),
            // Nothing saved under that name: ask, as if none had been chosen.
            Ok(None) => {}
            // The store is there but failed. Asking now would hide that.
            Err(why) => return Err(ConnectError::SavedCredential(why)),
        }
    }
    asker.ask(label).await.ok_or(ConnectError::Cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_transport::{LinkError, LinkState, RxChunk};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;
    use tokio::sync::broadcast;

    struct Asker {
        answer: Mutex<Option<Option<WriteBytes>>>,
        asked: Mutex<Vec<&'static str>>,
    }

    impl Asker {
        fn answering(text: &str) -> Self {
            Self {
                answer: Mutex::new(Some(Some(WriteBytes::secret(text.as_bytes().to_vec())))),
                asked: Mutex::new(Vec::new()),
            }
        }
        fn cancelling() -> Self {
            Self {
                answer: Mutex::new(Some(None)),
                asked: Mutex::new(Vec::new()),
            }
        }
        fn asked(&self) -> Vec<&'static str> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl SecretAsker for Asker {
        fn ask(&self, label: &'static str) -> SecretFuture {
            self.asked.lock().unwrap().push(label);
            let answer = self.answer.lock().unwrap().take().expect("asked once");
            Box::pin(async move { answer })
        }
    }

    struct AlwaysUp;

    impl crate::ssh_monitor::Observed for AlwaysUp {
        fn status(&self) -> serux_types::status::ConnectionStatus {
            serux_types::status::ConnectionStatus::Connected
        }
        fn reason(&self) -> Option<String> {
            None
        }
        fn close(&self) {}
        fn resize(&self, _cols: u16, _rows: u16) -> Result<(), String> {
            Ok(())
        }
    }

    struct FakeLink(broadcast::Sender<RxChunk>);

    impl ByteLink for FakeLink {
        fn write(&self, _: WriteBytes) -> Result<(), LinkError> {
            Ok(())
        }
        fn subscribe(&self) -> broadcast::Receiver<RxChunk> {
            self.0.subscribe()
        }
        fn state(&self) -> LinkState {
            LinkState::Open
        }
    }

    /// What the dialer was handed, kept so a test can check it.
    struct Call {
        secret: Option<Vec<u8>>,
        was_secret_type: bool,
    }

    struct FakeDialer {
        calls: Mutex<Vec<Call>>,
        outcome: Mutex<Option<Result<(), SshError>>>,
    }

    impl FakeDialer {
        fn ok() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                outcome: Mutex::new(Some(Ok(()))),
            }
        }
        fn failing(with: SshError) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                outcome: Mutex::new(Some(Err(with))),
            }
        }
        fn count(&self) -> usize {
            self.calls.lock().unwrap().len()
        }
        fn last(&self) -> Call {
            self.calls.lock().unwrap().pop().expect("a call")
        }
    }

    impl Dialer for FakeDialer {
        fn dial(&self, _auth: AuthChoice, secret: Option<WriteBytes>) -> DialFuture {
            self.calls.lock().unwrap().push(Call {
                secret: secret.as_ref().map(|s| s.as_slice().to_vec()),
                was_secret_type: secret.as_ref().is_some_and(WriteBytes::is_secret),
            });
            let outcome = self.outcome.lock().unwrap().take().expect("dialed once");
            Box::pin(async move {
                outcome.map(|()| {
                    let (tx, _) = broadcast::channel(1);
                    Dialed {
                        link: Arc::new(FakeLink(tx)) as Arc<dyn ByteLink>,
                        watch: Arc::new(AlwaysUp),
                    }
                })
            })
        }
    }

    fn encrypted_key() -> AuthChoice {
        AuthChoice::PublicKey {
            key_text: "fake".into(),
            has_passphrase: true,
        }
    }

    fn plain_key() -> AuthChoice {
        AuthChoice::PublicKey {
            key_text: "fake".into(),
            has_passphrase: false,
        }
    }

    fn loader(value: Option<&'static [u8]>) -> (SavedLoader, Arc<AtomicUsize>) {
        let reads = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&reads);
        let load: SavedLoader = Box::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(value.map(|v| WriteBytes::secret(v.to_vec())))
        });
        (load, reads)
    }

    #[tokio::test]
    async fn a_saved_credential_is_used_and_the_person_is_not_asked() {
        let (asker, dialer) = (Asker::answering("typed"), FakeDialer::ok());
        let (load, reads) = loader(Some(b"saved-secret"));

        connect(&dialer, &asker, Some(&load), &AuthChoice::Password)
            .await
            .unwrap();

        assert!(asker.asked().is_empty(), "the UI must not be asked");
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        let call = dialer.last();
        assert_eq!(call.secret.as_deref(), Some(&b"saved-secret"[..]));
        assert!(call.was_secret_type, "it travels as a Secret");
    }

    #[tokio::test]
    async fn without_a_saved_credential_the_person_is_asked_with_the_right_label() {
        let (asker, dialer) = (Asker::answering("typed"), FakeDialer::ok());

        connect(&dialer, &asker, None, &AuthChoice::Password)
            .await
            .unwrap();

        assert_eq!(asker.asked(), vec!["password"]);
        assert_eq!(dialer.last().secret.as_deref(), Some(&b"typed"[..]));
    }

    #[tokio::test]
    async fn a_reference_with_nothing_behind_it_falls_back_to_asking() {
        let (asker, dialer) = (Asker::answering("typed"), FakeDialer::ok());
        let (load, _) = loader(None);

        connect(&dialer, &asker, Some(&load), &AuthChoice::Password)
            .await
            .unwrap();

        assert_eq!(asker.asked(), vec!["password"]);
    }

    #[tokio::test]
    async fn a_store_that_fails_stops_the_connection_instead_of_asking() {
        let (asker, dialer) = (Asker::answering("typed"), FakeDialer::ok());
        let load: SavedLoader = Box::new(|| Err("the store is locked".to_owned()));

        let err = connect(&dialer, &asker, Some(&load), &AuthChoice::Password)
            .await
            .err()
            .expect("an error");

        assert!(matches!(err, ConnectError::SavedCredential(_)));
        assert!(asker.asked().is_empty());
        assert_eq!(dialer.count(), 0, "no connection attempt on a locked store");
    }

    #[tokio::test]
    async fn cancelling_the_question_dials_nothing() {
        let (asker, dialer) = (Asker::cancelling(), FakeDialer::ok());

        let err = connect(&dialer, &asker, None, &AuthChoice::Password)
            .await
            .err()
            .expect("an error");

        assert_eq!(err, ConnectError::Cancelled);
        assert_eq!(dialer.count(), 0);
    }

    #[tokio::test]
    async fn a_key_without_a_passphrase_asks_nothing() {
        let (asker, dialer) = (Asker::cancelling(), FakeDialer::ok());

        connect(&dialer, &asker, None, &plain_key()).await.unwrap();

        assert!(asker.asked().is_empty());
        assert!(dialer.last().secret.is_none());
    }

    #[tokio::test]
    async fn a_key_with_a_passphrase_asks_for_the_passphrase() {
        let (asker, dialer) = (Asker::answering("phrase"), FakeDialer::ok());

        connect(&dialer, &asker, None, &encrypted_key())
            .await
            .unwrap();

        assert_eq!(asker.asked(), vec!["passphrase"]);
    }

    #[tokio::test]
    async fn keyboard_interactive_asks_with_its_own_label() {
        let (asker, dialer) = (Asker::answering("otp"), FakeDialer::ok());

        connect(&dialer, &asker, None, &AuthChoice::KeyboardInteractive)
            .await
            .unwrap();

        assert_eq!(asker.asked(), vec!["keyboard-interactive"]);
    }

    #[tokio::test]
    async fn a_refusal_by_the_server_is_passed_on_and_not_retried() {
        let (asker, dialer) = (
            Asker::answering("typed"),
            FakeDialer::failing(SshError::AuthFailed),
        );

        let err = connect(&dialer, &asker, None, &AuthChoice::Password)
            .await
            .err()
            .expect("an error");

        assert_eq!(err, ConnectError::Ssh(SshError::AuthFailed));
        assert_eq!(dialer.count(), 1, "tried once (F-CRED-03)");
        assert_eq!(asker.asked().len(), 1, "not asked a second time");
    }
}
