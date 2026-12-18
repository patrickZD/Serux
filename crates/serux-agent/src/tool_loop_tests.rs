//! The tool loop against a scripted model, a fake reader and fake ports
//! (DESIGN.md 4.9.1, 4.9.12). No network, no real device.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use serux_llm::{
    Adapter, ContentBlock, Egress, KeyProvider, LlmError, RedactError, Redactor, Reply,
    ScriptedAdapter, SecretKey, StopReason, StreamEvent, Usage,
};
use serux_types::status::ActionStatus;

use crate::actions::{ActionRunner, OutputFail, Ran, Rejection, RunReply, RunRequest};
use crate::budget::{BUDGET_EXHAUSTED, MAX_AGENT_STEPS};
use crate::console_actions::{ConsoleReply, ConsoleRequest, KeysDone};
use crate::conversation::Conversation;
use crate::events::{AiEvent, EventBody, Item, NoticeKind, Reference, ToolState};
use crate::ports::{
    EventSink, Outbound, Protocol, Providers, RefError, Refusal, ResolveError, Resolved, TurnCtx,
    TurnPort, WebDecision,
};
use crate::prompt::ContextInfo;
use crate::redact::web::WebRedactor;
use crate::redact::{CustomMap, RedactorConfig, TextRedactor};
use crate::reduce::STOPPED_TOOL_TEXT;
use crate::sink::ConversationSink;
use crate::state::{EndpointRef, Phase};
use crate::tools::{
    ConnectionRow, ExecOutcome, LinesText, LinesWanted, OutputWindow, ReadActionOutput, ReadFail,
    RunChannel, ScreenText, SearchSpec, SearchText, StreamEnds, TermLine, TerminalReader, ToolEnv,
};
use crate::web::ask::{WebAnswer, WebAsk, WebAskKind};
use crate::web::gate::Consent;
use crate::web::{
    AuditFailed, BoxFuture, WebAudit, WebBackend, WebEnv, WebEventKind, WebSettings, WebTurn,
};

struct AllowAll;
impl Egress for AllowAll {
    fn allows(&self, _host: &str, _port: u16) -> bool {
        true
    }
}
struct NoKeys;
impl KeyProvider for NoKeys {
    fn key(&self, _key_ref: &str) -> Option<SecretKey> {
        None
    }
}

/// The device's terminals. Counts calls and how many ran at the same time.
#[derive(Default)]
struct Reader {
    calls: AtomicUsize,
    inflight: AtomicUsize,
    max_inflight: AtomicUsize,
    /// How long each read takes.
    delay_ms: AtomicU64,
    /// Lines a `lines` read returns.
    line_count: AtomicUsize,
    /// A search is running (it ends when the stop flag is set or after 3 s).
    searching: AtomicBool,
    search_done: AtomicBool,
}

impl Reader {
    fn enter(&self) {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let now = self.inflight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_inflight.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(self.delay_ms.load(Ordering::SeqCst)));
        self.inflight.fetch_sub(1, Ordering::SeqCst);
    }
}

impl TerminalReader for Reader {
    fn list(&self, _device: &str) -> Vec<ConnectionRow> {
        self.enter();
        vec![ConnectionRow::new("ssh:lab", 24, 80)]
    }
    fn screen(&self, _device: &str, _connection: &str) -> Result<ScreenText, ReadFail> {
        self.enter();
        Err(ReadFail::Unavailable)
    }
    fn lines(&self, _d: &str, _c: &str, _w: LinesWanted) -> Result<LinesText, ReadFail> {
        self.enter();
        let n = self.line_count.load(Ordering::SeqCst).max(1);
        let lines = (0..n)
            .map(|i| TermLine {
                seq: i as u64,
                text: format!("boot step {i:04} key sk-secret {}", "x".repeat(60)),
                at_ms: 1_700_000_000_000,
                complete: true,
            })
            .collect();
        Ok(LinesText {
            lines,
            out_of_range: false,
            lagged_chunks: 0,
        })
    }
    fn search(
        &self,
        _d: &str,
        _c: &str,
        _spec: &SearchSpec,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> Result<SearchText, ReadFail> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.searching.store(true, Ordering::SeqCst);
        let began = Instant::now();
        while !should_stop() && began.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.search_done.store(true, Ordering::SeqCst);
        Err(ReadFail::Cancelled)
    }
}

struct Mask;
impl Redactor for Mask {
    fn redact(&self, raw: &str) -> Result<String, RedactError> {
        Ok(raw.replace("sk-secret", "<REDACTED:credential>"))
    }
}

/// The web side of the rig: answers and remembers what it was asked.
/// Counts the requests that were dropped before they finished.
struct DropGuard(Arc<AtomicUsize>);

impl Drop for DropGuard {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct WebFake {
    /// A search that never answers (it is waiting on a slow service).
    hang: AtomicBool,
    started: AtomicBool,
    dropped: Arc<AtomicUsize>,
    queries: Mutex<Vec<String>>,
    urls: Mutex<Vec<String>>,
    page_text: Mutex<String>,
}

impl WebBackend for WebFake {
    fn search<'a>(
        &'a self,
        query: &'a serux_web::SearchQuery,
    ) -> BoxFuture<'a, Result<serux_web::SearchResults, serux_web::WebError>> {
        self.queries.lock().unwrap().push(query.query.clone());
        if self.hang.load(Ordering::SeqCst) {
            self.started.store(true, Ordering::SeqCst);
            let guard = DropGuard(self.dropped.clone());
            return Box::pin(async move {
                let _guard = guard;
                std::future::pending().await
            });
        }
        Box::pin(async {
            Ok(serux_web::SearchResults {
                hits: vec![serux_web::SearchHit {
                    title: "Kernel docs".into(),
                    url: "https://docs.example.test/kernel".into(),
                    snippet: "about oops".into(),
                }],
                dropped: 0,
            })
        })
    }
    fn fetch<'a>(
        &'a self,
        url: &'a str,
    ) -> BoxFuture<'a, Result<serux_web::Fetched, serux_web::WebError>> {
        self.urls.lock().unwrap().push(url.to_owned());
        let text = self.page_text.lock().unwrap().clone();
        let url = url.to_owned();
        Box::pin(async move {
            Ok(serux_web::Fetched::Page(serux_web::FetchPage {
                url,
                title: "Page".into(),
                bytes: text.len(),
                text,
                status: 200,
                content_type: "text/html".into(),
                truncated: false,
            }))
        })
    }
}

/// The web events of the rig, and whether writing them fails.
#[derive(Default)]
struct Journal {
    events: Mutex<Vec<(WebEventKind, Value)>>,
    fail: AtomicBool,
}

impl WebAudit for Journal {
    fn record(&self, kind: WebEventKind, payload: Value) -> Result<(), AuditFailed> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(AuditFailed);
        }
        self.events.lock().unwrap().push((kind, payload));
        Ok(())
    }
}

/// One `record_pdf_images` call: the call id and each page's name and hash.
type PdfImagesRecord = (String, Vec<(String, String)>);

