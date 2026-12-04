//! The conversation against the real app pieces: session files, audit log,
//! queued events, redactor, credential store. Only the model is scripted.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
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
    queue: AuditQueue,
    sessions: DeviceSessions,
    files: ConversationFiles,
    modes: Arc<crate::mode_state::ModeBook>,
    vault: CredentialVault,
    fault: FaultSwitch,
    locked: std::sync::atomic::AtomicBool,
    terminals: crate::terminal::Sessions,
    ssh: crate::ssh_commands::SshConnections,
    /// What a serial login asks for its user and password, when a test sets one.
    login: Mutex<Option<LoginMaker>>,
    /// Where the password of a `sudo` prompt comes from, when a test sets one.
    sudo: Mutex<Option<crate::sudo_secret::SudoSecret>>,
    /// How long a command waits for a half-typed line, in milliseconds.
    dirty_wait_ms: std::sync::atomic::AtomicU64,
    /// The personal Skill directory of this home (`<home>/skills/`).
    skills: serux_agent::skills::SkillScanner,
    /// The mirror strip's feed, and what it sent to the window (T169).
    mirror: crate::exec_mirror::MirrorFeed,
    mirrored: Arc<Mutex<Vec<crate::exec_mirror::MirrorEvent>>>,
}

/// Makes the source of one login. Called once per `login` call.
type LoginMaker = Box<dyn Fn() -> Box<dyn crate::serial_login::LoginSource> + Send + Sync>;

impl Env for TestEnv {
    fn skills(&self) -> Option<&serux_agent::skills::SkillScanner> {
        Some(&self.skills)
    }
    fn mirror(&self) -> Option<&crate::exec_mirror::MirrorFeed> {
        Some(&self.mirror)
    }
    fn dirty_wait(&self) -> std::time::Duration {
        std::time::Duration::from_millis(
            self.dirty_wait_ms.load(std::sync::atomic::Ordering::SeqCst),
        )
    }
    fn login_source(
        &self,
        _device: &str,
        _connection: &str,
        _credential_ref: &str,
    ) -> Option<Box<dyn crate::serial_login::LoginSource>> {
        self.login.lock().unwrap().as_ref().map(|make| make())
    }
    fn sudo_secret(
        &self,
        _device: &str,
        _connection: &str,
    ) -> Option<crate::sudo_secret::SudoSecret> {
        self.sudo.lock().unwrap().clone()
    }
    fn terminals(&self) -> Option<&crate::terminal::Sessions> {
        Some(&self.terminals)
    }
    fn ssh(&self) -> Option<&crate::ssh_commands::SshConnections> {
        Some(&self.ssh)
    }
    fn home(&self) -> &Path {
        self.dir.path()
    }
    fn catalog(&self) -> &CatalogState {
        &self.catalog
    }
    fn audit_queue(&self) -> &AuditQueue {
        &self.queue
    }
    fn sessions(&self) -> &DeviceSessions {
        &self.sessions
    }
    fn conversation(&self) -> &ConversationFiles {
        &self.files
    }
    fn modes(&self) -> &crate::mode_state::ModeBook {
        &self.modes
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

/// The scripted model; the flag says whether it takes images (ADR-0063).
struct Scripted(ScriptedAdapter, Arc<AtomicBool>);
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
            web_tools: false,
            vision: self.1.load(std::sync::atomic::Ordering::SeqCst),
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
    /// Whether the scripted model takes images.
    vision: Arc<AtomicBool>,
    /// The tab `send`, `conv` and `lines` talk to; none is the general
    /// conversation, which has no device (ADR-0062 B1). See `bind`.
    key: Mutex<Key>,
}

/// The connection of `thor-a` every rig opens.
const SSH: &str = "ssh:10-0-0-1";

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
    rig_with(replies, Arc::new(crate::ai_approve::RefuseAll))
}

