//! The turn task: the driver of `reduce` (DESIGN.md 4.9.10). It only talks to
//! the world between two awaits and hands every result to `reduce` as a step.
//! The order of every request is fixed: redact, flush queued audit, audit, send, record.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use serux_llm::{ContentBlock, Io, LlmError, Redacted, Role, StreamEvent, Usage, WireMessage};

use crate::assistant::message_body;
use crate::conversation::{Shared, ToolScope};
use crate::events::{Card, ErrorKind, TurnError};
use crate::ports::{Refusal, Resolved, TurnCtx, TurnPort};
use crate::prompt::{
    self, ResolvedRef, PROMPT_VERSION, SYSTEM_PROMPT, SYSTEM_PROMPT_INLINE_NO_WEB,
    SYSTEM_PROMPT_INLINE_RUN_NO_WEB, SYSTEM_PROMPT_INLINE_RUN_WEB, SYSTEM_PROMPT_INLINE_WEB,
    SYSTEM_PROMPT_NO_WEB, SYSTEM_PROMPT_WEB,
};
use crate::skill_load::{self, LoadFail, Via};
use crate::state::{Phase, TurnStep, UserInput};
use crate::tool_loop;
use crate::tools::tool_defs;
use crate::web::schema::web_tool_defs;

/// Output limit of one model answer.
const MAX_OUTPUT_TOKENS: u32 = 8192;

/// How many times a mid-stream network/timeout error is retried before failing
/// the turn (DESIGN.md §4.9.10).
const STREAM_MAX_RETRIES: u32 = 3;

/// Base backoff between stream retries (doubles each attempt).
const STREAM_RETRY_BASE: Duration = Duration::from_secs(1);

enum Next {
    Again,
    Done,
    /// The stream broke with a retriable error; the caller may retry.
    StreamBroke(LlmError),
}

/// The new user message of a request, redacted, and the context block it carries.
struct Prepared {
    message: WireMessage,
    /// The device part of the context block this message carries, if it is new.
    context: Option<String>,
    /// What the model has been told about Skills once this message is sent.
    skills_told: Option<std::collections::BTreeMap<String, String>>,
}

/// If the task dies without ending the turn (a panic), the turn still ends,
/// with an error the window can show (RL-06).
struct Guard {
    shared: Arc<Shared>,
    /// The generation of the turn this task runs; a queued message starts a new one.
    gen: AtomicU64,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let active = {
            let g = self.shared.lock();
            g.state.gen() == self.gen.load(Ordering::SeqCst) && g.state.phase().is_active()
        };
        if active {
            let error =
                TurnError::new(ErrorKind::Internal, false, "the AI turn ended unexpectedly");
            self.shared
                .turn_step(self.gen.load(Ordering::SeqCst), TurnStep::Fail(error));
        }
    }
}

