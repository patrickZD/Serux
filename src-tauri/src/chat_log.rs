//! What T56's conversation loop calls around each model request (T55,
//! DESIGN.md 4.13, AC-71).
//!
//! Per turn, in this order:
//! 1. `redact_turn`: redact the new content. A redactor error means no request,
//!    no `out` line, and an `llm.error` event with category `redaction` (RL-08).
//! 2. `AuditQueue::flush` (T54), which writes queued audit events.
//! 3. `start_request`: write `llm.request` to the audit log, then the `out`
//!    line. If the audit event cannot be written the request is refused
//!    (RL-10). A line that holds a credential value is refused too.
//! 4. After the answer: `record_response` (the `in` line) or `record_error`
//!    (`llm.error`, a category only, never the response body).

use serde_json::{json, Value};
use serux_agent::question::QuestionRecord;
use serux_llm::{LlmError, RedactError, Redactor};
use serux_store::chat::ChatTurn;
use time::OffsetDateTime;

use crate::audit_queue::{AuditEntry, AuditError, AuditSink};
use serux_types::event::{Actor, EventType};

/// One `chat.jsonl` line to write.
pub enum ChatRecord<'a> {
    Out {
        prompt_version: &'a str,
        body: &'a Value,
    },
    In {
        body: &'a Value,
        usage: Option<&'a Value>,
    },
    Tool {
        body: &'a Value,
    },
    Note {
        body: &'a Value,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatWriteError {
    /// The device has no open session, so there is no directory to write to.
    NoSession,
    /// The line held a credential value and was not written.
    Credential,
    Failed,
}

/// Where `chat.jsonl` lines go. `DeviceSessions` implements it.
pub trait ChatSink {
    fn put_chat(
        &self,
        device: &str,
        turn: &ChatTurn<'_>,
        record: &ChatRecord<'_>,
        secrets: &[&str],
    ) -> Result<(), ChatWriteError>;
}

/// Everything the loop needs from one sink.
pub trait TurnSink: AuditSink + ChatSink {}
impl<T: AuditSink + ChatSink> TurnSink for T {}

/// Why a request must not be sent. The panel shows it (translated by code).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The redactor failed, or could not be built.
    Redaction,
    /// The audit event could not be written (RL-10).
    Audit,
    /// The content still held a credential value after redaction.
    Credential,
}

impl Refusal {
    /// Stable code for the panel.
    pub fn code(self) -> &'static str {
        match self {
            Refusal::Redaction => "redaction",
            Refusal::Audit => "audit",
            Refusal::Credential => "credential",
        }
    }
}

/// Which turn of which device, to which endpoint and model.
#[derive(Debug, Clone, Copy)]
pub struct TurnCtx<'a> {
    pub device: &'a str,
    pub endpoint_id: &'a str,
    pub model: &'a str,
    pub turn: u64,
    pub prompt_version: &'a str,
    /// What the request is for: `turn` for an ordinary turn, `skill_draft` for
    /// the user-triggered draft generation (ADR-0074). Written as `purpose`.
    pub purpose: &'a str,
}

/// A request that may go out. `chat_logged` is false when `chat.jsonl` could
/// not be written; that only warns (DESIGN.md 4.13).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Started {
    pub chat_logged: bool,
}

/// Write one audit event as the AI actor. Errors are returned, never hidden.
fn audit(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    event_type: EventType,
    payload: Value,
) -> Result<(), AuditError> {
    let entry = AuditEntry {
        ts: now,
        event_type,
        actor: Actor::Ai,
        payload,
    };
    AuditSink::append(sink, ctx.device, entry)
}

fn turn_payload(ctx: &TurnCtx<'_>) -> Value {
    // A request that is not a turn of the conversation has no turn number.
    if ctx.purpose == "turn" {
        json!(ctx.turn)
    } else {
        Value::Null
    }
}

fn error_payload(ctx: &TurnCtx<'_>, category: &str) -> Value {
    json!({
        "endpoint_id": ctx.endpoint_id,
        "model": ctx.model,
        "category": category,
        "turn": turn_payload(ctx),
        "purpose": ctx.purpose,
    })
}

/// Write `llm.error`. If it cannot be written the request is refused anyway,
/// so the failure is not reported separately.
fn log_error(sink: &dyn TurnSink, ctx: &TurnCtx<'_>, now: OffsetDateTime, category: &str) {
    let _ = audit(
        sink,
        ctx,
        now,
        EventType::LlmError,
        error_payload(ctx, category),
    );
}

/// Redact the new content of a turn. On a redactor error nothing is sent and
/// no `out` line is written; `llm.error` with category `redaction` is.
pub fn redact_turn(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    redactor: &dyn Redactor,
    raw: &str,
) -> Result<String, Refusal> {
    redactor
        .redact(raw)
        .map_err(|_: RedactError| refuse_redaction(sink, ctx, now))
}

/// For a redactor that could not be built (vault locked): same outcome as a
/// redactor error.
pub fn refuse_redaction(sink: &dyn TurnSink, ctx: &TurnCtx<'_>, now: OffsetDateTime) -> Refusal {
    log_error(sink, ctx, now, "redaction");
    Refusal::Redaction
}

