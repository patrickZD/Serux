//! The conversation against the real app pieces: session files, audit log,
//! consent, redactor, credential store. Only the model is scripted.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serux_agent::redact::FaultSwitch;
use serux_agent::{AiEvent, EventBody, OpError};
use serux_llm::{
    Adapter, Egress, KeyProvider, Reply, ScriptedAdapter, SecretKey, StopReason, StreamEvent,
};
use serux_store::credential::{CredentialError, CredentialVault};
use serux_store::meta::CredentialRef;
use serux_store::testutil::{mock_vault, TempDir};
use serux_types::ids::EndpointId;
use serux_types::secret::WriteBytes;
use time::macros::datetime;

use super::*;
use crate::catalog::DeviceForm;
use crate::device_session::NewConnection;
use serux_store::meta::ConnectionConfig as Cfg;

const ENDPOINTS: &str = r#"
schema_version = 1
default = "main"

[[endpoint]]
id = "main"
name = "Cloud"
protocol = "anthropic"
base_url = "https://example.invalid"
model = "m1"
location = "cloud"
key_ref = "cred://endpoint/main"
"#;

struct TestEnv {
    dir: TempDir,
    catalog: CatalogState,
    consent: Consent,
    sessions: DeviceSessions,
    vault: CredentialVault,
    fault: FaultSwitch,
    locked: std::sync::atomic::AtomicBool,
}

impl Env for TestEnv {
    fn home(&self) -> &Path {
        self.dir.path()
    }
    fn catalog(&self) -> &CatalogState {
        &self.catalog
    }
    fn consent(&self) -> &Consent {
        &self.consent
    }
    fn sessions(&self) -> &DeviceSessions {
        &self.sessions
    }
    fn vault(&self) -> Result<CredentialVault, CredentialError> {
        if self.locked.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(CredentialError::Unavailable("locked".into()));
        }
        Ok(self.vault.clone())
    }
    fn redactor_fault(&self) -> Option<FaultSwitch> {
        Some(self.fault.clone())
    }
}

struct AllowAll;
impl Egress for AllowAll {
    fn allows(&self, _: &str, _: u16) -> bool {
        true
    }
}
struct NoKeys;
impl KeyProvider for NoKeys {
    fn key(&self, _: &str) -> Option<SecretKey> {
        None
    }
}

struct Scripted(ScriptedAdapter);
impl Providers for Scripted {
    fn resolve(&self, _: &str, _: Option<&str>) -> Result<Resolved, ResolveError> {
        Ok(Resolved {
            endpoint: EndpointRef {
                id: "main".into(),
                name: "Cloud".into(),
                model: "m1".into(),
                context_tokens: 200_000,
            },
            protocol: Protocol::Anthropic,
            adapter: Adapter::Scripted(self.0.clone()),
            egress: Arc::new(AllowAll),
            keys: Arc::new(NoKeys),
            idle_timeout: Duration::from_secs(5),
        })
    }
}

#[derive(Clone, Default)]
struct Collect(Arc<Mutex<Vec<AiEvent>>>);
impl EventSink for Collect {
    fn send(&self, e: &AiEvent) -> bool {
        self.0.lock().unwrap().push(e.clone());
        true
    }
}

struct Rig {
    rt: tokio::runtime::Runtime,
    env: Arc<TestEnv>,
    ai: Arc<AiState>,
    adapter: ScriptedAdapter,
    events: Collect,
    session: PathBuf,
}

fn answer() -> Reply {
    Reply::Events(vec![
        Ok(StreamEvent::TextDelta("fine".into())),
        Ok(StreamEvent::Stop {
            reason: StopReason::EndTurn,
            usage: None,
            refusal: None,
        }),
    ])
}

fn conn() -> NewConnection {
    NewConnection {
        id: "ssh:10-0-0-1".parse().unwrap(),
        display_name: "10.0.0.1".into(),
        config: Cfg::Ssh {
            host: "10.0.0.1".into(),
            port: 22,
            user: "root".into(),
            auth: "password".into(),
        },
    }
}