struct Rig {
    journal: Arc<Journal>,
    decisions: Mutex<Vec<WebDecision>>,
    web: AtomicBool,
    consent: Mutex<Consent>,
    web_fake: Arc<WebFake>,
    adapter: ScriptedAdapter,
    reader: Arc<Reader>,
    chat: Mutex<Vec<(String, Value)>>,
    /// The stop flag the last tool environment was given.
    cancel: Mutex<Option<Arc<AtomicBool>>>,
    tools: AtomicBool,
    web_tools: AtomicBool,
    context_tokens: AtomicU64,
    /// The turn's environment carries the execution tools.
    actions_on: AtomicBool,
    runner: Arc<FakeRunner>,
    /// The Skills the turn can load, and what `skill.loaded` was asked to record.
    skills: Mutex<Arc<crate::skills::SkillCatalog>>,
    skill_log: Mutex<Vec<crate::ports::SkillLoaded>>,
    skill_audit_ok: AtomicBool,
    todo_audit_ok: AtomicBool,
    todo_log: Mutex<Vec<crate::ports::TodoCounts>>,
    /// What `question.answered` was asked to record, and whether it can be written.
    question_log: Mutex<Vec<crate::question::QuestionRecord>>,
    question_audit_ok: AtomicBool,
    /// `load` returns the lines this turn already wrote, as `chat.jsonl` would.
    live_record: AtomicBool,
    /// How many times `load` was asked. A deferred switch reads nothing until
    /// the card has a result.
    loads: AtomicUsize,
    /// The model takes images, and the PDF the turn can read (T192).
    vision: AtomicBool,
    pdf: Mutex<Option<Arc<dyn crate::tools::PdfReader>>>,
    /// What `audit_images` was asked to write, and whether it can be written.
    image_audits: Mutex<Vec<usize>>,
    image_audit_ok: AtomicBool,
    /// What `record_pdf_images` was asked to write: call id and (page, sha256).
    pdf_images: Mutex<Vec<PdfImagesRecord>>,
}

/// Answers `run_command` from a script and notes what it was asked.
#[derive(Default)]
struct FakeRunner {
    requests: Mutex<Vec<RunRequest>>,
    replies: Mutex<VecDeque<RunReply>>,
    delay_ms: AtomicU64,
    inflight: AtomicUsize,
    max_inflight: AtomicUsize,
    window: Mutex<Option<Result<OutputWindow, OutputFail>>>,
    console_requests: Mutex<Vec<ConsoleRequest>>,
    console_replies: Mutex<VecDeque<ConsoleReply>>,
}

impl ActionRunner for FakeRunner {
    fn run<'a>(&'a self, request: RunRequest) -> BoxFuture<'a, RunReply> {
        Box::pin(async move {
            self.requests.lock().unwrap().push(request);
            let now = self.inflight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_inflight.fetch_max(now, Ordering::SeqCst);
            let delay = self.delay_ms.load(Ordering::SeqCst);
            if delay > 0 {
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            self.inflight.fetch_sub(1, Ordering::SeqCst);
            let scripted = self.replies.lock().unwrap().pop_front();
            scripted.unwrap_or_else(|| RunReply::Ran(Box::new(ran("hello\n"))))
        })
    }
    fn console<'a>(&'a self, request: ConsoleRequest) -> BoxFuture<'a, ConsoleReply> {
        Box::pin(async move {
            self.console_requests.lock().unwrap().push(request);
            let now = self.inflight.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_inflight.fetch_max(now, Ordering::SeqCst);
            let delay = self.delay_ms.load(Ordering::SeqCst);
            if delay > 0 {
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            self.inflight.fetch_sub(1, Ordering::SeqCst);
            let scripted = self.console_replies.lock().unwrap().pop_front();
            scripted.unwrap_or_else(|| {
                ConsoleReply::Keys(KeysDone {
                    action_id: "act-k".into(),
                    status: ActionStatus::Completed,
                    state_after: "shell_idle".into(),
                    decision: "R1，用户批准".into(),
                })
            })
        })
    }
    fn read_output(
        &self,
        _device: &str,
        _call: &ReadActionOutput,
    ) -> Result<OutputWindow, OutputFail> {
        self.window
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(Err(OutputFail::Unavailable))
    }
}

fn ran(stdout: &str) -> Ran {
    Ran {
        outcome: ExecOutcome {
            action_id: "act-1".into(),
            connection: "ssh:lab".into(),
            status: ActionStatus::Succeeded,
            exit_code: Some(0),
            reason: None,
            stdout: StreamEnds {
                head: stdout.as_bytes().to_vec(),
                ..StreamEnds::default()
            },
            stderr: StreamEnds::default(),
        },
        duration_ms: 5,
        decision: "R0，允许".into(),
        notes: Vec::new(),
    }
}

impl ConversationSink for Arc<Rig> {
    fn fresh_id(&self) -> String {
        "c1".into()
    }
    fn open(&self, id: &str, _device: Option<&str>) -> Result<String, Refusal> {
        Ok(id.to_owned())
    }
    fn release(&self) {}
    fn load(&self, _id: &str) -> Result<crate::sink::Loaded, crate::sink::LoadError> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        if !self.live_record.load(Ordering::SeqCst) {
            return Err(crate::sink::LoadError::NotFound);
        }
        // Audit notes live in the event log, not in `chat.jsonl`.
        let chat = self.chat.lock().unwrap();
        let kept = chat
            .iter()
            .filter(|(kind, _)| matches!(kind.as_str(), "out" | "in" | "tool" | "note"));
        let lines = kept
            .enumerate()
            .map(|(seq, (kind, body))| {
                serde_json::json!({
                    "v": 1, "seq": seq, "ts": "2026-11-22T10:00:00.000Z", "turn": 1,
                    "kind": kind, "endpoint": "main", "model": "m1", "body": body,
                })
                .to_string()
            })
            .collect();
        Ok(crate::sink::Loaded {
            lines,
            last_endpoint: None,
            skipped: Vec::new(),
        })
    }
    fn question_answered(&self, record: &crate::question::QuestionRecord) -> Result<(), Refusal> {
        if !self.question_audit_ok.load(Ordering::SeqCst) {
            return Err(Refusal::Audit);
        }
        self.question_log.lock().unwrap().push(record.clone());
        self.note(
            "audit",
            serde_json::json!({"event": "question.answered", "state": record.state.as_str()}),
        );
        Ok(())
    }
}

/// One turn: the rig, and what the turn has used of the web tools.
struct Port(Arc<Rig>, Arc<WebTurn>);