pub(crate) async fn run(shared: Arc<Shared>, gen: u64, res: Resolved, cancel: Arc<AtomicBool>) {
    let guard = Guard {
        shared: shared.clone(),
        gen: AtomicU64::new(gen),
    };
    let mut input = shared.lock().state.unsent().cloned();
    let mut res = res;
    let mut gen = gen;
    loop {
        match request(&shared, gen, &res, &cancel, input.take()).await {
            // A switch noted while `ask_user` waited applies now, on the
            // boundary after the tool result (DESIGN.md 3.6.3). A message typed
            // meanwhile goes with the same request (DESIGN.md 4.9.17 (d)).
            Next::Again => {
                if let Some(next) = shared.retarget_after_ask() {
                    res = next;
                }
                shared.deliver_queued();
                input = shared.lock().state.unsent().cloned();
            }
            // A turn that ended well hands over to the first queued message.
            Next::Done => match shared.begin_queued() {
                Some(next) => {
                    gen = next;
                    guard.gen.store(next, Ordering::SeqCst);
                    input = shared.lock().state.unsent().cloned();
                }
                None => return,
            },
            // `stream_with_retry` turns this into a failure or a retry; it never gets here.
            Next::StreamBroke(_) => return,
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
    cancel: &Arc<AtomicBool>,
    input: Option<UserInput>,
) -> Next {
    if let Err(refusal) = open_files(shared, gen).await {
        return fail(shared, gen, refusal_error(refusal));
    }
    let ctx = turn_ctx(shared, res, input.as_ref());
    let port = match begin(shared, ctx).await {
        Ok(port) => port,
        Err(refusal) => return fail(shared, gen, refusal_error(refusal)),
    };
    let mut refs = match read_refs(shared, input.as_ref()).await {
        Ok(refs) => refs,
        Err(error) => return fail(shared, gen, error),
    };
    // `/<name>`: the Skill file is read and audited before the request is built.
    if let Some(skill) = input.as_ref().and_then(|i| i.skill.as_deref()) {
        match load_chosen_skill(shared, gen, &*port, skill) {
            Ok(block) => refs.push(ResolvedRef::Skill(block)),
            Err(error) => return fail(shared, gen, error),
        }
    }
    let files: Vec<crate::file_ref::AttachHead> = refs
        .iter()
        .filter_map(|r| match r {
            ResolvedRef::File(file) => Some(file.clone()),
            _ => None,
        })
        .collect();
    let offer_skills = res.tools && shared.scope == ToolScope::Full;
    let prepared = match prepare(shared, &*port, input.as_ref(), refs, offer_skills) {
        Ok(p) => p,
        Err(error) => return fail(shared, gen, error),
    };
    if let Err(refusal) = port.flush_queued() {
        return fail(shared, gen, refusal_error(refusal));
    }
    // Audit first: the files this message carries, then the request that carries them.
    if let Err(refusal) = port.audit_attachments(&files) {
        return fail(shared, gen, refusal_error(refusal));
    }
    let user = prepared.as_ref().map(|p| p.message.clone());
    // What the model gets has the mode notices in front; the record keeps the
    // message as typed and the notices as their own `note` lines (T141).
    let wire_user = user.as_ref().map(|m| with_mode_notices(shared, m));
    let req = build_request(shared, res, wire_user.as_ref());
    let body = json!({ "messages": user.iter().map(message_body).collect::<Vec<_>>() });
    // Every image this request carries, new or from the history, is on record
    // before the request starts (RL-10, ADR-0063 I5).
    if let Err(refusal) = port.audit_images(&request_images(&req)) {
        return fail(shared, gen, refusal_error(refusal));
    }
    if let Err(refusal) = port.start_request(&body, request_bytes(&req)) {
        return fail(shared, gen, refusal_error(refusal));
    }
    if let Some(block) = prepared.as_ref().and_then(|p| p.context.clone()) {
        shared.lock().last_context = Some(block);
    }
    if let Some(told) = prepared.as_ref().and_then(|p| p.skills_told.clone()) {
        shared.lock().skills_told = told;
    }
    let sent_user = wire_user.is_some();
    shared.turn_step(gen, TurnStep::Sent { user: wire_user });
    if sent_user {
        shared.lock().mode_notices.clear();
    }
    stream_with_retry(shared, gen, res, &*port, cancel, req).await
}

/// `message` with the notices of the permission modes the person switched to
/// since the last user message in front of it, as text blocks.
fn with_mode_notices(shared: &Shared, message: &WireMessage) -> WireMessage {
    let notices = shared.lock().mode_notices.clone();
    let mut blocks: Vec<ContentBlock> = notices
        .iter()
        .filter_map(|to| prompt::mode_notice(to))
        .map(|text| ContentBlock::Text(Redacted::fixed(text)))
        .collect();
    blocks.extend(message.blocks.iter().cloned());
    WireMessage {
        role: message.role,
        blocks,
    }
}

/// The first request of a conversation creates its files, before anything is
/// redacted for sending (DESIGN.md 4.9.13). Later requests find them open and
/// do nothing.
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

fn turn_ctx(shared: &Shared, res: &Resolved, input: Option<&UserInput>) -> TurnCtx {
    let quotes = input.is_some_and(|i| i.refs.iter().any(Card::is_quote));
    let g = shared.lock();
    TurnCtx {
        conversation: g.state.conversation().to_owned(),
        device: g.device.clone(),
        endpoint_id: res.endpoint.id.clone(),
        model: res.endpoint.model.clone(),
        turn: g.state.turn(),
        prompt_version: PROMPT_VERSION,
        quotes,
    }
}

/// The credential store is read on a blocking thread (DESIGN.md 4.11).
async fn begin(shared: &Shared, ctx: TurnCtx) -> Result<Box<dyn TurnPort>, Refusal> {
    let outbound = shared.outbound.clone();
    tokio::task::spawn_blocking(move || outbound.begin_turn(&ctx))
        .await
        .unwrap_or(Err(Refusal::Unavailable))
}

/// The content of each card: a record card's lines read from the record by
/// the backend, a quote cleaned as typed text (DESIGN.md 4.17.4).
async fn read_refs(
    shared: &Shared,
    input: Option<&UserInput>,
) -> Result<Vec<ResolvedRef>, TurnError> {
    let mut refs = Vec::new();
    for card in input.map_or(&[][..], |i| &i.refs[..]) {
        let resolved = match card {
            Card::File(file) => {
                let (outbound, id) = (shared.outbound.clone(), file.id.clone());
                let read = tokio::task::spawn_blocking(move || outbound.attachment_head(&id)).await;
                let head = read.ok().and_then(Result::ok).ok_or_else(|| {
                    TurnError::new(ErrorKind::Internal, false, "a file could not be read")
                })?;
                ResolvedRef::File(head)
            }
            Card::Image(image) => {
                // Defence in depth: `Conversation::send` has checked this already.
                if !input.is_some_and(|i| i.confirmed_images.contains(&image.id)) {
                    return Err(TurnError::new(
                        ErrorKind::Internal,
                        false,
                        "an image was not confirmed",
                    ));
                }
                let (outbound, id) = (shared.outbound.clone(), image.id.clone());
                let read =
                    tokio::task::spawn_blocking(move || outbound.attachment_image(&id)).await;
                let block = read.ok().and_then(Result::ok).ok_or_else(|| {
                    TurnError::new(ErrorKind::Internal, false, "an image could not be read")
                })?;
                ResolvedRef::Image(block)
            }
            Card::Record(reference) => {
                let outbound = shared.outbound.clone();
                let (device, card) = (shared.lock().device.clone(), reference.clone());
                let read = tokio::task::spawn_blocking(move || {
                    outbound.read_ref(device.as_deref(), &card)
                })
                .await;
                let text = read.ok().and_then(Result::ok).ok_or_else(|| {
                    TurnError::new(ErrorKind::Internal, false, "a reference could not be read")
                })?;
                ResolvedRef::Record {
                    reference: reference.clone(),
                    text,
                }
            }
            Card::Pdf(pdf) => {
                let (outbound, id) = (shared.outbound.clone(), pdf.id.clone());
                let read =
                    tokio::task::spawn_blocking(move || outbound.attachment_pdf_head(&id)).await;
                let head = read.ok().and_then(Result::ok).ok_or_else(|| {
                    TurnError::new(ErrorKind::Internal, false, "a PDF could not be read")
                })?;
                ResolvedRef::Pdf(head)
            }
        };
        refs.push(resolved);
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
    offer_skills: bool,
) -> Result<Option<Prepared>, TurnError> {
    let Some(input) = input else { return Ok(None) };
    let device = shared.lock().device.clone();
    // No device, no context block: there is nothing to say about one.
    let block = shared
        .outbound
        .context(device.as_deref())
        .map(|info| prompt::context_block(&info));
    let last = shared.lock().last_context.clone();
    let context = prompt::context_to_send(block, last.as_deref());
    // The Skill list goes where the device block goes: whole the first time,
    // then only what is new or changed (DESIGN.md 4.9.3).
    let delta = offer_skills
        .then(|| {
            let told = shared.lock().skills_told.clone();
            let briefs = crate::skill_context::briefs_of(&shared.outbound.skill_catalog());
            crate::skill_context::skills_delta(&briefs, &told)
        })
        .flatten();
    let carried = crate::skill_context::merge_skills(
        context.clone(),
        delta.as_ref().map(|d| d.text.as_str()),
    );
    let redacted =
        prompt::redacted_user_text(port.redactor(), carried.as_deref(), &input.text, &refs)
            .map_err(|_| refusal_error(Refusal::Redaction))?;
    // The text first, then the confirmed images: pixels are not redacted
    // (ADR-0063 I6), they are sent because the person confirmed them.
    let mut blocks = vec![ContentBlock::Text(redacted)];
    blocks.extend(refs.iter().filter_map(|r| match r {
        ResolvedRef::Image(image) => Some(ContentBlock::Image(image.clone())),
        _ => None,
    }));
    let message = WireMessage {
        role: Role::User,
        blocks,
    };
    Ok(Some(Prepared {
        message,
        context,
        skills_told: delta.map(|d| d.told),
    }))
}

/// Reads the file of the Skill the person chose, writes `skill.loaded` and tells
/// the window. The block goes into the message; a failure sends nothing.
fn load_chosen_skill(
    shared: &Shared,
    gen: u64,
    port: &dyn TurnPort,
    name: &str,
) -> Result<String, TurnError> {
    let max = crate::skills::SKILL_FILE_MAX + 1024;
    let text = skill_load::load(port, name, None, Via::User, max).map_err(|fail| match fail {
        LoadFail::Audit => refusal_error(Refusal::Audit),
        _ => TurnError::new(ErrorKind::Internal, false, "the Skill could not be read"),
    })?;
    shared.note_skill_loaded(&text.name, text.version.clone());
    let row = format!(
        "{}	{}	{}",
        text.name,
        text.version.as_deref().unwrap_or_default(),
        text.source.as_str()
    );
    shared.turn_step(gen, TurnStep::SkillLoaded { text: row });
    Ok(skill_load::block_of(&text))
}

fn build_request(
    shared: &Shared,
    res: &Resolved,
    user: Option<&WireMessage>,
) -> serux_llm::TurnRequest {
    let mut req = shared.lock().state.request_with(user);
    // The web rules go with the web tools, so a chat without them keeps the same
    // cached prefix, and one with them keeps its own for the whole chat.
    // An analysis-only endpoint takes no tools, so web search is not something
    // that could be set up for it and the prompt says nothing about it.
    let scope = shared.scope;
    req.system = Some(Redacted::fixed(match (res.tools, res.web_tools, scope) {
        (true, true, ToolScope::Full) => SYSTEM_PROMPT_WEB,
        (true, false, ToolScope::Full) => SYSTEM_PROMPT_NO_WEB,
        (true, true, ToolScope::ReadAndWeb) => SYSTEM_PROMPT_INLINE_WEB,
        (true, false, ToolScope::ReadAndWeb) => SYSTEM_PROMPT_INLINE_NO_WEB,
        (true, true, ToolScope::InlineRun) => SYSTEM_PROMPT_INLINE_RUN_WEB,
        (true, false, ToolScope::InlineRun) => SYSTEM_PROMPT_INLINE_RUN_NO_WEB,
        (false, _, _) => SYSTEM_PROMPT,
    }));
    req.max_tokens = MAX_OUTPUT_TOKENS;
    // The tool set is fixed (DESIGN.md 4.9.2); an analysis-only endpoint gets none.
    // The web tools come after the read tools, so a chat without them keeps the
    // same cached prefix (DESIGN.md 4.9.14).
    if res.tools {
        req.tools = tool_defs();
        req.tools.retain(|d| shared.scope.offers(d.name));
        if res.web_tools {
            req.tools.extend(web_tool_defs());
        }
    }
    req
}

/// Size of the request body, counted from its text.
/// The images a request carries, in order.
fn request_images(req: &serux_llm::TurnRequest) -> Vec<serux_llm::ImageBlock> {
    req.history
        .iter()
        .flat_map(|m| m.blocks.iter())
        .filter_map(|b| match b {
            ContentBlock::Image(image) => Some(image.clone()),
            _ => None,
        })
        .collect()
}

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
    cancel: &Arc<AtomicBool>,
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
            Some(Err(e)) if is_retriable(&e) => return Next::StreamBroke(e),
            Some(Err(e)) => return failed(shared, gen, port, &e),
            None => return Next::StreamBroke(LlmError::Network),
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
            let line = port.record_response(&body, usage_json(usage).as_ref());
            let mut g = shared.lock();
            match line {
                Some(seq) => g.state.bind_answers(seq),
                None => g.state.pending_answers.clear(),
            }
        }
        if phase != Phase::Streaming {
            return after_answer(shared, gen, port, cancel).await;
        }
    }
}

