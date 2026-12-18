//! The conversation state and the steps that change it (DESIGN.md 4.9.10).
//!
//! `State` holds the items (what the window shows) and the wire history (what
//! the model gets) together. Only `reduce` changes it, so the two cannot drift.

use crate::web::ask::WebAsk;
use serux_llm::{History, Opaque, RedactError, Redacted, Redactor, WireMessage};
use serux_llm::{StreamEvent, TurnRequest};

use crate::budget::ContextMeter;
use crate::events::{AiEvent, Card, EventBody, Item, ItemId, ItemTime, TurnError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Preparing,
    Streaming,
    RunningTools,
    PausedAtStepLimit,
    /// Not set any more: a conversation does not end with a connection
    /// (DESIGN.md 4.9.13). Kept so the wire type stays the same.
    Closed,
}

impl Phase {
    /// A turn task may be running.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Phase::Preparing | Phase::Streaming | Phase::RunningTools
        )
    }
}

/// What the person typed and attached. Kept until the request is sent, so a
/// retry after a failed preparation can start again from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserInput {
    pub text: String,
    pub refs: Vec<Card>,
    /// The image tokens the person confirmed for this one message (ADR-0063 I2, I7).
    pub confirmed_images: Vec<String>,
    /// A Skill the person asked for with `/<name>`; its file is loaded before
    /// the request (DESIGN.md 4.9.16).
    pub skill: Option<String>,
}

/// A message typed while a turn runs, waiting in memory for its turn (DESIGN.md
/// 4.9.17 (d)). Nothing is redacted or written until it is delivered.
#[derive(Debug, Clone, PartialEq)]
pub struct Queued {
    pub id: u64,
    pub input: UserInput,
}

/// What the window shows of a queued message, and gets back when it is retracted or
/// the turn is stopped.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedView {
    pub id: u64,
    pub text: String,
    pub refs: Vec<Card>,
}

impl Queued {
    pub(crate) fn view(&self) -> QueuedView {
        QueuedView {
            id: self.id,
            text: self.input.text.clone(),
            refs: self.input.refs.clone(),
        }
    }
}

/// The endpoint a turn goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndpointRef {
    pub id: String,
    pub name: String,
    pub model: String,
    pub context_tokens: u64,
}

/// Changes that come from an operation, not from a running turn.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Begin {
        input: UserInput,
        endpoint: EndpointRef,
    },
    Retry {
        endpoint: EndpointRef,
    },
    ContinueSteps {
        endpoint: EndpointRef,
    },
    /// A message typed while the turn runs waits in the queue.
    Enqueue {
        input: UserInput,
    },
    /// The person took a queued message back.
    Unqueue {
        id: u64,
    },
    /// The turn is at a tool-result boundary (`Preparing`): the first queued
    /// message goes with the next request.
    Deliver,
    /// The turn ended and the conversation is idle: the first queued message
    /// starts the next turn.
    BeginQueued,
    /// The person stopped.
    Abort,
    /// `New`: forget everything and move to the conversation `id`.
    Reset {
        id: String,
    },
    /// Replace everything with a stored conversation.
    Resume(Box<ResumeData>),
    /// The next message goes to another endpoint of the same protocol.
    Switched {
        endpoint: EndpointRef,
    },
    /// The next request of this turn goes to `endpoint`. Set while the phase is
    /// `Preparing`, after an `ask_user` call has its result (DESIGN.md 3.6.3).
    /// `history` replaces the wire history when the protocol changed; the items
    /// stay, because the window already shows this turn.
    Retarget {
        endpoint: EndpointRef,
        history: Option<Vec<WireMessage>>,
    },
    /// The person ran a suggested command (observe mode, AC-44). It happens outside any turn, so
    /// the window learns of it as a notice row; the model is not told. `text` is as for
    /// `NoticeKind::UserRun`.
    UserRan {
        text: String,
    },
}

/// A stored conversation to install (`Resume`, DESIGN.md 4.9.13).
#[derive(Debug, Clone, PartialEq)]
pub struct ResumeData {
    pub id: String,
    pub endpoint: EndpointRef,
    pub history: Vec<WireMessage>,
    pub items: Vec<Item>,
    /// When each item was written, in milliseconds since the epoch, by item id.
    pub times: Vec<ItemTime>,
    /// Estimated size of `history`, in tokens.
    pub used_tokens: u64,
    pub dropped_turns: usize,
    /// The `chat.jsonl` line of each assistant text item, by item id.
    pub answer_seqs: std::collections::HashMap<ItemId, u64>,
    /// The task list of the record (DESIGN.md 4.9.17 (e)).
    pub todos: Vec<crate::tools::TodoItem>,
    /// First line that could not be read, when the record is damaged.
    pub partial_at: Option<u64>,
    /// Tell the window the conversation was resumed. Off when a switch to
    /// another protocol reads the open conversation again (ADR-0060 X4).
    pub announce: bool,
}