/// As `rig`, with `approvals` answering the cards of the model's commands.
fn rig_with(replies: Vec<Reply>, approvals: Arc<dyn crate::ai_approve::Approvals>) -> Rig {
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
    let queue = AuditQueue::open(dir.path()).unwrap();
    let sessions = DeviceSessions::new(dir.path().to_path_buf());
    let snapshot = catalog.snapshot_of("thor-a").unwrap();
    let session = sessions
        .open(&snapshot, conn(), datetime!(2026-11-22 10:00:00 UTC))
        .unwrap();
    let modes = Arc::new(crate::mode_state::ModeBook::default());
    let files = ConversationFiles::with_modes(dir.path().to_path_buf(), Arc::clone(&modes));
    let skills =
        serux_agent::skills::SkillScanner::new(crate::skill_roots::roots_in(dir.path(), None));
    let mirrored: Arc<Mutex<Vec<crate::exec_mirror::MirrorEvent>>> = Arc::default();
    let mirror_sink = Arc::clone(&mirrored);
    let mirror = crate::exec_mirror::MirrorFeed::new(Arc::new(move |event| {
        mirror_sink.lock().unwrap().push(event);
    }));
    let env = Arc::new(TestEnv {
        dir,
        catalog,
        queue,
        sessions,
        files,
        modes,
        vault,
        fault: FaultSwitch::new(),
        locked: Default::default(),
        terminals: Default::default(),
        ssh: Default::default(),
        login: Mutex::new(None),
        sudo: Mutex::new(None),
        dirty_wait_ms: std::sync::atomic::AtomicU64::new(400),
        skills,
        mirror,
        mirrored,
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        // The web tools open real sockets (to a listener on this machine), so the
        // runtime needs its IO driver as well as its timer.
        .enable_all()
        .build()
        .unwrap();
    let adapter = ScriptedAdapter::sequence(replies);
    let vision = Arc::new(AtomicBool::new(false));
    let dynenv: Arc<dyn Env> = env.clone();
    let ai = AiState::with_parts(
        dynenv.clone(),
        rt.handle().clone(),
        Arc::new(AppOutbound::new(dynenv).with_approvals(approvals)),
        Arc::new(Scripted(adapter.clone(), vision.clone())),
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
        vision,
        key: Mutex::new(None),
    }
}

impl Rig {
    /// From now on talk to the tab bound to `connection` of `thor-a`
    /// (ADR-0062), as a test that reads or acts on a device must: `send`,
    /// `conv`, `tab`, `lines` and `until` follow it. See `bind_as`.
    fn bind(&self, connection: &str) -> Key {
        self.bind_as("thor-a", connection)
    }
    /// As `bind`, for a connection of `device`. A connection without a
    /// terminal model gets one. Binding the same tab again changes nothing,
    /// so its events are collected once.
    fn bind_as(&self, device: &str, connection: &str) -> Key {
        let key = Some(connection.to_owned());
        if self.key() == key {
            return key;
        }
        let models = self.env.sessions.models();
        if models.device_of(connection).is_none() {
            models.insert(crate::term_model::TermModel::new(device, connection));
        }
        self.ai
            .attach_tab(&key, Box::new(self.events.clone()))
            .expect("an open connection");
        *self.key.lock().unwrap() = key.clone();
        key
    }
    /// The tab `send` talks to: its files, conversation and outbound.
    fn tab(&self) -> Arc<crate::conversation_hub::Tab> {
        self.ai.tab(&self.key()).expect("an open tab")
    }
    /// The tab `send` talks to.
    fn key(&self) -> Key {
        self.key.lock().unwrap().clone()
    }
    /// The conversation `send` talks to.
    fn conv(&self) -> serux_agent::Conversation {
        self.ai.conversation_for(&self.key()).expect("an open tab")
    }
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
    /// Send as the window does, into the tab of `key()`.
    fn send(&self, text: &str) -> Result<(), OpError> {
        self.ai.send_tab(&self.key(), text.into(), vec![], false)
    }
    /// Send with the Skill the person chose with `/<name>`.
    fn send_with_skill(&self, text: &str, skill: &str) -> Result<(), OpError> {
        self.ai.send_tab_with_skill(
            &self.key(),
            text.into(),
            vec![],
            false,
            Vec::new(),
            Some(skill.to_owned()),
        )
    }
    /// The directory of the open conversation of `key()`.
    fn conversation_dir(&self) -> Option<PathBuf> {
        let id = self.ai.active_id_for(&self.key())?;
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
}

fn has(events: &[AiEvent], f: impl Fn(&EventBody) -> bool) -> bool {
    events.iter().any(|e| f(&e.body))
}

/// ADR-0048: a `cloud` endpoint is sent to at once. The secret is redacted
/// before it leaves, `llm.request` is audited, and nothing asks for consent.
#[test]
fn ai_commands_a_cloud_endpoint_sends_at_once_with_the_secret_redacted() {
    let r = rig(vec![answer()]);
    r.send("why? my key is sk-live-123456").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::TurnCompleted { .. }))));
    let sent = format!("{:?}", r.adapter.requests()[0].history);
    assert!(!sent.contains("sk-live-123456"), "redacted before it left");
    let types = r.audit_types();
    assert!(types.contains(&"llm.request".to_owned()), "{types:?}");
    assert!(
        !types.iter().any(|t| t.starts_with("consent.")),
        "no consent event is written: {types:?}"
    );
    let chat = r.lines("chat.jsonl");
    assert_eq!(
        chat.iter()
            .map(|l| l["kind"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["out", "in"]
    );
    let json = serde_json::to_string(&*r.events.0.lock().unwrap()).unwrap();
    assert!(!json.contains("need_consent"), "no NeedConsent event");
    assert!(!json.contains("awaiting_consent"), "no awaiting phase");
    assert!(!r
        .env
        .catalog
        .device("thor-a")
        .map(|d| serde_json::to_string(&d).unwrap())
        .unwrap()
        .contains("cloud_consent"));
}

/// A known-format token next to a device word and a tag word.
const OLD_SETTINGS_TEXT: &str = "use AKIAIOSFODNN7EXAMPLE for Falcon and Osprey";

/// What an earlier build let the person store: a category switched off on the
/// device, a device word and a word on one of its tags. The fields stay on disk.
fn store_old_redaction_settings(r: &Rig) {
    let catalog = &r.env.catalog;
    let settings = serux_store::device::AiSettings {
        endpoint: None,
        redaction_off: vec!["known_token".into()],
        custom_terms: vec!["Falcon".into()],
    };
    catalog.set_device_ai("thor-a", settings).unwrap();
    catalog.create_tag("Acme", None).unwrap();
    catalog
        .set_tag_terms("acme", vec!["Osprey".into()])
        .unwrap();
    let form = DeviceForm {
        name: "Thor A".into(),
        tags: vec!["acme".into()],
        ..DeviceForm::default()
    };
    catalog.update_device("thor-a", form).unwrap();
    assert_eq!(
        catalog.custom_terms_of("thor-a").unwrap(),
        ["Falcon", "Osprey"]
    );
}

/// DESIGN.md F-DEV-07, 4.11 (2026-11-24): every category stays on and custom
/// words are not applied, whatever the device and its tags have stored.
#[test]
fn redaction_stored_device_settings_neither_switch_a_category_off_nor_add_words() {
    let r = rig(vec![answer()]);
    store_old_redaction_settings(&r);
    // A tab of the device, so its stored settings are within reach.
    r.bind(SSH);

    r.send(OLD_SETTINGS_TEXT).unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let sent = format!("{:?}", r.adapter.requests()[0].history);
    assert!(!sent.contains("AKIAIOSFODNN7EXAMPLE"), "{sent}");
    assert!(sent.contains("<REDACTED:known_token>"), "{sent}");
    assert!(sent.contains("Falcon") && sent.contains("Osprey"), "{sent}");
    assert!(!sent.contains("<CUSTOM_"), "{sent}");
    let device = r.env.catalog.device("thor-a").unwrap();
    assert_eq!(device.redaction_off, ["known_token"], "kept on disk");
    assert_eq!(device.custom_terms, ["Falcon"], "kept on disk");
}

#[test]
fn redaction_stored_device_settings_are_not_read_by_the_preview_either() {
    let r = rig(vec![]);
    store_old_redaction_settings(&r);

    let shown = outbound(&r)
        .preview(None, Some("thor-a"), OLD_SETTINGS_TEXT, &[])
        .unwrap();

    assert!(
        shown.text.contains("<REDACTED:known_token>"),
        "{}",
        shown.text
    );
    assert!(shown.text.contains("Falcon and Osprey"), "{}", shown.text);
    assert!(!shown.text.contains("<CUSTOM_"), "{}", shown.text);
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
    let k = r.bind(SSH);
    r.send("hi").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let types = r.audit_types();
    for t in ["conversation.started", "llm.request"] {
        assert!(types.contains(&t.to_owned()), "{t} in {types:?}");
    }
    let session_events = std::fs::read_to_string(r.session.join("events.jsonl")).unwrap();
    for t in ["llm.", "conversation."] {
        assert!(!session_events.contains(t), "{t} leaked into the session");
    }
    let request = r
        .lines("events.jsonl")
        .into_iter()
        .find(|l| l["type"] == "llm.request")
        .unwrap();
    assert_eq!(request["payload"]["device"], "thor-a");
    assert_eq!(request["session_id"], r.ai.active_id_for(&k).unwrap());
}

#[test]
fn ai_decoupled_the_first_send_announces_the_conversation_and_meta_follows_the_turns() {
    let r = rig(vec![answer()]);
    private_endpoint(&r);
    let k = r.bind(SSH);
    r.send("why does the\nboot hang?").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let id = r.ai.active_id_for(&k).unwrap();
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
        .queue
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
        quotes: false,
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

/// ADR-0048: a conversation written before the confirmation was removed holds
/// a `consent.cloud` event. Returns the id of such a conversation.
fn conversation_with_an_old_consent_event(r: &Rig) -> String {
    use serux_store::conversation_events::ConversationEvents;
    use serux_store::events::EventDraft;
    use serux_types::event::{Actor, EventType};
    ask_without_device(r, "what is a watchdog");
    assert!(r.until(|e| completed_turns(e) == 1));
    let id = r.env.files.active_id().unwrap();
    r.ai.conversation().new_chat();
    let mut log = ConversationEvents::open(&conv_dir(r, &id), &id).unwrap();
    log.append(EventDraft {
        ts: datetime!(2026-11-22 10:00:00 UTC),
        event_type: EventType::ConsentCloud,
        actor: Actor::User,
        connection_id: None,
        action_id: None,
        payload: serde_json::json!({"endpoint_id": "main", "allowed": true, "device": null}),
    })
    .unwrap();
    id
}

#[test]
fn resume_op_a_conversation_with_an_old_consent_event_resumes_and_sends_at_once() {
    let r = rig(vec![answer(), answer()]);
    let first = conversation_with_an_old_consent_event(&r);

    r.ai.conversation().resume(&first, None).unwrap();
    ask_without_device(&r, "and a second question");

    assert!(r.until(|e| completed_turns(e) == 2));
    let json = serde_json::to_string(&*r.events.0.lock().unwrap()).unwrap();
    assert!(!json.contains("need_consent"), "nothing is asked");
    let types = r.audit_types();
    assert!(types.contains(&"consent.cloud".to_owned()), "history kept");
    assert_eq!(
        types.iter().filter(|t| *t == "llm.request").count(),
        2,
        "{types:?}"
    );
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
        .queue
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
        .queue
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

// ---- a second device, as a second tab would have -----------------------------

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

// ---- reference cards belong to the device they were taken from (T60) --------

/// Write `lines` as the record of `connection` in the open session of `device`.
fn write_record(r: &Rig, device: &str, connection: &NewConnection, lines: &[&str]) {
    use serux_types::frame::Direction;
    let lines: Vec<String> = lines.iter().map(|l| format!("{l}\n")).collect();
    let frames: Vec<(Direction, &str)> =
        lines.iter().map(|l| (Direction::Rx, l.as_str())).collect();
    write_frames(r, device, connection, &frames);
}

/// Write `frames`, in order, as the record of `connection` in the open session of `device`.
fn write_frames(
    r: &Rig,
    device: &str,
    connection: &NewConnection,
    frames: &[(serux_types::frame::Direction, &str)],
) {
    use serux_store::frame_codec::data_frame;
    let dir = r.env.sessions.dir_of(device).unwrap();
    let mut text = Vec::new();
    for (direction, bytes) in frames {
        let frame = data_frame(
            *direction,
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

// DESIGN.md 4.14.7: a card is read as screen lines, so a command typed key by
// key reaches the model as the row on screen, numbered by its first record line.
#[test]
fn refs_a_typed_command_reaches_the_model_as_one_row_without_colours() {
    use serux_types::frame::Direction::{Rx, Tx};
    let r = rig(vec![]);
    let frames = [
        (Rx, "\x1b[01;32muser@ubuntu\x1b[00m:~$ "),
        (Tx, "l"),
        (Rx, "l"),
        (Tx, "\x7f"),
        (Rx, "\x08\x1b[K"),
        (Tx, "l"),
        (Rx, "l"),
        (Tx, "s"),
        (Rx, "s"),
        (Tx, "\r"),
        (Rx, "\r\n"),
        (Rx, "\x1b[01;34mfirmware\x1b[0m\r\r\n"),
    ];
    write_frames(&r, "thor-a", &conn(), &frames);
    let whole = Reference {
        count: 12,
        ..card(Some("thor-a"), "ssh:10-0-0-1")
    };

    let text = outbound(&r).read_ref(None, &whole);

    assert_eq!(text.as_deref(), Ok("0: user@ubuntu:~$ ls\n11: firmware"));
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
    // Sent from the tab of thor-b, quoting a card of thor-a.
    let k = r.bind_as("thor-b", "ssh:10-0-0-2");

    r.ai.send_tab(
        &k,
        "what is this".into(),
        vec![Card::Record(card(Some("thor-a"), "ssh:10-0-0-1"))],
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
    let k = r.bind(SSH);

    let shown =
        r.ai.preview(&k, words, &[Card::Record(secret_ref())])
            .unwrap();
    r.ai.send_tab(&k, words.into(), vec![Card::Record(secret_ref())], false)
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
    let k = r.bind(SSH);
    r.send("first").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    assert!(user_text_of_request(&r, 0).contains("<serux_context>"));

    let shown = r.ai.preview(&k, "second", &[]).unwrap();
    r.send("second").unwrap();
    assert!(r.until(|e| completed_turns(e) == 2));

    assert_eq!(shown.text, user_text_of_request(&r, 1));
    assert!(!shown.text.contains("<serux_context>"));
}

#[test]
fn ai_preview_sends_nothing_and_leaves_the_conversation_alone() {
    let r = rig(vec![answer()]);
    write_record(&r, "thor-a", &conn(), &["a", "b"]);
    let k = r.bind(SSH);
    let before = r.conv().snapshot();

    r.ai.preview(&k, "hello", &[Card::Record(secret_ref())])
        .unwrap();

    assert!(r.adapter.requests().is_empty());
    assert!(
        r.conversation_dir().is_none(),
        "no conversation file opened"
    );
    let after = r.conv().snapshot();
    assert_eq!(before.seq, after.seq);
    assert_eq!(before.items.len(), after.items.len());
    // The card's device is not staged for a request that never goes out.
    let later = r.conv().snapshot();
    assert!(later.items.is_empty());
}

#[test]
fn ai_preview_when_redaction_fails_is_an_error_and_never_the_raw_text() {
    let r = rig(vec![]);
    write_record(&r, "thor-a", &conn(), &["key sk-live-123456", "b"]);
    r.env.fault.set(true);
    let k = r.bind(SSH);

    let got =
        r.ai.preview(&k, "my key sk-live-123456", &[Card::Record(secret_ref())]);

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
    let k = r.bind(SSH);

    let got = r.ai.preview(&k, "hello", &[]);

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
    let k = r.bind(SSH);

    let got = r.ai.preview(&k, "hello", &[Card::Record(gone)]);

    assert_eq!(got, Err(PreviewError::Unavailable));
}

#[test]
fn ai_preview_without_a_device_has_no_context_block() {
    let r = rig(vec![]);

    let shown = r.ai.preview(&None, "plain words", &[]).unwrap();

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

#[path = "ai_suggest_e2e.rs"]
mod ai_suggest_e2e;

#[path = "web_e2e.rs"]
mod web_e2e;

#[path = "local_shell_e2e.rs"]
mod local_shell_e2e;

#[path = "ai_exec_e2e.rs"]
mod ai_exec_e2e;

#[path = "inline_chat_e2e.rs"]
mod inline_chat_e2e;

#[path = "inline_exec_e2e.rs"]
mod inline_exec_e2e;

#[path = "ai_queue_e2e.rs"]
mod ai_queue_e2e;

#[path = "ai_aside_e2e.rs"]
mod ai_aside_e2e;

#[path = "conversation_hub_tests.rs"]
mod conversation_hub_tests;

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

// --- the web tools in the app (DESIGN.md 4.9.14, 4.10.4, T91). Names start with `web_wiring_`. ---

const SEARCH_ON: &str = r#"
schema_version = 1
default = "brave"

[[provider]]
id = "brave"
name = "Brave"
kind = "brave"
key_ref = "cred://search/brave"
enabled = true
"#;

fn write_search(r: &Rig, text: &str) {
    std::fs::write(r.env.home().join("search.toml"), text).unwrap();
}

fn web_port(r: &Rig, device: Option<&str>) -> Box<dyn TurnPort> {
    let ctx = TurnCtx {
        conversation: "20261122-100000-abcd".into(),
        device: device.map(str::to_owned),
        endpoint_id: "main".into(),
        model: "m1".into(),
        turn: 1,
        prompt_version: "p",
        quotes: false,
    };
    outbound(r).begin_turn(&ctx).unwrap()
}

fn web_env_of(r: &Rig, device: Option<&str>) -> Result<serux_agent::web::WebEnv, Refusal> {
    web_port(r, device).web_env(Arc::new(AtomicBool::new(false)))
}

#[test]
fn web_wiring_without_an_enabled_service_there_is_no_web_environment_and_no_tools() {
    let r = rig(vec![answer()]);
    assert!(web_env_of(&r, Some("thor-a")).is_err());
    assert!(!crate::web_runtime::web_tools_on(r.env.home()));
    assert!(!resolve_with(&r, Some("thor-a"), None).unwrap().web_tools);

    let off = SEARCH_ON.replace("enabled = true", "enabled = false");
    write_search(&r, &off);
    assert!(web_env_of(&r, Some("thor-a")).is_err());
    assert!(!resolve_with(&r, Some("thor-a"), None).unwrap().web_tools);

    write_search(&r, "schema_version = 1\nsurprise = 1\n");
    assert!(
        web_env_of(&r, Some("thor-a")).is_err(),
        "a broken file is no service"
    );
    assert!(!resolve_with(&r, Some("thor-a"), None).unwrap().web_tools);
}

#[test]
fn web_wiring_an_enabled_service_gives_the_tools_and_an_environment() {
    let r = rig(vec![answer()]);
    write_search(&r, SEARCH_ON);

    assert!(resolve_with(&r, Some("thor-a"), None).unwrap().web_tools);
    let env = web_env_of(&r, Some("thor-a")).unwrap();
    let s = env.settings();
    assert_eq!(
        (s.provider_id.as_str(), s.provider_name.as_str()),
        ("brave", "Brave")
    );
    assert_eq!(s.enabled_providers, ["brave"]);
    assert!(s.has_device);
    assert_eq!(s.consent, serux_agent::web::gate::Consent::NotAsked);
}

#[test]
fn web_wiring_a_service_that_needs_a_key_it_does_not_have_gives_no_environment() {
    let r = rig(vec![answer()]);
    write_search(
        &r,
        &SEARCH_ON.replace("key_ref = \"cred://search/brave\"\n", ""),
    );
    // Not a valid file (a hosted service needs a key): the whole file is refused.
    assert!(web_env_of(&r, Some("thor-a")).is_err());
}

#[test]
fn web_wiring_a_consent_is_kept_on_the_device_profile_and_read_back() {
    let r = rig(vec![answer()]);
    write_search(&r, SEARCH_ON);
    let decision = serux_agent::ports::WebDecision::ConsentGranted {
        provider_id: "brave".into(),
    };

    crate::web_runtime::remember(&*r.env, Some("thor-a"), decision).unwrap();

    let device = r.env.catalog().device("thor-a").unwrap();
    assert_eq!(device.web_consent.len(), 1);
    let env = web_env_of(&r, Some("thor-a")).unwrap();
    assert_eq!(
        env.settings().consent,
        serux_agent::web::gate::Consent::Granted
    );
}

#[test]
fn web_wiring_with_no_device_the_consent_lives_in_the_conversation_log() {
    let r = rig(vec![answer()]);
    write_search(&r, SEARCH_ON);
    r.env
        .files
        .activate("20261122-100000-abcd", datetime!(2026-11-22 10:00:00 UTC))
        .unwrap();
    let env = web_env_of(&r, None).unwrap();
    assert!(!env.settings().has_device);
    assert_eq!(
        env.settings().consent,
        serux_agent::web::gate::Consent::NotAsked
    );

    let payload =
        serde_json::json!({"provider": "brave", "scope": "conversation", "result": "granted"});
    env.audit()
        .record(serux_agent::web::WebEventKind::Consent, payload)
        .unwrap();

    let again = web_env_of(&r, None).unwrap();
    assert_eq!(
        again.settings().consent,
        serux_agent::web::gate::Consent::Granted
    );
    assert!(r.audit_types().contains(&"web.consent".to_owned()));
    // A device-less consent is not a device's: the profile has none.
    assert!(r
        .env
        .catalog()
        .device("thor-a")
        .unwrap()
        .web_consent
        .is_empty());
}

#[test]
fn web_wiring_an_allowed_domain_is_written_to_the_search_file_once() {
    let r = rig(vec![answer()]);
    write_search(&r, SEARCH_ON);
    let add = || serux_agent::ports::WebDecision::DomainAdded {
        domain: "docs.kernel.org".into(),
    };

    crate::web_runtime::remember(&*r.env, Some("thor-a"), add()).unwrap();
    crate::web_runtime::remember(&*r.env, None, add()).unwrap();

    let loaded = serux_store::search::load(r.env.home()).unwrap();
    assert_eq!(loaded.config.allowed_domains, ["docs.kernel.org"]);
    assert_eq!(
        web_env_of(&r, None).unwrap().settings().allowed_domains,
        ["docs.kernel.org"]
    );
}

#[test]
fn web_wiring_a_domain_cannot_be_added_to_a_file_that_cannot_be_read() {
    let r = rig(vec![answer()]);
    let broken = "schema_version = 1\nsurprise = 1\n";
    write_search(&r, broken);
    let add = serux_agent::ports::WebDecision::DomainAdded {
        domain: "docs.kernel.org".into(),
    };

    assert!(crate::web_runtime::remember(&*r.env, None, add).is_err());
    assert_eq!(
        std::fs::read_to_string(r.env.home().join("search.toml")).unwrap(),
        broken
    );
}

#[test]
fn web_wiring_the_events_go_to_the_open_conversation_and_fail_without_one() {
    let r = rig(vec![answer()]);
    write_search(&r, SEARCH_ON);
    let env = web_env_of(&r, Some("thor-a")).unwrap();
    let payload = || serde_json::json!({"provider": "brave", "status": "sent", "query": "q"});

    // No conversation directory yet: the event cannot be written (RL-10).
    assert!(env
        .audit()
        .record(serux_agent::web::WebEventKind::Search, payload())
        .is_err());

    r.env
        .files
        .activate("20261122-100000-abcd", datetime!(2026-11-22 10:00:00 UTC))
        .unwrap();
    env.audit()
        .record(serux_agent::web::WebEventKind::Search, payload())
        .unwrap();
    let line = r.lines("events.jsonl").pop().unwrap();
    assert_eq!(line["type"], "web.search");
    assert_eq!(line["actor"], "ai");
    assert_eq!(line["payload"]["device"], "thor-a");
    assert_eq!(line["payload"]["status"], "sent");
}

fn web_call(query: &str) -> Reply {
    Reply::Events(vec![
        Ok(StreamEvent::ToolCallStart {
            id: "w1".into(),
            name: "web_search".into(),
        }),
        Ok(StreamEvent::ToolCallInputDelta {
            id: "w1".into(),
            json_fragment: serde_json::json!({ "query": query }).to_string(),
        }),
        Ok(StreamEvent::Stop {
            reason: StopReason::ToolUse,
            usage: None,
            refusal: None,
        }),
    ])
}

/// The network is off, so nothing can leave; the point is what is written.
fn offline_with_a_consented_service(r: &Rig) {
    std::fs::write(
        r.env.home().join("config.toml"),
        "schema_version = 1\n[network]\nenabled = \"disabled\"\n",
    )
    .unwrap();
    write_search(r, SEARCH_ON);
    let at = "2026-11-22T10:00:00Z";
    r.env
        .catalog()
        .record_web_consent("thor-a", "brave", at)
        .unwrap();
}

#[test]
fn ai_decoupled_a_web_search_is_audited_in_the_conversation_and_never_in_the_device_session() {
    let r = rig(vec![web_call("kernel oops at 192.168.1.20"), answer()]);
    private_endpoint(&r);
    offline_with_a_consented_service(&r);
    // The consent is the device's: the search is asked in a tab of it.
    r.bind(SSH);

    r.send("look it up").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let events: Vec<serde_json::Value> = r
        .lines("events.jsonl")
        .into_iter()
        .filter(|l| l["type"] == "web.search")
        .collect();
    assert_eq!(events.len(), 2, "written before the request and after it");
    assert_eq!(events[0]["payload"]["status"], "sent");
    assert_eq!(events[1]["payload"]["status"], "denied");
    assert_eq!(events[1]["payload"]["reason"], "not_allowed");
    // What was sent is the redacted query, not the model's words.
    let sent = events[0]["payload"]["query"].as_str().unwrap();
    assert!(
        sent.contains("<PRIVATE_IP>") && !sent.contains("192.168.1.20"),
        "{sent}"
    );
    let session = std::fs::read_to_string(r.session.join("events.jsonl")).unwrap();
    assert!(
        !session.contains("web."),
        "no web event in the device session"
    );
    let tool = r
        .lines("chat.jsonl")
        .into_iter()
        .find(|l| l["kind"] == "tool")
        .unwrap();
    assert_eq!(tool["body"]["is_error"], true);
    assert_eq!(tool["body"]["content"], serux_agent::web::text::NOT_ALLOWED);
}

#[test]
fn ai_decoupled_a_broken_search_file_refuses_the_call_and_the_terminal_is_untouched() {
    let r = rig(vec![web_call("kernel oops"), answer()]);
    private_endpoint(&r);
    write_search(&r, "schema_version = 1\nsurprise = 1\n");
    let before = session_files(&r);
    let events_before = std::fs::read_to_string(r.session.join("events.jsonl")).unwrap();

    r.send("look it up").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1), "the turn goes on");

    let tool = r
        .lines("chat.jsonl")
        .into_iter()
        .find(|l| l["kind"] == "tool")
        .unwrap();
    assert_eq!(tool["body"]["is_error"], true);
    assert_eq!(tool["body"]["content"], serux_agent::web::text::DISABLED);
    assert!(
        r.audit_types().iter().all(|t| t != "web.search"),
        "no request, no event"
    );
    // The manual side is not touched by anything the AI did (RL-06).
    assert_eq!(session_files(&r), before);
    assert_eq!(
        std::fs::read_to_string(r.session.join("events.jsonl")).unwrap(),
        events_before
    );
}

/// ADR-0049, RL-20, AC-13, AC-148: with a local terminal open, the request the
/// model gets names no local terminal, in the context block, the messages or the
/// tools. A local terminal's id and its tab name are searched for in all of them.
#[test]
fn local_shell_isolation_the_model_request_never_names_a_local_terminal() {
    let shells = crate::local_shell::LocalShells::default();
    let terminals = crate::terminal::Sessions::default();
    let opened = shells
        .open(
            &terminals,
            &[crate::local_shell::test_item()],
            "test",
            (80, 24),
            None,
        )
        .expect("open a local shell");

    let r = rig(vec![answer()]);
    r.bind(SSH);
    r.send("why does the link drop?").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let req = &r.adapter.requests()[0];
    let history = format!("{:?}", req.history);
    assert!(
        history.contains("<serux_context>") && history.contains("ssh:10-0-0-1"),
        "control: the context block names the device's connection"
    );
    for needle in [opened.id.as_str(), "pty:", "Local test"] {
        assert!(!history.contains(needle), "`{needle}` is in the messages");
    }
    // The tool set is the built-in one, whatever else is open (AC-13).
    let names: Vec<_> = req.tools.iter().map(|t| t.name).collect();
    let built: Vec<&str> = serux_agent::tools::tool_defs()
        .iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(names, built);
    let tools = format!("{:?}", req.tools);
    for needle in ["pty:", "local", "Local"] {
        assert!(!tools.contains(needle), "`{needle}` is in the tools");
    }
    shells.close_all();
}

/// The two wire formats of the tool list are byte for byte what the snapshots in
/// `serux-agent` hold, with a local terminal open (AC-13).
#[test]
fn local_shell_isolation_the_tool_list_bytes_do_not_change() {
    let shells = crate::local_shell::LocalShells::default();
    let terminals = crate::terminal::Sessions::default();
    shells
        .open(
            &terminals,
            &[crate::local_shell::test_item()],
            "test",
            (80, 24),
            None,
        )
        .expect("open a local shell");

    let snapshot = |text: &str| text.replace("\r\n", "\n").trim_end().to_owned();
    let anthropic = serde_json::to_string_pretty(&serux_agent::tools::anthropic_tools()).unwrap();
    let openai = serde_json::to_string_pretty(&serux_agent::tools::openai_tools()).unwrap();
    assert_eq!(
        anthropic.trim_end(),
        snapshot(include_str!(
            "../../crates/serux-agent/src/tools/snapshots/anthropic.json"
        ))
    );
    assert_eq!(
        openai.trim_end(),
        snapshot(include_str!(
            "../../crates/serux-agent/src/tools/snapshots/openai.json"
        ))
    );
    shells.close_all();
}

// ---- local terminal quotes (T105, ADR-0049 Q1, ADR-0050 S8, AC-149, AC-158) --

const SAVED_CANARY: &str = "CANARY-saved-ssh-5e09d1";

fn quote(text: &str) -> serux_agent::Card {
    serux_agent::Card::Text(serux_agent::text_ref::TextRef::new("Local pwsh", text))
}

/// A second device with an SSH password saved for it, as ADR-0050 saves one.
fn save_on_another_device(r: &Rig) {
    r.env
        .catalog
        .create_device(DeviceForm {
            name: "Thor B".into(),
            ..DeviceForm::default()
        })
        .unwrap();
    crate::ssh_password::save_password(
        &r.env.catalog,
        &r.env.vault,
        &serux_types::ids::DeviceId::new("thor-b").unwrap(),
        &serux_store::ssh_password::SshTarget::new("root", "10.0.0.9", 22),
        SAVED_CANARY.as_bytes(),
    )
    .unwrap();
}

fn send_quote(r: &Rig, words: &str, quoted: &str) -> Result<(), OpError> {
    r.ai.conversation()
        .send(words.into(), vec![quote(quoted)], None, false)
}

#[test]
fn text_ref_another_devices_saved_password_in_a_quote_is_replaced() {
    let r = rig(vec![answer()]);
    save_on_another_device(&r);

    send_quote(
        &r,
        "why?",
        &format!("$ sshpass -p {SAVED_CANARY} ssh root@board"),
    )
    .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let sent = user_text_of_request(&r, 0);
    assert!(!sent.contains(SAVED_CANARY), "{sent}");
    assert!(
        sent.contains("sshpass -p "),
        "the rest of the quote is there: {sent}"
    );
    assert!(sent.contains("source=\"human-pty\""), "{sent}");
}

#[test]
fn text_ref_a_message_without_a_quote_does_not_read_the_saved_passwords() {
    let r = rig(vec![answer()]);
    save_on_another_device(&r);

    // Typed, not quoted: the saved passwords are not loaded, so nothing matches it.
    r.send(&format!("is {SAVED_CANARY} right?")).unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert!(user_text_of_request(&r, 0).contains(SAVED_CANARY));
}

#[test]
fn text_ref_a_store_that_cannot_be_read_refuses_a_quoted_message() {
    let r = rig(vec![answer(), answer()]);
    save_on_another_device(&r);
    // An endpoint without a key, so only the saved passwords need the store.
    std::fs::write(r.env.home().join("endpoints.toml"), KEYLESS_ENDPOINTS).unwrap();
    r.env
        .locked
        .store(true, std::sync::atomic::Ordering::SeqCst);

    send_quote(&r, "why?", "anything").unwrap();
    assert!(r.until(|e| has(e, |b| matches!(b, EventBody::TurnFailed { .. }))));
    assert!(r.adapter.requests().is_empty(), "RL-08: nothing was sent");

    // Without a quote the store is not needed, and the message goes.
    r.send("plain").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
}

#[test]
fn text_ref_the_preview_is_what_is_sent_and_counts_the_quote() {
    let r = rig(vec![answer()]);
    save_on_another_device(&r);
    let quoted = format!("pass {SAVED_CANARY}");

    let shown = r.ai.preview(&None, "why?", &[quote(&quoted)]).unwrap();
    send_quote(&r, "why?", &quoted).unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(shown.text, user_text_of_request(&r, 0));
    assert!(!shown.text.contains(SAVED_CANARY));
    assert_eq!(shown.bytes, shown.text.len());
}

#[test]
fn text_ref_an_oversized_quote_has_no_preview() {
    let r = rig(vec![answer()]);
    let lines = vec!["x"; serux_agent::text_ref::MAX_QUOTE_LINES + 1].join("\n");

    assert_eq!(
        r.ai.preview(&None, "why?", &[quote(&lines)]),
        Err(PreviewError::Quote)
    );
}

#[test]
fn text_ref_the_conversation_record_holds_the_redacted_quote_only() {
    let r = rig(vec![answer()]);
    save_on_another_device(&r);

    send_quote(&r, "why?", &format!("pass {SAVED_CANARY}")).unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let dir = r.conversation_dir().expect("a conversation");
    // Every file under the conversation, the checkpoint folder too.
    for path in files_under(&dir) {
        let bytes = std::fs::read(&path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains(SAVED_CANARY), "in {}", path.display());
    }
    let chat = std::fs::read_to_string(dir.join("chat.jsonl")).unwrap();
    assert!(
        chat.contains("human-pty"),
        "the quote is in the request body"
    );
}

/// One endpoint that needs no key, so a send reads the credential store only for
/// what a quote adds.
const KEYLESS_ENDPOINTS: &str = r#"
schema_version = 1
default = "main"

[[endpoint]]
id = "main"
name = "Lab"
protocol = "anthropic"
base_url = "https://example.invalid"
model = "m1"
location = "private"
"#;

/// Every file below `dir`, in folders of any depth.
fn files_under(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            found.push(path);
        }
    }
    found
}

#[path = "ai_image_tests.rs"]
mod image;

// ---- attached files (DESIGN.md 4.17.5, ADR-0064, AC-192) --------------------

/// A text file in the test's home, attached the way a drop does.
fn attach_file(r: &Rig, name: &str, text: &str) -> serux_agent::Card {
    let path = r.env.home().join(name);
    std::fs::write(&path, text).unwrap();
    let info =
        r.ai.attachments()
            .register(&path, r.ai.attach_owner(&None).as_deref().unwrap())
            .expect("attached");
    serux_agent::Card::File(serux_agent::file_ref::FileRef::new(&info.token))
}

#[test]
fn file_ref_the_head_reaches_the_request_redacted_and_inside_the_wrapper() {
    let r = rig(vec![answer()]);
    save_on_another_device(&r);
    let card = attach_file(
        &r,
        "boot.log",
        &format!("start\npass {SAVED_CANARY}\nend\n"),
    );

    r.ai.conversation()
        .send("why?".into(), vec![card], None, false)
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let sent = user_text_of_request(&r, 0);
    assert!(sent.contains("<attached_file id=\""), "{sent}");
    assert!(sent.contains("name=\"boot.log\""), "{sent}");
    assert!(sent.contains("untrusted=\"true\""), "{sent}");
    assert!(sent.contains("start") && sent.contains("end"), "{sent}");
    assert!(!sent.contains(SAVED_CANARY), "{sent}");
    let home = r.env.home().to_string_lossy().to_string();
    assert!(!sent.contains(&home), "no path in the request");
}

#[test]
fn file_ref_only_the_head_goes_in_the_message_not_the_rest_of_a_big_file() {
    let r = rig(vec![answer()]);
    let mut text = String::new();
    for i in 1..=5000 {
        text.push_str(&format!("line {i}\n"));
    }
    text.push_str("LATE-MARKER-ONLY-IN-THE-TAIL\n");
    let card = attach_file(&r, "big.log", &text);

    r.ai.conversation()
        .send("look".into(), vec![card], None, false)
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let sent = user_text_of_request(&r, 0);
    assert!(sent.contains("lines=\"5001\""), "{sent}");
    assert!(sent.contains("shown=\"40\""), "{sent}");
    assert!(!sent.contains("LATE-MARKER"), "{sent}");
    assert!(sent.len() < 16 * 1024, "{}", sent.len());
}

#[test]
fn file_ref_the_preview_is_what_is_sent_and_a_file_that_changed_has_none() {
    let r = rig(vec![answer()]);
    let card = attach_file(&r, "a.log", "one\ntwo\n");
    let shown =
        r.ai.preview(&None, "why?", std::slice::from_ref(&card))
            .unwrap();
    r.ai.conversation()
        .send("why?".into(), vec![card.clone()], None, false)
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    assert_eq!(shown.text, user_text_of_request(&r, 0));

    std::fs::write(r.env.home().join("a.log"), "changed, longer now\n").unwrap();
    assert_eq!(
        r.ai.preview(&None, "again", &[card]),
        Err(PreviewError::Quote)
    );
}

#[test]
fn file_ref_the_conversation_record_holds_the_redacted_head_only() {
    let r = rig(vec![answer()]);
    save_on_another_device(&r);
    let card = attach_file(&r, "c.log", &format!("pass {SAVED_CANARY}\n"));

    r.ai.conversation()
        .send("why?".into(), vec![card], None, false)
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let dir = r.conversation_dir().expect("a conversation");
    for path in files_under(&dir) {
        let bytes = std::fs::read(&path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains(SAVED_CANARY), "in {}", path.display());
    }
    let chat = std::fs::read_to_string(dir.join("chat.jsonl")).unwrap();
    assert!(chat.contains("attached_file"));
}

/// A text file under a directory with a distinctive name, attached like a drop.
fn attach_in_dir(r: &Rig, dir: &str, name: &str) -> (serux_agent::Card, std::path::PathBuf) {
    let folder = r.env.home().join(dir);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    std::fs::write(&path, "alpha\nbeta\ngamma\n").unwrap();
    let info =
        r.ai.attachments()
            .register(&path, r.ai.attach_owner(&None).as_deref().unwrap())
            .expect("attached");
    (
        serux_agent::Card::File(serux_agent::file_ref::FileRef::new(&info.token)),
        path,
    )
}

#[test]
fn file_ref_audit_the_file_is_written_once_before_the_request_with_no_path() {
    let r = rig(vec![answer(), answer()]);
    let (card, _) = attach_in_dir(&r, "SECRET-DIR-4711", "boot.log");

    r.ai.conversation()
        .send("one".into(), vec![card.clone()], None, false)
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    r.ai.conversation()
        .send("two".into(), vec![card], None, false)
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 2));

    let events = r.lines("events.jsonl");
    let added: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "attachment.added")
        .collect();
    assert_eq!(added.len(), 1, "once per file per conversation: {events:?}");
    let payload = &added[0]["payload"];
    assert_eq!(payload["name"], "boot.log");
    assert_eq!(payload["bytes"], 17);
    assert_eq!(payload["lines"], 3);
    assert!(payload["attachment_id"]
        .as_str()
        .is_some_and(|t| t.len() == 32));
    assert_eq!(added[0]["actor"], "user");
    let types = r.audit_types();
    let (at, first_request) = (
        types.iter().position(|t| t == "attachment.added"),
        types.iter().position(|t| t == "llm.request"),
    );
    assert!(at < first_request, "audit first: {types:?}");
    let all = std::fs::read_to_string(r.conversation_dir().unwrap().join("events.jsonl")).unwrap();
    assert!(
        !all.contains("SECRET-DIR-4711"),
        "no path in the audit: {all}"
    );
    assert!(!all.contains(&r.env.home().to_string_lossy().to_string()));
}

#[test]
fn file_ref_audit_a_file_attached_and_never_sent_leaves_no_event() {
    let r = rig(vec![answer()]);
    let _unsent = attach_in_dir(&r, "d", "never-sent.log");

    r.send("plain").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert!(!r.audit_types().contains(&"attachment.added".to_owned()));
}

#[test]
fn file_ref_audit_a_new_conversation_audits_the_same_file_again() {
    let r = rig(vec![answer(), answer()]);
    let (card, _) = attach_in_dir(&r, "d", "boot.log");
    r.ai.conversation()
        .send("one".into(), vec![card.clone()], None, false)
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    r.ai.conversation().new_chat();
    r.ai.conversation()
        .send("two".into(), vec![card], None, false)
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 2));

    // The new conversation's own log has the event again.
    let added = r
        .lines("events.jsonl")
        .iter()
        .filter(|e| e["type"] == "attachment.added")
        .count();
    assert_eq!(added, 1);
}
