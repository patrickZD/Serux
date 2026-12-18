//! Items and events of the conversation protocol (DESIGN.md section 4.9.9).
//!
//! Wire names are camelCase like the other commands of the app. Messages that
//! carry text are fixed English sentences or stable codes: the window
//! translates by `kind`, it never shows `message` as is (RL-19).

use crate::web::ask::WebAsk;
use serde::Serialize;
use serux_llm::{LlmError, StopReason, Usage};

pub type ItemId = u64;

/// A reference card the person attached: a line range of one connection's record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    /// The device the card belongs to. Absent on older callers: then the device
    /// of the send is used (DESIGN.md 4.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    pub connection: String,
    pub from_line: u64,
    pub count: u64,
}

/// One card the person attached to a message: a line range of a record, or
/// (v0.2.5) a file reference or image (DESIGN.md 4.17.5, ADR-0063). A file
/// has `kind: "file"`; an image has `kind: "image"`; a record card has no
/// `kind`, which is how windows before v0.2.5 still send theirs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Card {
    /// A file the app holds, by its token (DESIGN.md 4.17.5).
    File(crate::file_ref::FileRef),
    /// An image the app holds, by its token (ADR-0063).
    Image(crate::file_ref::ImageRef),
    /// A PDF the app holds, by its token (ADR-0070, DESIGN.md 4.17.6).
    Pdf(crate::file_ref::PdfRef),
    Record(Reference),
}

