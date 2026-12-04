//! The conversation against a scripted model and fake ports. No network, no clock
//! the test does not control, no real credentials.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use serux_llm::{
    Adapter, Egress, KeyProvider, LlmError, RedactError, Redactor, Reply, ScriptedAdapter,
    SecretKey, StopReason, StreamEvent, Usage,
};
use tokio::runtime::Handle;

use crate::conversation::{Conversation, OpError};
use crate::events::{AiEvent, ErrorKind, EventBody, Reference};
use crate::ports::{
    EventSink, Outbound, Protocol, Providers, RefError, Refusal, ResolveError, Resolved, TurnCtx,
    TurnPort,
};
use crate::prompt::{ConnectionInfo, ContextInfo};
use crate::sink::{ConversationSink, LoadError, Loaded, ResumeNote};
use crate::state::{EndpointRef, Phase};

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

#[derive(Default)]
struct Flags {
    redact_fails: AtomicBool,
    audit_fails: AtomicBool,
    open_fails: AtomicBool,
    id_clash: AtomicBool,
    no_endpoint: AtomicBool,
    port_panics: AtomicBool,
    attach_audit_fails: AtomicBool,
    image_audit_fails: AtomicBool,
    vision: AtomicBool,
}

struct Rig {
    /// Stored conversations by id, as `chat.jsonl` lines.
    convs: Mutex<std::collections::HashMap<String, Vec<String>>>,
    /// Lines a rollback folded away, for every stored conversation.
    skipped: Mutex<Vec<(u64, u64)>>,
    last_endpoint: Mutex<Option<String>>,
    /// What the app would write to `chat.jsonl`, line by line.
    chat: Mutex<Vec<String>>,
    ids: std::sync::atomic::AtomicU32,
    log: Mutex<Vec<String>>,
    flags: Flags,
    adapter: ScriptedAdapter,
    /// `TurnCtx::quotes` of each turn begun, in order.
    quotes: Mutex<Vec<bool>>,
}

impl Rig {
    fn quotes_seen(&self) -> Vec<bool> {
        self.quotes.lock().unwrap().clone()
    }
    fn note(&self, what: &str) {
        self.log.lock().unwrap().push(what.to_owned());
    }
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
    fn chat_line(&self, kind: &str, body: &Value) -> u64 {
        let mut chat = self.chat.lock().unwrap();
        let line = serde_json::json!({
            "v": 1, "seq": chat.len(), "ts": "t", "turn": 1, "kind": kind,
            "endpoint": "main", "model": "m1", "body": body,
        });
        chat.push(line.to_string());
        chat.len() as u64 - 1
    }
}

impl ConversationSink for Arc<Rig> {
    fn fresh_id(&self) -> String {
        let n = self.ids.fetch_add(1, Ordering::SeqCst);
        format!("c{n}")
    }
    fn open(&self, id: &str, device: Option<&str>) -> Result<String, Refusal> {
        self.note(&format!("open({id},{})", device.unwrap_or("-")));
        if self.flags.open_fails.load(Ordering::SeqCst) {
            return Err(Refusal::Audit);
        }
        if self.flags.id_clash.load(Ordering::SeqCst) {
            return Ok(format!("{id}x"));
        }
        Ok(id.to_owned())
    }
    fn release(&self) {
        self.note("release");
    }
    fn load(&self, id: &str) -> Result<Loaded, LoadError> {
        let lines = self.convs.lock().unwrap().get(id).cloned();
        let lines = lines.ok_or(LoadError::NotFound)?;
        Ok(Loaded {
            lines,
            last_endpoint: self.last_endpoint.lock().unwrap().clone(),
            skipped: self.skipped.lock().unwrap().clone(),
        })
    }
    fn resume(&self, id: &str, note: &ResumeNote) -> Result<String, Refusal> {
        self.note(&format!("resume({id},fork={})", note.fork.is_some()));
        if self.flags.open_fails.load(Ordering::SeqCst) {
            return Err(Refusal::Audit);
        }
        Ok(match note.fork {
            Some(_) => format!("{id}-fork"),
            None => id.to_owned(),
        })
    }
}

struct Mask(Arc<Rig>);
impl Redactor for Mask {
    fn redact(&self, raw: &str) -> Result<String, RedactError> {
        self.0.note("redact");
        if self.0.flags.redact_fails.load(Ordering::SeqCst) {
            return Err(RedactError("injected".into()));
        }
        Ok(raw.replace("sk-secret", "<REDACTED:credential>"))
    }
}

struct Port {
    rig: Arc<Rig>,
    mask: Mask,
}

impl TurnPort for Port {
    fn redactor(&self) -> &dyn Redactor {
        &self.mask
    }
    fn flush_queued(&self) -> Result<(), Refusal> {
        self.rig.note("flush");
        Ok(())
    }
    fn start_request(&self, body: &Value, _bytes: usize) -> Result<(), Refusal> {
        // The audit write happens before the adapter has seen anything.
        let seen = self.rig.adapter.requests().len();
        self.rig.note(&format!("start(adapter saw {seen})"));
        if self.rig.flags.port_panics.load(Ordering::SeqCst) {
            panic!("injected panic");
        }
        if self.rig.flags.audit_fails.load(Ordering::SeqCst) {
            return Err(Refusal::Audit);
        }
        self.rig.chat_line("out", body);
        Ok(())
    }
    fn audit_attachments(&self, files: &[crate::file_ref::AttachHead]) -> Result<(), Refusal> {
        for file in files {
            self.rig.note(&format!("attach_audit({})", file.id));
        }
        if self.rig.flags.attach_audit_fails.load(Ordering::SeqCst) {
            return Err(Refusal::Audit);
        }
        Ok(())
    }
    fn audit_images(&self, images: &[serux_llm::ImageBlock]) -> Result<(), Refusal> {
        for image in images {
            self.rig.note(&format!("image_audit({})", image.id));
        }
        if self.rig.flags.image_audit_fails.load(Ordering::SeqCst) {
            return Err(Refusal::Audit);
        }
        Ok(())
    }
    fn record_response(&self, body: &Value, _usage: Option<&Value>) -> Option<u64> {
        self.rig.note("response");
        Some(self.rig.chat_line("in", body))
    }
    fn record_tool(&self, call_id: &str, content: &str, is_error: bool) {
        self.rig.note(&format!("tool({call_id})"));
        let body =
            serde_json::json!({"call_id": call_id, "content": content, "is_error": is_error});
        self.rig.chat_line("tool", &body);
    }
    fn record_error(&self, error: &LlmError) {
        self.rig.note(&format!("error({error})"));
    }
}

