//! Questions an SSH connection puts to the person, and the answers (T35c,
//! DESIGN.md 4.14.2, RL-03, RL-07).
//!
//! A connection waits here without a timeout: no authentication is sent while a
//! host key is unanswered. Every question has one `PromptId`, answered at most
//! once. Whatever ends the wait other than an answer (the window closing, the
//! connection closing, a second answer) counts as a refusal, so no task is left
//! hanging.
//!
//! A typed secret passes through here as text because the person just typed it
//! (DESIGN.md 4.14.2). It is turned into `WriteBytes::Secret` the moment it
//! arrives and the text is cleared; it is never logged or put in an error.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serux_transport::ssh::{HostKeyChallenge, HostKeyDecision, HostKeyKind};
use serux_types::secret::WriteBytes;
use tokio::sync::oneshot;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the UI is asked, camelCase as in `ui/src/ssh/api.ts`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PromptBody {
    #[serde(rename_all = "camelCase")]
    HostKey {
        change: &'static str,
        host: String,
        port: u16,
        algorithm: String,
        fingerprint: String,
        recorded: Vec<String>,
    },
    /// Carries a label only. Never a credential, never a credential reference.
    Secret { label: &'static str },
    /// Whether to save the password just used (ADR-0050). The target only:
    /// never the password, never its reference.
    SavePassword {
        user: String,
        host: String,
        port: u16,
    },
    /// A serial login needs a user name and a password (ADR-0051 L1). Asks for
    /// both; carries nothing.
    LoginCredentials,
    /// Whether to save the password of this serial login user (ADR-0051 L2). The
    /// user only: never the password, never its reference.
    SaveLogin { user: String },
}

/// The event the UI receives.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PromptEvent {
    pub prompt_id: String,
    pub connection_id: String,
    #[serde(flatten)]
    pub body: PromptBody,
}

pub const PROMPT_EVENT: &str = "ssh-prompt";

/// What the person answered, as `session_answer` receives it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub prompt_id: String,
    pub decision: Option<Decision>,
    pub secret: Option<String>,
    /// The user name typed with a `loginCredentials` answer. Not a secret.
    #[serde(default)]
    pub user: Option<String>,
    /// The answer to a `savePassword` or `saveLogin` offer.
    #[serde(default)]
    pub save: Option<bool>,
    #[serde(default)]
    pub cancel: bool,
}

// A derived `Debug` would print the secret text, so there is none (RL-03).
impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Answer")
            .field("prompt_id", &self.prompt_id)
            .field("decision", &self.decision)
            .field("user", &self.user)
            .field("secret", &self.secret.as_ref().map(|_| "<redacted>"))
            .field("save", &self.save)
            .field("cancel", &self.cancel)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Decision {
    Trust,
    Reject,
}

/// Why an answer was not accepted. The text is for the log, not the person.
#[derive(Debug, PartialEq, Eq)]
pub enum AnswerError {
    /// No such question, or it was answered already.
    Unknown,
    /// The answer is not the kind the question asked for.
    WrongKind,
    /// The person said save and the save did not work. The text is for the log.
    SaveFailed(String),
}

/// What happens when a save offer is answered: `true` to save, `false` when
/// the person said no or the offer was dropped. It owns the password copy, so
/// the copy is zeroed when the action is used or dropped.
pub type SaveAction = Box<dyn FnOnce(bool) -> Result<(), String> + Send>;

enum Waiter {
    HostKey(oneshot::Sender<HostKeyDecision>),
    Secret(oneshot::Sender<Option<WriteBytes>>),
    SavePassword(SaveAction),
    /// The user and the password of a serial login; `None` when cancelled.
    Login(oneshot::Sender<Option<(String, WriteBytes)>>),
    SaveLogin(SaveAction),
}

struct Pending {
    connection: String,
    waiter: Waiter,
}

/// All questions waiting for an answer.
#[derive(Default)]
pub struct Prompts {
    next: AtomicU64,
    pending: Mutex<HashMap<String, Pending>>,
}

impl Prompts {
    fn register(&self, connection: &str, waiter: Waiter) -> String {
        let id = format!("p{}", self.next.fetch_add(1, Ordering::Relaxed));
        lock(&self.pending).insert(
            id.clone(),
            Pending {
                connection: connection.to_owned(),
                waiter,
            },
        );
        id
    }