/// Whether the error is transient and worth retrying at the stream level.
fn is_retriable(e: &LlmError) -> bool {
    matches!(e, LlmError::Network | LlmError::Timeout)
}

/// Streams the model response, retrying on transient network errors up to
/// `STREAM_MAX_RETRIES` times (DESIGN.md §4.9.10 "流中断自动重试").
async fn stream_with_retry(
    shared: &Shared,
    gen: u64,
    res: &Resolved,
    port: &dyn TurnPort,
    cancel: &Arc<AtomicBool>,
    initial_req: serux_llm::TurnRequest,
) -> Next {
    let result = stream(shared, gen, res, port, cancel, initial_req).await;
    let first_error = match result {
        Next::StreamBroke(e) => e,
        other => return other,
    };
    // Retry loop: discard the partial answer, wait, rebuild the request.
    let mut last_error = first_error;
    for attempt in 1..=STREAM_MAX_RETRIES {
        shared.turn_step(gen, TurnStep::StreamRetry { attempt });
        if !backoff_or_cancelled(cancel, attempt).await {
            return Next::Done;
        }
        let req = build_request(shared, res, None);
        match stream(shared, gen, res, port, cancel, req).await {
            Next::StreamBroke(e) => last_error = e,
            other => return other,
        }
    }
    // All retries exhausted: fail the turn.
    failed(shared, gen, port, &last_error)
}