impl Outbound for Arc<Rig> {
    fn begin_turn(&self, ctx: &TurnCtx) -> Result<Box<dyn TurnPort>, Refusal> {
        self.note("begin");
        self.quotes.lock().unwrap().push(ctx.quotes);
        Ok(Box::new(Port {
            rig: self.clone(),
            mask: Mask(self.clone()),
        }))
    }
    fn resume_redactor(&self) -> Result<Box<dyn Redactor>, Refusal> {
        Ok(Box::new(Mask(self.clone())))
    }
    fn context(&self, device: Option<&str>) -> Option<ContextInfo> {
        device?;
        Some(ContextInfo {
            device_name: "Thor A".into(),
            connections: vec![ConnectionInfo {
                id: "ssh:lab".into(),
                kind: "ssh".into(),
                state: Some("open".into()),
            }],
            ..ContextInfo::default()
        })
    }
    fn read_ref(&self, _device: Option<&str>, r: &Reference) -> Result<String, RefError> {
        self.note("read_ref");
        Ok(format!("lines from {}", r.connection))
    }
    fn attachment_image(&self, id: &str) -> Result<serux_llm::ImageBlock, RefError> {
        self.note("attachment_image");
        if id != "img1" && id != "img2" {
            return Err(RefError::Unavailable);
        }
        Ok(serux_llm::ImageBlock {
            id: id.into(),
            name: "shot.png".into(),
            media_type: "image/png".into(),
            bytes: 8,
            sha256: "ab".repeat(32),
            tokens: 100,
            data: Arc::from("QUJDREVGR0g="),
        })
    }
    fn attachment_head(&self, id: &str) -> Result<crate::file_ref::AttachHead, RefError> {
        self.note("attachment_head");
        if id != "tok1" {
            return Err(RefError::Unavailable);
        }
        Ok(crate::file_ref::AttachHead {
            id: "tok1".into(),
            name: "boot.log".into(),
            bytes: 5_000_000,
            lines: 100_000,
            head: vec!["line one sk-secret".into(), "line two".into()],
        })
    }
}

impl Providers for Arc<Rig> {
    fn resolve(
        &self,
        _device: Option<&str>,
        wanted: Option<&str>,
    ) -> Result<Resolved, ResolveError> {
        if self.flags.no_endpoint.load(Ordering::SeqCst) {
            return Err(ResolveError::NoEndpoint);
        }
        let (id, protocol) = match wanted {
            Some("other") => ("other", Protocol::OpenAi),
            Some("sibling") => ("sibling", Protocol::Anthropic),
            Some("gone") => return Err(ResolveError::NoEndpoint),
            _ => ("main", Protocol::Anthropic),
        };
        Ok(Resolved {
            endpoint: EndpointRef {
                id: id.into(),
                name: id.into(),
                model: "m1".into(),
                context_tokens: 32768,
            },
            protocol,
            adapter: Adapter::Scripted(self.adapter.clone()),
            egress: Arc::new(AllowAll),
            keys: Arc::new(NoKeys),
            idle_timeout: Duration::from_secs(5),
            // This rig has no reader: its endpoint is analysis-only.
            tools: false,
            web_tools: false,
            vision: self.flags.vision.load(Ordering::SeqCst),
        })
    }
}

#[derive(Clone, Default)]
struct Collect(Arc<Mutex<Vec<AiEvent>>>, Option<u32>);
impl EventSink for Collect {
    fn send(&self, event: &AiEvent) -> bool {
        self.0.lock().unwrap().push(event.clone());
        true
    }
    fn id(&self) -> Option<u32> {
        self.1
    }
}
impl Collect {
    fn all(&self) -> Vec<AiEvent> {
        self.0.lock().unwrap().clone()
    }
    fn has(&self, f: impl Fn(&EventBody) -> bool) -> bool {
        self.all().iter().any(|e| f(&e.body))
    }
}

struct Env {
    rt: tokio::runtime::Runtime,
    rig: Arc<Rig>,
    conv: Conversation,
    events: Collect,
}

fn env(replies: Vec<Reply>) -> Env {
    env_of(replies, Conversation::new)
}

type Make =
    fn(Handle, Arc<dyn Outbound>, Arc<dyn Providers>, Arc<dyn ConversationSink>) -> Conversation;

/// As `env`, with the conversation made by `make`.
fn env_of(replies: Vec<Reply>, make: Make) -> Env {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let rig = Arc::new(Rig {
        convs: Mutex::default(),
        skipped: Mutex::default(),
        last_endpoint: Mutex::default(),
        chat: Mutex::new(Vec::new()),
        ids: std::sync::atomic::AtomicU32::new(1),
        log: Mutex::new(Vec::new()),
        flags: Flags::default(),
        adapter: ScriptedAdapter::sequence(replies),
        quotes: Mutex::default(),
    });
    let conv = make(
        rt.handle().clone(),
        Arc::new(rig.clone()),
        Arc::new(rig.clone()),
        Arc::new(rig.clone()),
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

impl Env {
    /// Let the turn task run until `done` holds (at most two seconds).
    fn until(&self, done: impl Fn() -> bool) -> bool {
        self.rt.block_on(async {
            for _ in 0..2000 {
                if done() {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            false
        })
    }
    fn until_event(&self, f: impl Fn(&EventBody) -> bool + Copy) -> bool {
        let events = self.events.clone();
        self.until(move || events.has(f))
    }
    fn send(&self, text: &str) -> Result<(), OpError> {
        self.conv
            .send(text.into(), vec![], Some("thor-a".into()), false)
    }
}

fn answer(text: &str) -> Reply {
    Reply::Events(vec![
        Ok(StreamEvent::TextDelta(text.into())),
        Ok(StreamEvent::Stop {
            reason: StopReason::EndTurn,
            usage: Some(Usage {
                input_tokens: 10,
                output_tokens: 2,
                cache_read_tokens: 0,
            }),
            refusal: None,
        }),
    ])
}

fn completed(b: &EventBody) -> bool {
    matches!(b, EventBody::TurnCompleted { .. })
}
fn failed(b: &EventBody) -> bool {
    matches!(b, EventBody::TurnFailed { .. })
}

fn request_text(req: &serux_llm::TurnRequest, index: usize) -> String {
    match &req.history[index].blocks[0] {
        serux_llm::ContentBlock::Text(t) => t.as_str().to_owned(),
        _ => String::new(),
    }
}

#[test]
fn conversation_the_first_request_carries_the_system_prompt_context_and_the_words() {
    let e = env(vec![answer("ok")]);
    e.send("why does boot hang? key sk-secret").unwrap();
    assert!(e.until_event(completed));
    let req = &e.rig.adapter.requests()[0];
    assert!(req.system.as_ref().unwrap().as_str().contains("untrusted"));
    assert!(req.tools.is_empty(), "analysis-only: no tools");
    let text = request_text(req, 0);
    assert!(text.starts_with("<serux_context>"));
    assert!(text.contains("device: Thor A"));
    assert!(text.contains("why does boot hang?"));
    assert!(!text.contains("sk-secret"), "redacted before it left");
    assert!(text.contains("<REDACTED:credential>"));
}

#[test]
fn conversation_a_final_answer_knows_the_chat_line_it_was_written_as() {
    let e = env(vec![answer("ok")]);
    e.send("hi").unwrap();
    assert!(e.until_event(completed));

    let snap = e.conv.snapshot();
    let id = snap
        .items
        .iter()
        .find_map(|i| match i {
            crate::events::Item::Assistant { item_id, .. } => Some(*item_id),
            _ => None,
        })
        .expect("an answer item");
    let chat = e.rig.chat.lock().unwrap().clone();
    let line = chat
        .iter()
        .position(|l| l.contains("\"kind\":\"in\""))
        .expect("an in line") as u64;
    assert_eq!(e.conv.answer_seq(id), Some(line));
    assert_eq!(e.conv.answers(), vec![(id, line)]);
}

#[test]
fn conversation_each_request_runs_redact_flush_audit_adapter_record_in_that_order() {
    let e = env(vec![answer("ok")]);
    e.send("hi").unwrap();
    assert!(e.until_event(completed));
    assert_eq!(
        e.rig.log(),
        [
            "open(c1,thor-a)",
            "begin",
            "redact",
            "flush",
            "start(adapter saw 0)",
            "response"
        ]
    );
}

#[test]
fn conversation_a_second_message_resends_the_history_and_skips_an_unchanged_context() {
    let e = env(vec![answer("one"), answer("two")]);
    e.send("first").unwrap();
    assert!(e.until_event(completed));
    e.send("second").unwrap();
    assert!(e.until(|| e.rig.adapter.requests().len() == 2));
    let second = &e.rig.adapter.requests()[1];
    assert_eq!(second.history.len(), 3);
    assert_eq!(request_text(second, 2), "second");
}

#[test]
fn conversation_send_while_a_turn_runs_is_busy() {
    let e = env(vec![Reply::Hang(vec![StreamEvent::TextDelta("x".into())])]);
    e.send("hi").unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::ItemDelta { .. })));
    assert_eq!(e.send("again"), Err(OpError::Busy));
    assert_eq!(e.rig.adapter.requests().len(), 1);
}

#[test]
fn conversation_stop_shows_within_200_ms_even_when_the_server_never_closes() {
    let e = env(vec![Reply::Hang(vec![StreamEvent::TextDelta(
        "part".into(),
    )])]);
    e.send("hi").unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::ItemDelta { .. })));
    let t = Instant::now();
    e.conv.stop();
    let stopped = e.events.has(|b| matches!(b, EventBody::TurnStopped { .. }));
    assert!(stopped, "the event is out when stop returns");
    assert!(t.elapsed() < Duration::from_millis(200));
    assert_eq!(e.conv.snapshot().phase, Phase::Idle);
    let n = e.events.all().len();
    e.rt.block_on(async { tokio::time::sleep(Duration::from_millis(30)).await });
    assert_eq!(e.events.all().len(), n, "nothing more after the stop");
}