impl TurnPort for Port {
    fn redactor(&self) -> &dyn Redactor {
        &Mask
    }
    fn flush_queued(&self) -> Result<(), Refusal> {
        Ok(())
    }
    fn start_request(&self, body: &Value, _bytes: usize) -> Result<(), Refusal> {
        self.0.note("out", body.clone());
        Ok(())
    }
    fn record_response(&self, body: &Value, _usage: Option<&Value>) -> Option<u64> {
        self.0.note("in", body.clone());
        None
    }
    fn record_tool(&self, call_id: &str, content: &str, is_error: bool) {
        let body =
            serde_json::json!({"call_id": call_id, "content": content, "is_error": is_error});
        self.0.note("tool", body);
    }
    fn record_error(&self, _error: &LlmError) {}
    fn skill_catalog(&self) -> Arc<crate::skills::SkillCatalog> {
        self.0.skills.lock().unwrap().clone()
    }
    fn audit_skill_loaded(&self, loaded: &crate::ports::SkillLoaded) -> Result<(), Refusal> {
        if !self.0.skill_audit_ok.load(Ordering::SeqCst) {
            return Err(Refusal::Audit);
        }
        self.0.skill_log.lock().unwrap().push(loaded.clone());
        self.0
            .note("audit", serde_json::json!({"event": "skill.loaded"}));
        Ok(())
    }
    fn audit_todo_updated(&self, counts: &crate::ports::TodoCounts) -> Result<(), Refusal> {
        if !self.0.todo_audit_ok.load(Ordering::SeqCst) {
            return Err(Refusal::Audit);
        }
        self.0.todo_log.lock().unwrap().push(*counts);
        self.0
            .note("audit", serde_json::json!({"event": "todo.updated"}));
        Ok(())
    }
    fn web_decision(&self, decision: WebDecision) -> Result<(), Refusal> {
        self.0.decisions.lock().unwrap().push(decision);
        Ok(())
    }
    fn web_env(&self, cancel: Arc<AtomicBool>) -> Result<WebEnv, Refusal> {
        if !self.0.web.load(Ordering::SeqCst) {
            return Err(Refusal::Unavailable);
        }
        let inner = TextRedactor::new(Vec::new(), RedactorConfig::default(), CustomMap::new())
            .map_err(|_| Refusal::Redaction)?;
        let settings = WebSettings {
            provider_id: "brave".into(),
            provider_name: "Brave".into(),
            enabled_providers: vec!["brave".into()],
            allowed_domains: vec!["docs.example.test".into()],
            consent: *self.0.consent.lock().unwrap(),
            has_device: true,
        };
        Ok(WebEnv::new(
            settings,
            self.0.web_fake.clone(),
            Arc::new(WebRedactor::new(inner, None)),
            Arc::new(Mask),
            self.1.clone(),
            cancel,
        )
        .with_audit(self.0.journal.clone()))
    }
    fn tool_env(&self, cancel: Arc<AtomicBool>) -> Result<ToolEnv, Refusal> {
        *self.0.cancel.lock().unwrap() = Some(cancel.clone());
        Ok(ToolEnv {
            device: "thor-a".into(),
            reader: self.0.reader.clone(),
            redactor: Arc::new(Mask),
            cancel,
            actions: self.0.actions_on.load(Ordering::SeqCst).then(|| {
                let runner: Arc<dyn ActionRunner> = self.0.runner.clone();
                runner
            }),
            attachments: None,
            pdf_reader: self.0.pdf.lock().unwrap().clone(),
        })
    }
    fn vision(&self) -> bool {
        self.0.vision.load(Ordering::SeqCst)
    }
    fn record_pdf_images(&self, call_id: &str, images: &[serux_llm::ImageBlock]) {
        let pages = images
            .iter()
            .map(|i| (i.name.clone(), i.sha256.clone()))
            .collect();
        self.0
            .pdf_images
            .lock()
            .unwrap()
            .push((call_id.to_owned(), pages));
    }
    fn audit_images(&self, images: &[serux_llm::ImageBlock]) -> Result<(), Refusal> {
        if !self.0.image_audit_ok.load(Ordering::SeqCst) {
            return Err(Refusal::Audit);
        }
        self.0.image_audits.lock().unwrap().push(images.len());
        Ok(())
    }
}

impl Rig {
    fn note(&self, kind: &str, body: Value) {
        self.chat.lock().unwrap().push((kind.to_owned(), body));
    }
    fn kinds(&self) -> Vec<String> {
        let chat = self.chat.lock().unwrap();
        chat.iter().map(|(k, _)| k.clone()).collect()
    }
    fn tool_lines(&self) -> Vec<Value> {
        let chat = self.chat.lock().unwrap();
        let tools = chat.iter().filter(|(k, _)| k == "tool");
        tools.map(|(_, b)| b.clone()).collect()
    }
}

impl Outbound for Arc<Rig> {
    fn skill_catalog(&self) -> Arc<crate::skills::SkillCatalog> {
        self.skills.lock().unwrap().clone()
    }
    fn begin_turn(&self, _ctx: &TurnCtx) -> Result<Box<dyn TurnPort>, Refusal> {
        Ok(Box::new(Port(self.clone(), Arc::new(WebTurn::default()))))
    }
    fn resume_redactor(&self) -> Result<Box<dyn Redactor>, Refusal> {
        Ok(Box::new(Mask))
    }
    fn context(&self, _device: Option<&str>) -> Option<ContextInfo> {
        None
    }
    fn read_ref(&self, _d: Option<&str>, _r: &Reference) -> Result<String, RefError> {
        Err(RefError::Unavailable)
    }
}

impl Providers for Arc<Rig> {
    fn resolve(&self, _d: Option<&str>, wanted: Option<&str>) -> Result<Resolved, ResolveError> {
        let (id, model, protocol) = match wanted {
            Some("other") => ("other", "m2", Protocol::OpenAi),
            Some("sibling") => ("sibling", "m3", Protocol::Anthropic),
            _ => ("main", "m1", Protocol::Anthropic),
        };
        Ok(Resolved {
            endpoint: EndpointRef {
                id: id.into(),
                name: id.into(),
                model: model.into(),
                context_tokens: self.context_tokens.load(Ordering::SeqCst),
            },
            protocol,
            adapter: Adapter::Scripted(self.adapter.clone()),
            egress: Arc::new(AllowAll),
            keys: Arc::new(NoKeys),
            idle_timeout: Duration::from_secs(5),
            tools: self.tools.load(Ordering::SeqCst),
            web_tools: self.web_tools.load(Ordering::SeqCst),
            vision: self.vision.load(Ordering::SeqCst),
            max_output_tokens: None,
        })
    }
}

#[derive(Clone, Default)]
struct Collect(Arc<Mutex<Vec<AiEvent>>>);
impl EventSink for Collect {
    fn send(&self, event: &AiEvent) -> bool {
        self.0.lock().unwrap().push(event.clone());
        true
    }
}

struct Env {
    rt: tokio::runtime::Runtime,
    rig: Arc<Rig>,
    conv: Conversation,
    events: Collect,
}

fn env_with(replies: Vec<Reply>, context_tokens: u64) -> Env {
    env_scoped(
        replies,
        context_tokens,
        crate::conversation::ToolScope::Full,
    )
}