/// Waits the backoff duration, checking the cancel flag each second. Returns
/// `false` if cancelled during the wait.
async fn backoff_or_cancelled(cancel: &Arc<AtomicBool>, attempt: u32) -> bool {
    let total = STREAM_RETRY_BASE.saturating_mul(2u32.saturating_pow(attempt - 1));
    let mut remaining = total;
    let tick = Duration::from_secs(1);
    while remaining > Duration::ZERO {
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        let wait = remaining.min(tick);
        tokio::time::sleep(wait).await;
        remaining = remaining.saturating_sub(wait);
    }
    !cancel.load(Ordering::SeqCst)
}

fn failed(shared: &Shared, gen: u64, port: &dyn TurnPort, e: &LlmError) -> Next {
    port.record_error(e);
    fail(shared, gen, TurnError::from_llm(e))
}

/// The answer is complete. Calls for tools run now and get their results in
/// one message; then ask again, or end (DESIGN.md 4.9.1).
async fn after_answer(
    shared: &Shared,
    gen: u64,
    port: &dyn TurnPort,
    cancel: &Arc<AtomicBool>,
) -> Next {
    let phase = tool_loop::run_pending(shared, gen, port, cancel).await;
    if phase == Phase::Preparing {
        Next::Again
    } else {
        Next::Done
    }
}