/// Last step before the bytes leave: `llm.request` first (RL-10), then the
/// `out` line. `bytes` is the size of the request body, `redaction_hits` the
/// number of replacements. Call after `AuditQueue::flush`.
pub fn start_request(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    body: &Value,
    bytes: usize,
    redaction_hits: usize,
    secrets: &[&str],
) -> Result<Started, Refusal> {
    // Redaction missed a credential value: treat it as a redaction failure.
    if serux_store::chat::holds_secret(body, secrets) {
        log_error(sink, ctx, now, "redaction");
        return Err(Refusal::Credential);
    }
    let payload = json!({
        "endpoint_id": ctx.endpoint_id,
        "model": ctx.model,
        "bytes": bytes,
        "redaction_hits": redaction_hits,
        "turn": turn_payload(ctx),
        "purpose": ctx.purpose,
    });
    audit(sink, ctx, now, EventType::LlmRequest, payload).map_err(|_| Refusal::Audit)?;
    let record = ChatRecord::Out {
        prompt_version: ctx.prompt_version,
        body,
    };
    match sink.put_chat(ctx.device, &turn_of(ctx, now), &record, secrets) {
        Ok(()) => Ok(Started { chat_logged: true }),
        Err(ChatWriteError::Credential) => Err(Refusal::Credential),
        Err(_) => Ok(Started { chat_logged: false }),
    }
}

/// `attachment.added`: a file the person attached goes out with a message for
/// the first time in this conversation (DESIGN.md 4.17.5). The payload is the
/// token, the base name, the size and the line count; never a path. Written
/// before the request, so a failure refuses the send (RL-10).
pub fn attachment_added(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    id: &str,
    name: &str,
    bytes: u64,
    lines: u64,
) -> Result<(), Refusal> {
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::AttachmentAdded,
        actor: Actor::User,
        payload: json!({
            "attachment_id": id,
            "name": name,
            "bytes": bytes,
            "lines": lines,
        }),
    };
    AuditSink::append(sink, ctx.device, entry).map_err(|_| Refusal::Audit)
}

/// What an image audit says about one image. No path, no pixels.
pub struct ImageFacts<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub media_type: &'a str,
    pub bytes: u64,
    pub sha256: &'a str,
}

fn image_payload(image: &ImageFacts<'_>) -> Value {
    json!({
        "attachment_id": image.id,
        "name": image.name,
        "kind": "image",
        "media_type": image.media_type,
        "bytes": image.bytes,
        "sha256": image.sha256,
    })
}

/// `attachment.added` for an image: the first time it goes out in this
/// conversation (DESIGN.md 4.17.5, ADR-0063 I5).
pub fn image_added(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    image: &ImageFacts<'_>,
) -> Result<(), Refusal> {
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::AttachmentAdded,
        actor: Actor::User,
        payload: image_payload(image),
    };
    AuditSink::append(sink, ctx.device, entry).map_err(|_| Refusal::Audit)
}

/// `attachment.sent`: this image is in the request that is about to go to this
/// endpoint and model. Written before the request, so a failure refuses the
/// send (RL-10).
pub fn image_sent(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    image: &ImageFacts<'_>,
) -> Result<(), Refusal> {
    let mut payload = image_payload(image);
    payload["endpoint_id"] = json!(ctx.endpoint_id);
    payload["model"] = json!(ctx.model);
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::AttachmentSent,
        actor: Actor::User,
        payload,
    };
    AuditSink::append(sink, ctx.device, entry).map_err(|_| Refusal::Audit)
}

/// What `skill.loaded` records about one file (DESIGN.md 4.13.4). The path is
/// never part of it: the Skill directory name is the name, the file is relative.
pub struct SkillFacts<'a> {
    pub conversation: &'a str,
    pub name: &'a str,
    pub version: Option<&'a str>,
    /// `personal` or `builtin`.
    pub source: &'a str,
    pub file: &'a str,
    /// The file as read; only its SHA-256 is written.
    pub content: &'a [u8],
    /// `ai` or `user`.
    pub via: &'a str,
}

/// `skill.loaded`: one Skill file is about to go to the model. Written before
/// the content is handed on, so a failure refuses the load (RL-10). The
/// actor is the person for `/<name>` and the AI for `load_skill`.
pub fn skill_loaded(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    facts: &SkillFacts<'_>,
) -> Result<(), Refusal> {
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::SkillLoaded,
        actor: if facts.via == "user" {
            Actor::User
        } else {
            Actor::Ai
        },
        payload: json!({
            "name": facts.name,
            "version": facts.version,
            "source": facts.source,
            "file": facts.file,
            "sha256": serux_store::attach_image::sha256_hex(facts.content),
            "via": facts.via,
            "conversation_id": facts.conversation,
        }),
    };
    AuditSink::append(sink, ctx.device, entry).map_err(|_| Refusal::Audit)
}

/// `pdf.read`: `read_pdf` is about to give text to the model (DESIGN.md 4.17.6,
/// ADR-0070). Written before the text goes back, so a failure refuses the read
/// (RL-10). Holds no path and no text.
pub fn pdf_read(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    conversation: &str,
    facts: &serux_agent::tools::PdfAuditFacts,
) -> Result<(), Refusal> {
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::PdfRead,
        actor: Actor::Ai,
        payload: json!({
            "sha256": facts.sha256,
            "pages": facts.pages,
            "returned": facts.returned,
            "bytes": facts.bytes,
            "ok": facts.ok,
            "no_text_layer": facts.no_text_layer,
            "extract_failed": facts.extract_failed,
            "rendered": facts.rendered,
            "endpoint_id": ctx.endpoint_id,
            "model": ctx.model,
            "conversation_id": conversation,
            "redaction": "credentials_only",
        }),
    };
    AuditSink::append(sink, ctx.device, entry).map_err(|_| Refusal::Audit)
}

