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
use crate::catalog::CatalogError;
use crate::catalog::DeviceForm;
use crate::consent::Answer;
use crate::conversation_sink::ConversationFiles;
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
    files: ConversationFiles,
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
    fn conversation(&self) -> &ConversationFiles {
        &self.files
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
    fn resolve(&self, _: Option<&str>, _: Option<&str>) -> Result<Resolved, ResolveError> {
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
            tools: true,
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
    ai: AiState,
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
    let files = ConversationFiles::new(dir.path().to_path_buf());
    let env = Arc::new(TestEnv {
        dir,
        catalog,
        consent,
        sessions,
        files,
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
    let ai = AiState::with_parts(
        dynenv.clone(),
        rt.handle().clone(),
        Arc::new(AppOutbound::new(dynenv)),
        Arc::new(Scripted(adapter.clone())),
    );
    let events = Collect::default();
    ai.conversation().attach(Box::new(events.clone()));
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
            .conversation()
            .send(text.into(), vec![], Some("thor-a".into()), false)
    }
    /// The directory of the open conversation.
    fn conversation_dir(&self) -> Option<PathBuf> {
        let id = self.env.files.active_id()?;
        Some(self.env.home().join("conversations").join(id))
    }
    fn lines(&self, file: &str) -> Vec<serde_json::Value> {
        let Some(dir) = self.conversation_dir() else {
            return Vec::new();
        };
        match std::fs::read_to_string(dir.join(file)) {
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
    /// The id of the newest `NeedConsent` question, as the window reads it.
    fn request_id(&self) -> String {
        let events = self.events.0.lock().unwrap();
        let found = events.iter().rev().find_map(|e| match &e.body {
            EventBody::NeedConsent { request_id, .. } => Some(request_id.clone()),
            _ => None,
        });
        found.expect("a NeedConsent event")
    }
    /// Answer as the window does: with the request id and the decision only.
    fn answer_with(&self, request_id: &str, allow: bool) -> Result<Answer, CatalogError> {
        let env = &self.env;
        let now = OffsetDateTime::now_utc();
        self.ai.answer_consent(
            &env.catalog,
            &env.consent,
            &env.files,
            request_id,
            allow,
            now,
        )
    }
    fn answer_consent_without_device(&self, allow: bool) {
        self.answer_with(&self.request_id(), allow).unwrap();
    }
    fn answer_consent(&self, allow: bool) {
        self.answer_with(&self.request_id(), allow).unwrap();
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

fn session_files(r: &Rig) -> Vec<String> {
    std::fs::read_dir(&r.session)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

fn private_endpoint(r: &Rig) {
    let text = ENDPOINTS.replace("location = \"cloud\"", "location = \"private\"");
    std::fs::write(r.env.home().join("endpoints.toml"), text).unwrap();
}

fn completed_turns(e: &[AiEvent]) -> usize {
    e.iter()
        .filter(|x| matches!(x.body, EventBody::TurnCompleted { .. }))
        .count()
}

#[test]
fn ai_decoupled_the_conversation_goes_on_after_the_last_connection_closes() {
    let r = rig(vec![answer(), answer()]);
    private_endpoint(&r);
    r.send("first").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    r.env
        .sessions
        .close("thor-a", &conn().id, datetime!(2026-11-22 10:05:00 UTC))
        .unwrap();

    r.send("second").unwrap();
    assert!(r.until(|e| completed_turns(e) == 2));

    assert!(!has(&r.events.0.lock().unwrap(), |b| matches!(
        b,
        EventBody::Closed
    )));
    let dir = r.conversation_dir().unwrap();
    assert!(dir.starts_with(r.env.home().join("conversations")));
    assert_eq!(r.lines("chat.jsonl").len(), 4, "two turns, out and in each");
    assert!(
        !session_files(&r).contains(&"chat.jsonl".to_owned()),
        "no chat.jsonl in the session directory"
    );
}

#[test]
fn ai_decoupled_ai_events_go_to_the_conversation_and_none_to_the_device_session() {
    let r = rig(vec![answer()]);
    r.send("hi").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::NeedConsent { .. }))));
    r.answer_consent(true);
    assert!(r.until(|e| completed_turns(e) == 1));

    let types = r.audit_types();
    for t in ["conversation.started", "consent.cloud", "llm.request"] {
        assert!(types.contains(&t.to_owned()), "{t} in {types:?}");
    }
    let session_events = std::fs::read_to_string(r.session.join("events.jsonl")).unwrap();
    for t in ["llm.", "consent.", "conversation."] {
        assert!(!session_events.contains(t), "{t} leaked into the session");
    }
    let request = r
        .lines("events.jsonl")
        .into_iter()
        .find(|l| l["type"] == "llm.request")
        .unwrap();
    assert_eq!(request["payload"]["device"], "thor-a");
    assert_eq!(request["session_id"], r.env.files.active_id().unwrap());
}

#[test]
fn ai_decoupled_without_a_device_consent_is_asked_once_and_kept_in_the_conversation() {
    let r = rig(vec![answer(), answer()]);
    let ask = |text: &str| {
        r.ai.conversation()
            .send(text.into(), vec![], None, false)
            .unwrap();
    };
    ask("what is a watchdog");
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::NeedConsent { .. }))));
    r.answer_consent_without_device(true);
    assert!(r.until(|e| completed_turns(e) == 1));

    ask("and a second question");
    assert!(r.until(|e| completed_turns(e) == 2));

    let asked = r
        .events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e.body, EventBody::NeedConsent { .. }))
        .count();
    assert_eq!(asked, 1, "once per conversation and endpoint");
    let consent = r
        .lines("events.jsonl")
        .into_iter()
        .find(|l| l["type"] == "consent.cloud")
        .unwrap();
    assert!(consent["payload"]["device"].is_null());
    assert!(
        !r.env
            .catalog
            .device("thor-a")
            .unwrap()
            .has_cloud_consent(&EndpointId::new("main").unwrap()),
        "no device profile was changed"
    );
}