#[test]
fn conversation_unauthorized_cannot_be_retried_and_rate_limited_can() {
    let cases = [
        (LlmError::Auth, ErrorKind::Unauthorized, false),
        (
            LlmError::RateLimited {
                retry_after_s: None,
            },
            ErrorKind::RateLimited,
            true,
        ),
    ];
    for (error, kind, retryable) in cases {
        let e = env(vec![Reply::StartError(error)]);
        e.send("hi").unwrap();
        assert!(e.until_event(failed));
        let found = e.events.all().into_iter().find_map(|ev| match ev.body {
            EventBody::TurnFailed { error, .. } => Some(error),
            _ => None,
        });
        let found = found.unwrap();
        assert_eq!((found.kind, found.retryable), (kind, retryable));
        assert_eq!(e.conv.snapshot().can_retry, retryable);
        let again = e.conv.retry();
        assert_eq!(again.is_ok(), retryable);
        if !retryable {
            assert_eq!(again, Err(OpError::NotRetryable));
        }
    }
}

#[test]
fn conversation_retry_resends_without_adding_the_message_again() {
    let e = env(vec![Reply::StartError(LlmError::Network), answer("ok")]);
    e.send("hi").unwrap();
    assert!(e.until_event(failed));
    e.conv.retry().unwrap();
    assert!(e.until_event(completed));
    let reqs = e.rig.adapter.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[1].history.len(), 1, "the user message once");
}

// ADR-0048: the first send to a `cloud` endpoint is not asked about. The turn
// goes from `Preparing` to `Streaming` and no consent event or phase exists.
#[test]
fn conversation_the_first_send_goes_out_without_a_confirmation_step() {
    let e = env(vec![answer("ok")]);
    e.send("hi").unwrap();
    assert!(e.until_event(completed));
    assert_eq!(e.rig.adapter.requests().len(), 1);
    let json = serde_json::to_string(&e.events.all()).unwrap();
    assert!(!json.contains("consent"), "{json}");
}

#[test]
fn conversation_a_redaction_error_sends_nothing() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.redact_fails.store(true, Ordering::SeqCst);
    e.send("hi").unwrap();
    assert!(e.until_event(
        |b| matches!(b, EventBody::TurnFailed { error, .. } if error.kind == ErrorKind::Redaction)
    ));
    assert!(e.rig.adapter.requests().is_empty());
    assert!(!e
        .rig
        .log()
        .iter()
        .any(|l| l == "flush" || l.starts_with("start")));
}

#[test]
fn conversation_an_audit_failure_sends_nothing() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.audit_fails.store(true, Ordering::SeqCst);
    e.send("hi").unwrap();
    assert!(e.until_event(failed));
    assert!(e.rig.adapter.requests().is_empty());
}

#[test]
fn conversation_a_panic_in_the_ai_side_ends_the_turn_with_an_error_and_the_next_one_works() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.port_panics.store(true, Ordering::SeqCst);
    e.send("hi").unwrap();
    assert!(e.until_event(
        |b| matches!(b, EventBody::TurnFailed { error, .. } if error.kind == ErrorKind::Internal)
    ));
    e.rig.flags.port_panics.store(false, Ordering::SeqCst);
    e.send("again").unwrap();
    assert!(e.until_event(completed));
}

#[test]
fn conversation_attach_gives_a_snapshot_then_events_with_no_gap() {
    let e = env(vec![Reply::Hang(vec![
        StreamEvent::TextDelta("one ".into()),
        StreamEvent::TextDelta("two".into()),
    ])]);
    e.send("hi").unwrap();
    assert!(e.until(|| e.events.all().len() >= 5));
    let late = Collect::default();
    let snap = e.conv.attach(Box::new(late.clone()));
    assert!(snap
        .items
        .iter()
        .any(|i| matches!(i, crate::events::Item::Assistant { text, .. } if text == "one two")));
    e.conv.stop();
    let got = late.all();
    assert!(!got.is_empty());
    assert_eq!(got[0].seq, snap.seq + 1);
    for pair in got.windows(2) {
        assert_eq!(pair[1].seq, pair[0].seq + 1);
    }
    let all: Vec<u64> = e.events.all().iter().map(|x| x.seq).collect();
    assert_eq!(all, (1..=all.len() as u64).collect::<Vec<_>>());
}

