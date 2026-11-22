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

use crate::conversation::{Conversation, OpError};
use crate::events::{AiEvent, ErrorKind, EventBody, Preview, Reference};
use crate::ports::{
    EventSink, Gate, Outbound, Protocol, Providers, RefError, Refusal, ResolveError, Resolved,
    TurnCtx, TurnPort,
};
use crate::prompt::{ConnectionInfo, ContextInfo};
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
    need_consent: AtomicBool,
    no_session: AtomicBool,
    no_endpoint: AtomicBool,
    port_panics: AtomicBool,
}

struct Rig {
    log: Mutex<Vec<String>>,
    flags: Flags,
    adapter: ScriptedAdapter,
}

impl Rig {
    fn note(&self, what: &str) {
        self.log.lock().unwrap().push(what.to_owned());
    }
    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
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
    fn gate(&self, redacted: &str) -> Result<Gate, Refusal> {
        self.rig.note("gate");
        if self.rig.flags.need_consent.load(Ordering::SeqCst) {
            let preview = Preview {
                text: redacted.to_owned(),
                bytes: redacted.len(),
                truncated: false,
            };
            return Ok(Gate::Need {
                endpoint_name: "Main".into(),
                preview,
            });
        }
        Ok(Gate::Proceed)
    }
    fn start_request(&self, _body: &Value, _bytes: usize) -> Result<(), Refusal> {
        // The audit write happens before the adapter has seen anything.
        let seen = self.rig.adapter.requests().len();
        self.rig.note(&format!("start(adapter saw {seen})"));
        if self.rig.flags.port_panics.load(Ordering::SeqCst) {
            panic!("injected panic");
        }
        if self.rig.flags.audit_fails.load(Ordering::SeqCst) {
            return Err(Refusal::Audit);
        }
        Ok(())
    }
    fn record_response(&self, _body: &Value, _usage: Option<&Value>) {
        self.rig.note("response");
    }
    fn record_error(&self, error: &LlmError) {
        self.rig.note(&format!("error({error})"));
    }
}

impl Outbound for Arc<Rig> {
    fn begin_turn(&self, _ctx: &TurnCtx) -> Result<Box<dyn TurnPort>, Refusal> {
        self.note("begin");
        Ok(Box::new(Port {
            rig: self.clone(),
            mask: Mask(self.clone()),
        }))
    }
    fn has_session(&self, _device: &str) -> bool {
        !self.flags.no_session.load(Ordering::SeqCst)
    }
    fn context(&self, _device: &str) -> ContextInfo {
        ContextInfo {
            device_name: "Thor A".into(),
            connections: vec![ConnectionInfo {
                id: "ssh:lab".into(),
                kind: "ssh".into(),
                state: Some("open".into()),
            }],
            ..ContextInfo::default()
        }
    }
    fn read_ref(&self, _device: &str, r: &Reference) -> Result<String, RefError> {
        Ok(format!("lines from {}", r.connection))
    }
}