#[test]
fn ai_decoupled_the_first_send_announces_the_conversation_and_meta_follows_the_turns() {
    let r = rig(vec![answer()]);
    private_endpoint(&r);
    r.send("why does the\nboot hang?").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let id = r.env.files.active_id().unwrap();
    assert!(has(&r.events.0.lock().unwrap(), |b| matches!(
        b,
        EventBody::ConversationChanged { id: x } if *x == id
    )));
    let dir = r.conversation_dir().unwrap();
    let meta = serux_store::conversation::read_meta(&dir).unwrap();
    assert_eq!(meta.title, "why does the boot hang?");
    assert_eq!(meta.turns, 1);
    assert_eq!(meta.last_endpoint_id.as_deref(), Some("main"));
    assert_eq!(meta.device_ids[0].as_str(), "thor-a");
}

#[test]
fn ai_decoupled_new_starts_another_directory_and_leaves_the_old_one() {
    let r = rig(vec![answer(), answer()]);
    private_endpoint(&r);
    r.send("one").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    let first = r.conversation_dir().unwrap();
    let before = std::fs::read(first.join("chat.jsonl")).unwrap();

    r.ai.conversation().new_chat();
    assert!(r.env.files.active_id().is_none());
    r.send("two").unwrap();
    assert!(r.until(|e| completed_turns(e) == 2));

    let second = r.conversation_dir().unwrap();
    assert_ne!(first, second);
    assert_eq!(std::fs::read(first.join("chat.jsonl")).unwrap(), before);
}

#[test]
fn ai_decoupled_when_the_conversation_directory_cannot_be_made_nothing_is_sent() {
    let r = rig(vec![answer()]);
    private_endpoint(&r);
    // A file where the folder must go: creating the directory fails.
    std::fs::write(r.env.home().join("conversations"), "x").unwrap();
    r.send("hi").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::TurnFailed { .. }))));
    assert!(r.adapter.requests().is_empty(), "RL-10");
}

#[test]
fn ai_decoupled_settings_changes_with_no_conversation_wait_and_are_merged_at_the_first_send() {
    let r = rig(vec![answer()]);
    private_endpoint(&r);
    let settings = serux_store::device::AiSettings {
        endpoint: None,
        redaction_off: vec!["known_token".into()],
        custom_terms: vec![],
    };
    let now = OffsetDateTime::now_utc();
    r.env
        .consent
        .change_settings(&r.env.catalog, &r.env.files, "thor-a", settings, now)
        .unwrap();
    assert!(r.env.home().join("pending-events.jsonl").exists());

    r.send("hi").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let types = r.audit_types();
    let (started, changed) = (
        types.iter().position(|t| t == "conversation.started"),
        types.iter().position(|t| t == "redaction.changed"),
    );
    assert!(changed.is_some() && started.is_some(), "{types:?}");
    assert!(changed < started, "merged before conversation.started");
    assert!(!r.env.home().join("pending-events.jsonl").exists());
}