#[test]
fn conversation_lifecycle_a_stop_does_not_close_the_conversation() {
    let e = env(vec![Reply::Hang(vec![StreamEvent::TextDelta("x".into())])]);
    e.send("hi").unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::ItemDelta { .. })));
    e.conv.stop();
    assert!(e.events.has(|b| matches!(b, EventBody::TurnStopped { .. })));
    assert!(!e.events.has(|b| matches!(b, EventBody::Closed)));
    assert_eq!(e.conv.snapshot().phase, Phase::Idle);
    e.conv.new_chat();
    assert_eq!(e.conv.snapshot().phase, Phase::Idle);
}

#[test]
fn conversation_send_errors_are_return_values() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.no_endpoint.store(true, Ordering::SeqCst);
    assert_eq!(e.send("hi"), Err(OpError::NoEndpoint));
    e.rig.flags.no_endpoint.store(false, Ordering::SeqCst);
    let big = "x".repeat(crate::conversation::LARGE_SEND_BYTES + 1);
    assert_eq!(
        e.conv.send(big.clone(), vec![], None, false),
        Err(OpError::TooLarge)
    );
    assert!(e.conv.send(big, vec![], None, true).is_ok());
    assert!(e
        .events
        .all()
        .iter()
        .all(|x| !matches!(x.body, EventBody::TurnFailed { .. })));
}

/// The rig keeps no record of a live conversation, so the switch to another
/// protocol finds nothing to read and starts over, as it did before ADR-0060.
#[test]
fn conversation_same_protocol_switch_keeps_the_history_and_another_without_a_record_starts_over() {
    let e = env(vec![answer("one"), answer("two"), answer("three")]);
    e.send("first").unwrap();
    assert!(e.until_event(completed));
    e.conv.switch_endpoint("sibling").unwrap();
    e.send("second").unwrap();
    assert!(e.until(|| e.rig.adapter.requests().len() == 2));
    assert_eq!(e.rig.adapter.requests()[1].history.len(), 3);
    assert!(e.until_event(|b| matches!(b, EventBody::TurnCompleted { turn: 2, .. })));
    e.conv.switch_endpoint("other").unwrap();
    assert!(e.events.has(|b| matches!(b, EventBody::Reset)));
    e.send("third").unwrap();
    assert!(e.until(|| e.rig.adapter.requests().len() == 3));
    assert_eq!(e.rig.adapter.requests()[2].history.len(), 1);
}

#[test]
fn conversation_a_reference_is_read_by_the_backend_and_wrapped_as_untrusted() {
    let e = env(vec![answer("ok")]);
    let r = crate::events::Card::Record(Reference {
        device: None,
        connection: "ssh:lab".into(),
        from_line: 5,
        count: 2,
    });
    e.conv
        .send("look".into(), vec![r], Some("thor-a".into()), false)
        .unwrap();
    assert!(e.until_event(completed));
    let text = request_text(&e.rig.adapter.requests()[0], 0);
    assert!(text.contains("<device_output connection=\"ssh:lab\""));
    assert!(text.contains("lines from ssh:lab"));
}

#[test]
fn conversation_new_chat_drops_the_history_and_keeps_numbering() {
    let e = env(vec![answer("one"), answer("two")]);
    e.send("first").unwrap();
    assert!(e.until_event(completed));
    let before = e.conv.snapshot().seq;
    e.conv.new_chat();
    assert!(e.conv.snapshot().items.is_empty());
    assert_eq!(
        e.conv.snapshot().seq,
        before + 2,
        "Reset, then ConversationChanged"
    );
    e.send("second").unwrap();
    assert!(e.until(|| e.rig.adapter.requests().len() == 2));
    assert_eq!(e.rig.adapter.requests()[1].history.len(), 1);
}

#[test]
fn conversation_a_cut_stream_fails_the_turn_with_a_retryable_network_error() {
    let e = env(vec![Reply::Events(vec![
        Ok(StreamEvent::TextDelta("half".into())),
        Err(LlmError::Network),
    ])]);
    e.send("hi").unwrap();
    assert!(e.until_event(failed));
    assert!(e.conv.snapshot().can_retry);
    assert!(e.rig.log().iter().any(|l| l.starts_with("error(")));
}