/// `question.answered`: an `ask_user` card ended (DESIGN.md 4.9.16, 4.13.4). The
/// payload holds ids and counts only; the questions and the answers are in
/// `chat.jsonl`. Written before the result goes back to the model, so a failure
/// refuses the answer and the card stays open (RL-10). The actor is the person,
/// also for a card their stop closed.
pub fn question_answered(
    sink: &dyn AuditSink,
    device: &str,
    now: OffsetDateTime,
    record: &QuestionRecord,
) -> Result<(), Refusal> {
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::QuestionAnswered,
        actor: Actor::User,
        payload: json!({
            "conversation_id": record.conversation,
            "question_count": record.question_count,
            "state": record.state.as_str(),
            "answered_count": record.answered_count,
        }),
    };
    AuditSink::append(sink, device, entry).map_err(|_| Refusal::Audit)
}

/// `todo.updated`: the task list changed (DESIGN.md 4.9.17 (e), 4.13.4). The
/// payload holds the conversation id and counts only; the task text stays in
/// `chat.jsonl`. Written before the result goes back to the model, so a failure
/// refuses the update (RL-10).
pub fn todo_updated(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    conversation: &str,
    counts: &serux_agent::ports::TodoCounts,
) -> Result<(), Refusal> {
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::TodoUpdated,
        actor: Actor::Ai,
        payload: json!({
            "conversation_id": conversation,
            "total": counts.total,
            "pending": counts.pending,
            "in_progress": counts.in_progress,
            "completed": counts.completed,
        }),
    };
    AuditSink::append(sink, ctx.device, entry).map_err(|_| Refusal::Audit)
}

/// `side_question.asked`: a `/aside` request is about to go to the model
/// (DESIGN.md 4.9.17 (f), 4.13.4). It takes the place of `llm.request` for the
/// side question, and writes no `chat.jsonl` line, so the main conversation's
/// record stays as it was. The payload has the size of the question and no
/// text. Written before the request leaves, so a failure refuses it (RL-10).
pub fn side_question_asked(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    conversation: &str,
    question_chars: usize,
) -> Result<(), Refusal> {
    let payload = json!({
        "conversation_id": conversation,
        "endpoint_id": ctx.endpoint_id,
        "model": ctx.model,
        "question_chars": question_chars,
        "origin": "aside",
    });
    audit(sink, ctx, now, EventType::SideQuestionAsked, payload).map_err(|_| Refusal::Audit)
}

/// `llm.request` of a Skill draft (DESIGN.md 4.9.7, ADR-0074 D12): `turn` is
/// null and `purpose` is `skill_draft`; no `chat.jsonl` line is written. A
/// credential value the redactor missed is a redaction failure and nothing is
/// sent (RL-08). Written before the request leaves, so a failure refuses it
/// (RL-10).
pub fn skill_draft_request(
    sink: &dyn AuditSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    body: &Value,
    bytes: usize,
    redaction_hits: usize,
    secrets: &[&str],
) -> Result<(), Refusal> {
    if serux_store::chat::holds_secret(body, secrets) {
        skill_draft_error(sink, ctx, now, "redaction");
        return Err(Refusal::Credential);
    }
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::LlmRequest,
        actor: Actor::Ai,
        payload: json!({
            "endpoint_id": ctx.endpoint_id,
            "model": ctx.model,
            "bytes": bytes,
            "redaction_hits": redaction_hits,
            "turn": Value::Null,
            "purpose": ctx.purpose,
        }),
    };
    AuditSink::append(sink, ctx.device, entry).map_err(|_| Refusal::Audit)
}

/// `llm.error` of a Skill draft: a category only, `turn` null and `purpose`
/// `skill_draft` (ADR-0074). A failure to write it changes nothing else.
pub fn skill_draft_error(
    sink: &dyn AuditSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    category: &str,
) {
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::LlmError,
        actor: Actor::Ai,
        payload: error_payload(ctx, category),
    };
    let _ = AuditSink::append(sink, ctx.device, entry);
}

/// `skill_draft.generated`: the model returned a draft clean of known
/// credentials (ADR-0074). Written before the draft is shown, so a failure
/// keeps it hidden (RL-10). No text of the draft.
pub fn skill_draft_generated(
    sink: &dyn AuditSink,
    device: &str,
    now: OffsetDateTime,
    conversation: &str,
    name: Option<&str>,
    turns: usize,
) -> Result<(), Refusal> {
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::SkillDraftGenerated,
        actor: Actor::User,
        payload: json!({
            "conversation_id": conversation,
            "source": "conversation",
            "name": name,
            "turns": turns,
        }),
    };
    AuditSink::append(sink, device, entry).map_err(|_| Refusal::Audit)
}

/// The facts of one `skill.saved` audit line (ADR-0074 D18).
pub struct SkillSaved<'a> {
    pub conversation: &'a str,
    pub name: &'a str,
    pub version: Option<&'a str>,
    pub bytes: usize,
    pub sha256: &'a str,
    pub replaced: &'a str,
}