#[test]
fn ai_commands_a_request_body_that_still_holds_a_credential_is_refused_before_the_audit_write() {
    let r = rig(vec![answer()]);
    let dynenv: Arc<dyn Env> = r.env.clone();
    let outbound = AppOutbound::new(dynenv);
    let ctx = TurnCtx {
        conversation: "20261122-100000-abcd".into(),
        device: Some("thor-a".into()),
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

#[test]
fn ai_decoupled_a_tool_result_is_written_as_a_tool_line_between_the_answers() {
    let call = Reply::Events(vec![
        Ok(StreamEvent::ToolCallStart {
            id: "t1".into(),
            name: "read_a".into(),
        }),
        Ok(StreamEvent::ToolCallInputDelta {
            id: "t1".into(),
            json_fragment: "{}".into(),
        }),
        Ok(StreamEvent::Stop {
            reason: StopReason::ToolUse,
            usage: None,
            refusal: None,
        }),
    ]);
    let r = rig(vec![call, answer()]);
    private_endpoint(&r);
    r.send("look").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let kinds: Vec<String> = r
        .lines("chat.jsonl")
        .iter()
        .map(|l| l["kind"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(kinds, ["out", "in", "tool", "out", "in"]);
    let tool = &r.lines("chat.jsonl")[2];
    assert_eq!(tool["body"]["call_id"], "t1");
    assert_eq!(tool["body"]["is_error"], true);
}

// ---- resume (T74) ------------------------------------------------------------

fn conv_dir(r: &Rig, id: &str) -> PathBuf {
    r.env.home().join("conversations").join(id)
}

/// Two finished conversations; returns the ids of the first and the second.
fn two_conversations(r: &Rig) -> (String, String) {
    private_endpoint(r);
    r.send("first question").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    let first = r.env.files.active_id().unwrap();
    r.ai.conversation().new_chat();
    r.send("second question").unwrap();
    assert!(r.until(|e| completed_turns(e) == 2));
    (first, r.env.files.active_id().unwrap())
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

/// Sends without a device and counts how often the window was asked.
fn ask_without_device(r: &Rig, text: &str) {
    r.ai.conversation()
        .send(text.into(), vec![], None, false)
        .unwrap();
}

fn consent_questions(r: &Rig) -> usize {
    let events = r.events.0.lock().unwrap();
    events
        .iter()
        .filter(|e| matches!(e.body, EventBody::NeedConsent { .. }))
        .count()
}

/// A conversation without a device whose one `cloud` endpoint was agreed to.
fn agreed_conversation(r: &Rig) -> String {
    ask_without_device(r, "what is a watchdog");
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::NeedConsent { .. }))));
    r.answer_consent_without_device(true);
    assert!(r.until(|e| completed_turns(e) == 1));
    r.env.files.active_id().unwrap()
}

#[test]
fn resume_op_a_consent_the_conversation_already_has_is_read_back_and_not_asked_again() {
    let r = rig(vec![answer(), answer()]);
    let first = agreed_conversation(&r);
    r.ai.conversation().new_chat();

    r.ai.conversation().resume(&first, None).unwrap();
    ask_without_device(&r, "and a second question");

    assert!(r.until(|e| completed_turns(e) == 2));
    assert_eq!(
        consent_questions(&r),
        1,
        "asked once, not again after resume"
    );
}

#[test]
fn resume_op_a_consent_of_another_conversation_is_not_borrowed() {
    let r = rig(vec![answer(), answer(), answer()]);
    let first = agreed_conversation(&r);
    r.ai.conversation().new_chat();
    ask_without_device(&r, "a different conversation");
    assert!(r.until(|e| consent_questions_in(e) == 2));
    r.answer_consent_without_device(false);

    assert_eq!(consent_questions(&r), 2);
    assert_ne!(r.env.files.active_id().unwrap(), first);
}

fn consent_questions_in(events: &[AiEvent]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e.body, EventBody::NeedConsent { .. }))
        .count()
}

#[test]
fn resume_op_a_resumed_conversation_goes_on_in_its_own_files_with_continuous_seq() {
    let r = rig(vec![answer(), answer(), answer()]);
    let (first, second) = two_conversations(&r);
    let untouched = read(&conv_dir(&r, &second).join("chat.jsonl"));

    let out = r.ai.conversation().resume(&first, None).unwrap();
    assert_eq!(out.snapshot.conversation, first);
    r.send("third question").unwrap();
    assert!(r.until(|e| completed_turns(e) == 3));

    let chat = r.lines("chat.jsonl");
    let seqs: Vec<u64> = chat.iter().map(|l| l["seq"].as_u64().unwrap()).collect();
    assert_eq!(
        seqs,
        (0..seqs.len() as u64).collect::<Vec<_>>(),
        "no gap, no repeat"
    );
    assert_eq!(chat.len(), 4, "two turns, out and in each");
    let types = r.audit_types();
    let (resumed, request) = (
        types
            .iter()
            .position(|t| t == "conversation.resumed")
            .unwrap(),
        types.iter().rposition(|t| t == "llm.request").unwrap(),
    );
    assert!(resumed < request, "{types:?}");
    assert_eq!(
        read(&conv_dir(&r, &second).join("chat.jsonl")),
        untouched,
        "the other conversation is not touched"
    );
    let meta = serux_store::conversation::read_meta(&conv_dir(&r, &first)).unwrap();
    assert_eq!(meta.turns, 2);
    assert_eq!(meta.title, "first question");
}