fn rig(replies: Vec<Reply>) -> Rig {
    let dir = TempDir::new();
    std::fs::write(dir.path().join("endpoints.toml"), ENDPOINTS).unwrap();
    let catalog = CatalogState::open(dir.path().to_path_buf()).unwrap();
    catalog
        .create_device(DeviceForm {
            name: "Thor A".into(),
            ..DeviceForm::default()
        })
        .unwrap();
    let vault = mock_vault();
    let key = CredentialRef::parse("cred://endpoint/main").unwrap();
    vault
        .save(&key, &WriteBytes::secret(b"sk-live-123456".to_vec()))
        .unwrap();
    let consent = Consent::open(dir.path()).unwrap();
    let sessions = DeviceSessions::new(dir.path().to_path_buf());
    let snapshot = catalog.snapshot_of("thor-a").unwrap();
    let session = sessions
        .open(&snapshot, conn(), datetime!(2026-11-22 10:00:00 UTC))
        .unwrap();
    let env = Arc::new(TestEnv {
        dir,
        catalog,
        consent,
        sessions,
        vault,
        fault: FaultSwitch::new(),
        locked: Default::default(),
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let adapter = ScriptedAdapter::sequence(replies);
    let dynenv: Arc<dyn Env> = env.clone();
    let ai = Arc::new(AiState::with_parts(
        dynenv.clone(),
        rt.handle().clone(),
        Arc::new(AppOutbound::new(dynenv)),
        Arc::new(Scripted(adapter.clone())),
    ));
    // The same wiring the app does in `lib.rs`; weak so the test rig has no cycle.
    let weak = Arc::downgrade(&ai);
    env.sessions.on_session_end(move |device| {
        if let Some(ai) = weak.upgrade() {
            ai.connection_closed(device);
        }
    });
    let events = Collect::default();
    ai.conversation("thor-a").attach(Box::new(events.clone()));
    Rig {
        rt,
        env,
        ai,
        adapter,
        events,
        session,
    }
}

impl Rig {
    fn until(&self, f: impl Fn(&[AiEvent]) -> bool) -> bool {
        let events = self.events.clone();
        self.rt.block_on(async move {
            for _ in 0..3000 {
                if f(&events.0.lock().unwrap()) {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            false
        })
    }
    fn send(&self, text: &str) -> Result<(), OpError> {
        self.ai
            .conversation("thor-a")
            .send(text.into(), vec![], false)
    }
    fn lines(&self, file: &str) -> Vec<serde_json::Value> {
        match std::fs::read_to_string(self.session.join(file)) {
            Ok(t) => t
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect(),
            Err(_) => Vec::new(),
        }
    }
    fn audit_types(&self) -> Vec<String> {
        self.lines("events.jsonl")
            .iter()
            .filter_map(|l| l["type"].as_str().map(str::to_owned))
            .collect()
    }
    fn answer_consent(&self, allow: bool) {
        let id = EndpointId::new("main").unwrap();
        let now = OffsetDateTime::now_utc();
        let env = &self.env;
        let answer = env
            .consent
            .answer(&env.catalog, &env.sessions, "thor-a", &id, allow, now)
            .unwrap();
        self.ai.resume("thor-a", answer);
    }
}

fn has(events: &[AiEvent], f: impl Fn(&EventBody) -> bool) -> bool {
    events.iter().any(|e| f(&e.body))
}

#[test]
fn ai_commands_a_cloud_endpoint_asks_first_and_nothing_is_written_or_sent_before_the_answer() {
    let r = rig(vec![answer()]);
    r.send("why? my key is sk-live-123456").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::NeedConsent { .. }))));
    assert!(r.adapter.requests().is_empty());
    assert!(r.lines("chat.jsonl").is_empty());
    assert!(!r.audit_types().contains(&"llm.request".to_owned()));
    let shown = r
        .events
        .0
        .lock()
        .unwrap()
        .iter()
        .find_map(|e| match &e.body {
            EventBody::NeedConsent { preview, .. } => Some(preview.text.clone()),
            _ => None,
        });
    assert!(
        !shown.unwrap().contains("sk-live-123456"),
        "the preview is the redacted text"
    );
}

#[test]
fn ai_commands_agreeing_sends_the_redacted_text_and_writes_audit_before_chat() {
    let r = rig(vec![answer()]);
    r.send("why? my key is sk-live-123456").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::NeedConsent { .. }))));
    r.answer_consent(true);
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::TurnCompleted { .. }))));
    let sent = format!("{:?}", r.adapter.requests()[0].history);
    assert!(!sent.contains("sk-live-123456"));
    let types = r.audit_types();
    let (consent, request) = (
        types.iter().position(|t| t == "consent.cloud").unwrap(),
        types.iter().position(|t| t == "llm.request").unwrap(),
    );
    assert!(consent < request, "{types:?}");
    let chat = r.lines("chat.jsonl");
    assert_eq!(
        chat.iter()
            .map(|l| l["kind"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["out", "in"]
    );
    assert!(!chat
        .iter()
        .any(|l| l.to_string().contains("sk-live-123456")));
}

#[test]
fn ai_commands_refusing_consent_sends_nothing_and_writes_no_chat_line() {
    let r = rig(vec![answer()]);
    r.send("hi").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::NeedConsent { .. }))));
    r.answer_consent(false);
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::TurnFailed { .. }))));
    assert!(r.adapter.requests().is_empty());
    assert!(r.lines("chat.jsonl").is_empty());
    assert!(!r.audit_types().contains(&"llm.request".to_owned()));
}