/// `skill.saved`: one square of a personal Skill is about to be written
/// (ADR-0074 D18). Written before the file, so a failure leaves it unwritten
/// (RL-10). No text and no path.
pub fn skill_saved(
    sink: &dyn AuditSink,
    device: &str,
    now: OffsetDateTime,
    fact: SkillSaved<'_>,
) -> Result<(), Refusal> {
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::SkillSaved,
        actor: Actor::User,
        payload: json!({
            "conversation_id": fact.conversation,
            "name": fact.name,
            "version": fact.version,
            "bytes": fact.bytes,
            "sha256": fact.sha256,
            "replaced": fact.replaced,
        }),
    };
    AuditSink::append(sink, device, entry).map_err(|_| Refusal::Audit)
}

/// The facts of one `skill.exported` audit line (ADR-0074 D23).
pub struct SkillExported<'a> {
    pub conversation: &'a str,
    pub name: &'a str,
    pub version: Option<&'a str>,
    pub target: &'a str,
    pub files: usize,
    pub bytes: usize,
    pub replaced: bool,
}

/// `skill.exported`: a saved personal Skill is about to be copied to another
/// platform's folder (ADR-0074 D23). Written before the copy, so a failure
/// leaves the target alone (RL-10). `target` is the platform name or
/// `folder`, never a path.
pub fn skill_exported(
    sink: &dyn AuditSink,
    device: &str,
    now: OffsetDateTime,
    fact: SkillExported<'_>,
) -> Result<(), Refusal> {
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::SkillExported,
        actor: Actor::User,
        payload: json!({
            "conversation_id": fact.conversation,
            "name": fact.name,
            "version": fact.version,
            "target": fact.target,
            "files": fact.files,
            "bytes": fact.bytes,
            "replaced": fact.replaced,
        }),
    };
    AuditSink::append(sink, device, entry).map_err(|_| Refusal::Audit)
}

fn turn_of<'a>(ctx: &TurnCtx<'a>, now: OffsetDateTime) -> ChatTurn<'a> {
    ChatTurn {
        ts: now,
        turn: ctx.turn,
        endpoint: ctx.endpoint_id,
        model: ctx.model,
    }
}

/// The `in` line: complete content blocks and usage. A failure here only
/// warns; the caller keeps the answer.
pub fn record_response(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    body: &Value,
    usage: Option<&Value>,
    secrets: &[&str],
) -> Result<(), ChatWriteError> {
    let record = ChatRecord::In { body, usage };
    sink.put_chat(ctx.device, &turn_of(ctx, now), &record, secrets)
}

/// The stored form of a successful `read_pdf` result: facts about the text, not
/// the text (DESIGN.md 4.17.6, AC-232). `None` for any other tool result.
///
/// Only a result that starts with the `<pdf_text` wrapper counts. Device output
/// is wrapped in `<device_output>`, so text that merely contains the marker is
/// not mistaken for a PDF read. `content` keeps one fixed sentence so resume
/// and the model history read the line like any other result.
pub fn pdf_placeholder(body: &Value) -> Option<Value> {
    if body["is_error"].as_bool().unwrap_or(false) {
        return None;
    }
    let content = body["content"].as_str()?;
    let head = content.split_once('\n').map(|(h, _)| h)?;
    if !head.starts_with("<pdf_text token=\"") {
        return None;
    }
    let pages = head
        .split_once("pages=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map_or("", |(p, _)| p);
    Some(json!({
        "call_id": body["call_id"],
        "content": serux_agent::resume::PDF_NOT_KEPT,
        "is_error": false,
        "kind": "pdf_text",
        "sha256": serux_store::attach_image::sha256_hex(content.as_bytes()),
        "pages": pages,
        "bytes": content.len(),
    }))
}

/// The `note` that says page images of a PDF read went to the model (DESIGN.md
/// 4.17.6, AC-232). Each page is kept by name, hash and size, never by pixels, so a
/// resumed conversation can say the pages were there. An older reader skips a note
/// it does not know.
pub fn pdf_page_images_note(call_id: &str, images: &[serux_llm::ImageBlock]) -> Value {
    let pages: Vec<Value> = images
        .iter()
        .map(|i| json!({"name": i.name, "sha256": i.sha256, "bytes": i.bytes}))
        .collect();
    json!({"what": "pdf_page_image", "call_id": call_id, "pages": pages})
}

/// Write that note. A failure only warns.
pub fn record_pdf_images(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    call_id: &str,
    images: &[serux_llm::ImageBlock],
) {
    let body = pdf_page_images_note(call_id, images);
    let record = ChatRecord::Note { body: &body };
    let _ = sink.put_chat(ctx.device, &turn_of(ctx, now), &record, &[]);
}

/// The `tool` line of one result. A failure only warns.
pub fn record_tool(
    sink: &dyn TurnSink,
    ctx: &TurnCtx<'_>,
    now: OffsetDateTime,
    body: &Value,
    secrets: &[&str],
) {
    let kept = pdf_placeholder(body);
    let record = ChatRecord::Tool {
        body: kept.as_ref().unwrap_or(body),
    };
    let _ = sink.put_chat(ctx.device, &turn_of(ctx, now), &record, secrets);
}

/// A failed request: `llm.error` with a category, never the response body.
pub fn record_error(sink: &dyn TurnSink, ctx: &TurnCtx<'_>, now: OffsetDateTime, error: &LlmError) {
    log_error(sink, ctx, now, category_of(error));
}

/// Error category written to `llm.error`.
pub fn category_of(error: &LlmError) -> &'static str {
    match error {
        LlmError::Network => "network",
        LlmError::Timeout => "timeout",
        LlmError::Auth => "auth",
        LlmError::RateLimited { .. } => "rate_limited",
        LlmError::Server(_) => "server",
        LlmError::Refusal => "refusal",
        LlmError::InvalidRequest => "invalid_request",
        LlmError::NotFound => "not_found",
        LlmError::ContextOverflow => "context_overflow",
        LlmError::EgressDenied => "egress_denied",
        LlmError::Protocol(_) => "protocol",
    }
}