impl Card {
    /// A card whose text comes from the person's own files, not
    /// from a session record: the turn then also checks the saved passwords.
    pub fn is_quote(&self) -> bool {
        matches!(self, Card::File(_) | Card::Pdf(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    Generating,
    Running,
    /// A web call waits for the person's answer (`ask` says to what).
    Asking,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    Stopped,
    Compacted,
    Switched,
    StepLimit,
    ContextNear,
    /// A stored conversation was opened again.
    Resumed,
    /// Older turns do not fit the context and were left out; `text` is the count.
    ResumeTruncated,
    /// The record could not be read from a line on; `text` is the line number.
    /// The model stream broke and is being retried; `text` is the attempt number.
    StreamRetry,
    ResumePartial,
    /// A Skill file was loaded for the person's message (`/<name>`): `text` is
    /// `name`, `version` (empty when there is none) and `source`, joined by tabs.
    SkillLoaded,
    /// The person ran a suggested command with its "run" button (AC-44): `text` is the command,
    /// the exit code (empty when none was seen) and the time in milliseconds, joined by tabs.
    UserRun,
    /// The answer stopped because it reached the output limit of one answer; it may end mid-sentence.
    OutputLimit,
}

/// What the window shows and `chat.jsonl` records. Each has a stable `item_id`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Item {
    User {
        item_id: ItemId,
        text: String,
        refs: Vec<Card>,
    },
    Assistant {
        item_id: ItemId,
        text: String,
        /// The stream ended before the message was complete.
        interrupted: bool,
    },
    Reasoning {
        item_id: ItemId,
        summary: String,
        interrupted: bool,
    },
    ToolCall {
        item_id: ItemId,
        call_id: String,
        name: String,
        /// The JSON arguments, as text, accumulated while they stream in.
        input: String,
        state: ToolState,
        /// One line for the card ("128 lines", "3 hits").
        summary: String,
        /// What went back to the model: redacted, escaped, cut. Empty while the
        /// call is still running.
        #[serde(skip_serializing_if = "String::is_empty")]
        result: String,
        /// The question while `state` is `Asking`.
        #[serde(skip_serializing_if = "Option::is_none")]
        ask: Option<WebAsk>,
    },
    Notice {
        item_id: ItemId,
        notice: NoticeKind,
        text: String,
    },
}

impl Item {
    pub fn id(&self) -> ItemId {
        match self {
            Item::User { item_id, .. }
            | Item::Assistant { item_id, .. }
            | Item::Reasoning { item_id, .. }
            | Item::ToolCall { item_id, .. }
            | Item::Notice { item_id, .. } => *item_id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Network,
    Timeout,
    Unauthorized,
    RateLimited,
    Server,
    Refused,
    ContextOverflow,
    InvalidRequest,
    Redaction,
    EgressDenied,
    Internal,
}

/// A failed turn. `message` is a fixed sentence: no response body, no request
/// header, no key (DESIGN.md 4.9.9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnError {
    pub kind: ErrorKind,
    pub retryable: bool,
    pub message: String,
    /// Why the model refused, when it said: a short code, validated by `serux-llm`.
    pub category: Option<String>,
    /// The provider's own words about a refusal, length-limited by `serux-llm`.
    /// Untrusted text: the window shows it as text only (RL-15), never markup.
    pub explanation: Option<String>,
}

impl TurnError {
    pub fn new(kind: ErrorKind, retryable: bool, message: &str) -> Self {
        Self {
            kind,
            retryable,
            message: message.to_owned(),
            category: None,
            explanation: None,
        }
    }

    /// The error the window gets for a failed model request.
    pub fn from_llm(e: &LlmError) -> Self {
        use ErrorKind as K;
        let (kind, retryable, message) = match e {
            LlmError::Network => (K::Network, true, "could not reach the endpoint"),
            LlmError::Timeout => (K::Timeout, true, "the endpoint did not answer in time"),
            LlmError::Auth => (
                K::Unauthorized,
                false,
                "the endpoint did not accept the key, or no key is saved",
            ),
            LlmError::RateLimited { .. } => (
                K::RateLimited,
                true,
                "the endpoint is rate limiting requests",
            ),
            LlmError::Server(_) => (K::Server, true, "the endpoint returned a server error"),
            LlmError::Refusal => (K::Refused, false, "the model declined to answer"),
            LlmError::InvalidRequest => (
                K::InvalidRequest,
                false,
                "the endpoint rejected the request settings",
            ),
            LlmError::NotFound => (
                K::InvalidRequest,
                false,
                "the endpoint address or model was not found",
            ),
            LlmError::ContextOverflow => (
                K::ContextOverflow,
                false,
                "the conversation no longer fits the model's context",
            ),
            LlmError::EgressDenied => (
                K::EgressDenied,
                true,
                "the network settings do not allow connecting to this model endpoint",
            ),
            LlmError::Protocol(_) => (
                K::Server,
                true,
                "the endpoint answered in a way Serux cannot read",
            ),
        };
        Self::new(kind, retryable, message)
    }
}

/// When one restored item was written (`ItemTimes`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemTime {
    pub item_id: ItemId,
    /// Milliseconds since the epoch, from the `ts` of the line in `chat.jsonl`.
    pub at_ms: i64,
    /// The model that line recorded; absent when it named none (DESIGN.md 4.9.13).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// Token counts for the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageView {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl From<Usage> for UsageView {
    fn from(u: Usage) -> Self {
        Self {
            input_tokens: u.input_tokens,
            output_tokens: u.output_tokens,
        }
    }
}

pub fn stop_reason_code(reason: StopReason) -> &'static str {
    match reason {
        StopReason::EndTurn => "end_turn",
        StopReason::ToolUse => "tool_use",
        StopReason::MaxTokens => "max_tokens",
        StopReason::Refusal => "refusal",
        StopReason::PauseTurn => "pause_turn",
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum EventBody {
    TurnStarted {
        turn: u64,
        endpoint: String,
        model: String,
    },
    ItemStarted {
        item: Item,
    },
    ItemDelta {
        item_id: ItemId,
        delta: String,
    },
    ItemCompleted {
        item: Item,
    },
    /// Sent once by a resume, before the restored items: when each of them was
    /// written. The window shows these times instead of the moment the items
    /// arrive, so reopening a conversation does not make it look new.
    ItemTimes {
        times: Vec<ItemTime>,
    },
    StepLimit {
        turn: u64,
        steps: u32,
    },
    TurnCompleted {
        turn: u64,
        stop_reason: String,
        usage: Option<UsageView>,
        elapsed_ms: u64,
    },
    TurnFailed {
        turn: u64,
        error: TurnError,
    },
    TurnStopped {
        turn: u64,
    },
    /// Not sent any more (AC-75 is superseded by AC-89): a conversation does
    /// not end when the last connection closes. The type stays for old windows.
    Closed,
    /// `New` discarded the history; the window clears the list.
    Reset,
    /// The conversation has this id from now on: its directory was created by
    /// the first `Send`, or `New` started another one. Carries the new id in
    /// the event's `conversation` field too.
    ConversationChanged {
        id: String,
    },
    /// The queue of messages typed while a turn runs changed (DESIGN.md 4.9.17 (d)).
    /// `queued` is what waits now, oldest first. `returned` is what left without
    /// being sent (retracted, or cut off by a stop or a failed turn): the window puts
    /// its text back in the input box.
    QueueChanged {
        queued: Vec<crate::state::QueuedView>,
        returned: Vec<crate::state::QueuedView>,
    },
    /// The task list changed (DESIGN.md 4.9.17 (e)): the whole list, plain text.
    TodosChanged {
        todos: Vec<crate::tools::TodoItem>,
    },
    /// The next turn goes to this endpoint and model. A switch that keeps the conversation
    /// (ADR-0060) sends no snapshot, so without this the window's model picker kept the old one.
    EndpointChanged {
        endpoint: crate::conversation::EndpointView,
    },
    /// Suggested follow-up questions extracted from the last answer (DESIGN.md §4.9.18).
    SuggestionsChanged {
        suggestions: Vec<String>,
    },
}

/// One event of the stream. `seq` rises by one with every event of a conversation.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiEvent {
    pub seq: u64,
    pub conversation: String,
    #[serde(flatten)]
    pub body: EventBody,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_event_serializes_with_seq_conversation_and_a_type_tag() {
        let event = AiEvent {
            seq: 7,
            conversation: "thor-a".into(),
            body: EventBody::ItemDelta {
                item_id: 3,
                delta: "hi".into(),
            },
        };
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({"seq": 7, "conversation": "thor-a", "type": "item_delta", "itemId": 3, "delta": "hi"})
        );
    }

    #[test]
    fn retryable_follows_the_design_table() {
        let retry = |e: LlmError| TurnError::from_llm(&e).retryable;
        assert!(retry(LlmError::RateLimited {
            retry_after_s: None
        }));
        assert!(retry(LlmError::Server(502)));
        assert!(retry(LlmError::Network));
        assert!(retry(LlmError::Timeout));
        assert!(!retry(LlmError::Auth));
        assert!(!retry(LlmError::Refusal));
        assert!(!retry(LlmError::InvalidRequest));
        assert!(!retry(LlmError::ContextOverflow));
    }

    #[test]
    fn an_error_message_never_carries_the_error_detail() {
        let e = TurnError::from_llm(&LlmError::Protocol("bearer sk-secret"));
        assert!(!e.message.contains("sk-secret"));
    }
}
