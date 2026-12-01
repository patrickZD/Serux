//! T81, DESIGN.md 4.9.13, AC-91 to AC-99: the conversation from first message
//! to a restarted app, over the real app pieces (files, audit, queued
//! events, redactor, credential store). Only the model is scripted. A canary key that
//! is a stored endpoint credential goes through the whole flow, and nothing
//! under the home directory may hold it afterwards (RL-03).
//!
//! This module is a child of `ai_commands::tests` so it reuses the scripted
//! provider, the collecting sink and the endpoint fixtures.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serux_agent::redact::FaultSwitch;
use serux_agent::{AiEvent, EventBody};
use serux_llm::{Reply, ScriptedAdapter};
use serux_store::conversation_list::{self, Filter};
use serux_store::credential::{CredentialError, CredentialVault};
use serux_store::meta::CredentialRef;
use serux_store::testutil::{mock_vault, TempDir};
use serux_types::secret::WriteBytes;
use time::macros::datetime;

use super::{answer, conn, Collect, Scripted, ENDPOINTS};
use crate::ai_commands::{AiState, AppOutbound, Env};
use crate::audit_queue::AuditQueue;
use crate::catalog::{CatalogState, DeviceForm};
use crate::conversation_commands::conversation_meta;
use crate::conversation_sink::ConversationFiles;
use crate::device_session::DeviceSessions;

/// A made-up credential. It is the stored key of the endpoint, so the redactor
/// must find it wherever the person pastes it.
const CANARY: &str = "CANARY-t81-Pa55w0rd-8c2e";

/// The app pieces over a home directory that outlives one "run" of the app.
struct E2eEnv {
    home: PathBuf,
    catalog: CatalogState,
    queue: AuditQueue,
    sessions: DeviceSessions,
    files: ConversationFiles,
    modes: Arc<crate::mode_state::ModeBook>,
    vault: CredentialVault,
}

impl Env for E2eEnv {
    fn home(&self) -> &Path {
        &self.home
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
        Ok(self.vault.clone())
    }
    fn redactor_fault(&self) -> Option<FaultSwitch> {
        None
    }
}

/// One run of the app: what a restart throws away.
struct App {
    rt: tokio::runtime::Runtime,
    env: Arc<E2eEnv>,
    ai: AiState,
    adapter: ScriptedAdapter,
    events: Collect,
}