#[test]
fn resume_op_a_damaged_record_forks_and_the_original_directory_keeps_its_bytes() {
    let r = rig(vec![answer(), answer(), answer()]);
    let (first, _second) = two_conversations(&r);
    let chat = conv_dir(&r, &first).join("chat.jsonl");
    let mut damaged = read(&chat);
    damaged.extend_from_slice(b"{\"v\":1,\"seq\":2,\"kind\":\"ou");
    std::fs::write(&chat, &damaged).unwrap();
    let before = (read(&chat), read(&conv_dir(&r, &first).join("meta.json")));

    let out = r.ai.conversation().resume(&first, None).unwrap();

    assert_ne!(out.snapshot.conversation, first);
    assert_eq!(
        (read(&chat), read(&conv_dir(&r, &first).join("meta.json"))),
        before,
        "the original is only read"
    );
    let forked = conv_dir(&r, &out.snapshot.conversation);
    let copied = std::fs::read_to_string(forked.join("chat.jsonl")).unwrap();
    assert_eq!(copied.lines().count(), 2, "the valid part only");
    let meta = serux_store::conversation::read_meta(&forked).unwrap();
    assert_eq!(meta.resumed_from.map(|f| (f.id, f.line)), Some((first, 3)));
    r.send("after the fork").unwrap();
    assert!(r.until(|e| completed_turns(e) == 3));
    assert_eq!(r.lines("chat.jsonl").last().unwrap()["seq"], 3);
}

#[test]
fn resume_op_a_meta_that_cannot_be_read_is_unreadable_and_nothing_changes() {
    let r = rig(vec![answer(), answer()]);
    let (first, second) = two_conversations(&r);
    std::fs::write(conv_dir(&r, &first).join("meta.json"), "{not json").unwrap();

    let out = r.ai.conversation().resume(&first, None);

    assert_eq!(out, Err(serux_agent::ResumeError::Unreadable));
    assert_eq!(r.env.files.active_id().as_deref(), Some(second.as_str()));
    assert_eq!(
        r.ai.conversation().resume("../x", None),
        Err(serux_agent::ResumeError::NotFound),
        "an id that is not an id never becomes a path"
    );
}

#[test]
fn resume_op_replayed_text_goes_through_the_redactor_again() {
    let r = rig(vec![answer(), answer(), answer()]);
    let (first, _second) = two_conversations(&r);
    // A line that an older setting let through: the endpoint key is in it.
    let chat = conv_dir(&r, &first).join("chat.jsonl");
    let leaked = std::fs::read_to_string(&chat)
        .unwrap()
        .replace("first question", "first question sk-live-123456");
    std::fs::write(&chat, leaked).unwrap();

    r.ai.conversation().resume(&first, None).unwrap();
    r.send("third").unwrap();
    assert!(r.until(|e| completed_turns(e) == 3));

    let sent = format!("{:?}", r.adapter.requests().last().unwrap().history);
    assert!(!sent.contains("sk-live-123456"), "{sent}");
    assert!(sent.contains("<REDACTED:credential>"));
}

#[test]
fn resume_op_events_queued_while_no_conversation_was_open_are_merged_before_resumed() {
    let r = rig(vec![answer(), answer()]);
    let (first, _second) = two_conversations(&r);
    r.ai.conversation().new_chat();
    let settings = serux_store::device::AiSettings {
        endpoint: None,
        redaction_off: vec!["known_token".into()],
        custom_terms: vec![],
    };
    r.env
        .consent
        .change_settings(
            &r.env.catalog,
            &r.env.files,
            "thor-a",
            settings,
            OffsetDateTime::now_utc(),
        )
        .unwrap();
    assert!(r.env.home().join("pending-events.jsonl").exists());

    r.ai.conversation().resume(&first, None).unwrap();

    let types = r.audit_types();
    let (changed, resumed) = (
        types.iter().position(|t| t == "redaction.changed").unwrap(),
        types
            .iter()
            .position(|t| t == "conversation.resumed")
            .unwrap(),
    );
    assert!(changed < resumed, "{types:?}");
    assert!(!r.env.home().join("pending-events.jsonl").exists());
}