#[test]
fn ai_commands_a_redactor_failure_sends_nothing_and_audits_the_redaction_error() {
    let r = rig(vec![answer()]);
    r.env.fault.set(true);
    r.send("hi").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::TurnFailed { error, .. } if error.kind == serux_agent::events::ErrorKind::Redaction))));
    assert!(r.adapter.requests().is_empty());
    assert!(r.lines("chat.jsonl").is_empty());
    let errors: Vec<_> = r
        .lines("events.jsonl")
        .into_iter()
        .filter(|l| l["type"] == "llm.error")
        .collect();
    assert_eq!(errors[0]["payload"]["category"], "redaction");
    assert!(!has(&r.events.0.lock().unwrap(), |b| matches!(
        b,
        EventBody::NeedConsent { .. }
    )));
}

#[test]
fn ai_commands_a_locked_credential_store_sends_nothing() {
    let r = rig(vec![answer()]);
    r.env
        .locked
        .store(true, std::sync::atomic::Ordering::SeqCst);
    r.send("hi").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::TurnFailed { error, .. } if error.kind == serux_agent::events::ErrorKind::Redaction))));
    assert!(r.adapter.requests().is_empty());
    assert!(r.lines("chat.jsonl").is_empty());
}

#[test]
fn ai_commands_a_private_endpoint_never_asks() {
    let r = rig(vec![answer()]);
    let text = ENDPOINTS.replace("location = \"cloud\"", "location = \"private\"");
    std::fs::write(r.env.home().join("endpoints.toml"), text).unwrap();
    r.send("hi").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::TurnCompleted { .. }))));
    assert!(!has(&r.events.0.lock().unwrap(), |b| matches!(
        b,
        EventBody::NeedConsent { .. }
    )));
}

#[test]
fn ai_commands_closing_the_last_connection_ends_the_conversation_and_a_new_session_starts_empty() {
    let r = rig(vec![answer()]);
    let id = conn().id;
    r.env
        .sessions
        .close("thor-a", &id, datetime!(2026-11-22 10:05:00 UTC))
        .unwrap();
    // No explicit `connection_closed` call: closing the session is what tells it.
    assert!(has(&r.events.0.lock().unwrap(), |b| matches!(
        b,
        EventBody::Closed
    )));
    assert_eq!(r.send("hi"), Err(OpError::Closed));
    let snapshot = r.env.catalog.snapshot_of("thor-a").unwrap();
    r.env
        .sessions
        .open(&snapshot, conn(), datetime!(2026-11-22 11:00:00 UTC))
        .unwrap();
    assert!(r.ai.conversation("thor-a").snapshot().items.is_empty());
    assert!(r.send("hi").is_ok());
}

#[test]
fn ai_commands_without_a_connection_there_is_no_session() {
    let r = rig(vec![answer()]);
    let only = r.env.sessions.dir_of("thor-a");
    assert!(only.is_some());
    let other = r.ai.conversation("thor-b").send("hi".into(), vec![], false);
    assert_eq!(other, Err(OpError::NoSession));
}

#[test]
fn ai_commands_a_request_body_that_still_holds_a_credential_is_refused_before_the_audit_write() {
    let r = rig(vec![answer()]);
    let dynenv: Arc<dyn Env> = r.env.clone();
    let outbound = AppOutbound::new(dynenv);
    let ctx = TurnCtx {
        device: "thor-a".into(),
        endpoint_id: "main".into(),
        model: "m1".into(),
        turn: 1,
        prompt_version: "p",
    };
    let port = outbound.begin_turn(&ctx).unwrap();
    let leaked = serde_json::json!({"messages": [{"role": "user", "content": "sk-live-123456"}]});
    assert_eq!(port.start_request(&leaked, 10), Err(Refusal::Credential));
    assert!(!r.audit_types().contains(&"llm.request".to_owned()));
    assert!(r.lines("chat.jsonl").is_empty());
}

fn closed_count(r: &Rig) -> usize {
    r.events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e.body, EventBody::Closed))
        .count()
}

fn second_connection() -> NewConnection {
    NewConnection {
        id: "ssh:10-0-0-2".parse().unwrap(),
        display_name: "10.0.0.2".into(),
        ..conn()
    }
}

#[test]
fn ai_commands_closing_the_last_connection_sends_closed_once() {
    let r = rig(vec![]);
    let at = datetime!(2026-11-22 10:05:00 UTC);

    r.env.sessions.close("thor-a", &conn().id, at).unwrap();
    // A later call checks the session again and must not announce it twice.
    let _ = r.ai.conversation("thor-a");
    r.ai.connection_closed("thor-a");

    assert_eq!(closed_count(&r), 1);
}

#[test]
fn ai_commands_closing_a_connection_that_is_not_the_last_sends_nothing() {
    let r = rig(vec![]);
    let snapshot = r.env.catalog.snapshot_of("thor-a").unwrap();
    r.env
        .sessions
        .open(
            &snapshot,
            second_connection(),
            datetime!(2026-11-22 10:01:00 UTC),
        )
        .unwrap();

    r.env
        .sessions
        .close(
            "thor-a",
            &second_connection().id,
            datetime!(2026-11-22 10:02:00 UTC),
        )
        .unwrap();

    assert_eq!(closed_count(&r), 0);
    assert!(r.send("hi").is_ok());
}
