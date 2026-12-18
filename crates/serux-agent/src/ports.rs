//! What the conversation needs from the outside (DESIGN.md 4.9.9). `serux-agent`
//! does no file or network I/O of its own: the app implements these.
//!
//! One turn calls them in this order, and the order is the contract:
//! redact (nothing is sent if that fails), `flush_queued` (audit events that
//! waited for a conversation directory, RL-10), `start_request` (audit first),
//! then the adapter, then `record_response` or `record_error`.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use serux_llm::{Adapter, Egress, KeyProvider, LlmError, Redactor};

use crate::events::{AiEvent, Reference};
use crate::prompt::ContextInfo;
use crate::skills::SkillCatalog;
use crate::state::EndpointRef;
use crate::tools::ToolEnv;
use crate::web::WebEnv;

/// Which turn of which conversation (and device, when there is one), to which
/// endpoint and model.
#[derive(Debug, Clone)]
pub struct TurnCtx {
    pub conversation: String,
    pub device: Option<String>,
    pub endpoint_id: String,
    pub model: String,
    pub turn: u64,
    pub prompt_version: &'static str,
    /// The message of this turn quotes a local terminal (DESIGN.md 4.17.4). The
    /// app then also redacts every saved device password (ADR-0050 S8).
    pub quotes: bool,
    /// The model of this turn takes images (ADR-0063 I3).
    pub vision: bool,
}

/// Why a request must not go out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The redactor failed or could not be built (RL-08).
    Redaction,
    /// The audit event could not be written (RL-10).
    Audit,
    /// The content still held a credential value after redaction.
    Credential,
    /// The endpoint or the device is no longer there.
    Unavailable,
}

/// The per-request side of the app: holds this request's redactor (and the
/// credential values it was built from) and drops them with the request.
pub trait TurnPort: Send + Sync {
    /// Redacts text. A failure is written to the audit log by the implementation
    /// (`llm.error`, category `redaction`) and the caller sends nothing.
    fn redactor(&self) -> &dyn Redactor;
    /// Writes the audit events that were queued while no conversation
    /// directory existed. A failure means nothing is sent (RL-10).
    fn flush_queued(&self) -> Result<(), Refusal>;
    /// Last step before the bytes leave: `llm.request` first, then the `out`
    /// line. `body` is the new wire content, `bytes` the size of the request.
    fn start_request(&self, body: &Value, bytes: usize) -> Result<(), Refusal>;
    /// Audit the files this message carries, before its request starts: one
    /// `attachment.added` per file the first time it goes out in this
    /// conversation. A failure means nothing is sent (RL-10, DESIGN.md 4.17.5).
    fn audit_attachments(&self, _files: &[crate::file_ref::AttachHead]) -> Result<(), Refusal> {
        Ok(())
    }
    /// Audit the images this request carries, before the request is built:
    /// `attachment.added` the first time an image goes out in this conversation,
    /// and `attachment.sent` for each image in this request. A failure means
    /// nothing is sent (RL-10, ADR-0063 I5).
    fn audit_images(&self, _images: &[serux_llm::ImageBlock]) -> Result<(), Refusal> {
        Ok(())
    }
    /// The page images the person confirmed for `call_id` went into the history
    /// (ADR-0070 G3). The record keeps each page's name and hash, never the pixels,
    /// so a resumed conversation can say an image was there. A failure only warns.
    fn record_pdf_images(&self, _call_id: &str, _images: &[serux_llm::ImageBlock]) {}
    /// The model of this turn takes images (ADR-0063 I3). `read_pdf` with
    /// `render` draws nothing and asks nothing when it does not (ADR-0070 G3).
    fn vision(&self) -> bool {
        false
    }
    /// The `in` line. A failure only warns.
    /// Returns the `seq` the line got, when it was written.
    fn record_response(&self, body: &Value, usage: Option<&Value>) -> Option<u64>;
    /// A tool result that went into the history: the `tool` line. A failure
    /// only warns. Results of calls the person stopped are not recorded; a
    /// resume fills them in (DESIGN.md 4.9.13).
    fn record_tool(&self, call_id: &str, content: &str, is_error: bool);
    /// What the read tools of this turn use: the device's reader, a redactor
    /// built from this turn's credential values, and the turn's stop flag.
    /// A failure means no tool runs (RL-08). The default has no tools.
    fn tool_env(&self, _cancel: Arc<AtomicBool>) -> Result<ToolEnv, Refusal> {
        Err(Refusal::Unavailable)
    }
    /// What the web tools of this turn use: the settings and the backend, the
    /// web tier of the redactor, and the counts of the whole turn (DESIGN.md
    /// 4.9.14). A failure or the default means no web tool runs.
    fn web_env(&self, _cancel: Arc<AtomicBool>) -> Result<WebEnv, Refusal> {
        Err(Refusal::Unavailable)
    }
    /// The person's answer to a web question, to be remembered: a consent for a
    /// service (this device or this conversation), or a domain added to the
    /// allowed list. A failure only means it is not remembered; the call goes on
    /// for this turn.
    fn web_decision(&self, _decision: WebDecision) -> Result<(), Refusal> {
        Ok(())
    }
    /// The Skills on disk now (DESIGN.md 4.9.5). The default has none.
    fn skill_catalog(&self) -> Arc<SkillCatalog> {
        Arc::new(SkillCatalog::default())
    }
    /// Writes `skill.loaded` before the file's content goes anywhere: `Err`
    /// means the content is not returned (RL-10, DESIGN.md 4.13.4).
    fn audit_skill_loaded(&self, _loaded: &SkillLoaded) -> Result<(), Refusal> {
        Ok(())
    }
    /// Writes `todo.updated` (counts only, no task text) before the result of
    /// `update_todos` goes back: `Err` leaves the list unchanged (RL-10, DESIGN.md
    /// 4.9.17 (e)).
    fn audit_todo_updated(&self, _counts: &TodoCounts) -> Result<(), Refusal> {
        Ok(())
    }
    /// `llm.error`: a category, never the response body.
    fn record_error(&self, error: &LlmError);
}