#[test]
fn resume_op_a_broken_event_chain_refuses_and_the_open_conversation_stays() {
    let r = rig(vec![answer(), answer()]);
    let (first, second) = two_conversations(&r);
    let events = conv_dir(&r, &first).join("events.jsonl");
    let tampered =
        std::fs::read_to_string(&events)
            .unwrap()
            .replacen("llm.request", "llm.errorr", 1);
    std::fs::write(&events, tampered).unwrap();

    let out = r.ai.conversation().resume(&first, None);

    assert_eq!(out, Err(serux_agent::ResumeError::Audit));
    assert_eq!(r.env.files.active_id().as_deref(), Some(second.as_str()));
}

#[test]
fn resume_op_when_the_resumed_event_cannot_be_recorded_the_old_conversation_stays_open() {
    let r = rig(vec![answer(), answer()]);
    let (first, second) = two_conversations(&r);
    r.ai.conversation().new_chat();
    let settings = serux_store::device::AiSettings {
        endpoint: None,
        redaction_off: vec!["known_token".into()],
        custom_terms: vec![],
    };
    let now = OffsetDateTime::now_utc();
    r.env
        .consent
        .change_settings(&r.env.catalog, &r.env.files, "thor-a", settings, now)
        .unwrap();
    // A folder where the queue file is: merging the queue cannot finish.
    let queue = r.env.home().join("pending-events.jsonl");
    std::fs::remove_file(&queue).unwrap();
    std::fs::create_dir(&queue).unwrap();
    let open_before = r.env.files.active_id();
    assert!(open_before.is_none(), "New released the files");

    let out = r.ai.conversation().resume(&first, None);

    assert!(
        matches!(out, Err(serux_agent::ResumeError::Audit)),
        "{out:?}"
    );
    assert_eq!(r.env.files.active_id(), open_before);
    let _ = second;
}

// ---- consent belongs to the device the turn was sent for (F-DEV-07) ---------

/// A second device with its own open session, as a second tab would have.
fn add_device_b(r: &Rig) -> PathBuf {
    let env = &r.env;
    env.catalog
        .create_device(DeviceForm {
            name: "Thor B".into(),
            ..DeviceForm::default()
        })
        .unwrap();
    let snapshot = env.catalog.snapshot_of("thor-b").unwrap();
    env.sessions
        .open(&snapshot, conn_b(), datetime!(2026-11-22 10:00:00 UTC))
        .unwrap()
}

fn conn_b() -> NewConnection {
    NewConnection {
        id: "ssh:10-0-0-2".parse().unwrap(),
        display_name: "10.0.0.2".into(),
        config: Cfg::Ssh {
            host: "10.0.0.2".into(),
            port: 22,
            user: "root".into(),
            auth: "password".into(),
        },
    }
}

fn consent_events(r: &Rig) -> Vec<serde_json::Value> {
    r.lines("events.jsonl")
        .into_iter()
        .filter(|l| l["type"] == "consent.cloud")
        .collect()
}

fn agreed_by(r: &Rig, device: &str) -> bool {
    let id = EndpointId::new("main").unwrap();
    r.env.catalog.device(device).unwrap().has_cloud_consent(&id)
}

#[test]
fn consent_the_event_names_the_device_and_the_answer_is_recorded_for_it_only() {
    let r = rig(vec![answer()]);
    let b_session = add_device_b(&r);
    r.send("hi").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::NeedConsent { .. }))));
    let named = r
        .events
        .0
        .lock()
        .unwrap()
        .iter()
        .find_map(|e| match &e.body {
            EventBody::NeedConsent { device_id, .. } => Some(device_id.clone()),
            _ => None,
        });
    assert_eq!(named.unwrap().as_deref(), Some("thor-a"));

    // The window may now show tab B. Its answer has no device to give: the
    // old shape `(device, endpoint_id, allow)` no longer exists.
    r.answer_with(&r.request_id(), true).unwrap();

    assert!(agreed_by(&r, "thor-a"));
    assert!(!agreed_by(&r, "thor-b"), "B's profile is untouched");
    let events = consent_events(&r);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["payload"]["device"], "thor-a");
    let b_log = std::fs::read_to_string(b_session.join("events.jsonl")).unwrap();
    assert!(!b_log.contains("consent."), "B's audit is untouched");
    assert!(r.until(|e| completed_turns(e) == 1));
}