/// What a running turn reports. Each is checked against the turn's code.
#[derive(Debug, Clone)]
pub enum TurnStep {
    /// The conversation's files exist now, under `id` (a clash may have changed
    /// the name that was planned).
    Opened {
        id: String,
    },
    /// The request goes out now. `user` is the new message it carries, if any
    /// (a resend and a continuation carry none).
    Sent {
        user: Option<WireMessage>,
    },
    Model(StreamEvent),
    /// A web call waits for the person: its card shows the question.
    WebAsking {
        call_id: String,
        ask: WebAsk,
    },
    /// The Skill of a `/<name>` message was loaded: the window shows a row. `text`
    /// is as for `NoticeKind::SkillLoaded`.
    SkillLoaded {
        text: String,
    },
    /// `update_todos` took effect: the list is replaced.
    TodosUpdated {
        todos: Vec<crate::tools::TodoItem>,
    },
    /// The person answered; the call goes on (or is refused).
    WebAnswered {
        call_id: String,
    },
    /// Page images the person confirmed for a call (ADR-0070 G3). They join the
    /// message of the results; sent before the call's `ToolDone`.
    ToolImages {
        call_id: String,
        images: Vec<serux_llm::ImageBlock>,
    },
    ToolDone {
        call_id: String,
        content: Redacted,
        is_error: bool,
        /// One line for the card: what was read, or why it failed.
        summary: String,
    },
    /// The model stream broke and will be retried (DESIGN.md §4.9.10).
    StreamRetry {
        attempt: u32,
    },
    Fail(TurnError),
}

#[derive(Debug, Clone)]
pub enum Step {
    Control {
        at_ms: u64,
        op: Control,
    },
    Turn {
        gen: u64,
        at_ms: u64,
        step: TurnStep,
    },
}

/// One block of the assistant message that is still arriving.
#[derive(Debug, Clone)]
pub(crate) enum DraftBlock {
    Text(ItemId),
    Thinking(ItemId),
    Tool(ItemId, String),
    Opaque(Opaque),
}