    /// Ask whether to trust a host key. The receiver gives `Reject` if the
    /// question is dropped without an answer.
    pub fn ask_host_key(
        &self,
        connection: &str,
        challenge: &HostKeyChallenge,
    ) -> (PromptEvent, oneshot::Receiver<HostKeyDecision>) {
        let (tx, rx) = oneshot::channel();
        let id = self.register(connection, Waiter::HostKey(tx));
        let body = PromptBody::HostKey {
            change: match challenge.kind {
                HostKeyKind::Unknown => "unknown",
                HostKeyKind::Changed => "changed",
            },
            host: challenge.host.clone(),
            port: challenge.port,
            algorithm: challenge.algorithm.clone(),
            fingerprint: challenge.fingerprint.clone(),
            recorded: challenge.recorded.clone(),
        };
        (event(id, connection, body), rx)
    }

    /// Ask for a secret to type. The receiver gives `None` when cancelled.
    pub fn ask_secret(
        &self,
        connection: &str,
        label: &'static str,
    ) -> (PromptEvent, oneshot::Receiver<Option<WriteBytes>>) {
        let (tx, rx) = oneshot::channel();
        let id = self.register(connection, Waiter::Secret(tx));
        (event(id, connection, PromptBody::Secret { label }), rx)
    }

    /// Ask for the user name and the password of a serial login. The receiver gives
    /// `None` when the person cancels or the connection closes.
    pub fn ask_login(
        &self,
        connection: &str,
    ) -> (PromptEvent, oneshot::Receiver<Option<(String, WriteBytes)>>) {
        let (tx, rx) = oneshot::channel();
        let id = self.register(connection, Waiter::Login(tx));
        (event(id, connection, PromptBody::LoginCredentials), rx)
    }

    /// Offer to save the password of the serial login `user`. Nothing waits on it.
    /// `action` runs once, when it is answered or when the connection closes.
    pub fn offer_save_login(
        &self,
        connection: &str,
        user: &str,
        action: SaveAction,
    ) -> PromptEvent {
        let id = self.register(connection, Waiter::SaveLogin(action));
        let body = PromptBody::SaveLogin {
            user: user.to_owned(),
        };
        (event(id, connection, body)).clone()
    }

    /// Offer to save the password of `user@host:port`. Nothing waits on it: the
    /// connection is already up. `action` runs once, when it is answered or
    /// when the connection closes.
    pub fn offer_save_password(
        &self,
        connection: &str,
        user: &str,
        host: &str,
        port: u16,
        action: SaveAction,
    ) -> PromptEvent {
        let id = self.register(connection, Waiter::SavePassword(action));
        let body = PromptBody::SavePassword {
            user: user.to_owned(),
            host: host.to_owned(),
            port,
        };
        event(id, connection, body)
    }

    /// Deliver an answer. The question is gone afterwards, so a second answer
    /// to it is `Unknown`.
    pub fn answer(&self, mut answer: Answer) -> Result<(), AnswerError> {
        // The text becomes a zero-on-drop buffer straight away and the `String`
        // goes out of scope inside `into_secret`, so no plain copy is kept here.
        let secret = answer.secret.take().map(into_secret);
        self.deliver(&answer, secret)
    }