fn env_scoped(
    replies: Vec<Reply>,
    context_tokens: u64,
    scope: crate::conversation::ToolScope,
) -> Env {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let rig = Arc::new(Rig {
        journal: Arc::new(Journal::default()),
        decisions: Mutex::new(Vec::new()),
        web: AtomicBool::new(false),
        consent: Mutex::new(Consent::Granted),
        web_fake: Arc::new(WebFake::default()),
        adapter: ScriptedAdapter::sequence(replies),
        reader: Arc::new(Reader::default()),
        chat: Mutex::new(Vec::new()),
        cancel: Mutex::new(None),
        tools: AtomicBool::new(true),
        web_tools: AtomicBool::new(false),
        context_tokens: AtomicU64::new(context_tokens),
        actions_on: AtomicBool::new(true),
        runner: Arc::new(FakeRunner::default()),
        skills: Mutex::new(Arc::new(crate::skills::SkillCatalog::default())),
        skill_log: Mutex::new(Vec::new()),
        skill_audit_ok: AtomicBool::new(true),
        todo_audit_ok: AtomicBool::new(true),
        todo_log: Mutex::new(Vec::new()),
        question_log: Mutex::new(Vec::new()),
        question_audit_ok: AtomicBool::new(true),
        live_record: AtomicBool::new(false),
        loads: AtomicUsize::new(0),
        vision: AtomicBool::new(false),
        pdf: Mutex::new(None),
        image_audits: Mutex::new(Vec::new()),
        image_audit_ok: AtomicBool::new(true),
        pdf_images: Mutex::new(Vec::new()),
    });
    let conv = Conversation::with_scope(
        rt.handle().clone(),
        Arc::new(rig.clone()),
        Arc::new(rig.clone()),
        Arc::new(rig.clone()),
        scope,
    );
    let events = Collect::default();
    conv.attach(Box::new(events.clone()));
    Env {
        rt,
        rig,
        conv,
        events,
    }
}

fn env(replies: Vec<Reply>) -> Env {
    env_with(replies, 200_000)
}

impl Env {
    fn until(&self, done: impl Fn() -> bool) -> bool {
        self.rt.block_on(async {
            for _ in 0..3000 {
                if done() {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            false
        })
    }
    fn until_event(&self, f: impl Fn(&EventBody) -> bool) -> bool {
        self.until(|| self.events.0.lock().unwrap().iter().any(|e| f(&e.body)))
    }
    fn send(&self, text: &str) {
        let device = Some("thor-a".to_owned());
        self.conv.send(text.into(), vec![], device, false).unwrap();
    }
    fn requests(&self) -> Vec<serux_llm::TurnRequest> {
        self.rig.adapter.requests()
    }
    fn tool_items(&self) -> Vec<Item> {
        let items = self.conv.snapshot().items;
        let calls = items.into_iter();
        calls
            .filter(|i| matches!(i, Item::ToolCall { .. }))
            .collect()
    }
}

fn completed(b: &EventBody) -> bool {
    matches!(b, EventBody::TurnCompleted { .. })
}

fn stop(reason: StopReason, input_tokens: u64) -> Result<StreamEvent, LlmError> {
    Ok(StreamEvent::Stop {
        reason,
        usage: Some(Usage {
            input_tokens,
            output_tokens: 1,
            cache_read_tokens: 0,
        }),
        refusal: None,
    })
}

fn answer(text: &str) -> Reply {
    Reply::Events(vec![
        Ok(StreamEvent::TextDelta(text.into())),
        stop(StopReason::EndTurn, 10),
    ])
}

/// An answer that asks for tools: `(call id, tool name, JSON arguments)`.
fn calls_with_usage(list: &[(&str, &str, &str)], input_tokens: u64) -> Reply {
    let mut events = Vec::new();
    for (id, name, json) in list {
        events.push(Ok(StreamEvent::ToolCallStart {
            id: (*id).into(),
            name: (*name).into(),
        }));
        events.push(Ok(StreamEvent::ToolCallInputDelta {
            id: (*id).into(),
            json_fragment: (*json).into(),
        }));
    }
    events.push(stop(StopReason::ToolUse, input_tokens));
    Reply::Events(events)
}

fn calls(list: &[(&str, &str, &str)]) -> Reply {
    calls_with_usage(list, 10)
}

const READ: &str = r#"{"connection":"ssh:lab","view":"lines"}"#;

/// The tool results of request `index`, in the order they were sent, with the
/// number of messages that carried them.
fn results_of(req: &serux_llm::TurnRequest, index: usize) -> Vec<(String, String, bool)> {
    let message = &req.history[index];
    message
        .blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::ToolResult {
                id,
                content,
                is_error,
            } => Some((id.clone(), content.as_str().to_owned(), *is_error)),
            _ => None,
        })
        .collect()
}

fn last_results(req: &serux_llm::TurnRequest) -> Vec<(String, String, bool)> {
    results_of(req, req.history.len() - 1)
}

#[test]
fn tool_loop_calls_of_one_answer_run_together_and_come_back_in_one_message() {
    let three = [
        ("a", "list_connections", "{}"),
        ("b", "read_terminal", READ),
        ("c", "read_terminal", READ),
    ];
    let e = env(vec![calls(&three), answer("done")]);
    e.rig.reader.delay_ms.store(150, Ordering::SeqCst);
    e.send("look");
    assert!(e.until_event(completed));

    assert_eq!(e.rig.reader.calls.load(Ordering::SeqCst), 3);
    assert!(
        e.rig.reader.max_inflight.load(Ordering::SeqCst) >= 2,
        "read-only tools of one answer run side by side"
    );
    let second = &e.requests()[1];
    let results = last_results(second);
    let ids: Vec<&str> = results.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(
        ids,
        ["a", "b", "c"],
        "one message, in the order of the calls"
    );
    assert!(results.iter().all(|r| !r.2));
    assert!(results[1].1.contains("<device_output"));
}

#[test]
fn tool_loop_a_card_goes_from_generating_through_running_to_done_with_its_result() {
    let e = env(vec![calls(&[("a", "read_terminal", READ)]), answer("ok")]);
    e.send("look");
    assert!(e.until_event(completed));
    let states: Vec<ToolState> = e
        .events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter_map(|ev| match &ev.body {
            EventBody::ItemStarted {
                item: Item::ToolCall { state, .. },
            }
            | EventBody::ItemCompleted {
                item: Item::ToolCall { state, .. },
            } => Some(*state),
            _ => None,
        })
        .collect();
    assert_eq!(
        states,
        [ToolState::Generating, ToolState::Running, ToolState::Done]
    );
    let Item::ToolCall {
        summary, result, ..
    } = &e.tool_items()[0]
    else {
        panic!("a tool item");
    };
    assert!(summary.contains('1'), "one line: {summary}");
    assert!(result.contains("<device_output"));
    assert!(!result.contains("sk-secret"));
}