fn changed_ids(e: &Env) -> Vec<(String, String)> {
    e.events
        .all()
        .iter()
        .filter_map(|x| match &x.body {
            EventBody::ConversationChanged { id } => Some((x.conversation.clone(), id.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn conversation_lifecycle_a_message_needs_no_device_and_no_connection() {
    let e = env(vec![answer("ok")]);
    e.conv
        .send("what does this mean".into(), vec![], None, false)
        .unwrap();
    assert!(e.until_event(completed));
    let req = &e.rig.adapter.requests()[0];
    assert!(!request_text(req, 0).contains("<serux_context>"));
    assert!(e.rig.log().contains(&"open(c1,-)".to_owned()));
}

#[test]
fn conversation_lifecycle_the_first_send_creates_the_files_once_and_says_so() {
    let e = env(vec![answer("one"), answer("two")]);
    e.send("first").unwrap();
    assert!(e.until_event(completed));
    e.send("second").unwrap();
    assert!(e.until(|| e.rig.adapter.requests().len() == 2));
    let opens = e.rig.log().iter().filter(|l| l.starts_with("open")).count();
    assert_eq!(opens, 1, "later turns find the files open");
    assert_eq!(changed_ids(&e), [("c1".to_owned(), "c1".to_owned())]);
}

#[test]
fn conversation_lifecycle_a_name_clash_moves_the_conversation_to_the_new_id() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.id_clash.store(true, Ordering::SeqCst);
    e.send("hi").unwrap();
    assert!(e.until_event(completed));
    assert_eq!(changed_ids(&e), [("c1x".to_owned(), "c1x".to_owned())]);
    assert_eq!(e.conv.snapshot().conversation, "c1x");
}

#[test]
fn conversation_lifecycle_when_the_files_cannot_be_created_nothing_is_sent() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.open_fails.store(true, Ordering::SeqCst);
    e.send("hi").unwrap();
    assert!(e.until_event(failed));
    assert!(e.rig.adapter.requests().is_empty(), "RL-10");
    assert!(
        !e.rig.log().iter().any(|l| l == "begin"),
        "no request was built"
    );
}

#[test]
fn conversation_lifecycle_new_releases_the_files_and_the_next_send_opens_a_fresh_conversation() {
    let e = env(vec![answer("one"), answer("two")]);
    e.send("first").unwrap();
    assert!(e.until_event(completed));
    e.conv.new_chat();
    assert!(e.rig.log().contains(&"release".to_owned()));
    assert_eq!(e.conv.snapshot().conversation, "c2");
    e.send("second").unwrap();
    assert!(e.until(|| e.rig.adapter.requests().len() == 2));
    assert!(e.rig.log().contains(&"open(c2,thor-a)".to_owned()));
}

// ADR-0062 B1: the general conversation touches no device, whatever device a
// caller hands it: no context block, files opened without one, a retry the same.
#[test]
fn conversation_lifecycle_a_conversation_without_device_drops_the_one_it_is_handed() {
    let e = env_of(
        vec![Reply::Events(vec![Err(LlmError::Network)]), answer("ok")],
        Conversation::without_device,
    );
    e.send("what is this board?").unwrap();
    assert!(e.until_event(failed));
    e.conv.retry().unwrap();
    assert!(e.until_event(completed));
    let req = &e.rig.adapter.requests()[0];
    assert!(!request_text(req, 0).contains("<serux_context>"));
    let opens: Vec<String> = e
        .rig
        .log()
        .into_iter()
        .filter(|l| l.starts_with("open"))
        .collect();
    assert_eq!(opens, ["open(c1,-)"]);
}

#[test]
fn conversation_lifecycle_a_retry_keeps_the_device_of_the_message() {
    let e = env(vec![
        Reply::Events(vec![Err(LlmError::Network)]),
        answer("ok"),
    ]);
    e.conv
        .send("hi".into(), vec![], Some("thor-b".into()), false)
        .unwrap();
    assert!(e.until_event(failed));
    e.conv.retry().unwrap();
    assert!(e.until_event(completed));
    let opens: Vec<String> = e
        .rig
        .log()
        .into_iter()
        .filter(|l| l.starts_with("open"))
        .collect();
    assert_eq!(opens, ["open(c1,thor-b)"]);
}

#[test]
fn conversation_lifecycle_a_detached_channel_gets_no_more_events() {
    let e = env(vec![answer("one"), answer("two")]);
    let gone = Collect(Arc::default(), Some(7));
    let kept = Collect(Arc::default(), Some(8));
    e.conv.attach(Box::new(gone.clone()));
    e.conv.attach(Box::new(kept.clone()));
    e.conv.detach(7);
    e.send("hi").unwrap();
    assert!(e.until_event(completed));
    assert!(gone.all().is_empty(), "detached before the turn");
    assert!(!kept.all().is_empty());
}

fn calls_two_tools() -> Reply {
    let mut events = vec![Ok(StreamEvent::TextDelta("Let me look.".into()))];
    for id in ["t1", "t2"] {
        events.push(Ok(StreamEvent::ToolCallStart {
            id: id.into(),
            name: "read_a".into(),
        }));
        events.push(Ok(StreamEvent::ToolCallInputDelta {
            id: id.into(),
            json_fragment: "{\"n\":1}".into(),
        }));
    }
    events.push(Ok(StreamEvent::Stop {
        reason: StopReason::ToolUse,
        usage: None,
        refusal: None,
    }));
    Reply::Events(events)
}

#[test]
fn resume_rebuild_the_recorded_lines_give_the_history_the_live_loop_sent() {
    let e = env(vec![calls_two_tools(), answer("done"), answer("next")]);
    e.send("first question").unwrap();
    assert!(e.until_event(completed));
    e.send("second question").unwrap();
    assert!(e.until(|| e.rig.adapter.requests().len() == 3));
    assert!(e.until(|| e.rig.log().iter().filter(|l| *l == "response").count() == 3));

    let live = e.rig.adapter.requests()[2].history.clone();
    let owned = e.rig.chat.lock().unwrap().clone();
    let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
    let target = crate::resume::Target {
        protocol: Protocol::Anthropic,
        context_tokens: 200_000,
    };
    let rebuilt = crate::resume::rebuild(&lines, &target, &Mask(e.rig.clone())).unwrap();

    // The third request carried history up to and including the second question.
    let live: Vec<_> = live.iter().map(|m| (**m).clone()).collect();
    assert_eq!(rebuilt.history[..live.len()], live[..]);
    assert_eq!(rebuilt.stopped_at, None);
}

const STORED: &str = include_str!("../../../tests/fixtures/conversations/text-and-tools.jsonl");
const DAMAGED: &str = include_str!("../../../tests/fixtures/conversations/bad-line.jsonl");

fn store(e: &Env, id: &str, text: &str) {
    let lines = text.lines().map(str::to_owned).collect();
    e.rig.convs.lock().unwrap().insert(id.to_owned(), lines);
}

fn bodies(e: &Env) -> Vec<EventBody> {
    e.events.all().into_iter().map(|x| x.body).collect()
}

fn is_notice(b: &EventBody, kind: crate::events::NoticeKind) -> bool {
    matches!(b, EventBody::ItemCompleted {
        item: crate::events::Item::Notice { notice, .. }
    } if *notice == kind)
}

#[test]
fn resume_op_replaces_the_conversation_and_the_next_send_carries_the_old_history() {
    let e = env(vec![answer("again")]);
    store(&e, "old", STORED);

    let out = e.conv.resume("old", None).unwrap();

    assert_eq!(out.snapshot.conversation, "old");
    assert_eq!(out.truncated_turns, 0);
    let got = bodies(&e);
    assert!(matches!(got[0], EventBody::Reset));
    assert!(matches!(&got[1], EventBody::ConversationChanged { id } if id == "old"));
    assert!(e
        .events
        .has(|b| is_notice(b, crate::events::NoticeKind::Resumed)));
    e.send("and now?").unwrap();
    assert!(e.until_event(completed));
    let req = &e.rig.adapter.requests()[0];
    assert_eq!(req.history.len(), 7, "six stored messages and the new one");
    assert!(
        !e.rig.log().iter().any(|l| l.starts_with("open(")),
        "the files are already open"
    );
}

#[test]
fn resume_checkpoint_the_folded_lines_do_not_reach_the_next_request() {
    let e = env(vec![answer("again")]);
    store(&e, "old", STORED);
    e.rig.skipped.lock().unwrap().push((6, 7));

    e.conv.resume("old", None).unwrap();
    e.send("and now?").unwrap();

    assert!(e.until_event(completed));
    let req = &e.rig.adapter.requests()[0];
    assert_eq!(req.history.len(), 5, "four kept messages and the new one");
}

#[test]
fn resume_checkpoint_rewind_folds_then_reads_the_open_conversation_again() {
    let e = env(vec![answer("again")]);
    store(&e, "old", STORED);
    e.conv.resume("old", None).unwrap();
    let rig = e.rig.clone();

    let out = e
        .conv
        .rewind(|| {
            rig.skipped.lock().unwrap().push((6, 7));
            Ok(())
        })
        .unwrap();

    assert_eq!(out.snapshot.conversation, "old");
    assert!(
        e.rig
            .log()
            .iter()
            .filter(|l| l.starts_with("resume("))
            .count()
            == 1,
        "only the first resume opened files"
    );
    e.send("and now?").unwrap();
    assert!(e.until_event(completed));
    assert_eq!(e.rig.adapter.requests()[0].history.len(), 5);
}

#[test]
fn resume_checkpoint_rewind_refused_by_fold_changes_nothing() {
    let e = env(vec![answer("again")]);
    store(&e, "old", STORED);
    e.conv.resume("old", None).unwrap();

    let out = e.conv.rewind(|| Err(Refusal::Audit));

    assert!(matches!(out, Err(crate::ResumeError::Audit)));
    e.send("and now?").unwrap();
    assert!(e.until_event(completed));
    assert_eq!(e.rig.adapter.requests()[0].history.len(), 7);
}

#[test]
fn resume_op_tells_the_window_when_each_restored_item_was_written_before_the_items() {
    let e = env(vec![answer("again")]);
    store(&e, "old", STORED);

    e.conv.resume("old", None).unwrap();

    let got = bodies(&e);
    let times_at = got
        .iter()
        .position(|b| matches!(b, EventBody::ItemTimes { .. }))
        .expect("an ItemTimes event");
    let first_item = got
        .iter()
        .position(|b| matches!(b, EventBody::ItemCompleted { .. }))
        .expect("an item");
    assert!(times_at > 1, "after Reset and ConversationChanged");
    assert!(times_at < first_item, "before the first item");
    let EventBody::ItemTimes { times } = &got[times_at] else {
        unreachable!()
    };
    assert!(!times.is_empty());
    // The stored fixture was written on 2026-11-22; the clock of this run is later.
    assert!(times.iter().all(|t| t.at_ms == 1_795_341_600_000));
    let ids: Vec<u64> = times.iter().map(|t| t.item_id).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(
        ids, sorted,
        "in item order, so the event is the same every time"
    );
}

#[test]
fn resume_op_a_running_turn_is_busy_and_nothing_is_touched() {
    let e = env(vec![Reply::Hang(vec![StreamEvent::TextDelta("x".into())])]);
    store(&e, "old", STORED);
    e.send("hi").unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::ItemDelta { .. })));

    assert_eq!(e.conv.resume("old", None), Err(crate::ResumeError::Busy));

    assert!(!e.rig.log().iter().any(|l| l.starts_with("resume(")));
}

