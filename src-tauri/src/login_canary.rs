//! A serial login on a fake console, through the secure-input question, the audit
//! and the credential store (T134, AC-168, AC-04, ADR-0051). The password is a
//! canary: it must reach the console and nothing else (RL-03).
//!
//! The person is played by a task that answers the questions the way the window
//! does, through `Prompts::answer`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serux_console::testkit::FakeConsole;
use serux_console::{run_login, ConsoleState, LoginError, LoginRun, LoginSecrets, Profile};
use serux_policy::{
    AiAction, ApprovalBook, Approved, ConsoleAccepts, Context, Nonce, Outcome, Source, LINUX_SHELL,
};
use serux_store::credential::CredentialError;
use serux_store::login_password::LoginTarget;
use serux_store::meta::{ConnectionConfig, CredentialRef, DeviceSnapshot};
use serux_store::testutil::TempDir;
use serux_types::ids::DeviceId;
use serux_types::permission::Mode;
use serux_types::secret::WriteBytes;
use serux_types::status::ActionStatus;
use time::macros::datetime;
use time::OffsetDateTime;

use crate::audit_queue::ActionAudit;
use crate::catalog::{CatalogState, DeviceForm};
use crate::device_session::{DeviceSessions, NewConnection};
use crate::serial_login::AppLoginSecrets;
use crate::ssh_password::PasswordStore;
use crate::ssh_prompt::{Answer, PromptBody, PromptEvent, Prompts};

const CANARY: &str = "CANARY-serial-login-3fa9c1";

#[derive(Default)]
struct FakeStore {
    values: Mutex<HashMap<String, Vec<u8>>>,
    temporary: bool,
    fail_load: AtomicBool,
}

impl PasswordStore for FakeStore {
    fn persistent(&self) -> bool {
        !self.temporary
    }
    fn save(&self, r: &CredentialRef, secret: &WriteBytes) -> Result<(), CredentialError> {
        self.values
            .lock()
            .unwrap()
            .insert(r.to_string(), secret.as_slice().to_vec());
        Ok(())
    }
    fn load(&self, r: &CredentialRef) -> Result<WriteBytes, CredentialError> {
        if self.fail_load.load(Ordering::SeqCst) {
            return Err(CredentialError::Unavailable("locked".into()));
        }
        match self.values.lock().unwrap().get(&r.to_string()) {
            Some(v) => Ok(WriteBytes::secret(v.clone())),
            None => Err(CredentialError::NotFound),
        }
    }
    fn delete(&self, r: &CredentialRef) -> Result<(), CredentialError> {
        self.values.lock().unwrap().remove(&r.to_string());
        Ok(())
    }
}

/// What the window would be shown, as JSON text, in order.
type Shown = Arc<Mutex<Vec<String>>>;

struct Rig {
    home: TempDir,
    catalog: Arc<CatalogState>,
    store: Arc<FakeStore>,
    prompts: Arc<Prompts>,
    sessions: Arc<DeviceSessions>,
    shown: Shown,
    session_dir: std::path::PathBuf,
}

fn at(second: i64) -> OffsetDateTime {
    datetime!(2026-11-26 10:00:00 UTC) + time::Duration::seconds(second)
}

fn dev() -> DeviceId {
    DeviceId::new("thor-a").unwrap()
}

impl Rig {
    fn new(store: FakeStore) -> Self {
        let home = TempDir::new();
        let catalog = Arc::new(CatalogState::open(home.path().to_path_buf()).unwrap());
        catalog
            .create_device(DeviceForm {
                name: "Thor A".into(),
                ..DeviceForm::default()
            })
            .unwrap();
        let sessions = Arc::new(DeviceSessions::new(home.path().to_path_buf()));
        let snapshot = DeviceSnapshot {
            id: dev(),
            name: "Thor A".into(),
            model_no: None,
            software_version: None,
            tags: vec![],
        };
        let session_dir = sessions
            .open(
                &snapshot,
                NewConnection {
                    id: "com:com5".parse().unwrap(),
                    display_name: "COM5".into(),
                    config: ConnectionConfig::Serial {
                        port: "COM5".into(),
                        baud: 115_200,
                        data_bits: 8,
                        parity: "none".into(),
                        stop_bits: "1".into(),
                        flow: "none".into(),
                    },
                },
                at(0),
            )
            .unwrap();
        Self {
            home,
            catalog,
            store: Arc::new(store),
            prompts: Arc::new(Prompts::default()),
            sessions,
            shown: Arc::default(),
            session_dir,
        }
    }