impl ChatSink for crate::device_session::DeviceSessions {
    fn put_chat(
        &self,
        device: &str,
        turn: &ChatTurn<'_>,
        record: &ChatRecord<'_>,
        secrets: &[&str],
    ) -> Result<(), ChatWriteError> {
        self.append_chat(device, turn, record, secrets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_session::{DeviceSessions, NewConnection};
    use serux_agent::redact::{CustomMap, FaultSwitch, RedactorConfig, TextRedactor};
    use serux_store::meta::{ConnectionConfig, DeviceSnapshot};
    use serux_store::recover::EVENTS_FILE;
    use serux_types::event::AuditEvent;
    use serux_types::ids::DeviceId;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use time::macros::datetime;

    const SECRET: &str = "Canary-Pass-91";

    struct Home(PathBuf);

    impl Home {
        fn new(tag: &str) -> Self {
            let p =
                std::env::temp_dir().join(format!("serux-chatlog-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Home(p)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn now() -> OffsetDateTime {
        datetime!(2026-11-22 09:00:00 UTC)
    }

    fn ctx() -> TurnCtx<'static> {
        TurnCtx {
            device: "thor-a",
            endpoint_id: "lab",
            model: "model-x",
            turn: 1,
            prompt_version: "p1",
            purpose: "turn",
        }
    }

    /// A real session on disk, so the tests read the files back.
    fn open_session(home: &Home) -> (DeviceSessions, PathBuf) {
        let sessions = DeviceSessions::new(home.0.clone());
        let device = DeviceSnapshot {
            id: DeviceId::new("thor-a").unwrap(),
            name: "Thor A".into(),
            model_no: None,
            software_version: None,
            tags: vec![],
        };
        let conn = NewConnection {
            id: "ssh:10-0-0-1".parse().unwrap(),
            display_name: "10.0.0.1".into(),
            config: ConnectionConfig::Ssh {
                host: "10.0.0.1".into(),
                port: 22,
                user: "root".into(),
                auth: "password".into(),
            },
        };
        let dir = sessions.open(&device, conn, now()).unwrap();
        (sessions, dir)
    }

    fn events(dir: &Path) -> Vec<AuditEvent> {
        std::fs::read_to_string(dir.join(EVENTS_FILE))
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn chat(dir: &Path) -> Vec<Value> {
        match std::fs::read_to_string(dir.join("chat.jsonl")) {
            Ok(t) => t
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    fn redactor(fault: &FaultSwitch) -> TextRedactor {
        TextRedactor::new(Vec::new(), RedactorConfig::default(), CustomMap::new())
            .unwrap()
            .with_fault(fault.clone())
    }

    fn body(text: &str) -> Value {
        json!([{"role": "user", "content": text}])
    }

    /// Records the order of writes; each kind can be made to fail.
    #[derive(Default)]
    struct Fake {
        log: Mutex<Vec<String>>,
        audit_fails: bool,
        attach_audit_fails: bool,
        chat_fails: bool,
        payloads: Mutex<Vec<(EventType, Actor, Value)>>,
    }

    impl AuditSink for Fake {
        fn append(&self, _: &str, entry: AuditEntry) -> Result<(), AuditError> {
            if self.audit_fails && entry.event_type == EventType::LlmRequest {
                return Err(AuditError::Failed);
            }
            let attach = matches!(
                entry.event_type,
                EventType::AttachmentAdded
                    | EventType::AttachmentSent
                    | EventType::SkillLoaded
                    | EventType::QuestionAnswered
                    | EventType::SideQuestionAsked
            );
            if self.attach_audit_fails && attach {
                return Err(AuditError::Failed);
            }
            self.log
                .lock()
                .unwrap()
                .push(format!("{:?}", entry.event_type));
            self.payloads
                .lock()
                .unwrap()
                .push((entry.event_type, entry.actor, entry.payload));
            Ok(())
        }
    }

    impl ChatSink for Fake {
        fn put_chat(
            &self,
            _: &str,
            _: &ChatTurn<'_>,
            record: &ChatRecord<'_>,
            _: &[&str],
        ) -> Result<(), ChatWriteError> {
            if self.chat_fails {
                return Err(ChatWriteError::Failed);
            }
            let kind = if matches!(record, ChatRecord::Out { .. }) {
                "out"
            } else {
                "in"
            };
            self.log.lock().unwrap().push(kind.to_owned());
            Ok(())
        }
    }

    #[test]
    fn chat_log_redactor_fault_sends_nothing_and_logs_no_out_line() {
        let home = Home::new("fault");
        let (sessions, dir) = open_session(&home);
        let fault = FaultSwitch::new();
        fault.set(true);

        let refused = redact_turn(&sessions, &ctx(), now(), &redactor(&fault), "show ip");

        assert_eq!(refused, Err(Refusal::Redaction));
        assert_eq!(refused.unwrap_err().code(), "redaction");
        assert!(chat(&dir).iter().all(|l| l["kind"] != "out"));
        let ev = events(&dir);
        assert!(ev.iter().all(|e| e.event_type != EventType::LlmRequest));
        let err = ev
            .iter()
            .find(|e| e.event_type == EventType::LlmError)
            .unwrap();
        assert_eq!(err.payload["category"], "redaction");
        assert!(!err.payload.to_string().contains("show ip"));
    }

    #[test]
    fn chat_log_a_redactor_that_could_not_be_built_is_refused_the_same_way() {
        let home = Home::new("vault");
        let (sessions, dir) = open_session(&home);

        let r = refuse_redaction(&sessions, &ctx(), now());

        assert_eq!(r, Refusal::Redaction);
        let ev = events(&dir);
        assert_eq!(ev.last().unwrap().event_type, EventType::LlmError);
        assert_eq!(ev.last().unwrap().payload["category"], "redaction");
    }

    #[test]
    fn chat_log_a_normal_turn_writes_request_event_then_out_then_in() {
        let home = Home::new("turn");
        let (sessions, dir) = open_session(&home);
        let fault = FaultSwitch::new();

        let text = redact_turn(
            &sessions,
            &ctx(),
            now(),
            &redactor(&fault),
            "password: Canary-Pass-91",
        )
        .unwrap();
        assert!(!text.contains(SECRET));
        let b = body(&text);
        let started = start_request(&sessions, &ctx(), now(), &b, 321, 1, &[SECRET]).unwrap();
        let usage = json!({"input_tokens": 5});
        let blocks = json!([{"type": "text", "text": "done"}]);
        record_response(&sessions, &ctx(), now(), &blocks, Some(&usage), &[SECRET]).unwrap();

        assert!(started.chat_logged);
        let req = events(&dir)
            .into_iter()
            .find(|e| e.event_type == EventType::LlmRequest)
            .unwrap();
        assert_eq!(
            req.payload,
            json!({"endpoint_id": "lab", "model": "model-x", "bytes": 321,
                   "redaction_hits": 1, "turn": 1, "purpose": "turn"})
        );
        let lines = chat(&dir);
        assert_eq!(lines[0]["kind"], "out");
        assert_eq!(lines[0]["prompt_version"], "p1");
        assert_eq!(lines[0]["body"], b);
        assert_eq!(lines[1]["kind"], "in");
        assert_eq!(lines[1]["usage"], usage);
        let all = std::fs::read_to_string(dir.join("chat.jsonl")).unwrap();
        assert!(!all.contains(SECRET));
    }

    #[test]
    fn chat_log_the_audit_event_is_written_before_the_out_line() {
        let fake = Fake::default();

        start_request(&fake, &ctx(), now(), &body("x"), 1, 0, &[]).unwrap();

        assert_eq!(*fake.log.lock().unwrap(), ["LlmRequest", "out"]);
    }

    #[test]
    fn chat_log_an_attached_file_is_audited_by_the_person_with_facts_and_no_path() {
        let fake = Fake::default();

        attachment_added(&fake, &ctx(), now(), "tok-1", "boot.log", 2048, 31).unwrap();

        let (kind, actor, payload) = fake.payloads.lock().unwrap()[0].clone();
        assert_eq!(kind, EventType::AttachmentAdded);
        assert_eq!(actor, Actor::User);
        assert_eq!(
            payload,
            json!({"attachment_id": "tok-1", "name": "boot.log", "bytes": 2048, "lines": 31})
        );
    }

    fn skill_facts<'a>(via: &'a str, content: &'a [u8]) -> SkillFacts<'a> {
        SkillFacts {
            conversation: "c-1",
            name: "flash-check",
            version: Some("1.0.0"),
            source: "personal",
            file: "references/notes.md",
            content,
            via,
        }
    }

    #[test]
    fn chat_log_a_loaded_skill_is_audited_with_the_hash_of_the_file_and_no_path() {
        let fake = Fake::default();

        skill_loaded(&fake, &ctx(), now(), &skill_facts("ai", b"abc")).unwrap();

        let (kind, actor, payload) = fake.payloads.lock().unwrap()[0].clone();
        assert_eq!(kind, EventType::SkillLoaded);
        assert_eq!(actor, Actor::Ai);
        assert_eq!(
            payload,
            json!({
                "name": "flash-check", "version": "1.0.0", "source": "personal",
                "file": "references/notes.md",
                "sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                "via": "ai", "conversation_id": "c-1",
            })
        );
    }

    #[test]
    fn chat_log_a_skill_the_person_chose_is_audited_as_the_person() {
        let fake = Fake::default();

        skill_loaded(&fake, &ctx(), now(), &skill_facts("user", b"x")).unwrap();

        assert_eq!(fake.payloads.lock().unwrap()[0].1, Actor::User);
    }

    #[test]
    fn chat_log_a_skill_without_a_version_writes_null_and_a_failed_write_refuses() {
        let fake = Fake::default();
        let mut facts = skill_facts("ai", b"x");
        facts.version = None;
        skill_loaded(&fake, &ctx(), now(), &facts).unwrap();
        assert_eq!(fake.payloads.lock().unwrap()[0].2["version"], Value::Null);

        let failing = Fake {
            attach_audit_fails: true,
            ..Fake::default()
        };
        assert_eq!(
            skill_loaded(&failing, &ctx(), now(), &facts),
            Err(Refusal::Audit)
        );
    }

    #[test]
    fn chat_log_a_side_question_audit_has_counts_and_no_text() {
        let fake = Fake::default();

        side_question_asked(&fake, &ctx(), now(), "c-1", 42).unwrap();

        let rows = fake.payloads.lock().unwrap();
        let (_, _, payload) = &rows[0];
        assert_eq!(payload["question_chars"], 42);
        assert_eq!(payload["origin"], "aside");
        assert_eq!(payload["conversation_id"], "c-1");
        assert_eq!(payload.as_object().unwrap().len(), 5);
        assert_eq!(
            *fake.log.lock().unwrap(),
            ["SideQuestionAsked"],
            "no chat line"
        );
    }

    #[test]
    fn chat_log_a_side_question_that_cannot_be_audited_is_refused() {
        let failing = Fake {
            attach_audit_fails: true,
            ..Fake::default()
        };
        assert_eq!(
            side_question_asked(&failing, &ctx(), now(), "c-1", 1),
            Err(Refusal::Audit)
        );
    }

    fn question_record(state: serux_agent::question::QuestionState) -> QuestionRecord {
        QuestionRecord {
            conversation: "c-1".to_owned(),
            device: Some("thor-a".to_owned()),
            question_count: 3,
            state,
            answered_count: 2,
        }
    }

    #[test]
    fn chat_log_an_answered_question_is_audited_with_counts_and_no_text() {
        use serux_agent::question::QuestionState;
        let fake = Fake::default();

        question_answered(
            &fake,
            "thor-a",
            now(),
            &question_record(QuestionState::Answered),
        )
        .unwrap();

        let (kind, actor, payload) = fake.payloads.lock().unwrap()[0].clone();
        assert_eq!(kind, EventType::QuestionAnswered);
        assert_eq!(actor, Actor::User);
        assert_eq!(
            payload,
            json!({"conversation_id": "c-1", "question_count": 3,
                "state": "answered", "answered_count": 2})
        );
    }

    #[test]
    fn chat_log_each_ending_of_a_question_has_its_state_name() {
        use serux_agent::question::QuestionState;
        let fake = Fake::default();

        for state in [
            QuestionState::Skipped,
            QuestionState::Stopped,
            QuestionState::Superseded,
        ] {
            question_answered(&fake, "thor-a", now(), &question_record(state)).unwrap();
        }

        let states: Vec<Value> = fake
            .payloads
            .lock()
            .unwrap()
            .iter()
            .map(|p| p.2["state"].clone())
            .collect();
        assert_eq!(states, ["skipped", "stopped", "superseded"]);
    }

    #[test]
    fn chat_log_a_question_event_that_cannot_be_written_is_refused() {
        use serux_agent::question::QuestionState;
        let failing = Fake {
            attach_audit_fails: true,
            ..Fake::default()
        };

        let r = question_answered(
            &failing,
            "thor-a",
            now(),
            &question_record(QuestionState::Answered),
        );

        assert_eq!(r, Err(Refusal::Audit));
    }

    #[test]
    fn chat_log_when_the_attachment_event_cannot_be_written_it_is_refused() {
        let fake = Fake {
            attach_audit_fails: true,
            ..Fake::default()
        };

        let r = attachment_added(&fake, &ctx(), now(), "t", "a.log", 1, 1);

        assert_eq!(r, Err(Refusal::Audit));
        assert!(fake.log.lock().unwrap().is_empty());
    }

    fn facts() -> ImageFacts<'static> {
        ImageFacts {
            id: "tok-2",
            name: "shot.png",
            media_type: "image/png",
            bytes: 4096,
            sha256: "ab",
        }
    }

    #[test]
    fn chat_log_an_image_is_audited_as_added_and_as_sent_to_that_model() {
        let fake = Fake::default();

        image_added(&fake, &ctx(), now(), &facts()).unwrap();
        image_sent(&fake, &ctx(), now(), &facts()).unwrap();

        let rows = fake.payloads.lock().unwrap().clone();
        assert_eq!(rows[0].0, EventType::AttachmentAdded);
        assert_eq!(rows[1].0, EventType::AttachmentSent);
        assert_eq!(rows[0].2["kind"], "image");
        assert_eq!(rows[0].2["sha256"], "ab");
        assert_eq!(rows[1].2["endpoint_id"], "lab");
        assert_eq!(rows[1].2["model"], "model-x");
        assert!(rows[0].2.get("endpoint_id").is_none());
    }

    #[test]
    fn chat_log_when_an_image_event_cannot_be_written_it_is_refused() {
        let fake = Fake {
            attach_audit_fails: true,
            ..Fake::default()
        };

        assert_eq!(
            image_added(&fake, &ctx(), now(), &facts()),
            Err(Refusal::Audit)
        );
        assert_eq!(
            image_sent(&fake, &ctx(), now(), &facts()),
            Err(Refusal::Audit)
        );
        assert!(fake.log.lock().unwrap().is_empty());
    }

    #[test]
    fn chat_log_when_the_audit_event_cannot_be_written_nothing_is_sent_or_logged() {
        let fake = Fake {
            audit_fails: true,
            ..Fake::default()
        };

        let r = start_request(&fake, &ctx(), now(), &body("x"), 1, 0, &[]);

        assert_eq!(r, Err(Refusal::Audit));
        assert!(fake.log.lock().unwrap().iter().all(|k| k != "out"));
    }

    #[test]
    fn chat_log_a_device_without_a_session_is_refused() {
        let home = Home::new("nosession");
        let sessions = DeviceSessions::new(home.0.clone());

        let r = start_request(&sessions, &ctx(), now(), &body("x"), 1, 0, &[]);

        assert_eq!(r, Err(Refusal::Audit));
    }

    #[test]
    fn chat_log_a_credential_left_in_the_content_stops_the_request() {
        let home = Home::new("leak");
        let (sessions, dir) = open_session(&home);

        let r = start_request(&sessions, &ctx(), now(), &body(SECRET), 9, 0, &[SECRET]);

        assert_eq!(r, Err(Refusal::Credential));
        assert!(chat(&dir).is_empty());
        let ev = events(&dir);
        assert!(ev.iter().all(|e| e.event_type != EventType::LlmRequest));
        let err = ev
            .iter()
            .find(|e| e.event_type == EventType::LlmError)
            .unwrap();
        assert_eq!(err.payload["category"], "redaction");
        let raw = std::fs::read_to_string(dir.join(EVENTS_FILE)).unwrap();
        assert!(!raw.contains(SECRET));
    }

    #[test]
    fn chat_log_a_failed_chat_write_only_warns() {
        let fake = Fake {
            chat_fails: true,
            ..Fake::default()
        };

        let r = start_request(&fake, &ctx(), now(), &body("x"), 1, 0, &[]);

        assert_eq!(r, Ok(Started { chat_logged: false }));
    }

    #[test]
    fn chat_log_an_error_event_has_a_category_and_no_body() {
        let home = Home::new("error");
        let (sessions, dir) = open_session(&home);

        record_error(&sessions, &ctx(), now(), &LlmError::Auth);
        record_error(
            &sessions,
            &ctx(),
            now(),
            &LlmError::RateLimited {
                retry_after_s: Some(3),
            },
        );

        let ev = events(&dir);
        let errs: Vec<_> = ev
            .iter()
            .filter(|e| e.event_type == EventType::LlmError)
            .collect();
        assert_eq!(errs[0].payload["category"], "auth");
        assert_eq!(errs[1].payload["category"], "rate_limited");
        assert_eq!(errs[0].payload["endpoint_id"], "lab");
        assert!(errs[0].payload.get("body").is_none());
    }

    #[test]
    fn chat_log_every_error_has_its_own_category() {
        let all = [
            LlmError::Network,
            LlmError::Timeout,
            LlmError::Auth,
            LlmError::RateLimited {
                retry_after_s: None,
            },
            LlmError::Server(500),
            LlmError::Refusal,
            LlmError::InvalidRequest,
            LlmError::NotFound,
            LlmError::ContextOverflow,
            LlmError::EgressDenied,
            LlmError::Protocol("x"),
        ];
        let mut names: Vec<_> = all.iter().map(category_of).collect();
        names.sort_unstable();
        names.dedup();

        assert_eq!(names.len(), all.len());
        assert!(names.iter().all(|n| !n.is_empty()));
    }

    const PDF_RESULT: &str = "<pdf_text token=\"pdf-a1\" pages=\"3-5\" untrusted=\"true\">\n\
        3 pages: 3 ok\nthe quick brown fox\n</pdf_text>";

    #[test]
    fn chat_log_a_pdf_result_is_stored_as_a_placeholder_without_its_text() {
        let body = json!({"call_id": "t1", "content": PDF_RESULT, "is_error": false});

        let stored = pdf_placeholder(&body).expect("a pdf result");

        assert_eq!(stored["call_id"], "t1");
        assert_eq!(stored["is_error"], false);
        assert_eq!(stored["kind"], "pdf_text");
        assert_eq!(stored["pages"], "3-5");
        assert_eq!(stored["bytes"], PDF_RESULT.len());
        assert_eq!(
            stored["sha256"],
            serux_store::attach_image::sha256_hex(PDF_RESULT.as_bytes())
        );
        assert!(!stored.to_string().contains("quick brown fox"));
        // The model's history gets one fixed sentence, never the text.
        assert_eq!(stored["content"], serux_agent::resume::PDF_NOT_KEPT);
    }

    #[test]
    fn chat_log_page_images_are_noted_by_name_hash_and_size_and_never_by_pixels() {
        let image = |n: u32| serux_llm::ImageBlock {
            id: format!("pdf-a1-p{n}"),
            name: format!("page-{n}.png"),
            media_type: "image/png".into(),
            bytes: 42,
            sha256: "ab".repeat(32),
            tokens: 100,
            data: "SECRETPIXELS".into(),
        };

        let note = pdf_page_images_note("t1", &[image(2), image(3)]);

        assert_eq!(note["what"], "pdf_page_image");
        assert_eq!(note["call_id"], "t1");
        assert_eq!(note["pages"].as_array().map(Vec::len), Some(2));
        assert_eq!(note["pages"][0]["name"], "page-2.png");
        assert_eq!(note["pages"][0]["sha256"], "ab".repeat(32));
        assert_eq!(note["pages"][0]["bytes"], 42);
        assert!(!note.to_string().contains("SECRETPIXELS"));
    }

    #[test]
    fn chat_log_other_tool_results_and_pdf_errors_are_stored_unchanged() {
        let plain = json!({"call_id": "t2", "content": "ok", "is_error": false});
        let failed = json!({
            "call_id": "t3",
            "content": "<pdf_text token=\"x\" pages=\"1\">",
            "is_error": true,
        });
        // A device that printed the marker is not a PDF read: only the start counts.
        let echoed = json!({"call_id": "t4", "content": "x <pdf_text token=\"a\" pages=\"1\">", "is_error": false});

        assert!(pdf_placeholder(&plain).is_none());
        assert!(pdf_placeholder(&failed).is_none());
        assert!(pdf_placeholder(&echoed).is_none());
    }
}