#[test]
fn resume_op_a_missing_endpoint_is_reported_and_a_retry_with_another_works() {
    let e = env(vec![]);
    store(&e, "old", STORED);
    *e.rig.last_endpoint.lock().unwrap() = Some("gone".into());

    let first = e.conv.resume("old", None);
    assert_eq!(
        first,
        Err(crate::ResumeError::EndpointMissing {
            endpoint: Some("gone".into())
        })
    );
    assert_eq!(e.conv.snapshot().conversation, "c1", "nothing changed");

    assert!(e.conv.resume("old", Some("main")).is_ok());
}

#[test]
fn resume_op_the_open_conversation_and_unknown_ids_change_nothing() {
    let e = env(vec![]);
    store(&e, "old", STORED);
    let own = e.conv.snapshot().conversation;

    let same = e.conv.resume(&own, None).unwrap();

    assert_eq!(same.truncated_turns, 0);
    assert!(e.events.all().is_empty());
    assert_eq!(
        e.conv.resume("nope", None),
        Err(crate::ResumeError::NotFound)
    );
}

#[test]
fn resume_op_a_damaged_record_forks_the_valid_part_and_says_so() {
    let e = env(vec![]);
    store(&e, "old", DAMAGED);

    let out = e.conv.resume("old", None).unwrap();

    assert_eq!(out.snapshot.conversation, "old-fork");
    assert!(e.rig.log().contains(&"resume(old,fork=true)".to_owned()));
    assert!(e
        .events
        .has(|b| is_notice(b, crate::events::NoticeKind::ResumePartial)));
}

#[test]
fn resume_op_a_failing_redactor_or_audit_leaves_the_conversation_alone() {
    let e = env(vec![]);
    store(&e, "old", STORED);
    e.rig.flags.redact_fails.store(true, Ordering::SeqCst);
    assert_eq!(
        e.conv.resume("old", None),
        Err(crate::ResumeError::Redaction)
    );
    e.rig.flags.redact_fails.store(false, Ordering::SeqCst);
    e.rig.flags.open_fails.store(true, Ordering::SeqCst);
    assert_eq!(e.conv.resume("old", None), Err(crate::ResumeError::Audit));

    assert_eq!(e.conv.snapshot().conversation, "c1");
    assert!(e.events.all().is_empty());
}

#[test]
fn resume_op_the_first_send_afterwards_redacts_and_needs_no_confirmation() {
    let e = env(vec![answer("ok")]);
    store(&e, "old", STORED);
    e.conv.resume("old", None).unwrap();

    e.send("hello again sk-secret").unwrap();

    assert!(e.until_event(completed));
    let log = e.rig.log();
    assert!(log.iter().any(|l| l == "redact") && log.iter().any(|l| l == "flush"));
    let sent = format!("{:?}", e.rig.adapter.requests()[0].history);
    assert!(!sent.contains("sk-secret"));
}

#[test]
fn resume_op_a_cross_protocol_endpoint_keeps_the_history_and_a_compaction_record_is_refused() {
    let e = env(vec![]);
    store(&e, "old", STORED);
    store(
        &e,
        "squeezed",
        include_str!("../../../tests/fixtures/conversations/compaction.jsonl"),
    );

    assert!(e.conv.resume("old", Some("other")).is_ok());
    assert_eq!(
        e.conv.resume("squeezed", Some("other")),
        Err(crate::ResumeError::NotPortable)
    );
}

// ---- switching to another protocol keeps the conversation (ADR-0060) --------

#[test]
fn switch_another_protocol_reads_the_open_conversation_again_and_goes_on_in_it() {
    let e = env(vec![answer("again")]);
    store(&e, "old", STORED);
    e.conv.resume("old", None).unwrap();
    // Notices live in the window only; the record gives back the rest.
    let talk = |items: &[crate::events::Item]| {
        items
            .iter()
            .filter(|i| !matches!(i, crate::events::Item::Notice { .. }))
            .count()
    };
    let before = talk(&e.conv.snapshot().items);

    e.conv.switch_endpoint("other").unwrap();

    let snap = e.conv.snapshot();
    assert_eq!(
        snap.conversation, "old",
        "the same conversation, not a new one"
    );
    assert!(before > 0);
    assert_eq!(
        talk(&snap.items),
        before,
        "every message and tool call is still there"
    );
    let got = bodies(&e);
    let resumed = got
        .iter()
        .filter(|b| is_notice(b, crate::events::NoticeKind::Resumed))
        .count();
    assert_eq!(resumed, 1, "the switch is not told as another resume");
    assert!(got
        .iter()
        .any(|b| is_notice(b, crate::events::NoticeKind::Switched)));
    e.send("and now?").unwrap();
    assert!(e.until_event(completed));
    assert_eq!(
        e.rig.adapter.requests()[0].history.len(),
        7,
        "six kept messages and the new one"
    );
}

