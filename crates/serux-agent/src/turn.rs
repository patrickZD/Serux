//! The turn task: the driver of `reduce` (DESIGN.md 4.9.10). It only talks to
//! the world between two awaits and hands every result to `reduce` as a step.
//! The order of every request is fixed: redact, consent, audit, send, record.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};
use serux_llm::{ContentBlock, Io, LlmError, Redacted, Role, StreamEvent, Usage, WireMessage};
use tokio::sync::oneshot;

use crate::assistant::message_body;
use crate::conversation::{PendingConsent, Shared};
use crate::events::{ErrorKind, TurnError};
use crate::ports::{Gate, Refusal, Resolved, TurnCtx, TurnPort};
use crate::prompt::{self, ResolvedRef, PROMPT_VERSION, SYSTEM_PROMPT};
use crate::state::{Phase, TurnStep, UserInput};

/// Output limit of one model answer.
const MAX_OUTPUT_TOKENS: u32 = 8192;
/// What the model hears when it asks for a tool: v0.2's loop offers none.
const TOOL_UNAVAILABLE: &str = "This tool is not available.";

enum Next {
    Again,
    Done,
}

/// The new user message of a request, redacted, and the context block it carries.
struct Prepared {
    message: WireMessage,
    text: String,
    context: Option<String>,
}

/// If the task dies without ending the turn (a panic), the turn still ends,
/// with an error the window can show (RL-06).
struct Guard {
    shared: Arc<Shared>,
    gen: u64,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let active = {
            let g = self.shared.lock();
            g.state.gen() == self.gen && g.state.phase().is_active()
        };
        if active {
            let error =
                TurnError::new(ErrorKind::Internal, false, "the AI turn ended unexpectedly");
            self.shared.turn_step(self.gen, TurnStep::Fail(error));
        }
    }
}

pub(crate) async fn run(shared: Arc<Shared>, gen: u64, res: Resolved, cancel: Arc<AtomicBool>) {
    let _guard = Guard {
        shared: shared.clone(),
        gen,
    };
    let mut input = shared.lock().state.unsent().cloned();
    loop {
        match request(&shared, gen, &res, &cancel, input.take()).await {
            Next::Again => {}
            Next::Done => return,
        }
    }
}

fn fail(shared: &Shared, gen: u64, error: TurnError) -> Next {
    shared.turn_step(gen, TurnStep::Fail(error));
    Next::Done
}

fn refusal_error(r: Refusal) -> TurnError {
    match r {
        Refusal::Redaction | Refusal::Credential => TurnError::new(
            ErrorKind::Redaction,
            true,
            "redaction failed, nothing was sent",
        ),
        Refusal::Unavailable => TurnError::new(
            ErrorKind::Internal,
            false,
            "the endpoint is no longer available, nothing was sent",
        ),
        Refusal::Audit => TurnError::new(
            ErrorKind::Internal,
            true,
            "the audit log cannot be written, nothing was sent",
        ),
    }
}

/// One model request: everything from redaction to the end of the answer.
async fn request(
    shared: &Arc<Shared>,
    gen: u64,
    res: &Resolved,
    cancel: &AtomicBool,
    input: Option<UserInput>,
) -> Next {
    if let Err(refusal) = open_files(shared, gen).await {
        return fail(shared, gen, refusal_error(refusal));
    }
    let ctx = turn_ctx(shared, res);
    let port = match begin(shared, ctx).await {
        Ok(port) => port,
        Err(refusal) => return fail(shared, gen, refusal_error(refusal)),
    };
    let refs = match read_refs(shared, input.as_ref()).await {
        Ok(refs) => refs,
        Err(error) => return fail(shared, gen, error),
    };
    let prepared = match prepare(shared, &*port, input.as_ref(), refs) {
        Ok(p) => p,
        Err(error) => return fail(shared, gen, error),
    };
    let text = prepared.as_ref().map_or("", |p| p.text.as_str());
    if let Err(error) = consent(shared, gen, &*port, text).await {
        return fail(shared, gen, error);
    }
    let user = prepared.as_ref().map(|p| p.message.clone());
    let req = build_request(shared, user.as_ref());
    let body = json!({ "messages": user.iter().map(message_body).collect::<Vec<_>>() });
    if let Err(refusal) = port.start_request(&body, request_bytes(&req)) {
        return fail(shared, gen, refusal_error(refusal));
    }
    if let Some(block) = prepared.as_ref().and_then(|p| p.context.clone()) {
        shared.lock().last_context = Some(block);
    }
    shared.turn_step(gen, TurnStep::Sent { user });
    stream(shared, gen, res, &*port, cancel, req).await
}