    /// The secrets of one login. `credential_ref` is what the model named.
    fn secrets(&self, credential_ref: Option<&str>) -> AppLoginSecrets {
        let shown = self.shown.clone();
        let (catalog, store) = (self.catalog.clone(), self.store.clone());
        AppLoginSecrets::new(
            self.catalog.clone(),
            self.store.clone(),
            self.prompts.clone(),
            Arc::new(move |event: PromptEvent| {
                shown
                    .lock()
                    .unwrap()
                    .push(serde_json::to_string(&event).unwrap());
            }),
            dev(),
            "com:com5",
            credential_ref.map(str::to_owned),
            Arc::new(move |target: &LoginTarget, password: &[u8]| {
                crate::serial_login::save_login(&catalog, &*store, &dev(), target, password)
            }),
        )
    }

    /// Play the person: answer each question that appears with `reply`, until told to stop.
    fn person(
        &self,
        reply: impl Fn(&PromptBody, &str) -> Option<Answer> + Send + 'static,
    ) -> Person {
        let (prompts, shown) = (self.prompts.clone(), self.shown.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let answered = Arc::new(AtomicUsize::new(0));
        let handle = {
            let (stop, answered) = (stop.clone(), answered.clone());
            tokio::spawn(async move {
                let mut seen = 0;
                while !stop.load(Ordering::SeqCst) {
                    let next = shown.lock().unwrap().get(seen).cloned();
                    if let Some(text) = next {
                        seen += 1;
                        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
                        let id = v["promptId"].as_str().unwrap().to_owned();
                        let body = match v["kind"].as_str().unwrap() {
                            "loginCredentials" => PromptBody::LoginCredentials,
                            "saveLogin" => PromptBody::SaveLogin {
                                user: v["user"].as_str().unwrap().to_owned(),
                            },
                            other => panic!("unexpected question {other}"),
                        };
                        if let Some(answer) = reply(&body, &id) {
                            let _ = prompts.answer(answer);
                            answered.fetch_add(1, Ordering::SeqCst);
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
        };
        Person {
            stop,
            handle,
            answered,
        }
    }

    fn events_text(&self) -> String {
        self.sessions.flush("thor-a", at(5)).unwrap();
        std::fs::read_to_string(self.session_dir.join("events.jsonl")).unwrap_or_default()
    }

    /// Every file of the home directory and the session, as text, for the canary search.
    fn everything_on_disk(&self) -> String {
        let mut out = self.events_text();
        for root in [self.home.path().to_path_buf(), self.session_dir.clone()] {
            collect(&root, &mut out);
        }
        out
    }
}

fn collect(dir: &std::path::Path, out: &mut String) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if let Ok(text) = std::fs::read_to_string(&path) {
            out.push_str(&text);
        }
    }
}

struct Person {
    stop: Arc<AtomicBool>,
    handle: tokio::task::JoinHandle<()>,
    answered: Arc<AtomicUsize>,
}

impl Person {
    async fn leave(self) -> usize {
        // Give the last question a moment to be answered.
        tokio::time::sleep(Duration::from_millis(60)).await;
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.handle.await;
        self.answered.load(Ordering::SeqCst)
    }
}

fn types(
    user: &str,
    password: &str,
) -> impl Fn(&PromptBody, &str) -> Option<Answer> + Send + 'static {
    let (user, password) = (user.to_owned(), password.to_owned());
    move |body, id| match body {
        PromptBody::LoginCredentials => Some(Answer {
            prompt_id: id.to_owned(),
            decision: None,
            secret: Some(password.clone()),
            user: Some(user.clone()),
            save: None,
            cancel: false,
        }),
        _ => None,
    }
}

fn approved() -> Approved<AiAction> {
    let ctx = Context {
        mode: Mode::Auto,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: "act-login".into(),
        connection: "com:com5".into(),
        command: "login".into(),
    };
    let mut book = ApprovalBook::default();
    let (_, outcome) = book
        .submit(action, Source::Ai, &ctx, Nonce::from_random([8; 16]))
        .expect("submit");
    match outcome {
        Outcome::Approved(a) => a,
        Outcome::Pending(card) => book
            .redeem(&card.action.id, card.nonce.as_str(), true, &ctx)
            .expect("redeem"),
        other => panic!("unexpected {other:?}"),
    }
}

fn profile() -> &'static Profile {
    Box::leak(Box::new(Profile::linux_posix().expect("profile")))
}

fn options<'a>(credential_ref: &'a str) -> LoginRun<'a> {
    LoginRun {
        profile: profile(),
        credential_ref,
        timeout: Duration::from_secs(5),
        takeover: None,
    }
}