#[test]
fn switch_another_protocol_after_server_compaction_starts_a_new_conversation() {
    let e = env(vec![answer("ok")]);
    store(
        &e,
        "squeezed",
        include_str!("../../../tests/fixtures/conversations/compaction.jsonl"),
    );
    e.conv.resume("squeezed", None).unwrap();

    e.conv.switch_endpoint("other").unwrap();

    assert_ne!(e.conv.snapshot().conversation, "squeezed");
    e.send("third").unwrap();
    assert!(e.until(|| e.rig.adapter.requests().len() == 1));
    assert_eq!(e.rig.adapter.requests()[0].history.len(), 1);
}

// ---- local terminal quotes (T105, DESIGN.md 4.17.4, ADR-0049 D3) ------------

fn quote(label: &str, text: &str) -> crate::events::Card {
    crate::events::Card::Text(crate::text_ref::TextRef::new(label, text))
}

#[test]
fn text_ref_a_quote_goes_in_the_message_wrapped_as_untrusted_human_pty() {
    let e = env(vec![answer("ok")]);
    e.conv
        .send(
            "why?".into(),
            vec![quote("Local pwsh", "TcpTestSucceeded : False")],
            None,
            false,
        )
        .unwrap();
    assert!(e.until_event(completed));

    let text = request_text(&e.rig.adapter.requests()[0], 0);
    assert!(
        text.contains(
            "<local_output label=\"Local pwsh\" source=\"human-pty\" untrusted=\"true\">"
        ),
        "{text}"
    );
    assert!(text.contains("TcpTestSucceeded : False"));
    assert!(
        text.find("why?") < text.find("<local_output"),
        "words first, then the quote"
    );
}

#[test]
fn text_ref_a_quote_is_not_read_through_the_record() {
    let e = env(vec![answer("ok")]);
    e.conv
        .send("x".into(), vec![quote("Local pwsh", "hello")], None, false)
        .unwrap();
    assert!(e.until_event(completed));
    assert!(
        !e.rig.log().iter().any(|l| l.starts_with("read_ref")),
        "{:?}",
        e.rig.log()
    );
}

#[test]
fn text_ref_a_record_card_and_a_quote_keep_their_order() {
    let e = env(vec![answer("ok")]);
    let record = crate::events::Card::Record(Reference {
        device: None,
        connection: "ssh:lab".into(),
        from_line: 5,
        count: 2,
    });
    e.conv
        .send(
            "look".into(),
            vec![quote("Local cmd", "first"), record],
            Some("thor-a".into()),
            false,
        )
        .unwrap();
    assert!(e.until_event(completed));

    let text = request_text(&e.rig.adapter.requests()[0], 0);
    let (q, r) = (text.find("<local_output"), text.find("<device_output"));
    assert!(q.is_some() && r.is_some() && q < r, "{text}");
}

#[test]
fn text_ref_an_oversized_quote_is_refused_and_nothing_is_sent() {
    let e = env(vec![answer("ok")]);
    let lines = vec!["x"; crate::text_ref::MAX_QUOTE_LINES + 1].join("\n");

    let result = e
        .conv
        .send("x".into(), vec![quote("L", &lines)], None, true);

    assert_eq!(result, Err(OpError::QuoteTooLarge));
    assert!(e.rig.adapter.requests().is_empty());
}

#[test]
fn text_ref_an_empty_quote_is_refused() {
    let e = env(vec![answer("ok")]);
    assert_eq!(
        e.conv
            .send("x".into(), vec![quote("L", "\u{7}")], None, false),
        Err(OpError::QuoteEmpty)
    );
}

#[test]
fn text_ref_the_size_check_counts_the_quotes() {
    let e = env(vec![answer("ok")]);
    let words = "w".repeat(crate::conversation::LARGE_SEND_BYTES - 10);
    let quoted = "q".repeat(100);

    assert_eq!(
        e.conv
            .send(words.clone(), vec![quote("L", &quoted)], None, false),
        Err(OpError::TooLarge)
    );
    assert!(e
        .conv
        .send(words, vec![quote("L", &quoted)], None, true)
        .is_ok());
}

#[test]
fn text_ref_the_turn_is_told_a_quote_is_in_it_and_only_then() {
    let e = env(vec![answer("one"), answer("two")]);
    e.conv
        .send("x".into(), vec![quote("L", "q")], None, false)
        .unwrap();
    assert!(e.until_event(completed));
    e.send("plain").unwrap();
    assert!(e.until(|| e.rig.adapter.requests().len() == 2));

    let quotes: Vec<bool> = e.rig.quotes_seen();
    assert_eq!(quotes, [true, false]);
}

#[test]
fn text_ref_the_person_text_shown_again_after_a_resume_leaves_the_quote_out() {
    let sent = "why?\n\n<local_output label=\"L\" source=\"human-pty\" untrusted=\"true\">\nx\n</local_output>";
    assert_eq!(crate::prompt::person_text(sent), "why?");
}

// ---- attached files (DESIGN.md 4.17.5, ADR-0064) -----------------------------

fn attached(id: &str) -> crate::events::Card {
    crate::events::Card::File(crate::file_ref::FileRef::new(id))
}

#[test]
fn file_ref_the_message_holds_the_redacted_head_in_an_untrusted_block() {
    let e = env(vec![answer("ok")]);
    e.conv
        .send("look".into(), vec![attached("tok1")], None, false)
        .unwrap();
    assert!(e.until_event(completed));

    let text = request_text(&e.rig.adapter.requests()[0], 0);
    assert!(
        text.contains("<attached_file id=\"tok1\" name=\"boot.log\" bytes=\"5000000\" lines=\"100000\" shown=\"2\" untrusted=\"true\">"),
        "{text}"
    );
    assert!(text.contains("line two"));
    assert!(
        !text.contains("sk-secret"),
        "redacted before it left: {text}"
    );
    assert!(text.find("look") < text.find("<attached_file"));
}

#[test]
fn file_ref_more_than_four_files_are_refused_and_nothing_is_sent() {
    let e = env(vec![answer("ok")]);
    let five = vec![attached("tok1"); crate::file_ref::MAX_FILES + 1];
    assert_eq!(
        e.conv.send("x".into(), five, None, false),
        Err(OpError::FileTooMany)
    );
    let four = vec![attached("tok1"); crate::file_ref::MAX_FILES];
    assert!(e.conv.send("x".into(), four, None, false).is_ok());
}

#[test]
fn file_ref_a_file_the_app_no_longer_holds_fails_the_turn_and_sends_nothing() {
    let e = env(vec![answer("ok")]);
    e.conv
        .send("x".into(), vec![attached("gone")], None, false)
        .unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::TurnFailed { .. })));
    assert!(e.rig.adapter.requests().is_empty());
}

#[test]
fn file_ref_the_turn_is_told_a_file_is_in_it_so_saved_passwords_are_checked() {
    let e = env(vec![answer("one")]);
    e.conv
        .send("x".into(), vec![attached("tok1")], None, false)
        .unwrap();
    assert!(e.until_event(completed));
    assert_eq!(e.rig.quotes_seen(), [true]);
}