/// One Skill file about to be given to the model: what `skill.loaded` records.
/// `content` is the file as read, so the app can hash its bytes; it is not
/// written to the audit log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillLoaded {
    pub name: String,
    pub version: Option<String>,
    /// `personal` or `builtin`.
    pub source: &'static str,
    /// Relative path inside the Skill directory.
    pub file: String,
    pub content: String,
    /// `ai` (`load_skill`) or `user` (`/<name>`).
    pub via: &'static str,
}

/// What `todo.updated` records: counts only, never the text of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TodoCounts {
    pub total: usize,
    pub pending: usize,
    pub in_progress: usize,
    pub completed: usize,
}

/// What an answer asks the app to remember (DESIGN.md 4.9.14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebDecision {
    ConsentGranted { provider_id: String },
    DomainAdded { domain: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefError {
    /// The record is not there (session gone, line out of range).
    Unavailable,
}

/// The app side: sessions, the device profile, the session record.
pub trait Outbound: Send + Sync {
    /// Start the request side of one turn. Reads the credentials the redactor
    /// needs; a failure means nothing is sent.
    /// Blocking (the credential store): the turn calls it on a blocking thread.
    fn begin_turn(&self, ctx: &TurnCtx) -> Result<Box<dyn TurnPort>, Refusal>;
    /// A turn started without the window's send: a queued message began it
    /// (DESIGN.md 4.9.17 (d)). The app starts its list of the turn's actions over.
    fn turn_started(&self) {}
    /// A redactor for text that is not part of a turn (a resumed history).
    /// Default categories, no custom words. Blocking (the credential store).
    fn resume_redactor(&self) -> Result<Box<dyn Redactor>, Refusal>;
    /// The Skills on disk now, for the list in `<serux_context>` and for
    /// checking a `/<name>` send. The default has none.
    fn skill_catalog(&self) -> Arc<SkillCatalog> {
        Arc::new(SkillCatalog::default())
    }
    /// What `<serux_context>` says about the device. `None` without a device:
    /// then the message carries no context block.
    fn context(&self, device: Option<&str>) -> Option<ContextInfo>;
    /// The lines of a reference card, read from the session record by the
    /// backend: the window's own text is never trusted (DESIGN.md 4.9.9).
    /// Blocking (reads the record file).
    fn read_ref(&self, device: Option<&str>, reference: &Reference) -> Result<String, RefError>;
    /// What a file card adds to the message: the app's facts about the file and
    /// its first lines, by token. A token it does not hold, or a file that
    /// changed, is `Unavailable` (DESIGN.md 4.17.5). Blocking (reads the file).
    fn attachment_head(&self, _id: &str) -> Result<crate::file_ref::AttachHead, RefError> {
        Err(RefError::Unavailable)
    }
    /// What an image card adds to the message: the pixels of an image the app
    /// holds for this tab, by token. A token it does not hold is `Unavailable`.
    fn attachment_image(&self, _id: &str) -> Result<serux_llm::ImageBlock, RefError> {
        Err(RefError::Unavailable)
    }
    /// What a PDF card adds to the message: the metadata of a PDF the app
    /// holds for this tab, by token (DESIGN.md 4.17.6, ADR-0070).
    fn attachment_pdf_head(&self, _id: &str) -> Result<crate::file_ref::PdfHead, RefError> {
        Err(RefError::Unavailable)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Anthropic,
    OpenAi,
}

impl Protocol {
    /// The most tokens one answer may have (DESIGN.md 4.9.1). Anthropic models take far
    /// more than this. OpenAI-compatible services differ and several refuse a request
    /// above 8192 (DeepSeek chat, for one), so they keep the older value.
    pub fn max_output_tokens(self) -> u32 {
        match self {
            Protocol::Anthropic => 16_384,
            Protocol::OpenAi => 8_192,
        }
    }

    /// The endpoint's own `max_output_tokens` when it sets one, else the default above.
    pub fn output_limit(self, endpoint_limit: Option<u32>) -> u32 {
        endpoint_limit.unwrap_or_else(|| self.max_output_tokens())
    }
}

#[cfg(test)]
mod protocol_tests {
    use super::Protocol;

    #[test]
    fn an_anthropic_answer_may_be_longer_than_an_openai_compatible_one() {
        assert_eq!(Protocol::Anthropic.max_output_tokens(), 16_384);
        assert_eq!(Protocol::OpenAi.max_output_tokens(), 8_192);
    }

    #[test]
    fn an_endpoint_that_sets_its_own_limit_overrides_the_default_on_either_protocol() {
        assert_eq!(Protocol::OpenAi.output_limit(Some(32_000)), 32_000);
        assert_eq!(Protocol::Anthropic.output_limit(Some(4_096)), 4_096);
        assert_eq!(Protocol::OpenAi.output_limit(None), 8_192);
        assert_eq!(Protocol::Anthropic.output_limit(None), 16_384);
    }
}

/// An endpoint ready to use: its adapter and what the adapter needs per request.
#[derive(Clone)]
pub struct Resolved {
    pub endpoint: EndpointRef,
    pub protocol: Protocol,
    pub adapter: Adapter,
    pub egress: Arc<dyn Egress>,
    pub keys: Arc<dyn KeyProvider>,
    pub idle_timeout: Duration,
    /// The endpoint takes tool definitions. `false` for an analysis-only
    /// endpoint (`tools = "no"`): its requests carry none (DESIGN.md 4.9.1).
    pub tools: bool,
    /// A search service is enabled, so `web_search` and `web_fetch` are offered
    /// (DESIGN.md 4.9.14). Has no effect when `tools` is false.
    pub web_tools: bool,
    /// The model takes images (ADR-0063 I3).
    pub vision: bool,
    /// The endpoint's own limit of tokens for one answer; `None` uses the protocol's default.
    pub max_output_tokens: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolveError {
    /// No endpoint is configured.
    NoEndpoint,
    /// There is an endpoint file, but nothing from it can be used now: the file is not
    /// accepted, or the adapter for the endpoint could not be made. The person has
    /// something to fix, which is not "set up an endpoint".
    Unusable,
}

pub trait Providers: Send + Sync {
    /// The endpoint for a device: `wanted` when given, else the device's own
    /// choice (when there is a device), else the default.
    fn resolve(&self, device: Option<&str>, wanted: Option<&str>)
        -> Result<Resolved, ResolveError>;
}

/// Where events go: the window's channel. `false` means it is gone.
pub trait EventSink: Send {
    fn send(&self, event: &AiEvent) -> bool;
    /// The window's channel id, so `detach` can find it. `None` for a sink
    /// that cannot be detached by id.
    fn id(&self) -> Option<u32> {
        None
    }
}