    fn deliver(&self, answer: &Answer, secret: Option<WriteBytes>) -> Result<(), AnswerError> {
        let mut map = lock(&self.pending);
        let Some(pending) = map.get(&answer.prompt_id) else {
            return Err(AnswerError::Unknown);
        };
        // A wrong kind leaves the question open: a mistaken call must not
        // cancel the question the person is still looking at.
        let only = |decision: bool, secret_given: bool, save: bool| {
            answer.decision.is_some() == decision
                && secret.is_some() == secret_given
                && answer.save.is_some() == save
                && answer.user.is_none()
        };
        let fits = match (&pending.waiter, answer.cancel) {
            (_, true) => true,
            (Waiter::HostKey(_), false) => only(true, false, false),
            (Waiter::Secret(_), false) => only(false, true, false),
            (Waiter::SavePassword(_), false) => only(false, false, true),
            (Waiter::Login(_), false) => {
                answer.decision.is_none()
                    && answer.save.is_none()
                    && secret.is_some()
                    && answer.user.is_some()
            }
            (Waiter::SaveLogin(_), false) => only(false, false, true),
        };
        if !fits {
            return Err(AnswerError::WrongKind);
        }
        let Some(pending) = map.remove(&answer.prompt_id) else {
            return Err(AnswerError::Unknown);
        };
        drop(map);
        match pending.waiter {
            Waiter::HostKey(tx) => {
                let decision = match (answer.cancel, answer.decision) {
                    (false, Some(Decision::Trust)) => HostKeyDecision::Trust,
                    _ => HostKeyDecision::Reject,
                };
                let _ = tx.send(decision);
            }
            Waiter::Secret(tx) => {
                let _ = tx.send(secret.filter(|_| !answer.cancel));
            }
            Waiter::SavePassword(action) | Waiter::SaveLogin(action) => {
                let yes = !answer.cancel && answer.save == Some(true);
                action(yes).map_err(AnswerError::SaveFailed)?;
            }
            Waiter::Login(tx) => {
                let given = match (answer.cancel, answer.user.clone(), secret) {
                    (false, Some(user), Some(secret)) => Some((user, secret)),
                    _ => None,
                };
                let _ = tx.send(given);
            }
        }
        Ok(())
    }

    /// Refuse every question of one connection. Used when it is closed.
    pub fn cancel_connection(&self, connection: &str) {
        let ids: Vec<String> = lock(&self.pending)
            .iter()
            .filter(|(_, p)| p.connection == connection)
            .map(|(id, _)| id.clone())
            .collect();
        for prompt_id in ids {
            let _ = self.answer(Answer {
                prompt_id,
                decision: None,
                secret: None,
                save: None,
                user: None,
                cancel: true,
            });
        }
    }

    /// How many questions are waiting. For tests and for shutdown.
    pub fn waiting(&self) -> usize {
        lock(&self.pending).len()
    }
}

/// Move the typed text into a zero-on-drop buffer. `into_bytes` reuses the
/// `String`'s allocation, so the text is not copied on the way.
fn into_secret(text: String) -> WriteBytes {
    WriteBytes::secret(text.into_bytes())
}