/// A tool call of the last assistant message and, once known, its result.
#[derive(Debug, Clone)]
pub struct ToolSlot {
    pub call_id: String,
    pub item_id: ItemId,
    pub name: String,
    pub input: serde_json::Value,
    pub result: Option<(Redacted, bool)>,
    /// Images confirmed for this call; they follow the results in the same message.
    pub images: Vec<serux_llm::ImageBlock>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resend {
    /// The user message never left: start from the typed input again.
    FromInput,
    /// The history already holds everything: request again.
    History,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Failure {
    pub retryable: bool,
    pub resend: Resend,
}

/// Text the model itself produced, replayed unchanged. The model only ever saw
/// redacted text, and editing its words would break the cached prefix.
pub(crate) struct ModelEcho;

impl Redactor for ModelEcho {
    fn redact(&self, raw: &str) -> Result<String, RedactError> {
        Ok(raw.to_owned())
    }
}

#[derive(Debug)]
pub struct State {
    pub(crate) conversation: String,
    /// The conversation's directory was created (the first `Send`).
    pub(crate) opened: bool,
    pub(crate) items: Vec<Item>,
    pub(crate) history: History,
    pub(crate) phase: Phase,
    pub(crate) seq: u64,
    pub(crate) gen: u64,
    pub(crate) turn: u64,
    pub(crate) next_item: u64,
    pub(crate) started_ms: u64,
    pub(crate) steps: u32,
    /// Tool calls one user turn may make before it pauses.
    pub(crate) max_steps: u32,
    /// Bytes of tool results this user turn has taken in (DESIGN.md 4.9.12).
    pub(crate) tool_bytes: u64,
    pub(crate) endpoint: Option<EndpointRef>,
    pub(crate) draft: Vec<DraftBlock>,
    pub(crate) slots: Vec<ToolSlot>,
    pub(crate) unsent: Option<UserInput>,
    /// Messages typed while a turn runs, oldest first. Memory only (AC-222).
    pub(crate) queue: Vec<Queued>,
    pub(crate) next_queue_id: u64,
    /// The task list of the latest successful `update_todos` call (DESIGN.md 4.9.17 (e)).
    pub(crate) todos: Vec<crate::tools::TodoItem>,
    /// Suggested follow-up questions from the last completed turn (DESIGN.md §4.9.18).
    pub(crate) suggestions: Vec<String>,
    pub(crate) failure: Option<Failure>,
    pub(crate) meter: ContextMeter,
    /// Body of the `in` line for the answer that just completed.
    pub(crate) last_response: Option<serde_json::Value>,
    /// The text items of the answer that just completed, until its line is known.
    pub(crate) pending_answers: Vec<ItemId>,
    /// The `chat.jsonl` line each assistant text item was written as.
    pub(crate) answer_seqs: std::collections::HashMap<ItemId, u64>,
}

impl State {
    pub fn new(conversation: &str) -> Self {
        Self {
            conversation: conversation.to_owned(),
            opened: false,
            items: Vec::new(),
            history: History::new(),
            phase: Phase::Idle,
            seq: 0,
            gen: 0,
            turn: 0,
            next_item: 1,
            started_ms: 0,
            steps: 0,
            max_steps: crate::budget::MAX_AGENT_STEPS,
            tool_bytes: 0,
            endpoint: None,
            draft: Vec::new(),
            slots: Vec::new(),
            unsent: None,
            queue: Vec::new(),
            next_queue_id: 1,
            todos: Vec::new(),
            suggestions: Vec::new(),
            failure: None,
            meter: ContextMeter::new(crate::budget::DEFAULT_CONTEXT_TOKENS),
            last_response: None,
            pending_answers: Vec::new(),
            answer_seqs: std::collections::HashMap::new(),
        }
    }

    pub fn conversation(&self) -> &str {
        &self.conversation
    }

    /// The conversation's directory exists.
    pub fn opened(&self) -> bool {
        self.opened
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// The code of the running turn. Steps with another code are ignored.
    pub fn gen(&self) -> u64 {
        self.gen
    }

    pub fn turn(&self) -> u64 {
        self.turn
    }

    pub fn seq(&self) -> u64 {
        self.seq
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The answer that just completed was written as line `seq`: its text items
    /// take that line, which is how a rating finds the answer again.
    pub fn bind_answers(&mut self, seq: u64) {
        for id in std::mem::take(&mut self.pending_answers) {
            self.answer_seqs.insert(id, seq);
        }
    }

    /// The `chat.jsonl` line of `item_id`, when it is a final answer: a text the
    /// model finished that no tool call follows before the next user message.
    pub fn answer_seq(&self, item_id: ItemId) -> Option<u64> {
        let at = self.items.iter().position(|i| i.id() == item_id)?;
        let Item::Assistant {
            interrupted: false, ..
        } = self.items[at]
        else {
            return None;
        };
        let calls_follow = self.items[at + 1..]
            .iter()
            .take_while(|i| !matches!(i, Item::User { .. }))
            .any(|i| matches!(i, Item::ToolCall { .. }));
        if calls_follow {
            return None;
        }
        self.answer_seqs.get(&item_id).copied()
    }

    /// Every final answer with its line, as (item id, `seq`), in item order.
    pub fn answers(&self) -> Vec<(ItemId, u64)> {
        self.items
            .iter()
            .filter_map(|i| self.answer_seq(i.id()).map(|seq| (i.id(), seq)))
            .collect()
    }

    pub fn endpoint(&self) -> Option<&EndpointRef> {
        self.endpoint.as_ref()
    }

    pub fn unsent(&self) -> Option<&UserInput> {
        self.unsent.as_ref()
    }

    /// The task list now.
    pub fn todos(&self) -> &[crate::tools::TodoItem] {
        &self.todos
    }

    /// Suggested follow-up questions from the last completed turn (§4.9.18).
    pub fn suggestions(&self) -> &[String] {
        &self.suggestions
    }

    /// What waits in the queue, oldest first.
    pub fn queued(&self) -> Vec<QueuedView> {
        self.queue.iter().map(Queued::view).collect()
    }

    pub fn meter(&self) -> &ContextMeter {
        &self.meter
    }

    /// The `in` line body of the answer that just completed, once.
    pub fn take_response(&mut self) -> Option<serde_json::Value> {
        self.last_response.take()
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// Tool calls of the last assistant message that have no result yet.
    pub fn tools_to_run(&self) -> Vec<&ToolSlot> {
        self.slots.iter().filter(|s| s.result.is_none()).collect()
    }

    /// What the next tool call may take: the context size, the bytes this user
    /// turn has already read, and whether the context is 80% full.
    pub fn tool_budget(&self) -> (u64, u64, bool) {
        (self.meter.limit(), self.tool_bytes, self.meter.is_near())
    }

    /// `Retry` is valid only after a failure that can be retried.
    pub fn can_retry(&self) -> bool {
        self.phase == Phase::Idle && self.failure.is_some_and(|f| f.retryable)
    }

    /// What the request of the running turn carries: the history so far plus
    /// the message that goes with it.
    pub fn request_with(&self, user: Option<&WireMessage>) -> TurnRequest {
        let mut req = TurnRequest::empty();
        req.history = self.history.snapshot();
        if let Some(message) = user {
            req.history.push(std::sync::Arc::new(message.clone()));
        }
        req
    }

    pub(crate) fn emit(&mut self, out: &mut Vec<AiEvent>, body: EventBody) {
        self.seq += 1;
        out.push(AiEvent {
            seq: self.seq,
            conversation: self.conversation.clone(),
            body,
        });
    }

    pub(crate) fn new_item_id(&mut self) -> ItemId {
        let id = self.next_item;
        self.next_item += 1;
        id
    }

    pub(crate) fn item_mut(&mut self, id: ItemId) -> Option<&mut Item> {
        self.items.iter_mut().rev().find(|i| i.id() == id)
    }
}