/// The first request of a conversation creates its files, before consent and
/// before anything is redacted for sending (DESIGN.md 4.9.13). Later requests
/// find them open and do nothing.
async fn open_files(shared: &Arc<Shared>, gen: u64) -> Result<(), Refusal> {
    let (id, device, opened) = {
        let g = shared.lock();
        (
            g.state.conversation().to_owned(),
            g.device.clone(),
            g.state.opened(),
        )
    };
    if opened {
        return Ok(());
    }
    let sink = shared.sink.clone();
    let done = tokio::task::spawn_blocking(move || sink.open(&id, device.as_deref())).await;
    let id = done.unwrap_or(Err(Refusal::Unavailable))?;
    shared.turn_step(gen, TurnStep::Opened { id });
    Ok(())
}

fn turn_ctx(shared: &Shared, res: &Resolved) -> TurnCtx {
    let g = shared.lock();
    TurnCtx {
        conversation: g.state.conversation().to_owned(),
        device: g.device.clone(),
        endpoint_id: res.endpoint.id.clone(),
        model: res.endpoint.model.clone(),
        turn: g.state.turn(),
        prompt_version: PROMPT_VERSION,
    }
}

/// The credential store is read on a blocking thread (DESIGN.md 4.11).
async fn begin(shared: &Shared, ctx: TurnCtx) -> Result<Box<dyn TurnPort>, Refusal> {
    let outbound = shared.outbound.clone();
    tokio::task::spawn_blocking(move || outbound.begin_turn(&ctx))
        .await
        .unwrap_or(Err(Refusal::Unavailable))
}

/// The lines of each reference card, read from the record by the backend.
async fn read_refs(
    shared: &Shared,
    input: Option<&UserInput>,
) -> Result<Vec<ResolvedRef>, TurnError> {
    let mut refs = Vec::new();
    for reference in input.map_or(&[][..], |i| &i.refs[..]) {
        let outbound = shared.outbound.clone();
        let (device, card) = (shared.lock().device.clone(), reference.clone());
        let read =
            tokio::task::spawn_blocking(move || outbound.read_ref(device.as_deref(), &card)).await;
        let text = read.ok().and_then(Result::ok).ok_or_else(|| {
            TurnError::new(ErrorKind::Internal, false, "a reference could not be read")
        })?;
        refs.push(ResolvedRef {
            reference: reference.clone(),
            text,
        });
    }
    Ok(refs)
}

/// Build the message text and redact it. `None` input is a resend: the
/// history already holds everything.
fn prepare(
    shared: &Shared,
    port: &dyn TurnPort,
    input: Option<&UserInput>,
    refs: Vec<ResolvedRef>,
) -> Result<Option<Prepared>, TurnError> {
    let Some(input) = input else { return Ok(None) };
    let device = shared.lock().device.clone();
    // No device, no context block: there is nothing to say about one.
    let block = shared
        .outbound
        .context(device.as_deref())
        .map(|info| prompt::context_block(&info));
    let changed = block.is_some() && shared.lock().last_context != block;
    let context = block.filter(|_| changed);
    let raw = prompt::user_text(context.as_deref(), &input.text, &refs);
    let redacted =
        Redacted::through(port.redactor(), &raw).map_err(|_| refusal_error(Refusal::Redaction))?;
    let text = redacted.as_str().to_owned();
    let message = WireMessage {
        role: Role::User,
        blocks: vec![ContentBlock::Text(redacted)],
    };
    Ok(Some(Prepared {
        message,
        text,
        context,
    }))
}