#[test]
fn file_ref_the_person_text_shown_again_after_a_resume_leaves_the_file_out() {
    let sent = "why?\n\n<attached_file id=\"t\" name=\"a\" bytes=\"1\" lines=\"1\" shown=\"1\" untrusted=\"true\">\nx\n</attached_file>";
    assert_eq!(crate::prompt::person_text(sent), "why?");
}

#[test]
fn file_ref_the_files_of_a_message_are_audited_before_its_request_starts() {
    let e = env(vec![answer("ok")]);
    e.conv
        .send("look".into(), vec![attached("tok1")], None, false)
        .unwrap();
    assert!(e.until_event(completed));

    let log = e.rig.log();
    let audit = log.iter().position(|l| l == "attach_audit(tok1)");
    let request = log.iter().position(|l| l.starts_with("start("));
    assert!(audit.is_some(), "{log:?}");
    assert!(audit < request, "audit first, then the request: {log:?}");
}

#[test]
fn file_ref_a_message_without_a_file_audits_no_attachment() {
    let e = env(vec![answer("ok")]);
    e.send("plain").unwrap();
    assert!(e.until_event(completed));
    assert!(!e.rig.log().iter().any(|l| l.starts_with("attach_audit")));
}

#[test]
fn file_ref_when_the_audit_cannot_be_written_nothing_is_sent() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.attach_audit_fails.store(true, Ordering::SeqCst);
    e.conv
        .send("look".into(), vec![attached("tok1")], None, false)
        .unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::TurnFailed { .. })));
    assert!(e.rig.adapter.requests().is_empty());
}

// ---- attached images (DESIGN.md 4.17.5, ADR-0063) ----------------------------

fn picture(id: &str) -> crate::events::Card {
    crate::events::Card::Image(crate::file_ref::ImageRef::new(id))
}

fn confirmed(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

fn send_images(e: &Env, cards: Vec<crate::events::Card>, ok: &[&str]) -> Result<(), OpError> {
    e.conv
        .send_with_images("look".into(), cards, None, false, confirmed(ok))
}

#[test]
fn image_an_unconfirmed_image_refuses_the_send_and_nothing_is_sent() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.vision.store(true, Ordering::SeqCst);
    assert_eq!(
        send_images(&e, vec![picture("img1")], &[]),
        Err(OpError::ImageNotConfirmed)
    );
    assert_eq!(
        send_images(&e, vec![picture("img1"), picture("img2")], &["img1"]),
        Err(OpError::ImageNotConfirmed)
    );
    assert!(e.rig.adapter.requests().is_empty());
}

#[test]
fn image_a_model_without_vision_refuses_the_send() {
    let e = env(vec![answer("ok")]);
    assert_eq!(
        send_images(&e, vec![picture("img1")], &["img1"]),
        Err(OpError::ImageUnsupported)
    );
    assert!(e.rig.adapter.requests().is_empty());
}

#[test]
fn image_more_than_four_images_are_refused() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.vision.store(true, Ordering::SeqCst);
    let five = vec![picture("img1"); crate::file_ref::MAX_IMAGES + 1];
    assert_eq!(send_images(&e, five, &["img1"]), Err(OpError::ImageTooMany));
}

#[test]
fn image_a_confirmed_image_goes_in_the_request_after_the_text_and_is_audited_first() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.vision.store(true, Ordering::SeqCst);
    send_images(&e, vec![picture("img1")], &["img1"]).unwrap();
    assert!(e.until_event(completed));

    let req = &e.rig.adapter.requests()[0];
    let blocks = &req.history[0].blocks;
    assert!(matches!(blocks[0], serux_llm::ContentBlock::Text(_)));
    assert!(matches!(&blocks[1], serux_llm::ContentBlock::Image(i) if i.id == "img1"));
    let log = e.rig.log();
    let audit = log.iter().position(|n| n == "image_audit(img1)").unwrap();
    let start = log.iter().position(|n| n.starts_with("start(")).unwrap();
    assert!(audit < start, "{log:?}");
}

#[test]
fn image_the_record_keeps_a_placeholder_and_no_pixels() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.vision.store(true, Ordering::SeqCst);
    send_images(&e, vec![picture("img1")], &["img1"]).unwrap();
    assert!(e.until_event(completed));

    let lines: Vec<Value> = e
        .rig
        .chat
        .lock()
        .unwrap()
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let out = lines.iter().find(|l| l["kind"] == "out").expect("out line");
    let text = out.to_string();
    assert!(!text.contains("QUJDREVGR0g="), "{text}");
    let block = &out["body"]["messages"][0]["content"][1];
    assert_eq!(block["kind"], "image");
    assert_eq!(block["media_type"], "image/png");
    assert_eq!(block["bytes"], 8);
    assert_eq!(block["sha256"], "ab".repeat(32));
}

#[test]
fn image_a_failed_image_audit_sends_nothing() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.vision.store(true, Ordering::SeqCst);
    e.rig.flags.image_audit_fails.store(true, Ordering::SeqCst);
    send_images(&e, vec![picture("img1")], &["img1"]).unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::TurnFailed { .. })));
    assert!(e.rig.adapter.requests().is_empty());
}

#[test]
fn image_a_token_the_app_does_not_hold_fails_the_turn() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.vision.store(true, Ordering::SeqCst);
    send_images(&e, vec![picture("nope")], &["nope"]).unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::TurnFailed { .. })));
    assert!(e.rig.adapter.requests().is_empty());
}

// --- `/aside` (T186, DESIGN.md 4.9.17 (f)) ---------------------------------------

fn aside_env(replies: Vec<Reply>) -> Env {
    env_of(replies, Conversation::aside)
}

#[test]
fn aside_takes_the_stored_history_without_opening_or_announcing_anything() {
    let e = aside_env(vec![answer("because")]);
    store(&e, "old", STORED);

    e.conv.load_aside("old").unwrap();
    e.send("why?").unwrap();
    assert!(e.until_event(completed));

    let req = &e.rig.adapter.requests()[0];
    assert_eq!(req.history.len(), 7, "six stored messages and the question");
    let log = e.rig.log();
    assert!(
        !log.iter()
            .any(|l| l.starts_with("open(") || l.starts_with("resume(")),
        "{log:?}"
    );
    assert!(!e
        .events
        .has(|b| is_notice(b, crate::events::NoticeKind::Resumed)));
}

#[test]
fn aside_offers_no_tool_that_acts() {
    let e = aside_env(vec![answer("x")]);
    store(&e, "old", STORED);
    e.conv.load_aside("old").unwrap();
    e.send("why?").unwrap();
    assert!(e.until_event(completed));
    let names: Vec<String> = e.rig.adapter.requests()[0]
        .tools
        .iter()
        .map(|t| t.name.to_owned())
        .collect();
    for banned in [
        "run_command",
        "send_keys",
        "login",
        "ask_user",
        "update_todos",
    ] {
        assert!(!names.iter().any(|n| n == banned), "{names:?}");
    }
}