fn event(id: String, connection: &str, body: PromptBody) -> PromptEvent {
    PromptEvent {
        prompt_id: id,
        connection_id: connection.to_owned(),
        body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn challenge(kind: HostKeyKind) -> HostKeyChallenge {
        HostKeyChallenge {
            kind,
            host: "192.0.2.10".into(),
            port: 22,
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:new".into(),
            recorded: if kind == HostKeyKind::Changed {
                vec!["SHA256:old".into()]
            } else {
                vec![]
            },
        }
    }

    fn trust(id: &str) -> Answer {
        Answer {
            prompt_id: id.into(),
            decision: Some(Decision::Trust),
            secret: None,
            save: None,
            user: None,
            cancel: false,
        }
    }

    fn typed(id: &str, text: &str) -> Answer {
        Answer {
            prompt_id: id.into(),
            decision: None,
            secret: Some(text.into()),
            save: None,
            user: None,
            cancel: false,
        }
    }

    #[test]
    fn a_host_key_question_carries_the_old_and_new_fingerprints_in_camel_case() {
        let prompts = Prompts::default();
        let (ev, _rx) = prompts.ask_host_key("ssh:thor", &challenge(HostKeyKind::Changed));

        let v = serde_json::to_value(&ev).unwrap();

        assert_eq!(v["kind"], "hostKey");
        assert_eq!(v["change"], "changed");
        assert_eq!(v["connectionId"], "ssh:thor");
        assert_eq!(v["fingerprint"], "SHA256:new");
        assert_eq!(v["recorded"][0], "SHA256:old");
        assert!(v["promptId"].as_str().unwrap().starts_with('p'));
    }

    #[test]
    fn trusting_gives_trust_and_rejecting_gives_reject() {
        for (decision, want) in [
            (Decision::Trust, HostKeyDecision::Trust),
            (Decision::Reject, HostKeyDecision::Reject),
        ] {
            let prompts = Prompts::default();
            let (ev, mut rx) = prompts.ask_host_key("ssh:t", &challenge(HostKeyKind::Unknown));

            prompts
                .answer(Answer {
                    decision: Some(decision),
                    ..trust(&ev.prompt_id)
                })
                .unwrap();

            assert_eq!(rx.try_recv().unwrap(), want);
        }
    }

    #[test]
    fn a_question_can_be_answered_only_once() {
        let prompts = Prompts::default();
        let (ev, _rx) = prompts.ask_host_key("ssh:t", &challenge(HostKeyKind::Unknown));
        prompts.answer(trust(&ev.prompt_id)).unwrap();

        assert_eq!(
            prompts.answer(trust(&ev.prompt_id)),
            Err(AnswerError::Unknown)
        );
        assert_eq!(prompts.waiting(), 0);
    }

    #[test]
    fn an_unknown_prompt_id_is_refused() {
        let prompts = Prompts::default();

        assert_eq!(prompts.answer(trust("p999")), Err(AnswerError::Unknown));
    }

    #[test]
    fn a_secret_question_never_carries_the_secret_or_a_reference() {
        let prompts = Prompts::default();
        let (ev, _rx) = prompts.ask_secret("ssh:t", "password");

        let text = serde_json::to_string(&ev).unwrap();

        assert!(text.contains("\"label\":\"password\""));
        assert!(!text.contains("cred://"));
    }

    #[test]
    fn a_typed_secret_arrives_as_a_secret_and_only_once() {
        let prompts = Prompts::default();
        let (ev, mut rx) = prompts.ask_secret("ssh:t", "password");

        prompts.answer(typed(&ev.prompt_id, "hunter2")).unwrap();

        let got = rx.try_recv().unwrap().expect("a secret");
        assert!(got.is_secret(), "it must be a Secret, not plain bytes");
        assert_eq!(got.as_slice(), b"hunter2");
    }

    #[test]
    fn cancelling_a_secret_question_gives_none() {
        let prompts = Prompts::default();
        let (ev, mut rx) = prompts.ask_secret("ssh:t", "password");

        prompts
            .answer(Answer {
                prompt_id: ev.prompt_id,
                decision: None,
                secret: None,
                save: None,
                user: None,
                cancel: true,
            })
            .unwrap();

        assert!(rx.try_recv().unwrap().is_none());
    }

    #[test]
    fn a_cancel_that_also_carries_text_still_gives_none() {
        // A UI that sends both must not end up authenticating with what was typed.
        let prompts = Prompts::default();
        let (ev, mut rx) = prompts.ask_secret("ssh:t", "password");

        prompts
            .answer(Answer {
                prompt_id: ev.prompt_id,
                decision: None,
                secret: Some("typed-then-cancelled".into()),
                save: None,
                user: None,
                cancel: true,
            })
            .unwrap();

        assert!(rx.try_recv().unwrap().is_none());
    }

    #[test]
    fn a_wrong_kind_of_answer_leaves_the_question_open() {
        let prompts = Prompts::default();
        let (host, mut host_rx) = prompts.ask_host_key("ssh:t", &challenge(HostKeyKind::Unknown));
        let (secret, mut secret_rx) = prompts.ask_secret("ssh:t", "password");

        assert_eq!(
            prompts.answer(typed(&host.prompt_id, "x")),
            Err(AnswerError::WrongKind)
        );
        assert_eq!(
            prompts.answer(trust(&secret.prompt_id)),
            Err(AnswerError::WrongKind)
        );

        assert_eq!(prompts.waiting(), 2);
        assert!(host_rx.try_recv().is_err(), "still waiting");
        assert!(secret_rx.try_recv().is_err(), "still waiting");
    }

    #[test]
    fn closing_a_connection_refuses_all_of_its_questions_and_only_its_own() {
        let prompts = Prompts::default();
        let (_, mut a) = prompts.ask_host_key("ssh:a", &challenge(HostKeyKind::Unknown));
        let (_, mut b) = prompts.ask_secret("ssh:a", "password");
        let (_, mut other) = prompts.ask_host_key("ssh:b", &challenge(HostKeyKind::Unknown));

        prompts.cancel_connection("ssh:a");

        assert_eq!(a.try_recv().unwrap(), HostKeyDecision::Reject);
        assert!(b.try_recv().unwrap().is_none());
        assert!(
            other.try_recv().is_err(),
            "the other connection still waits"
        );
        assert_eq!(prompts.waiting(), 1);
    }

    #[test]
    fn an_answer_never_prints_its_secret() {
        let a = typed("p1", "canary-hunter2");

        assert!(!format!("{a:?}").contains("canary"));
    }

    #[tokio::test]
    async fn a_question_dropped_without_an_answer_ends_the_wait() {
        let prompts = Prompts::default();
        let (_, rx) = prompts.ask_host_key("ssh:t", &challenge(HostKeyKind::Unknown));

        // The registry going away drops the sender; the waiter must not hang.
        drop(prompts);

        assert!(rx.await.is_err());
    }

    // ADR-0050: the offer to save a password. It carries the target, never the
    // password, and the connection does not wait for it.

    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    fn save(id: &str, yes: bool) -> Answer {
        Answer {
            prompt_id: id.into(),
            decision: None,
            secret: None,
            save: Some(yes),
            user: None,
            cancel: false,
        }
    }

    /// An action that counts how it was called and can be told to fail.
    fn action(fails: bool) -> (SaveAction, Arc<Mutex<Vec<bool>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&calls);
        let act: SaveAction = Box::new(move |yes| {
            seen.lock().unwrap().push(yes);
            if fails && yes {
                Err("the store is locked".into())
            } else {
                Ok(())
            }
        });
        (act, calls)
    }

    #[test]
    fn ssh_password_the_offer_names_the_target_and_holds_no_password() {
        let prompts = Prompts::default();
        let (act, _) = action(false);

        let ev = prompts.offer_save_password("ssh:thor", "root", "10.0.0.5", 22, act);

        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["kind"], "savePassword");
        assert_eq!(v["connectionId"], "ssh:thor");
        assert_eq!(v["user"], "root");
        assert_eq!(v["host"], "10.0.0.5");
        assert_eq!(v["port"], 22);
        let mut keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            ["connectionId", "host", "kind", "port", "promptId", "user"]
        );
    }

    #[test]
    fn ssh_password_saying_yes_runs_the_save_and_saying_no_runs_nothing() {
        for (yes, want) in [(true, vec![true]), (false, vec![false])] {
            let prompts = Prompts::default();
            let (act, calls) = action(false);
            let ev = prompts.offer_save_password("ssh:t", "root", "h", 22, act);

            prompts.answer(save(&ev.prompt_id, yes)).unwrap();

            assert_eq!(*calls.lock().unwrap(), want);
            assert_eq!(prompts.waiting(), 0);
        }
    }

    #[test]
    fn ssh_password_a_save_that_fails_is_reported_and_the_offer_is_gone() {
        let prompts = Prompts::default();
        let (act, _) = action(true);
        let ev = prompts.offer_save_password("ssh:t", "root", "h", 22, act);

        let result = prompts.answer(save(&ev.prompt_id, true));

        assert!(
            matches!(result, Err(AnswerError::SaveFailed(_))),
            "{result:?}"
        );
        assert_eq!(
            prompts.answer(save(&ev.prompt_id, true)),
            Err(AnswerError::Unknown)
        );
    }

    #[test]
    fn ssh_password_a_secret_or_a_decision_is_not_an_answer_to_the_offer() {
        let prompts = Prompts::default();
        let (act, calls) = action(false);
        let ev = prompts.offer_save_password("ssh:t", "root", "h", 22, act);

        assert_eq!(
            prompts.answer(typed(&ev.prompt_id, "x")),
            Err(AnswerError::WrongKind)
        );
        assert_eq!(
            prompts.answer(trust(&ev.prompt_id)),
            Err(AnswerError::WrongKind)
        );
        assert!(calls.lock().unwrap().is_empty());
        assert_eq!(prompts.waiting(), 1, "the offer is still open");
    }

    #[test]
    fn ssh_password_a_save_answer_is_not_an_answer_to_a_secret_question() {
        let prompts = Prompts::default();
        let (ev, _rx) = prompts.ask_secret("ssh:t", "password");

        assert_eq!(
            prompts.answer(save(&ev.prompt_id, true)),
            Err(AnswerError::WrongKind)
        );
    }

    #[test]
    fn ssh_password_closing_the_connection_drops_the_offer_without_saving() {
        let prompts = Prompts::default();
        let (act, calls) = action(false);
        let ev = prompts.offer_save_password("ssh:t", "root", "h", 22, act);

        prompts.cancel_connection("ssh:t");

        assert_eq!(*calls.lock().unwrap(), [false]);
        assert_eq!(
            prompts.answer(save(&ev.prompt_id, true)),
            Err(AnswerError::Unknown)
        );
    }

    #[test]
    fn ssh_password_the_password_is_dropped_with_the_offer() {
        // The action owns the password copy; dropping the registry must drop it.
        let dropped = Arc::new(AtomicUsize::new(0));
        struct Guard(Arc<AtomicUsize>);
        impl Drop for Guard {
            fn drop(&mut self) {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
        let guard = Guard(Arc::clone(&dropped));
        let prompts = Prompts::default();
        let act: SaveAction = Box::new(move |_| {
            let _keep = &guard;
            Ok(())
        });
        prompts.offer_save_password("ssh:t", "root", "h", 22, act);

        drop(prompts);

        assert_eq!(dropped.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    // ADR-0051: the serial login questions.

    fn login_answer(id: &str, user: &str, password: &str) -> Answer {
        Answer {
            prompt_id: id.into(),
            decision: None,
            secret: Some(password.into()),
            user: Some(user.into()),
            save: None,
            cancel: false,
        }
    }

    #[test]
    fn login_the_credentials_question_carries_nothing_and_is_answered_with_user_and_password() {
        let prompts = Prompts::default();
        let (ev, mut rx) = prompts.ask_login("com:thor");

        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["kind"], "loginCredentials");
        assert_eq!(v["connectionId"], "com:thor");
        assert_eq!(
            v.as_object().unwrap().len(),
            3,
            "kind, prompt id, connection: {v}"
        );

        prompts
            .answer(login_answer(&ev.prompt_id, "root", "pw"))
            .unwrap();
        let (user, secret) = rx.try_recv().unwrap().expect("given");
        assert_eq!(user, "root");
        assert!(secret.is_secret());
        assert_eq!(secret.as_slice(), b"pw");
    }

    #[test]
    fn login_the_credentials_question_needs_both_a_user_and_a_secret() {
        let prompts = Prompts::default();
        let (ev, _rx) = prompts.ask_login("com:thor");
        let no_user = Answer {
            user: None,
            ..login_answer(&ev.prompt_id, "x", "pw")
        };
        assert_eq!(prompts.answer(no_user), Err(AnswerError::WrongKind));
        let no_secret = Answer {
            secret: None,
            ..login_answer(&ev.prompt_id, "root", "x")
        };
        assert_eq!(prompts.answer(no_secret), Err(AnswerError::WrongKind));
        assert_eq!(
            prompts.waiting(),
            1,
            "a wrong answer leaves the question open"
        );
    }

    #[test]
    fn login_cancelling_the_credentials_question_gives_nothing() {
        let prompts = Prompts::default();
        let (ev, mut rx) = prompts.ask_login("com:thor");
        prompts
            .answer(Answer {
                prompt_id: ev.prompt_id,
                decision: None,
                secret: None,
                user: None,
                save: None,
                cancel: true,
            })
            .unwrap();
        assert!(rx.try_recv().unwrap().is_none());
    }

    #[test]
    fn login_closing_the_connection_cancels_its_credentials_question() {
        let prompts = Prompts::default();
        let (_ev, mut rx) = prompts.ask_login("com:thor");
        prompts.cancel_connection("com:thor");
        assert!(rx.try_recv().unwrap().is_none());
        assert_eq!(prompts.waiting(), 0);
    }

    #[test]
    fn login_a_user_name_is_refused_on_the_other_kinds_of_question() {
        let prompts = Prompts::default();
        let (ev, _rx) = prompts.ask_secret("ssh:t", "password");
        let with_user = Answer {
            user: Some("root".into()),
            ..typed(&ev.prompt_id, "pw")
        };
        assert_eq!(prompts.answer(with_user), Err(AnswerError::WrongKind));
    }

    #[test]
    fn login_the_save_offer_names_the_user_only_and_runs_once_with_the_answer() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&calls);
        let prompts = Prompts::default();
        let ev = prompts.offer_save_login(
            "com:thor",
            "root",
            Box::new(move |yes| {
                log.lock().unwrap().push(yes);
                Ok(())
            }),
        );

        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["kind"], "saveLogin");
        assert_eq!(v["user"], "root");

        prompts.answer(save(&ev.prompt_id, true)).unwrap();
        assert_eq!(*calls.lock().unwrap(), [true]);
        assert_eq!(
            prompts.answer(save(&ev.prompt_id, true)),
            Err(AnswerError::Unknown)
        );
    }
}