#[test]
fn consent_a_stale_or_unknown_request_id_is_refused_and_records_nothing() {
    let r = rig(vec![answer()]);
    let nothing = r.answer_with("consent-1", true);
    assert!(nothing.is_err(), "nothing is waiting yet");

    r.send("hi").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::NeedConsent { .. }))));
    let refused = r.answer_with("consent-99", true);
    assert!(refused.is_err());
    assert!(!agreed_by(&r, "thor-a"));
    assert!(consent_events(&r).is_empty());
    assert!(r.adapter.requests().is_empty(), "the turn still waits");

    r.answer_with(&r.request_id(), true).unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    let again = r.answer_with(&r.request_id(), true);
    assert!(again.is_err(), "a question is answered once");
    assert_eq!(consent_events(&r).len(), 1);
}

#[test]
fn consent_a_conversation_without_a_device_records_it_in_the_conversation_only() {
    let r = rig(vec![answer()]);
    ask_without_device(&r, "what is a watchdog");
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::NeedConsent { .. }))));
    let named = r
        .events
        .0
        .lock()
        .unwrap()
        .iter()
        .find_map(|e| match &e.body {
            EventBody::NeedConsent { device_id, .. } => Some(device_id.clone()),
            _ => None,
        });
    assert_eq!(named.unwrap(), None);

    r.answer_with(&r.request_id(), true).unwrap();

    assert!(!agreed_by(&r, "thor-a"), "no device profile changed");
    let events = consent_events(&r);
    assert_eq!(events.len(), 1);
    assert!(events[0]["payload"]["device"].is_null());
    assert!(r.until(|e| completed_turns(e) == 1));
}

// ---- reference cards belong to the device they were taken from (T60) --------

/// Write `lines` as the record of `connection` in the open session of `device`.
fn write_record(r: &Rig, device: &str, connection: &NewConnection, lines: &[&str]) {
    use serux_store::frame_codec::data_frame;
    use serux_types::frame::Direction;
    let dir = r.env.sessions.dir_of(device).unwrap();
    let mut text = Vec::new();
    for l in lines {
        let bytes = format!("{l}\n");
        let frame = data_frame(
            Direction::Rx,
            datetime!(2026-11-22 10:01:00 UTC),
            bytes.as_bytes(),
        );
        text.extend(serde_json::to_vec(&frame).unwrap());
        text.push(b'\n');
    }
    let name = serux_store::session_dir::conn_log_file_name(&connection.id);
    std::fs::write(dir.join(name), text).unwrap();
}

fn two_devices_with_records(r: &Rig) {
    add_device_b(r);
    write_record(r, "thor-a", &conn(), &["alpha-a", "beta-a"]);
    write_record(r, "thor-b", &conn_b(), &["alpha-b", "beta-b"]);
}

fn card(device: Option<&str>, connection: &str) -> Reference {
    Reference {
        device: device.map(str::to_owned),
        connection: connection.into(),
        from_line: 0,
        count: 2,
    }
}

fn outbound(r: &Rig) -> AppOutbound {
    let env: Arc<dyn Env> = r.env.clone();
    AppOutbound::new(env)
}

#[test]
fn refs_a_card_of_tab_a_is_read_from_a_when_the_send_comes_from_tab_b() {
    let r = rig(vec![]);
    two_devices_with_records(&r);

    let text = outbound(&r).read_ref(Some("thor-b"), &card(Some("thor-a"), "ssh:10-0-0-1"));

    assert_eq!(text.as_deref(), Ok("0: alpha-a\n1: beta-a"));
}

#[test]
fn refs_a_card_whose_device_has_no_session_is_unavailable() {
    let r = rig(vec![]);
    two_devices_with_records(&r);

    for device in ["thor-zzz", "../thor-a", ""] {
        let got = outbound(&r).read_ref(Some("thor-b"), &card(Some(device), "ssh:10-0-0-1"));
        assert_eq!(got, Err(RefError::Unavailable), "device {device:?}");
    }
}

#[test]
fn refs_a_card_without_a_device_is_read_from_the_device_of_the_send() {
    let r = rig(vec![]);
    two_devices_with_records(&r);

    let text = outbound(&r).read_ref(Some("thor-b"), &card(None, "ssh:10-0-0-2"));

    assert_eq!(text.as_deref(), Ok("0: alpha-b\n1: beta-b"));
}

#[test]
fn refs_a_card_names_its_own_device_even_when_the_connection_is_the_senders() {
    let r = rig(vec![]);
    two_devices_with_records(&r);

    // The connection id exists only in B, the card says A: nothing is read.
    let got = outbound(&r).read_ref(Some("thor-b"), &card(Some("thor-a"), "ssh:10-0-0-2"));

    assert_eq!(got, Err(RefError::Unavailable));
}