#[test]
fn tool_loop_the_step_limit_pauses_and_continue_goes_on() {
    // Two batches of half the limit reach it exactly on the second request.
    let half = MAX_AGENT_STEPS / 2;
    let one_batch: Vec<(String, &str, &str)> = (0..half)
        .map(|i| (format!("t{i}"), "list_connections", "{}"))
        .collect();
    let batch = |tag: &str| {
        let owned: Vec<(String, &str, &str)> = one_batch
            .iter()
            .map(|(id, n, j)| (format!("{tag}{id}"), *n, *j))
            .collect();
        let refs: Vec<(&str, &str, &str)> =
            owned.iter().map(|(i, n, j)| (i.as_str(), *n, *j)).collect();
        calls(&refs)
    };
    let e = env(vec![batch("x"), batch("y"), answer("conclusion")]);
    e.send("look");
    assert!(e.until(|| e.conv.snapshot().phase == Phase::PausedAtStepLimit));
    assert_eq!(e.requests().len(), 2, "no third request while paused");
    let notices = e.conv.snapshot().items.into_iter().filter(|i| {
        matches!(
            i,
            Item::Notice {
                notice: NoticeKind::StepLimit,
                ..
            }
        )
    });
    assert_eq!(notices.count(), 1);

    e.conv.continue_steps().unwrap();
    assert!(e.until_event(completed));
    assert_eq!(e.requests().len(), 3);
    assert_eq!(last_results(&e.requests()[2]).len(), half as usize);
}

#[test]
fn tool_loop_a_retry_does_not_run_finished_calls_again() {
    let e = env(vec![
        calls(&[("a", "list_connections", "{}")]),
        Reply::StartError(LlmError::Network),
        answer("done"),
    ]);
    e.send("look");
    assert!(e.until_event(|b| matches!(b, EventBody::TurnFailed { .. })));
    assert_eq!(e.rig.reader.calls.load(Ordering::SeqCst), 1);

    e.conv.retry().unwrap();
    assert!(e.until_event(completed));
    assert_eq!(e.rig.reader.calls.load(Ordering::SeqCst), 1, "not replayed");
    let third = &e.requests()[2];
    assert_eq!(last_results(third).len(), 1, "the one result, once");
    assert_eq!(e.rig.tool_lines().len(), 1);
}

#[test]
fn tool_loop_a_spent_budget_returns_the_fixed_result_and_does_not_read() {
    // 4096 tokens: 4915 bytes per turn, 2048 for one result. The third call
    // would have 819 bytes left, under the 1024 floor.
    let three = [
        ("a", "read_terminal", READ),
        ("b", "read_terminal", READ),
        ("c", "read_terminal", READ),
    ];
    let e = env_with(vec![calls(&three), answer("conclusion")], 4096);
    e.rig.reader.line_count.store(300, Ordering::SeqCst);
    e.send("look");
    assert!(e.until_event(completed));

    assert_eq!(e.rig.reader.calls.load(Ordering::SeqCst), 2);
    let results = last_results(&e.requests()[1]);
    assert!(!results[0].2 && results[0].1.len() <= 2048);
    assert_eq!(results[2].1, BUDGET_EXHAUSTED);
    assert!(results[2].2, "an error result");
}

#[test]
fn tool_loop_a_context_at_eighty_percent_runs_no_tool() {
    // The answer reports 900 of 1000 tokens used.
    let reply = calls_with_usage(&[("a", "read_terminal", READ)], 900);
    let e = env_with(vec![reply, answer("conclusion")], 1000);
    e.send("look");
    assert!(e.until_event(completed));
    assert_eq!(e.rig.reader.calls.load(Ordering::SeqCst), 0);
    assert_eq!(last_results(&e.requests()[1])[0].1, BUDGET_EXHAUSTED);
}

#[test]
fn tool_loop_an_unknown_tool_and_bad_arguments_get_an_error_result_and_nothing_runs() {
    let reply = calls(&[
        ("a", "host_probe", "{}"),
        (
            "b",
            "read_terminal",
            r#"{"connection":"ssh:lab","view":"bogus"}"#,
        ),
        ("c", "list_connections", "{}"),
        ("d", "list_connections", "{not json"),
    ]);
    let e = env(vec![reply, answer("done")]);
    e.send("look");
    assert!(e.until_event(completed));

    let results = last_results(&e.requests()[1]);
    let flags: Vec<bool> = results.iter().map(|r| r.2).collect();
    assert_eq!(flags, [true, true, false, true]);
    assert!(!results[1].1.contains("bogus"), "values are not echoed");
    assert_eq!(
        e.rig.reader.calls.load(Ordering::SeqCst),
        1,
        "only `c` read"
    );
}

#[test]
fn tool_loop_stop_sets_the_flag_at_once_and_marks_the_open_call() {
    let search = r#"{"connection":"ssh:lab","pattern":"panic"}"#;
    let e = env(vec![
        calls(&[("a", "search_terminal", search)]),
        answer("ok"),
    ]);
    e.send("look");
    assert!(e.until(|| e.rig.reader.searching.load(Ordering::SeqCst)));

    let began = Instant::now();
    e.conv.stop();
    assert!(
        began.elapsed() < Duration::from_millis(200),
        "stop waits for nothing"
    );
    assert_eq!(e.conv.snapshot().phase, Phase::Idle);
    let flag = e.rig.cancel.lock().unwrap().clone().unwrap();
    assert!(
        flag.load(Ordering::SeqCst),
        "the running tool is told to stop"
    );
    assert!(
        e.until(|| e.rig.reader.search_done.load(Ordering::SeqCst)),
        "and it ends well before its own 3 s limit"
    );
    assert!(began.elapsed() < Duration::from_secs(2));

    let Item::ToolCall { state, result, .. } = &e.tool_items()[0] else {
        panic!("a tool item");
    };
    assert_eq!(*state, ToolState::Failed);
    assert_eq!(result, STOPPED_TOOL_TEXT);
    assert!(
        e.rig.tool_lines().is_empty(),
        "a stopped call is not recorded"
    );

    e.send("again");
    assert!(e.until_event(completed));
    let history_end = &e.requests()[1];
    let stopped = results_of(history_end, history_end.history.len() - 2);
    assert_eq!(stopped[0].1, STOPPED_TOOL_TEXT);
    assert!(stopped[0].2);
}

#[test]
fn tool_loop_an_analysis_only_endpoint_gets_no_tools_and_others_get_the_three() {
    let e = env(vec![answer("one"), answer("two")]);
    e.rig.tools.store(false, Ordering::SeqCst);
    e.send("hi");
    assert!(e.until_event(completed));
    assert!(e.requests()[0].tools.is_empty());

    e.rig.tools.store(true, Ordering::SeqCst);
    e.send("again");
    assert!(e.until(|| e.requests().len() == 2));
    let names: Vec<&str> = e.requests()[1].tools.iter().map(|t| t.name).collect();
    assert_eq!(names, builtin_tools());
}

/// The tools every request carries, as `tool_defs()` lists them.
fn builtin_tools() -> Vec<&'static str> {
    crate::tools::tool_defs().iter().map(|d| d.name).collect()
}