async fn login(
    rig: &Rig,
    console: &Arc<FakeConsole>,
    secrets: &mut AppLoginSecrets,
) -> Result<serux_console::LoginReport, LoginError> {
    let audit = ActionAudit {
        sink: &*rig.sessions,
        device: "thor-a",
        conversation: None,
        linked: false,
    };
    run_login(
        approved(),
        ConsoleState::LoginPrompt,
        &**console,
        &audit,
        secrets,
        options("cred://thor-a/login"),
    )
    .await
}

fn console() -> Arc<FakeConsole> {
    let console = FakeConsole::new().with_login(CANARY);
    console.show_entry_prompt();
    console
}

#[tokio::test]
async fn login_canary_a_typed_password_reaches_the_console_and_nothing_else() {
    let rig = Rig::new(FakeStore::default());
    let console = console();
    let person = rig.person(|body, id| match body {
        PromptBody::LoginCredentials => types("root", CANARY)(body, id),
        PromptBody::SaveLogin { .. } => Some(Answer {
            prompt_id: id.to_owned(),
            decision: None,
            secret: None,
            user: None,
            save: Some(true),
            cancel: false,
        }),
        _ => None,
    });
    let mut secrets = rig.secrets(None);

    let report = login(&rig, &console, &mut secrets).await.expect("login");
    secrets.offer_save(report.status == ActionStatus::Succeeded);
    let answered = person.leave().await;

    assert_eq!(report.status, ActionStatus::Succeeded);
    assert_eq!(report.state_after, ConsoleState::ShellIdle);
    assert!(!report.password_was_saved, "it was typed this time");
    assert_eq!(answered, 2, "the credentials, then the offer to save");
    assert!(String::from_utf8_lossy(&console.written()).contains(CANARY));
    // It went to the console, to the store through the save, and nowhere else.
    assert!(!format!("{report:?}").contains(CANARY));
    for shown in rig.shown.lock().unwrap().iter() {
        assert!(!shown.contains(CANARY), "a question carried it: {shown}");
    }
    let disk = rig.everything_on_disk();
    assert!(
        !disk.contains(CANARY),
        "the password is on disk outside the store"
    );
    let reference = LoginTarget::new("root").credential_ref(&dev());
    assert_eq!(
        rig.store
            .values
            .lock()
            .unwrap()
            .get(&reference.to_string())
            .map(Vec::as_slice),
        Some(CANARY.as_bytes())
    );
    assert_eq!(
        rig.catalog.login_passwords_of(&dev()).unwrap(),
        [LoginTarget::new("root")]
    );
}

#[tokio::test]
async fn login_canary_the_audit_has_the_fill_and_no_password() {
    let rig = Rig::new(FakeStore::default());
    let console = console();
    let person = rig.person(types("root", CANARY));
    let mut secrets = rig.secrets(None);

    login(&rig, &console, &mut secrets).await.expect("login");
    person.leave().await;

    let events = rig.events_text();
    assert!(events.contains("credential.filled"));
    assert!(events.contains("serial_login"));
    assert!(events.contains("act-login"));
    assert!(!events.contains(CANARY));
}

#[tokio::test]
async fn login_canary_a_saved_password_is_used_without_asking_and_is_marked_saved() {
    let rig = Rig::new(FakeStore::default());
    crate::serial_login::save_login(
        &rig.catalog,
        &*rig.store,
        &dev(),
        &LoginTarget::new("root"),
        CANARY.as_bytes(),
    )
    .unwrap();
    let console = console();
    let reference = LoginTarget::new("root").credential_ref(&dev()).to_string();
    let mut secrets = rig.secrets(Some(&reference));

    let report = login(&rig, &console, &mut secrets).await.expect("login");
    secrets.offer_save(report.status == ActionStatus::Succeeded);

    assert_eq!(report.status, ActionStatus::Succeeded);
    assert!(report.password_was_saved);
    assert!(
        rig.shown.lock().unwrap().is_empty(),
        "nobody was asked, nobody was offered"
    );
}