#[test]
fn refs_the_device_of_a_card_is_listed_in_the_conversation_meta() {
    let r = rig(vec![answer()]);
    private_endpoint(&r);
    two_devices_with_records(&r);

    r.ai.conversation()
        .send(
            "what is this".into(),
            vec![card(Some("thor-a"), "ssh:10-0-0-1")],
            Some("thor-b".into()),
            false,
        )
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let meta = serux_store::conversation::read_meta(&r.conversation_dir().unwrap()).unwrap();
    let ids: Vec<&str> = meta.device_ids.iter().map(|d| d.as_str()).collect();
    assert_eq!(ids, ["thor-b", "thor-a"]);
}

// ---- the preview shows what the next message will carry (T61) ---------------

/// The text of the user message the model endpoint received in request `n`.
fn user_text_of_request(r: &Rig, n: usize) -> String {
    use serux_llm::{ContentBlock, Role};
    let req = &r.adapter.requests()[n];
    let message = req
        .history
        .iter()
        .rev()
        .find(|m| m.role == Role::User)
        .expect("a user message");
    match &message.blocks[0] {
        ContentBlock::Text(t) => t.as_str().to_owned(),
        other => panic!("not text: {other:?}"),
    }
}

fn secret_ref() -> Reference {
    Reference {
        device: Some("thor-a".into()),
        connection: "ssh:10-0-0-1".into(),
        from_line: 0,
        count: 2,
    }
}

#[test]
fn ai_preview_is_byte_for_byte_the_user_message_the_endpoint_receives() {
    let r = rig(vec![answer()]);
    private_endpoint(&r);
    write_record(&r, "thor-a", &conn(), &["login ok", "key sk-live-123456"]);
    let words = "why? my key is sk-live-123456";

    let shown =
        r.ai.preview(Some("thor-a"), words, &[secret_ref()])
            .unwrap();
    r.ai.conversation()
        .send(
            words.into(),
            vec![secret_ref()],
            Some("thor-a".into()),
            false,
        )
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let sent = user_text_of_request(&r, 0);
    assert_eq!(shown.text, sent);
    assert_eq!(shown.bytes, sent.len());
    assert!(!shown.text.contains("sk-live-123456"), "{}", shown.text);
    assert!(shown.text.contains("login ok"));
}

#[test]
fn ai_preview_of_a_later_message_has_no_context_block_just_like_the_request() {
    let r = rig(vec![answer(), answer()]);
    private_endpoint(&r);
    r.send("first").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let shown = r.ai.preview(Some("thor-a"), "second", &[]).unwrap();
    r.send("second").unwrap();
    assert!(r.until(|e| completed_turns(e) == 2));

    assert_eq!(shown.text, user_text_of_request(&r, 1));
    assert!(!shown.text.contains("<serux_context>"));
}

#[test]
fn ai_preview_sends_nothing_asks_nothing_and_leaves_the_conversation_alone() {
    let r = rig(vec![answer()]);
    write_record(&r, "thor-a", &conn(), &["a", "b"]);
    let before = r.ai.conversation().snapshot();

    r.ai.preview(Some("thor-a"), "hello", &[secret_ref()])
        .unwrap();

    assert!(r.adapter.requests().is_empty());
    assert!(!has(&r.events.0.lock().unwrap(), |b| matches!(
        b,
        EventBody::NeedConsent { .. }
    )));
    assert!(
        r.conversation_dir().is_none(),
        "no conversation file opened"
    );
    assert_eq!(consent_questions(&r), 0);
    let after = r.ai.conversation().snapshot();
    assert_eq!(before.seq, after.seq);
    assert_eq!(before.items.len(), after.items.len());
    // The card's device is not staged for a request that never goes out.
    let later = r.ai.conversation().snapshot();
    assert!(later.items.is_empty());
}

#[test]
fn ai_preview_when_redaction_fails_is_an_error_and_never_the_raw_text() {
    let r = rig(vec![]);
    write_record(&r, "thor-a", &conn(), &["key sk-live-123456", "b"]);
    r.env.fault.set(true);

    let got =
        r.ai.preview(Some("thor-a"), "my key sk-live-123456", &[secret_ref()]);

    assert_eq!(got, Err(PreviewError::Redaction));
    let json = serde_json::to_string(&got).unwrap();
    assert!(!json.contains("sk-live"), "{json}");
}

#[test]
fn ai_preview_when_the_credential_store_is_locked_is_a_redaction_error() {
    let r = rig(vec![]);
    r.env
        .locked
        .store(true, std::sync::atomic::Ordering::SeqCst);

    let got = r.ai.preview(Some("thor-a"), "hello", &[]);

    assert_eq!(got, Err(PreviewError::Redaction));
}