/// First send to a `cloud` endpoint: pause until the window answers.
async fn consent(
    shared: &Shared,
    gen: u64,
    port: &dyn TurnPort,
    redacted: &str,
) -> Result<(), TurnError> {
    let gate = port.gate(redacted).map_err(refusal_error)?;
    let Gate::Need {
        endpoint_name,
        preview,
    } = gate
    else {
        return Ok(());
    };
    let (tx, rx) = oneshot::channel();
    {
        let at_ms = shared.now_ms();
        let mut g = shared.lock();
        let endpoint_id = g.state.endpoint().map(|e| e.id.clone()).unwrap_or_default();
        // The device is the one this turn was sent for: nothing the window
        // does later changes where the consent is recorded.
        let device = g.device.clone();
        let request_id = g.next_consent_id();
        g.consent = Some(PendingConsent {
            request_id: request_id.clone(),
            device: device.clone(),
            endpoint_id: endpoint_id.clone(),
            tx,
        });
        let step = TurnStep::AwaitConsent {
            request_id,
            device,
            endpoint_id,
            endpoint_name,
            preview,
        };
        g.apply_turn(gen, at_ms, step);
    }
    match rx.await {
        Ok(true) => {
            shared.turn_step(gen, TurnStep::ConsentGiven);
            Ok(())
        }
        _ => Err(TurnError::new(
            ErrorKind::Declined,
            false,
            "the first send to this endpoint was not agreed to",
        )),
    }
}

fn build_request(shared: &Shared, user: Option<&WireMessage>) -> serux_llm::TurnRequest {
    let mut req = shared.lock().state.request_with(user);
    req.system = Some(Redacted::fixed(SYSTEM_PROMPT));
    req.max_tokens = MAX_OUTPUT_TOKENS;
    req
}

/// Size of the request body, counted from its text.
fn request_bytes(req: &serux_llm::TurnRequest) -> usize {
    let system = req.system.as_ref().map_or(0, |s| s.as_str().len());
    system
        + req
            .history
            .iter()
            .map(|m| message_body(m).to_string().len())
            .sum::<usize>()
}

fn usage_json(usage: Option<Usage>) -> Option<Value> {
    usage.map(|u| {
        json!({
            "input_tokens": u.input_tokens,
            "output_tokens": u.output_tokens,
            "cache_read_tokens": u.cache_read_tokens,
        })
    })
}

/// Send the request and feed the answer to `reduce` event by event.
async fn stream(
    shared: &Shared,
    gen: u64,
    res: &Resolved,
    port: &dyn TurnPort,
    cancel: &AtomicBool,
    req: serux_llm::TurnRequest,
) -> Next {
    let io = Io {
        egress: &*res.egress,
        keys: &*res.keys,
        idle_timeout: res.idle_timeout,
    };
    let mut answer = match res.adapter.start(req, &io).await {
        Ok(answer) => answer,
        Err(e) => return failed(shared, gen, port, &e),
    };
    let mut usage = None;
    loop {
        let event = match answer.next().await {
            Some(Ok(event)) => event,
            Some(Err(e)) => return failed(shared, gen, port, &e),
            None => return failed(shared, gen, port, &LlmError::Network),
        };
        if cancel.load(Ordering::SeqCst) {
            return Next::Done;
        }
        if let StreamEvent::Stop {
            usage: u, reason, ..
        } = &event
        {
            usage = *u;
            if *reason == serux_llm::StopReason::Refusal {
                port.record_error(&LlmError::Refusal);
            }
        }
        let phase = shared.turn_step(gen, TurnStep::Model(event));
        let body = shared.lock().state.take_response();
        if let Some(body) = body {
            port.record_response(&body, usage_json(usage).as_ref());
        }
        if phase != Phase::Streaming {
            return after_answer(shared, gen, port);
        }
    }
}

fn failed(shared: &Shared, gen: u64, port: &dyn TurnPort, e: &LlmError) -> Next {
    port.record_error(e);
    fail(shared, gen, TurnError::from_llm(e))
}

/// The answer is complete. Calls for tools get their results; v0.2's loop has
/// no tools, so each gets a fixed error. Then ask again, or end.
fn after_answer(shared: &Shared, gen: u64, port: &dyn TurnPort) -> Next {
    let calls: Vec<String> = shared
        .lock()
        .state
        .tools_to_run()
        .iter()
        .map(|t| t.call_id.clone())
        .collect();
    let mut phase = shared.lock().state.phase();
    for call_id in calls {
        port.record_tool(&call_id, TOOL_UNAVAILABLE, true);
        phase = shared.turn_step(
            gen,
            TurnStep::ToolDone {
                call_id,
                content: Redacted::fixed(TOOL_UNAVAILABLE),
                is_error: true,
            },
        );
    }
    if phase == Phase::Preparing {
        Next::Again
    } else {
        Next::Done
    }
}