#[test]
fn web_tools_appear_only_with_a_search_service_enabled() {
    let e = env(vec![answer("one"), answer("two")]);
    e.rig.tools.store(true, Ordering::SeqCst);
    e.rig.web_tools.store(false, Ordering::SeqCst);
    e.send("hi");
    assert!(e.until_event(completed));
    let without: Vec<&str> = e.requests()[0].tools.iter().map(|t| t.name).collect();
    assert_eq!(without, builtin_tools());

    e.rig.web_tools.store(true, Ordering::SeqCst);
    e.conv.new_chat();
    e.send("again");
    assert!(e.until(|| e.requests().len() == 2));
    let with: Vec<&str> = e.requests()[1].tools.iter().map(|t| t.name).collect();
    let mut expected = builtin_tools();
    expected.extend(["web_search", "web_fetch"]);
    assert_eq!(with, expected);
    let system = |i: usize| e.requests()[i].system.as_ref().unwrap().as_str().to_owned();

    e.rig.tools.store(true, Ordering::SeqCst);
    e.rig.web_tools.store(false, Ordering::SeqCst);
    e.send("hi");
    assert!(e.until_event(completed));
    assert_eq!(system(0), crate::prompt::SYSTEM_PROMPT_NO_WEB);

    e.rig.web_tools.store(true, Ordering::SeqCst);
    e.conv.new_chat();
    e.send("again");
    assert!(e.until(|| e.requests().len() == 2));
    assert_eq!(system(1), crate::prompt::SYSTEM_PROMPT_WEB);
}

#[test]
fn web_tools_an_analysis_only_endpoint_gets_no_web_rules() {
    let e = env(vec![answer("one")]);
    e.rig.tools.store(false, Ordering::SeqCst);
    e.rig.web_tools.store(true, Ordering::SeqCst);

    e.send("hi");

    assert!(e.until_event(completed));
    let system = e.requests()[0].system.as_ref().unwrap().as_str().to_owned();
    assert_eq!(system, crate::prompt::SYSTEM_PROMPT);
}

#[test]
fn web_tools_an_analysis_only_endpoint_gets_no_web_tools_either() {
    let e = env(vec![answer("one")]);
    e.rig.tools.store(false, Ordering::SeqCst);
    e.rig.web_tools.store(true, Ordering::SeqCst);

    e.send("hi");

    assert!(e.until_event(completed));
    assert!(e.requests()[0].tools.is_empty());
}

#[test]
fn web_tools_no_request_carries_a_tool_a_provider_would_run() {
    let e = env(vec![answer("one")]);
    e.rig.tools.store(true, Ordering::SeqCst);
    e.rig.web_tools.store(true, Ordering::SeqCst);

    e.send("hi");

    assert!(e.until_event(completed));
    for tool in &e.requests()[0].tools {
        let schema = tool.input_schema.to_string();
        for banned in ["web_search_", "web_fetch_", "deepseek_", "\"type\":\"web"] {
            assert!(
                !tool.name.contains(banned) && !schema.contains(banned),
                "{}",
                tool.name
            );
        }
    }
}

#[test]
fn tool_loop_results_are_redacted_and_written_between_the_answers() {
    let e = env(vec![calls(&[("a", "read_terminal", READ)]), answer("done")]);
    e.send("look");
    assert!(e.until_event(completed));

    assert_eq!(e.rig.kinds(), ["out", "in", "tool", "out", "in"]);
    let line = &e.rig.tool_lines()[0];
    assert_eq!(line["call_id"], "a");
    assert_eq!(line["is_error"], false);
    let content = line["content"].as_str().unwrap();
    assert!(content.contains("<REDACTED:credential>"));
    assert!(!content.contains("sk-secret"));
    let sent = &last_results(&e.requests()[1])[0].1;
    assert_eq!(sent, content, "the record is what the model got");
}

#[test]
fn tool_loop_without_a_device_a_tool_call_gets_a_fixed_error() {
    let e = env(vec![
        calls(&[("a", "list_connections", "{}")]),
        answer("done"),
    ]);
    e.conv.send("hi".into(), vec![], None, false).unwrap();
    assert!(e.until_event(completed));
    assert_eq!(e.rig.reader.calls.load(Ordering::SeqCst), 0);
    let results = last_results(&e.requests()[1]);
    assert!(results[0].2);
}