#[test]
fn ai_preview_of_a_card_that_cannot_be_read_says_unavailable() {
    let r = rig(vec![]);
    write_record(&r, "thor-a", &conn(), &["a", "b"]);
    let gone = Reference {
        device: Some("thor-zzz".into()),
        ..secret_ref()
    };

    let got = r.ai.preview(Some("thor-a"), "hello", &[gone]);

    assert_eq!(got, Err(PreviewError::Unavailable));
}

#[test]
fn ai_preview_without_a_device_has_no_context_block() {
    let r = rig(vec![]);

    let shown = r.ai.preview(None, "plain words", &[]).unwrap();

    assert_eq!(shown.text, "plain words");
    assert_eq!(shown.bytes, 11);
}

#[path = "conversation_e2e.rs"]
mod conversation_e2e;

#[path = "ai_e2e.rs"]
mod ai_e2e;

#[path = "ai_resilience.rs"]
mod ai_resilience;

#[path = "ai_canary.rs"]
mod ai_canary;

// ---- which endpoint a conversation uses ------------------------------------

fn resolve_with(
    r: &Rig,
    device: Option<&str>,
    wanted: Option<&str>,
) -> Result<Resolved, ResolveError> {
    AppProviders::new(r.env.clone()).resolve(device, wanted)
}

fn save_device_endpoint(r: &Rig, id: &str) {
    let settings = serux_store::device::AiSettings {
        endpoint: Some(EndpointId::new(id).unwrap()),
        redaction_off: vec![],
        custom_terms: vec![],
    };
    r.env.catalog.set_device_ai("thor-a", settings).unwrap();
}

#[test]
fn which_endpoint_the_default_is_used_when_nothing_else_is_asked() {
    let r = rig(vec![]);

    let got = resolve_with(&r, Some("thor-a"), None).unwrap();

    assert_eq!(got.endpoint.id, "main");
}

#[test]
fn which_endpoint_a_device_whose_saved_endpoint_was_deleted_uses_the_default() {
    // The person deleted the endpoint the device remembered and made a new one: the
    // device must not stay stuck on an id that no longer exists.
    let r = rig(vec![]);
    save_device_endpoint(&r, "deleted-long-ago");

    let got = resolve_with(&r, Some("thor-a"), None).unwrap();

    assert_eq!(got.endpoint.id, "main");
}

#[test]
fn which_endpoint_a_conversation_that_chose_a_deleted_endpoint_uses_the_next_choice() {
    let r = rig(vec![]);

    let got = resolve_with(&r, Some("thor-a"), Some("deleted-long-ago")).unwrap();

    assert_eq!(got.endpoint.id, "main");
}

#[test]
fn which_endpoint_a_choice_that_exists_still_wins_over_the_default() {
    let r = rig(vec![]);
    std::fs::write(
        r.env.home().join("endpoints.toml"),
        format!(
            "{ENDPOINTS}\n[[endpoint]]\nid = \"second\"\nname = \"Second\"\nprotocol = \"anthropic\"\nbase_url = \"https://example.invalid\"\nmodel = \"m2\"\nlocation = \"cloud\"\nkey_ref = \"cred://endpoint/second\"\n"
        ),
    )
    .unwrap();
    save_device_endpoint(&r, "second");

    assert_eq!(
        resolve_with(&r, Some("thor-a"), None).unwrap().endpoint.id,
        "second"
    );
    assert_eq!(
        resolve_with(&r, Some("thor-a"), Some("main"))
            .unwrap()
            .endpoint
            .id,
        "main"
    );
}

#[test]
fn which_endpoint_none_configured_is_told_apart_from_a_file_that_is_not_used() {
    let r = rig(vec![]);
    // No file, and a file that holds no endpoint: nothing is set up.
    std::fs::remove_file(r.env.home().join("endpoints.toml")).unwrap();
    assert_eq!(
        resolve_with(&r, None, None).err(),
        Some(ResolveError::NoEndpoint)
    );
    std::fs::write(r.env.home().join("endpoints.toml"), "schema_version = 1").unwrap();
    assert_eq!(
        resolve_with(&r, None, None).err(),
        Some(ResolveError::NoEndpoint)
    );
    // A file that is there but is not accepted: the person has something to fix.

    std::fs::write(r.env.home().join("endpoints.toml"), "schema_version = 99\n").unwrap();
    assert_eq!(
        resolve_with(&r, None, None).err(),
        Some(ResolveError::Unusable)
    );
}