/// Start the app on `home`. The first start creates the device, the endpoint
/// and the stored key; a later start finds them on disk, as a real restart does.
fn boot(home: &Path, vault: &CredentialVault, replies: Vec<Reply>, first: bool) -> App {
    let private = ENDPOINTS.replace("location = \"cloud\"", "location = \"private\"");
    if first {
        std::fs::write(home.join("endpoints.toml"), private).unwrap();
        let key = CredentialRef::parse("cred://endpoint/main").unwrap();
        let secret = WriteBytes::secret(CANARY.as_bytes().to_vec());
        vault.save(&key, &secret).unwrap();
    }
    let catalog = CatalogState::open(home.to_path_buf()).unwrap();
    if first {
        let form = DeviceForm {
            name: "Thor A".into(),
            ..DeviceForm::default()
        };
        catalog.create_device(form).unwrap();
    }
    let sessions = DeviceSessions::new(home.to_path_buf());
    if first {
        let snapshot = catalog.snapshot_of("thor-a").unwrap();
        let now = datetime!(2026-11-22 10:00:00 UTC);
        sessions.open(&snapshot, conn(), now).unwrap();
    }
    let modes = Arc::new(crate::mode_state::ModeBook::default());
    let env = Arc::new(E2eEnv {
        home: home.to_path_buf(),
        catalog,
        queue: AuditQueue::open(home).unwrap(),
        sessions,
        files: ConversationFiles::with_modes(home.to_path_buf(), Arc::clone(&modes)),
        modes,
        vault: vault.clone(),
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let adapter = ScriptedAdapter::sequence(replies);
    let dynenv: Arc<dyn Env> = env.clone();
    let providers = Arc::new(Scripted(adapter.clone(), Default::default()));
    let outbound = Arc::new(AppOutbound::new(dynenv.clone()));
    let ai = AiState::with_parts(dynenv, rt.handle().clone(), outbound, providers);
    let events = Collect::default();
    ai.conversation().attach(Box::new(events.clone()));
    App {
        rt,
        env,
        ai,
        adapter,
        events,
    }
}

impl App {
    /// Send one message about `thor-a` and wait until `turns` turns have
    /// completed since this run of the app began.
    fn say(&self, text: &str, turns: usize) {
        let conversation = self.ai.conversation();
        conversation
            .send(text.into(), vec![], Some("thor-a".into()), false)
            .unwrap();
        let events = self.events.clone();
        let done = self.rt.block_on(async move {
            for _ in 0..3000 {
                if completed(&events.0.lock().unwrap()) == turns {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            false
        });
        assert!(done, "turn {turns} did not complete");
    }

    fn dir_of(&self, id: &str) -> PathBuf {
        self.env.home.join("conversations").join(id)
    }
}

fn completed(events: &[AiEvent]) -> usize {
    let done = |e: &&AiEvent| matches!(e.body, EventBody::TurnCompleted { .. });
    events.iter().filter(done).count()
}

fn lines(dir: &Path, file: &str) -> Vec<serde_json::Value> {
    let text = std::fs::read_to_string(dir.join(file)).unwrap();
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// `seq` of every line of `chat.jsonl` is 0, 1, 2, ... with no gap or repeat.
fn assert_seq_continuous(dir: &Path, expected_lines: usize) {
    let chat = lines(dir, "chat.jsonl");
    let seqs: Vec<u64> = chat.iter().map(|l| l["seq"].as_u64().unwrap()).collect();
    assert_eq!(seqs, (0..expected_lines as u64).collect::<Vec<_>>());
}

fn conversation_dirs(home: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(home.join("conversations"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// What the window gets from `conversation_list`, as the wire text.
fn list_text(home: &Path) -> (Vec<String>, String) {
    let filter = Filter {
        device: None,
        limit: 20,
        cursor: None,
    };
    let page = conversation_list::list(home, &filter).unwrap();
    let ids = page.items.iter().map(|i| i.id.clone()).collect();
    (ids, serde_json::to_string(&page).unwrap())
}

/// What a finished flow leaves behind for the checks.
struct Flow {
    home: TempDir,
    first: String,
    /// Wire text the window received: list pages and `conversation_get_meta`.
    shown: Vec<String>,
    /// Everything sent to the model, in both runs of the app.
    sent: Vec<String>,
}

/// With no conversation open, a redaction change waits in `pending-events.jsonl`
/// (AC-99). The queue must not hold the canary either.
fn queue_a_settings_change(app: &App, home: &Path) {
    let settings = serux_store::device::AiSettings {
        endpoint: None,
        redaction_off: vec!["known_token".into()],
        custom_terms: vec![],
    };
    let now = time::OffsetDateTime::now_utc();
    let env = &app.env;
    env.queue
        .change_settings(&env.catalog, &env.files, "thor-a", settings, now)
        .unwrap();
    let queue = home.join("pending-events.jsonl");
    assert!(
        queue.is_file(),
        "the change waits for the next conversation"
    );
    assert_clean(
        "pending-events.jsonl",
        &std::fs::read_to_string(queue).unwrap(),
    );
}

/// Two turns (the second after every connection closed), New, resume from the
/// list and one more turn, then a restart, resume again and one more turn.
fn run_flow() -> Flow {
    let home = TempDir::new();
    let vault = mock_vault();
    let mut shown = Vec::new();
    let mut sent = Vec::new();

    let app = boot(
        home.path(),
        &vault,
        vec![answer(), answer(), answer()],
        true,
    );
    app.say(&format!("why does it hang? my key is {CANARY}"), 1);
    let first = app.env.files.active_id().unwrap();
    let now = datetime!(2026-11-22 10:05:00 UTC);
    app.env.sessions.close("thor-a", &conn().id, now).unwrap();
    app.say("and after the connection closed?", 2);
    assert_eq!(app.env.files.active_id(), Some(first.clone()));
    app.ai.conversation().new_chat();
    assert_eq!(app.env.files.active_id(), None, "New released the files");
    queue_a_settings_change(&app, home.path());

    let (ids, text) = list_text(home.path());
    assert_eq!(
        ids,
        std::slice::from_ref(&first),
        "the list finds the conversation"
    );
    shown.push(text);
    let out = app.ai.conversation().resume(&ids[0], None).unwrap();
    assert_eq!(out.snapshot.conversation, first);
    app.say("a third question after resume", 3);
    assert_eq!(conversation_dirs(home.path()), std::slice::from_ref(&first));
    assert_seq_continuous(&app.dir_of(&first), 6);
    sent.push(format!("{:?}", app.adapter.requests()));
    drop(app);

    let app = boot(home.path(), &vault, vec![answer()], false);
    let (ids, text) = list_text(home.path());
    assert_eq!(
        ids,
        std::slice::from_ref(&first),
        "the list survives a restart"
    );
    shown.push(text);
    app.ai.conversation().resume(&first, None).unwrap();
    app.say("a fourth question after the restart", 1);
    assert_seq_continuous(&app.dir_of(&first), 8);
    sent.push(format!("{:?}", app.adapter.requests()));
    let meta = conversation_meta(home.path(), &first).unwrap();
    assert_eq!(meta.turns, 4);
    shown.push(serde_json::to_string(&meta).unwrap());
    Flow {
        home,
        first,
        shown,
        sent,
    }
}

#[test]
fn conversation_e2e_resume_continues_the_same_files_across_a_restart() {
    let flow = run_flow();
    let dir = flow.home.path().join("conversations").join(&flow.first);
    let events = lines(&dir, "events.jsonl");
    let resumed = events
        .iter()
        .filter(|e| e["type"] == "conversation.resumed")
        .count();
    assert_eq!(resumed, 2, "one resume before and one after the restart");
    assert_eq!(lines(&dir, "chat.jsonl").len(), 8, "four turns");
}

/// Every spelling of the canary a byte string could take in a file.
fn needles() -> Vec<String> {
    let hex: String = CANARY.bytes().map(|b| format!("{b:02x}")).collect();
    vec![
        CANARY.to_owned(),
        CANARY.to_lowercase(),
        hex.to_uppercase(),
        hex,
    ]
}

/// Every file under `root`, read as lossy text so binary data cannot hide it.
fn all_files(root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap();
                out.push((path, String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
    }
    out
}

fn assert_clean(what: &str, text: &str) {
    for needle in needles() {
        assert!(!text.contains(&needle), "{what} holds {needle}");
    }
}

#[test]
fn conversation_e2e_canary_is_in_no_file_no_list_and_no_model_request() {
    let flow = run_flow();
    let files = all_files(flow.home.path());
    for (path, text) in &files {
        assert_clean(&path.display().to_string(), text);
    }
    for (i, text) in flow.shown.iter().enumerate() {
        assert_clean(&format!("window reply {i}"), text);
    }
    for (i, text) in flow.sent.iter().enumerate() {
        assert_clean(&format!("model request set {i}"), text);
    }
    // Not vacuous: the flow wrote the files that could have held the canary,
    // and the ordinary words of the same message are in them.
    let dir = flow.home.path().join("conversations").join(&flow.first);
    for name in ["meta.json", "chat.jsonl", "events.jsonl"] {
        assert!(dir.join(name).is_file(), "{name} was written");
    }
    let chat = std::fs::read_to_string(dir.join("chat.jsonl")).unwrap();
    assert!(chat.contains("why does it hang"), "{chat}");
    assert!(
        chat.contains("my key is"),
        "the message with the key was recorded"
    );
    assert!(flow.shown[0].contains("why does it hang"));
}