#[test]
fn file_ref_an_attachment_tool_needs_no_device_and_an_unknown_file_gets_the_fixed_sentence() {
    let e = env(vec![
        calls(&[("a", "read_attachment", r#"{"id":"nope"}"#)]),
        answer("done"),
    ]);
    e.conv.send("hi".into(), vec![], None, false).unwrap();
    assert!(e.until_event(completed));
    // It reached the tool: the answer is the attachment sentence, not "no device".
    let results = last_results(&e.requests()[1]);
    assert!(results[0].2, "an error result");
    assert_eq!(results[0].1, crate::tools::ATTACH_GONE);
}

#[test]
fn tool_loop_the_total_counts_what_earlier_answers_of_the_turn_read() {
    // 4096 tokens: 4915 bytes per turn. Two full results use 4096 of it.
    let two = [("a", "read_terminal", READ), ("b", "read_terminal", READ)];
    let later = [("c", "read_terminal", READ)];
    let e = env_with(vec![calls(&two), calls(&later), answer("conclusion")], 4096);
    e.rig.reader.line_count.store(300, Ordering::SeqCst);
    e.send("look");
    assert!(e.until_event(completed));

    assert_eq!(
        e.rig.reader.calls.load(Ordering::SeqCst),
        2,
        "the third read did not run"
    );
    assert_eq!(last_results(&e.requests()[2])[0].1, BUDGET_EXHAUSTED);

    // A new user turn has a new budget.
    let again = env_with(
        vec![calls(&two), answer("a"), calls(&later), answer("b")],
        4096,
    );
    again.rig.reader.line_count.store(300, Ordering::SeqCst);
    again.send("one");
    assert!(again.until_event(completed));
    again.send("two");
    assert!(again.until(|| again.requests().len() == 4));
    assert_eq!(again.rig.reader.calls.load(Ordering::SeqCst), 3);
}

// --- web tools in the loop (DESIGN.md 4.9.14, T89c). Names start with `web_loop_`. ---

const SEARCH: &str = r#"{"query":"kernel oops arm64"}"#;

fn web_env_on(e: &Env) {
    e.rig.web.store(true, Ordering::SeqCst);
    e.rig.web_tools.store(true, Ordering::SeqCst);
}

#[test]
fn web_loop_a_search_runs_and_its_wrapped_result_goes_back_to_the_model() {
    let e = env(vec![calls(&[("a", "web_search", SEARCH)]), answer("done")]);
    web_env_on(&e);

    e.send("why");

    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert_eq!(results.len(), 1);
    assert!(!results[0].2, "{}", results[0].1);
    assert!(results[0]
        .1
        .starts_with("<web_page source=\"search\" provider=\"brave\""));
    assert!(results[0].1.contains("https://docs.example.test/kernel"));
    assert_eq!(
        *e.rig.web_fake.queries.lock().unwrap(),
        ["kernel oops arm64"]
    );
}

#[test]
fn web_loop_a_search_needs_no_device() {
    let e = env(vec![calls(&[("a", "web_search", SEARCH)]), answer("done")]);
    web_env_on(&e);

    e.conv.send("why".into(), vec![], None, false).unwrap();

    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert!(
        !results[0].2 && results[0].1.contains("<web_page"),
        "{}",
        results[0].1
    );
}

#[test]
fn web_loop_a_web_call_with_no_web_environment_is_refused_as_disabled() {
    let e = env(vec![calls(&[("a", "web_search", SEARCH)]), answer("done")]);
    e.rig.web.store(false, Ordering::SeqCst);

    e.send("why");

    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert!(results[0].2);
    assert_eq!(results[0].1, crate::web::text::DISABLED);
    assert!(e.rig.web_fake.queries.lock().unwrap().is_empty());
}

#[test]
fn web_loop_the_seventh_search_of_a_turn_is_over_quota() {
    let seven: Vec<(String, &str, &str)> = (0..7)
        .map(|i| (format!("s{i}"), "web_search", SEARCH))
        .collect();
    let list: Vec<(&str, &str, &str)> =
        seven.iter().map(|(a, b, c)| (a.as_str(), *b, *c)).collect();
    let e = env(vec![calls(&list), answer("done")]);
    web_env_on(&e);

    e.send("why");

    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert_eq!(results.iter().filter(|r| !r.2).count(), 6);
    assert_eq!(results[6].1, crate::web::text::QUOTA);
    assert_eq!(e.rig.web_fake.queries.lock().unwrap().len(), 6);
}

#[test]
fn web_loop_web_results_count_against_the_turns_byte_budget() {
    // 1000 tokens of context: 1200 bytes for the whole turn's tool results.
    let e = env_with(
        vec![
            calls(&[("a", "web_search", SEARCH), ("b", "web_search", SEARCH)]),
            answer("done"),
        ],
        1000,
    );
    web_env_on(&e);

    e.send("why");

    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert!(!results[0].2);
    assert_eq!(results[1].1, BUDGET_EXHAUSTED);
}

#[test]
fn web_loop_a_page_is_redacted_again_before_it_enters_the_history() {
    let e = env(vec![
        calls(&[("a", "web_fetch", r#"{"url":"https://docs.example.test/x"}"#)]),
        answer("done"),
    ]);
    web_env_on(&e);
    *e.rig.web_fake.page_text.lock().unwrap() = "the key is sk-secret here".to_owned();

    e.send("why");

    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert!(
        results[0].1.contains("<REDACTED:credential>"),
        "{}",
        results[0].1
    );
    assert!(!results[0].1.contains("sk-secret"));
    let lines = e.rig.tool_lines();
    assert!(!lines[0]["content"].as_str().unwrap().contains("sk-secret"));
}

// --- asking the person (DESIGN.md 4.9.14, T89d). Names start with `web_ask_`. ---

const OTHER_SITE: &str = r#"{"url":"https://elsewhere.example.test/x"}"#;

/// The call that is waiting for an answer, once the window has been told.
fn asking(e: &Env) -> Option<(String, WebAsk)> {
    let events = e.events.0.lock().unwrap();
    let last = events.iter().rev().find_map(|ev| match &ev.body {
        EventBody::ItemCompleted {
            item:
                Item::ToolCall {
                    call_id,
                    state,
                    ask,
                    ..
                },
        } if *state == ToolState::Asking => Some((call_id.clone(), ask.clone()?)),
        _ => None,
    });
    last
}

fn wait_asking(e: &Env) -> (String, WebAsk) {
    assert!(e.until(|| asking(e).is_some()), "no question was asked");
    asking(e).unwrap()
}

#[test]
fn web_ask_a_site_that_is_not_allowed_asks_and_reads_after_allow_once() {
    let e = env(vec![
        calls(&[("a", "web_fetch", OTHER_SITE)]),
        answer("done"),
    ]);
    web_env_on(&e);

    e.send("why");
    let (call_id, ask) = wait_asking(&e);

    assert_eq!(call_id, "a");
    assert_eq!(ask.kind, WebAskKind::Domain);
    assert_eq!(ask.subject, "elsewhere.example.test");
    assert!(
        e.rig.web_fake.urls.lock().unwrap().is_empty(),
        "nothing is read while asking"
    );
    e.conv.answer_web("a", WebAnswer::AllowOnce).unwrap();
    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert!(!results[0].2, "{}", results[0].1);
    assert_eq!(e.rig.web_fake.urls.lock().unwrap().len(), 1);
    assert!(
        e.rig.decisions.lock().unwrap().is_empty(),
        "once is not remembered"
    );
}

#[test]
fn web_ask_allow_domain_is_handed_to_the_app_and_not_asked_again_this_turn() {
    let e = env(vec![
        calls(&[
            ("a", "web_fetch", OTHER_SITE),
            ("b", "web_fetch", OTHER_SITE),
        ]),
        answer("done"),
    ]);
    web_env_on(&e);

    e.send("why");
    wait_asking(&e);
    e.conv.answer_web("a", WebAnswer::AllowDomain).unwrap();

    assert!(
        e.until_event(completed),
        "the second call needs no second question"
    );
    assert_eq!(
        *e.rig.decisions.lock().unwrap(),
        [WebDecision::DomainAdded {
            domain: "elsewhere.example.test".into()
        }]
    );
    assert_eq!(e.rig.web_fake.urls.lock().unwrap().len(), 2);
}

#[test]
fn web_ask_a_refusal_ends_the_question_for_the_domain_for_the_whole_turn() {
    let e = env(vec![
        calls(&[
            ("a", "web_fetch", OTHER_SITE),
            ("b", "web_fetch", OTHER_SITE),
        ]),
        answer("done"),
    ]);
    web_env_on(&e);

    e.send("why");
    wait_asking(&e);
    e.conv.answer_web("a", WebAnswer::Deny).unwrap();

    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert_eq!(results[0].1, crate::web::text::USER_DENIED);
    assert_eq!(results[1].1, crate::web::text::USER_DENIED);
    assert!(results.iter().all(|r| r.2));
    assert!(e.rig.web_fake.urls.lock().unwrap().is_empty());
}

#[test]
fn web_ask_the_first_search_asks_once_and_records_the_consent() {
    let e = env(vec![
        calls(&[("a", "web_search", SEARCH), ("b", "web_search", SEARCH)]),
        answer("done"),
    ]);
    web_env_on(&e);
    *e.rig.consent.lock().unwrap() = Consent::NotAsked;

    e.send("why");
    let (_, ask) = wait_asking(&e);
    assert_eq!(ask.kind, WebAskKind::FirstUse);
    assert_eq!(ask.subject, "Brave");
    e.conv.answer_web("a", WebAnswer::Allow).unwrap();

    assert!(e.until_event(completed));
    assert_eq!(e.rig.web_fake.queries.lock().unwrap().len(), 2);
    assert_eq!(
        *e.rig.decisions.lock().unwrap(),
        [WebDecision::ConsentGranted {
            provider_id: "brave".into()
        }]
    );
}

#[test]
fn web_ask_an_answer_that_does_not_fit_the_question_changes_nothing() {
    let e = env(vec![
        calls(&[("a", "web_fetch", OTHER_SITE)]),
        answer("done"),
    ]);
    web_env_on(&e);

    e.send("why");
    wait_asking(&e);

    assert!(
        e.conv.answer_web("a", WebAnswer::Allow).is_err(),
        "Allow is for the first use"
    );
    assert!(
        e.conv.answer_web("zzz", WebAnswer::Deny).is_err(),
        "no such question"
    );
    assert!(asking(&e).is_some());
    e.conv.answer_web("a", WebAnswer::Deny).unwrap();
    assert!(e.until_event(completed));
}

#[test]
fn web_ask_stop_while_asking_ends_the_turn_and_nothing_is_read() {
    let e = env(vec![
        calls(&[("a", "web_fetch", OTHER_SITE)]),
        answer("done"),
    ]);
    web_env_on(&e);

    e.send("why");
    wait_asking(&e);
    e.conv.stop();

    assert!(e.until_event(|b| matches!(b, EventBody::TurnStopped { .. })));
    assert!(
        e.conv.answer_web("a", WebAnswer::AllowOnce).is_err(),
        "the question is gone"
    );
    assert!(e.rig.web_fake.urls.lock().unwrap().is_empty());
    let Item::ToolCall { state, result, .. } = &e.tool_items()[0] else {
        panic!("a tool item");
    };
    assert_ne!(*state, ToolState::Asking);
    assert_eq!(result, STOPPED_TOOL_TEXT);
}

#[test]
fn web_tools_the_list_stays_the_same_for_the_whole_conversation() {
    let e = env(vec![answer("one"), answer("two"), answer("three")]);
    e.rig.tools.store(true, Ordering::SeqCst);
    let names =
        |i: usize| -> Vec<&'static str> { e.requests()[i].tools.iter().map(|t| t.name).collect() };

    // Switched on in the middle of a chat that began without it: no change.
    e.rig.web_tools.store(false, Ordering::SeqCst);
    e.send("one");
    assert!(e.until_event(completed));
    e.rig.web_tools.store(true, Ordering::SeqCst);
    e.send("two");
    assert!(e.until(|| e.requests().len() == 2));
    assert_eq!(names(1), names(0), "the cached prefix is the same");
    assert!(!names(1).contains(&"web_search"));

    // A new chat picks the change up, and keeps it when it is switched off again.
    assert!(e.until(|| e.conv.snapshot().phase == Phase::Idle));
    e.conv.new_chat();
    e.send("three");
    assert!(e.until(|| e.requests().len() == 3));
    assert!(names(2).contains(&"web_search"));
}

// --- consent events and failure behaviour (T91). Names start with `web_audit_`. ---

fn consents(e: &Env) -> Vec<Value> {
    let all = e.rig.journal.events.lock().unwrap();
    all.iter()
        .filter(|(k, _)| *k == WebEventKind::Consent)
        .map(|(_, p)| p.clone())
        .collect()
}

#[test]
fn web_audit_the_answer_to_first_use_is_written_before_the_search_goes() {
    let e = env(vec![calls(&[("a", "web_search", SEARCH)]), answer("done")]);
    web_env_on(&e);
    *e.rig.consent.lock().unwrap() = Consent::NotAsked;

    e.send("why");
    wait_asking(&e);
    e.conv.answer_web("a", WebAnswer::Allow).unwrap();

    assert!(e.until_event(completed));
    let events = consents(&e);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["provider"], "brave");
    assert_eq!(events[0]["result"], "granted");
    // The consent comes before the search in the log.
    let all = e.rig.journal.events.lock().unwrap();
    assert_eq!(all[0].0, WebEventKind::Consent);
    assert_eq!(all[1].0, WebEventKind::Search);
}

#[test]
fn web_audit_a_refusal_is_written_too() {
    let e = env(vec![calls(&[("a", "web_search", SEARCH)]), answer("done")]);
    web_env_on(&e);
    *e.rig.consent.lock().unwrap() = Consent::NotAsked;

    e.send("why");
    wait_asking(&e);
    e.conv.answer_web("a", WebAnswer::Deny).unwrap();

    assert!(e.until_event(completed));
    assert_eq!(consents(&e)[0]["result"], "denied");
    assert!(e.rig.web_fake.queries.lock().unwrap().is_empty());
}

#[test]
fn web_audit_when_the_consent_cannot_be_written_the_search_does_not_go() {
    let e = env(vec![calls(&[("a", "web_search", SEARCH)]), answer("done")]);
    web_env_on(&e);
    *e.rig.consent.lock().unwrap() = Consent::NotAsked;

    e.send("why");
    wait_asking(&e);
    e.rig.journal.fail.store(true, Ordering::SeqCst);
    e.conv.answer_web("a", WebAnswer::Allow).unwrap();

    assert!(e.until_event(completed));
    let results = last_results(&e.requests()[1]);
    assert!(results[0].2);
    assert_eq!(results[0].1, crate::web::text::AUDIT_FAILED);
    assert!(e.rig.web_fake.queries.lock().unwrap().is_empty());
    assert!(
        e.rig.decisions.lock().unwrap().is_empty(),
        "nothing is remembered either"
    );
}

#[test]
fn web_audit_stop_drops_the_request_that_is_on_its_way() {
    let e = env(vec![calls(&[("a", "web_search", SEARCH)]), answer("done")]);
    web_env_on(&e);
    e.rig.web_fake.hang.store(true, Ordering::SeqCst);

    e.send("why");
    assert!(
        e.until(|| e.rig.web_fake.started.load(Ordering::SeqCst)),
        "the request began"
    );
    e.conv.stop();

    assert!(e.until_event(|b| matches!(b, EventBody::TurnStopped { .. })));
    assert!(
        e.until(|| e.rig.web_fake.dropped.load(Ordering::SeqCst) == 1),
        "the request is dropped, not left running"
    );
    let Item::ToolCall { result, .. } = &e.tool_items()[0] else {
        panic!("a tool item");
    };
    assert_eq!(result, STOPPED_TOOL_TEXT);
}

#[path = "tool_loop_exec_tests.rs"]
mod exec;

#[path = "tool_loop_console_tests.rs"]
mod console;

#[path = "tool_loop_user_action_tests.rs"]
mod user_action;

#[path = "tool_loop_mode_tests.rs"]
mod mode;

#[path = "tool_loop_scope_tests.rs"]
mod scope;

#[path = "queue_tests.rs"]
mod queue;

#[path = "tool_loop_skill_tests.rs"]
mod skill;

#[path = "tool_loop_ask_tests.rs"]
mod ask;

#[path = "tool_loop_todo_tests.rs"]
mod todo;

#[path = "tool_loop_pdf_tests.rs"]
mod pdf;

#[test]
fn a_call_without_a_device_is_refused_with_a_code_and_the_reason() {
    let text = crate::tool_loop::NO_DEVICE_TEXT;
    assert!(text.starts_with("错误：no_device。"), "{text}");
    assert!(
        text.contains("标签页"),
        "it says which tab is meant: {text}"
    );
    // Maintainer 2026-11-29: from a local terminal the question may be about this computer.
    assert!(text.contains("本机终端"), "{text}");
    assert!(text.contains("发送到对话"), "{text}");
}