impl Providers for Arc<Rig> {
    fn resolve(&self, _device: &str, wanted: Option<&str>) -> Result<Resolved, ResolveError> {
        if self.flags.no_endpoint.load(Ordering::SeqCst) {
            return Err(ResolveError::NoEndpoint);
        }
        let (id, protocol) = match wanted {
            Some("other") => ("other", Protocol::OpenAi),
            Some("sibling") => ("sibling", Protocol::Anthropic),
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
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let rig = Arc::new(Rig {
        log: Mutex::new(Vec::new()),
        flags: Flags::default(),
        adapter: ScriptedAdapter::sequence(replies),
    });
    let conv = Conversation::new(
        "thor-a",
        rt.handle().clone(),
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
        self.conv.send(text.into(), vec![], false)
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
    assert!(req.tools.is_empty(), "no tools yet");
    let text = request_text(req, 0);
    assert!(text.starts_with("<serux_context>"));
    assert!(text.contains("device: Thor A"));
    assert!(text.contains("why does boot hang?"));
    assert!(!text.contains("sk-secret"), "redacted before it left");
    assert!(text.contains("<REDACTED:credential>"));
}

#[test]
fn conversation_each_request_runs_redact_gate_audit_adapter_record_in_that_order() {
    let e = env(vec![answer("ok")]);
    e.send("hi").unwrap();
    assert!(e.until_event(completed));
    assert_eq!(
        e.rig.log(),
        [
            "begin",
            "redact",
            "gate",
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
fn conversation_a_stop_while_waiting_for_consent_sends_nothing() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.need_consent.store(true, Ordering::SeqCst);
    e.send("hi").unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::NeedConsent { .. })));
    e.conv.stop();
    assert!(e.events.has(|b| matches!(b, EventBody::TurnStopped { .. })));
    assert!(e.rig.adapter.requests().is_empty());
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

#[test]
fn conversation_the_first_send_to_a_cloud_endpoint_waits_and_agreeing_continues_the_turn() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.need_consent.store(true, Ordering::SeqCst);
    e.send("hi").unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::NeedConsent { .. })));
    assert!(
        e.rig.adapter.requests().is_empty(),
        "nothing leaves before the answer"
    );
    assert_eq!(e.conv.snapshot().phase, Phase::AwaitingConsent);
    e.rig.flags.need_consent.store(false, Ordering::SeqCst);
    e.conv.consent(true).unwrap();
    assert!(e.until_event(completed));
    let turns = e
        .events
        .all()
        .into_iter()
        .filter(|x| matches!(x.body, EventBody::TurnStarted { .. }))
        .count();
    assert_eq!(turns, 1, "the same turn went on");
}

#[test]
fn conversation_refusing_consent_ends_the_turn_as_declined_and_sends_nothing() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.need_consent.store(true, Ordering::SeqCst);
    e.send("hi").unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::NeedConsent { .. })));
    e.conv.consent(false).unwrap();
    assert!(e.until_event(
        |b| matches!(b, EventBody::TurnFailed { error, .. } if error.kind == ErrorKind::Declined)
    ));
    assert!(e.rig.adapter.requests().is_empty());
    assert_eq!(e.conv.consent(true), Err(OpError::NotWaiting));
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
        .any(|l| l == "gate" || l.starts_with("start")));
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
fn conversation_the_last_connection_closing_ends_the_conversation() {
    let e = env(vec![Reply::Hang(vec![StreamEvent::TextDelta("x".into())])]);
    e.send("hi").unwrap();
    assert!(e.until_event(|b| matches!(b, EventBody::ItemDelta { .. })));
    e.conv.end();
    assert!(e.events.has(|b| matches!(b, EventBody::TurnStopped { .. })));
    assert!(e.events.has(|b| matches!(b, EventBody::Closed)));
    assert_eq!(e.send("more"), Err(OpError::Closed));
    assert_eq!(e.conv.retry(), Err(OpError::Closed));
    e.conv.new_chat();
    assert_eq!(e.conv.snapshot().phase, Phase::Idle);
}

#[test]
fn conversation_send_errors_are_return_values() {
    let e = env(vec![answer("ok")]);
    e.rig.flags.no_session.store(true, Ordering::SeqCst);
    assert_eq!(e.send("hi"), Err(OpError::NoSession));
    e.rig.flags.no_session.store(false, Ordering::SeqCst);
    e.rig.flags.no_endpoint.store(true, Ordering::SeqCst);
    assert_eq!(e.send("hi"), Err(OpError::NoEndpoint));
    e.rig.flags.no_endpoint.store(false, Ordering::SeqCst);
    let big = "x".repeat(crate::conversation::LARGE_SEND_BYTES + 1);
    assert_eq!(
        e.conv.send(big.clone(), vec![], false),
        Err(OpError::TooLarge)
    );
    assert!(e.conv.send(big, vec![], true).is_ok());
    assert!(e
        .events
        .all()
        .iter()
        .all(|x| !matches!(x.body, EventBody::TurnFailed { .. })));
}

#[test]
fn conversation_same_protocol_switch_keeps_the_history_and_another_protocol_starts_over() {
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
    let r = Reference {
        connection: "ssh:lab".into(),
        from_line: 5,
        count: 2,
    };
    e.conv.send("look".into(), vec![r], false).unwrap();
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
    assert_eq!(e.conv.snapshot().seq, before + 1);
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