#[tokio::test]
async fn login_canary_a_saved_password_that_is_refused_fails_once_and_asks_nothing() {
    let rig = Rig::new(FakeStore::default());
    crate::serial_login::save_login(
        &rig.catalog,
        &*rig.store,
        &dev(),
        &LoginTarget::new("root"),
        b"not-the-password",
    )
    .unwrap();
    let console = console();
    let reference = LoginTarget::new("root").credential_ref(&dev()).to_string();
    let mut secrets = rig.secrets(Some(&reference));

    let report = login(&rig, &console, &mut secrets).await.expect("login");

    assert_eq!(report.status, ActionStatus::Failed);
    assert_eq!(report.reason.as_deref(), Some("auth_failed"));
    assert!(
        rig.shown.lock().unwrap().is_empty(),
        "no second question (F-CRED-03)"
    );
    assert_eq!(
        String::from_utf8_lossy(&console.written())
            .matches("not-the-password")
            .count(),
        1,
        "one try"
    );
}

#[tokio::test]
async fn login_canary_cancelling_the_question_sends_nothing() {
    let rig = Rig::new(FakeStore::default());
    let console = console();
    let person = rig.person(|body, id| match body {
        PromptBody::LoginCredentials => Some(Answer {
            prompt_id: id.to_owned(),
            decision: None,
            secret: None,
            user: None,
            save: None,
            cancel: true,
        }),
        _ => None,
    });
    let mut secrets = rig.secrets(None);

    let err = login(&rig, &console, &mut secrets)
        .await
        .expect_err("cancelled");
    person.leave().await;

    assert_eq!(err, LoginError::UserCancelled);
    assert!(console.written().is_empty());
}

#[tokio::test]
async fn login_canary_a_reference_that_names_nothing_saved_asks_the_person() {
    let rig = Rig::new(FakeStore::default());
    let console = console();
    let person = rig.person(types("root", CANARY));
    let mut secrets = rig.secrets(Some("cred://thor-a/login-0000000000000000"));

    let report = login(&rig, &console, &mut secrets).await.expect("login");
    let answered = person.leave().await;

    assert_eq!(report.status, ActionStatus::Succeeded);
    assert_eq!(answered, 1);
}

#[tokio::test]
async fn login_canary_a_store_that_cannot_be_read_is_no_credential_and_nothing_is_asked() {
    let rig = Rig::new(FakeStore::default());
    crate::serial_login::save_login(
        &rig.catalog,
        &*rig.store,
        &dev(),
        &LoginTarget::new("root"),
        CANARY.as_bytes(),
    )
    .unwrap();
    rig.store.fail_load.store(true, Ordering::SeqCst);
    let console = console();
    let reference = LoginTarget::new("root").credential_ref(&dev()).to_string();
    let mut secrets = rig.secrets(Some(&reference));

    let err = login(&rig, &console, &mut secrets)
        .await
        .expect_err("no credential");

    assert_eq!(err, LoginError::NoCredential);
    assert!(rig.shown.lock().unwrap().is_empty());
    assert!(console.written().is_empty());
}

#[tokio::test]
async fn login_canary_nothing_is_offered_for_saving_when_the_store_forgets_at_exit() {
    let rig = Rig::new(FakeStore {
        temporary: true,
        ..FakeStore::default()
    });
    let console = console();
    let person = rig.person(types("root", CANARY));
    let mut secrets = rig.secrets(None);

    let report = login(&rig, &console, &mut secrets).await.expect("login");
    secrets.offer_save(report.status == ActionStatus::Succeeded);
    let answered = person.leave().await;

    assert_eq!(answered, 1, "only the credentials");
    assert!(rig
        .shown
        .lock()
        .unwrap()
        .iter()
        .all(|s| !s.contains("saveLogin")));
}

#[tokio::test]
async fn login_canary_nothing_is_offered_after_a_failed_login() {
    let rig = Rig::new(FakeStore::default());
    let console = console();
    let person = rig.person(types("root", "wrong-one"));
    let mut secrets = rig.secrets(None);

    let report = login(&rig, &console, &mut secrets).await.expect("login");
    secrets.offer_save(report.status == ActionStatus::Succeeded);
    person.leave().await;

    assert_eq!(report.status, ActionStatus::Failed);
    assert!(rig
        .shown
        .lock()
        .unwrap()
        .iter()
        .all(|s| !s.contains("saveLogin")));
    assert!(rig.catalog.login_passwords_of(&dev()).unwrap().is_empty());
}

#[test]
fn login_canary_the_secrets_type_is_a_login_source() {
    fn takes<S: LoginSecrets>() {}
    takes::<AppLoginSecrets>();
}
