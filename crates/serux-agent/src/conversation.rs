//! The one active conversation: a mutex-guarded state machine plus at most one
//! turn task (DESIGN.md 4.9.9, 4.9.13, ADR-0043, ADR-0046). It belongs to no
//! device and no connection. There is no inbox and no standing
//! task. Every operation is a method that makes one short, synchronous change
//! under the lock and returns; `stop` never waits for the turn or the model
//! (RL-05).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use serde::Serialize;
use tokio::runtime::Handle;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;

use crate::events::{AiEvent, Card, Item, ItemTime};
use crate::ports::{EventSink, Outbound, Protocol, Providers, Refusal, ResolveError, Resolved};
use crate::question::{settle, QuestionRecord, QuestionReply, QuestionState, Settled};
use crate::reduce::reduce;
use crate::resume::{rebuild_skipping, ResumeError as RebuildError, Target};
use crate::sink::{ConversationSink, Fork, LoadError, ResumeNote};
use crate::state::{Control, EndpointRef, Phase, ResumeData, State, Step, TurnStep, UserInput};
use crate::tools::Question;
use crate::turn;
use crate::web::ask::{PdfPassword, UserReply, WebAnswer, WebAskKind};

/// A message longer than this needs `confirm_large` (the "size check" of
/// DESIGN.md 4.11; the design gives no number, this is the conservative one).
pub const LARGE_SEND_BYTES: usize = 64 * 1024;

/// The image cards of a send, checked before anything starts (ADR-0063): not
/// too many, each one confirmed for this message, and a model that takes images.
pub fn check_images(refs: &[Card], confirmed: &[String], vision: bool) -> Result<(), OpError> {
    let images: Vec<&crate::file_ref::ImageRef> = refs
        .iter()
        .filter_map(|c| match c {
            Card::Image(image) => Some(image),
            _ => None,
        })
        .collect();
    if images.is_empty() {
        return Ok(());
    }
    if images.len() > crate::file_ref::MAX_IMAGES {
        return Err(OpError::ImageTooMany);
    }
    if !vision {
        return Err(OpError::ImageUnsupported);
    }
    if images.iter().any(|i| !confirmed.contains(&i.id)) {
        return Err(OpError::ImageNotConfirmed);
    }
    Ok(())
}

/// What a method returns instead of an event (DESIGN.md 4.9.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpError {
    /// The last turn is still running (or paused): no queue in v0.2.
    Busy,
    /// Not returned any more: a conversation needs no connection (AC-89).
    NoSession,
    NoEndpoint,
    /// An endpoint is configured but cannot be used (settings file not accepted, adapter
    /// not made). Not the same as having none.
    EndpointUnusable,
    /// Not returned any more: a conversation does not end with a connection.
    Closed,
    TooLarge,
    /// More files than a message may carry (DESIGN.md 4.17.5).
    FileTooMany,
    /// More images than a message may carry (ADR-0063 I1).
    ImageTooMany,
    /// An image card whose token is not in the message's confirmed list (ADR-0063 I7).
    ImageNotConfirmed,
    /// The model of this send takes no images (ADR-0063 I3).
    ImageUnsupported,
    /// `/<name>` names a Skill that is not on disk now (DESIGN.md 4.9.16).
    NoSuchSkill,
    /// `Retry` after something that cannot be retried.
    NotRetryable,
    /// `ContinueSteps` when the turn is not paused at the step limit.
    NotPaused,
    /// An answer for a web question that is not open (never asked, answered, or
    /// stopped).
    NoSuchAsk,
    /// An answer the question's card does not have, such as `allow` for a domain.
    WrongAnswer,
    /// The answer to a question card could not be written to the log, so it was
    /// not passed on and the card is still open (DESIGN.md 4.9.16, RL-10).
    QuestionAudit,
    /// `enqueue` while no turn runs: the message is sent as usual instead.
    NotRunning,
    /// `unqueue` of a message that is not in the queue (sent, retracted or cut off).
    NoSuchQueued,
}

/// Why `resume` did not switch the conversation (DESIGN.md 4.9.13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResumeError {
    /// A turn is running: stop it first.
    Busy,
    NotFound,
    /// `meta.json` or `chat.jsonl` cannot be read.
    Unreadable,
    /// The endpoint the conversation used is gone; the window asks which one.
    EndpointMissing {
        endpoint: Option<String>,
    },
    /// The record has a compaction block and the endpoint is of another kind.
    NotPortable,
    /// The redactor failed: nothing was changed (RL-08).
    Redaction,
    /// The files could not be opened or the audit event written (RL-10).
    Audit,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResumeOutcome {
    pub snapshot: Snapshot,
    /// Earliest turns left out of the context to fit the budget.
    pub truncated_turns: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EndpointView {
    pub id: String,
    pub name: String,
    pub model: String,
}

/// Everything the window needs to draw the conversation again after a reload.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub conversation: String,
    pub seq: u64,
    pub phase: Phase,
    pub items: Vec<Item>,
    pub can_retry: bool,
    pub endpoint: Option<EndpointView>,
    pub context_used: u64,
    pub context_limit: u64,
    /// Messages typed while a turn runs, oldest first (DESIGN.md 4.9.17 (d)).
    pub queued: Vec<crate::state::QueuedView>,
    /// The task list of the conversation (DESIGN.md 4.9.17 (e)).
    pub todos: Vec<crate::tools::TodoItem>,
    /// Suggested follow-up questions from the last completed turn (DESIGN.md §4.9.18).
    pub suggestions: Vec<String>,
}

pub(crate) struct Inner {
    pub state: State,
    sinks: Vec<Box<dyn EventSink>>,
    abort: Option<AbortHandle>,
    pub cancel: Arc<AtomicBool>,
    wanted: Option<String>,
    /// The device the last `Send` came from (the current tab), if any.
    pub device: Option<String>,
    protocol: Option<Protocol>,
    /// The `<serux_context>` block the model last saw.
    pub last_context: Option<String>,
    /// Web questions waiting for an answer, by call id. Dropped by stop, which
    /// ends the wait.
    web_asks: HashMap<String, (WebAskKind, oneshot::Sender<WebAnswer>)>,
    /// `request_user_action` cards waiting for the person, by call id. Dropped
    /// by stop like the web questions.
    user_asks: HashMap<String, oneshot::Sender<UserReply>>,
    /// Password cards of `read_pdf` waiting for the person, by call id. `None`
    /// means cancelled. Dropped by stop.
    password_asks: HashMap<String, oneshot::Sender<Option<PdfPassword>>>,
    /// `ask_user` cards waiting for the person, by call id (DESIGN.md 4.9.16).
    /// Dropped by stop, which writes their `stopped` event.
    question_asks: HashMap<String, PendingQuestion>,
    /// Whether this conversation offers the web tools, fixed by its first
    /// request so the tool list (and the cached prefix) does not change mid-chat
    /// (DESIGN.md 4.9.14). Cleared by a new chat and by a resume.
    web_tools: Option<bool>,
    /// Permission modes the person switched to since the last user message
    /// (T141). They go in front of the next user message, then are cleared.
    pub mode_notices: Vec<String>,
    /// What the model has been told about Skills, by name (DESIGN.md 4.9.3):
    /// the first message lists them all, later ones only what is new or changed.
    pub skills_told: std::collections::BTreeMap<String, String>,
    /// The Skill files loaded so far, with the turn that loaded them. A rating
    /// of an answer records the Skills of its turn (DESIGN.md 4.13.4).
    pub skills_loaded: Vec<LoadedSkill>,
    /// Endpoint to use once the open `ask_user` call has a result (DESIGN.md
    /// 3.6.3). Empty unless the turn is waiting on that card.
    pending_switch: Option<String>,
}

/// An `ask_user` card the person has not answered: what it asks, so a reply can
/// be checked against it, and where the answer goes.
struct PendingQuestion {
    questions: Vec<Question>,
    tx: oneshot::Sender<Settled>,
}

/// A Skill loaded in a turn, as a rating records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSkill {
    pub turn: u64,
    pub name: String,
    pub version: Option<String>,
}

impl Inner {
    /// Events go out under the lock, so `seq` order is delivery order.
    pub fn broadcast(&mut self, events: &[AiEvent]) {
        for event in events {
            self.sinks.retain(|sink| sink.send(event));
        }
    }

    fn apply(&mut self, step: Step) {
        let events = reduce(&mut self.state, step);
        self.broadcast(&events);
    }
}

/// Which tools a conversation offers, fixed when it is made (DESIGN.md 4.9.2).
/// The side panel's conversation has them all; the inline chat under a terminal
/// selection reads and searches but cannot act on a device (spec Q15, T149).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ToolScope {
    #[default]
    Full,
    ReadAndWeb,
    /// `ReadAndWeb` plus `run_command`, which the app lets through only when it is
    /// R0 (DESIGN.md 4.9.17 (c)). The inline chat under a terminal selection.
    InlineRun,
}

impl ToolScope {
    /// Whether a tool of this name is offered. A web tool still needs a search
    /// service, and every tool still needs an endpoint that takes tools.
    pub fn offers(self, name: &str) -> bool {
        match self {
            Self::Full => true,
            // The inline chat does not load Skills or ask questions either
            // (DESIGN.md 4.9.16).
            Self::InlineRun => name == "run_command" || Self::ReadAndWeb.offers(name),
            Self::ReadAndWeb => {
                !crate::tool_loop::is_exec_tool(name)
                    && !matches!(name, "load_skill" | "ask_user" | "update_todos")
            }
        }
    }
}

pub(crate) struct Shared {
    pub handle: Handle,
    pub scope: ToolScope,
    /// The conversation has no device whatever a caller hands it (ADR-0062
    /// B1): the general conversation of the side panel.
    deviceless: bool,
    pub sink: Arc<dyn ConversationSink>,
    pub outbound: Arc<dyn Outbound>,
    pub providers: Arc<dyn Providers>,
    started: Instant,
    inner: Mutex<Inner>,
}

impl Shared {
    /// Remember that this turn loaded a Skill, for the rating of its answer.
    pub(crate) fn note_skill_loaded(&self, name: &str, version: Option<String>) {
        let mut g = self.lock();
        let turn = g.state.turn();
        g.skills_loaded.push(LoadedSkill {
            turn,
            name: name.to_owned(),
            version,
        });
    }

    /// A panic elsewhere must not lock the conversation up for good.
    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Open a question: the answer arrives on the returned receiver. Done before
    /// the card shows the question, so an answer cannot come too early.
    pub fn open_ask(&self, call_id: &str, kind: WebAskKind) -> oneshot::Receiver<WebAnswer> {
        let (tx, rx) = oneshot::channel();
        self.lock().web_asks.insert(call_id.to_owned(), (kind, tx));
        rx
    }

    /// Open a `request_user_action` card: the reply arrives on the returned
    /// receiver. Done before the card shows, so a reply cannot come too early.
    pub fn open_user_ask(&self, call_id: &str) -> oneshot::Receiver<UserReply> {
        let (tx, rx) = oneshot::channel();
        self.lock().user_asks.insert(call_id.to_owned(), tx);
        rx
    }

    /// Open a PDF password card: the password (or `None` for cancel) arrives on
    /// the returned receiver. Done before the card shows.
    pub fn open_password_ask(&self, call_id: &str) -> oneshot::Receiver<Option<PdfPassword>> {
        let (tx, rx) = oneshot::channel();
        self.lock().password_asks.insert(call_id.to_owned(), tx);
        rx
    }

    /// Open an `ask_user` card: the reply arrives on the returned receiver. Done
    /// before the card shows, so a reply cannot come too early.
    pub fn open_question(
        &self,
        call_id: &str,
        questions: Vec<Question>,
    ) -> oneshot::Receiver<Settled> {
        let (tx, rx) = oneshot::channel();
        let pending = PendingQuestion { questions, tx };
        self.lock()
            .question_asks
            .insert(call_id.to_owned(), pending);
        rx
    }

    /// A step of the running turn. Returns the phase it left the state in.
    pub fn turn_step(&self, gen: u64, step: TurnStep) -> Phase {
        let at_ms = self.now_ms();
        let mut g = self.lock();
        g.apply(Step::Turn { gen, at_ms, step });
        g.state.phase()
    }

    /// At a tool-result boundary: the first queued message goes with the next request
    /// (DESIGN.md 4.9.17 (d)). `ask_user` waiting is not a boundary: this is only
    /// called once the results are in the history and the turn is `Preparing`.
    pub(crate) fn deliver_queued(&self) {
        let at_ms = self.now_ms();
        let mut g = self.lock();
        g.apply(Step::Control {
            at_ms,
            op: Control::Deliver,
        });
    }

    /// The turn ended without a failure or a stop and messages wait: the first one
    /// starts the next turn. Returns that turn's generation, or `None` when the
    /// conversation is not idle (a newer turn took over and delivers them itself).
    pub(crate) fn begin_queued(&self) -> Option<u64> {
        let at_ms = self.now_ms();
        let mut g = self.lock();
        let before = g.state.gen();
        g.apply(Step::Control {
            at_ms,
            op: Control::BeginQueued,
        });
        let after = g.state.gen();
        let started = after != before && g.state.phase() == Phase::Preparing;
        drop(g);
        if started {
            self.outbound.turn_started();
        }
        started.then_some(after)
    }

    /// Apply a switch noted while `ask_user` was open. Called once the tool
    /// result is in the history and the phase is `Preparing` (DESIGN.md 3.6.3).
    /// `None`: nothing was noted, or the record could not be carried to the
    /// other protocol, so this turn stays on the endpoint it started with.
    pub(crate) fn retarget_after_ask(&self) -> Option<Resolved> {
        let (endpoint_id, device, protocol) = {
            let g = self.lock();
            if g.state.phase() != Phase::Preparing {
                return None;
            }
            let id = g.pending_switch.clone()?;
            (id, g.device.clone(), g.protocol)
        };
        let Some(res) = self
            .providers
            .resolve(device.as_deref(), Some(&endpoint_id))
            .ok()
        else {
            self.lock().pending_switch = None;
            return None;
        };
        let crosses = protocol.is_some_and(|p| p != res.protocol);
        let history = if crosses {
            Some(self.rebuilt_history(&res)?)
        } else {
            None
        };
        self.apply_retarget(res, history)
    }

    /// The open record read for `res`, or `None` when it cannot be carried.
    /// `None` also clears the note, so the turn does not wait on it again.
    fn rebuilt_history(&self, res: &Resolved) -> Option<Vec<serux_llm::WireMessage>> {
        let id = self.lock().state.conversation().to_owned();
        let loaded = self.sink.load(&id).ok();
        let Some(loaded) = loaded else {
            self.lock().pending_switch = None;
            return None;
        };
        let Ok(redactor) = self.outbound.resume_redactor() else {
            self.lock().pending_switch = None;
            return None;
        };
        let lines: Vec<&str> = loaded.lines.iter().map(String::as_str).collect();
        let target = Target {
            protocol: res.protocol,
            context_tokens: res.endpoint.context_tokens,
        };
        let Ok(rebuilt) = rebuild_skipping(&lines, &target, &*redactor, &loaded.skipped) else {
            self.lock().pending_switch = None;
            return None;
        };
        let mut g = self.lock();
        g.skills_told = rebuilt.skills_told;
        g.mode_notices = rebuilt.mode_notices;
        Some(rebuilt.history)
    }

    /// Point the turn at `res`. The history changes only when one was rebuilt.
    fn apply_retarget(
        &self,
        mut res: Resolved,
        history: Option<Vec<serux_llm::WireMessage>>,
    ) -> Option<Resolved> {
        let mut g = self.lock();
        if g.state.phase() != Phase::Preparing {
            return None;
        }
        g.pending_switch = None;
        if let Some(on) = g.web_tools {
            res.web_tools = on;
        }
        g.wanted = Some(res.endpoint.id.clone());
        g.protocol = Some(res.protocol);
        let endpoint = res.endpoint.clone();
        let at_ms = self.now_ms();
        g.apply(Step::Control {
            at_ms,
            op: Control::Retarget { endpoint, history },
        });
        Some(res)
    }
}

#[derive(Clone)]
pub struct Conversation {
    shared: Arc<Shared>,
}

/// What every conversation is made of.
type Parts = (
    Handle,
    Arc<dyn Outbound>,
    Arc<dyn Providers>,
    Arc<dyn ConversationSink>,
);

impl Conversation {
    pub fn new(
        handle: Handle,
        outbound: Arc<dyn Outbound>,
        providers: Arc<dyn Providers>,
        sink: Arc<dyn ConversationSink>,
    ) -> Self {
        Self::with_scope(handle, outbound, providers, sink, ToolScope::Full)
    }

    /// The same, with no device for any of its turns, whatever `send` is
    /// handed (ADR-0062 B1, AC-190): no device tools (each answers
    /// `no_device`), no `<serux_context>`, files opened without a device. A
    /// reference card is still read, from the device it carries.
    pub fn without_device(
        handle: Handle,
        outbound: Arc<dyn Outbound>,
        providers: Arc<dyn Providers>,
        sink: Arc<dyn ConversationSink>,
    ) -> Self {
        let parts = (handle, outbound, providers, sink);
        Self::make(parts, ToolScope::Full, true)
    }

    /// The same, offering only the tools of `scope`, for every turn it has.
    pub fn with_scope(
        handle: Handle,
        outbound: Arc<dyn Outbound>,
        providers: Arc<dyn Providers>,
        sink: Arc<dyn ConversationSink>,
        scope: ToolScope,
    ) -> Self {
        Self::make((handle, outbound, providers, sink), scope, false)
    }

    /// A one-question conversation for `/aside` (DESIGN.md 4.9.17 (f)): the
    /// read and web tools only, and `ASIDE_MAX_STEPS` tool calls at most.
    pub fn aside(
        handle: Handle,
        outbound: Arc<dyn Outbound>,
        providers: Arc<dyn Providers>,
        sink: Arc<dyn ConversationSink>,
    ) -> Self {
        let conv = Self::with_scope(handle, outbound, providers, sink, ToolScope::ReadAndWeb);
        conv.shared.lock().state.max_steps = crate::budget::ASIDE_MAX_STEPS;
        conv
    }

    fn make(parts: Parts, scope: ToolScope, deviceless: bool) -> Self {
        let (handle, outbound, providers, sink) = parts;
        let inner = Inner {
            state: State::new(&sink.fresh_id()),
            sinks: Vec::new(),
            abort: None,
            cancel: Arc::new(AtomicBool::new(false)),
            wanted: None,
            device: None,
            protocol: None,
            last_context: None,
            web_asks: HashMap::new(),
            user_asks: HashMap::new(),
            password_asks: HashMap::new(),
            question_asks: HashMap::new(),
            web_tools: None,
            mode_notices: Vec::new(),
            skills_told: std::collections::BTreeMap::new(),
            skills_loaded: Vec::new(),
            pending_switch: None,
        };
        Self {
            shared: Arc::new(Shared {
                handle,
                scope,
                deviceless,
                sink,
                outbound,
                providers,
                started: Instant::now(),
                inner: Mutex::new(inner),
            }),
        }
    }

    /// Register the window's channel and return what it must draw. Taken under
    /// the lock, so the channel gets exactly the events after the snapshot.
    pub fn attach(&self, sink: Box<dyn EventSink>) -> Snapshot {
        let mut g = self.shared.lock();
        g.sinks.push(sink);
        snapshot_of(&g.state)
    }

    /// The window is gone (unmount): stop sending to its channel. A channel
    /// that fails on `send` is dropped by itself; this is for the one that
    /// still accepts events after nobody listens (T72).
    pub fn detach(&self, id: u32) {
        self.shared.lock().sinks.retain(|s| s.id() != Some(id));
    }

    /// What the model has been told about Skills, so a preview of the next
    /// message carries the same list lines the message will.
    pub fn skills_told(&self) -> std::collections::BTreeMap<String, String> {
        self.shared.lock().skills_told.clone()
    }

    /// Every Skill loaded in this conversation since it was opened, with its
    /// turn, in the order they were loaded.
    pub fn loaded_skills(&self) -> Vec<LoadedSkill> {
        self.shared.lock().skills_loaded.clone()
    }

    /// The Skills loaded in `turn`, once each, in the order they were loaded.
    pub fn skills_in_turn(&self, turn: u64) -> Vec<LoadedSkill> {
        let g = self.shared.lock();
        let mut out: Vec<LoadedSkill> = Vec::new();
        for s in g.skills_loaded.iter().filter(|s| s.turn == turn) {
            if !out.iter().any(|o| o.name == s.name) {
                out.push(s.clone());
            }
        }
        out
    }

    /// The context block the last request carried, so a preview can tell
    /// whether the next message will carry one (T61).
    pub fn last_context(&self) -> Option<String> {
        self.shared.lock().last_context.clone()
    }

    /// Tell the model, with the next user message, that the person switched the
    /// permission mode to `to` (T141, DESIGN.md 4.8.1). It adds a message and
    /// touches neither the system prompt nor the tool list. `false` for a name
    /// that is not a mode.
    pub fn note_mode(&self, to: &str) -> bool {
        if crate::prompt::mode_notice(to).is_none() {
            return false;
        }
        self.shared.lock().mode_notices.push(to.to_owned());
        true
    }

    /// Show a command the person ran with a suggestion's "run" button (AC-44):
    /// `text` is the command, the exit code (empty when none was seen) and the
    /// time in milliseconds, joined by tabs. It adds a notice and nothing else.
    pub fn note_user_run(&self, text: &str) {
        let mut g = self.shared.lock();
        self.control(
            &mut g,
            Control::UserRan {
                text: text.to_owned(),
            },
        );
    }

    /// The text of an assistant item, for the commands it suggests (T141).
    pub fn assistant_text(&self, item_id: u64) -> Option<String> {
        let g = self.shared.lock();
        g.state.items().iter().find_map(|i| match i {
            Item::Assistant {
                item_id: id, text, ..
            } if *id == item_id => Some(text.clone()),
            _ => None,
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        snapshot_of(&self.shared.lock().state)
    }

    /// The `chat.jsonl` line of `item_id` when it is a final answer (T159).
    pub fn answer_seq(&self, item_id: u64) -> Option<u64> {
        self.shared.lock().state.answer_seq(item_id)
    }

    /// Every final answer as (item id, `chat.jsonl` line), for the ratings (T159).
    pub fn answers(&self) -> Vec<(u64, u64)> {
        self.shared.lock().state.answers()
    }

    /// The model a message of `device` would go to now, and whether it takes
    /// images (ADR-0063 I3). `None` when no endpoint is usable.
    pub fn current_model(&self, device: Option<&str>) -> Option<(String, bool)> {
        let wanted = self.shared.lock().wanted.clone();
        let res = self.resolve(device, wanted.as_deref()).ok()?;
        Some((res.endpoint.model, res.vision))
    }

    /// The endpoint a message of `device` would use now, resolved once
    /// (ADR-0074 D9: a Skill draft uses the conversation's endpoint and model).
    pub fn resolve_endpoint(&self, device: Option<&str>) -> Result<Resolved, OpError> {
        let wanted = self.shared.lock().wanted.clone();
        self.resolve(device, wanted.as_deref())
    }

    /// Start a turn with the person's message. `device` is the device of the
    /// current tab, if any; there is no need for an open connection.
    pub fn send(
        &self,
        text: String,
        refs: Vec<Card>,
        device: Option<String>,
        confirm_large: bool,
    ) -> Result<(), OpError> {
        self.send_with_images(text, refs, device, confirm_large, Vec::new())
    }

    /// `send` with the image tokens the person confirmed for this message. An
    /// image card whose token is not in `confirmed_images` refuses the send.
    pub fn send_with_images(
        &self,
        text: String,
        refs: Vec<Card>,
        device: Option<String>,
        confirm_large: bool,
        confirmed_images: Vec<String>,
    ) -> Result<(), OpError> {
        self.send_with_skill(text, refs, device, confirm_large, confirmed_images, None)
    }

    /// `send_with_images` with a Skill the person chose with `/<name>`. The
    /// name must be a loadable Skill now; its file is read before the request
    /// (DESIGN.md 4.9.16). An unknown name sends nothing.
    pub fn send_with_skill(
        &self,
        text: String,
        refs: Vec<Card>,
        device: Option<String>,
        confirm_large: bool,
        confirmed_images: Vec<String>,
        skill: Option<String>,
    ) -> Result<(), OpError> {
        self.check_idle()?;
        if let Some(name) = &skill {
            let catalog = self.shared.outbound.skill_catalog();
            let known = catalog
                .entries()
                .iter()
                .any(|e| e.is_loadable() && &e.name == name);
            if !known {
                return Err(OpError::NoSuchSkill);
            }
        }
        let device = device.filter(|_| !self.shared.deviceless);
        let res = self.check_message(
            &text,
            &refs,
            device.as_deref(),
            confirm_large,
            &confirmed_images,
        )?;
        let mut g = self.shared.lock();
        check_phase(&g.state)?;
        let input = UserInput {
            text,
            refs,
            confirmed_images,
            skill,
        };
        let endpoint = res.endpoint.clone();
        g.device = device;
        g.protocol = Some(res.protocol);
        self.control(&mut g, Control::Begin { input, endpoint });
        self.launch(&mut g, res);
        Ok(())
    }

    /// The checks a message passes before it is sent or queued: the endpoint, the
    /// quote, the files, the images and the size (DESIGN.md 4.9.12, 4.17).
    fn check_message(
        &self,
        text: &str,
        refs: &[Card],
        device: Option<&str>,
        confirm_large: bool,
        confirmed_images: &[String],
    ) -> Result<Resolved, OpError> {
        let wanted = self.shared.lock().wanted.clone();
        let res = self.resolve(device, wanted.as_deref())?;
        let files = refs.iter().filter(|c| matches!(c, Card::File(_))).count();
        if files > crate::file_ref::MAX_FILES {
            return Err(OpError::FileTooMany);
        }
        check_images(refs, confirmed_images, res.vision)?;
        if text.len() > LARGE_SEND_BYTES && !confirm_large {
            return Err(OpError::TooLarge);
        }
        Ok(res)
    }

    /// A message typed while a turn runs. It waits in memory and goes to the model at
    /// the next tool-result boundary, or starts the next turn when this one ends
    /// without a tool call (DESIGN.md 4.9.17 (d)). Redaction, the audit and
    /// `chat.jsonl` happen at delivery, on the path of any message. `/` commands are
    /// not queued. Returns the id the window retracts it by.
    pub fn enqueue(
        &self,
        text: String,
        refs: Vec<Card>,
        device: Option<String>,
        confirm_large: bool,
        confirmed_images: Vec<String>,
    ) -> Result<u64, OpError> {
        if !self.shared.lock().state.phase().is_active() {
            return Err(OpError::NotRunning);
        }
        let device = device.filter(|_| !self.shared.deviceless);
        self.check_message(
            &text,
            &refs,
            device.as_deref(),
            confirm_large,
            &confirmed_images,
        )?;
        let mut g = self.shared.lock();
        // The turn may have ended while the message was checked.
        if !g.state.phase().is_active() {
            return Err(OpError::NotRunning);
        }
        let input = UserInput {
            text,
            refs,
            confirmed_images,
            skill: None,
        };
        self.control(&mut g, Control::Enqueue { input });
        g.state
            .queued()
            .last()
            .map(|q| q.id)
            .ok_or(OpError::NotRunning)
    }

    /// The person takes a queued message back; the window puts its text in the input box.
    pub fn unqueue(&self, id: u64) -> Result<(), OpError> {
        let mut g = self.shared.lock();
        if !g.state.queued().iter().any(|q| q.id == id) {
            return Err(OpError::NoSuchQueued);
        }
        self.control(&mut g, Control::Unqueue { id });
        Ok(())
    }

    /// What waits in the queue, oldest first.
    pub fn queued(&self) -> Vec<crate::state::QueuedView> {
        self.shared.lock().state.queued()
    }

    /// Stop. Nothing here waits: the event is out before the call returns.
    pub fn stop(&self) {
        let mut g = self.shared.lock();
        self.cut(&mut g);
        self.control(&mut g, Control::Abort);
    }

    /// The person's answer to the web question on the card of `call_id`. The
    /// call goes on or is refused; the turn is waiting for exactly this.
    pub fn answer_web(&self, call_id: &str, answer: WebAnswer) -> Result<(), OpError> {
        let mut g = self.shared.lock();
        let (kind, _) = g.web_asks.get(call_id).ok_or(OpError::NoSuchAsk)?;
        if !answer.fits(*kind) {
            return Err(OpError::WrongAnswer);
        }
        let (_, tx) = g.web_asks.remove(call_id).ok_or(OpError::NoSuchAsk)?;
        // A closed receiver means the turn ended first; the answer is moot.
        let _ = tx.send(answer);
        Ok(())
    }

    /// The password typed on the card of `call_id`, or `None` for cancel.
    pub fn answer_pdf_password(
        &self,
        call_id: &str,
        password: Option<PdfPassword>,
    ) -> Result<(), OpError> {
        let mut g = self.shared.lock();
        let tx = g.password_asks.remove(call_id).ok_or(OpError::NoSuchAsk)?;
        let _ = tx.send(password);
        Ok(())
    }

    /// The person's reply to the `request_user_action` card of `call_id`. The
    /// turn is waiting for exactly this.
    pub fn answer_user_action(&self, call_id: &str, reply: UserReply) -> Result<(), OpError> {
        let mut g = self.shared.lock();
        let tx = g.user_asks.remove(call_id).ok_or(OpError::NoSuchAsk)?;
        // A closed receiver means the turn ended first; the reply is moot.
        let _ = tx.send(reply);
        Ok(())
    }

    /// The person's reply to the `ask_user` card of `call_id` (DESIGN.md 4.9.16).
    /// The reply is checked against the card and `question.answered` is written;
    /// only then does the turn get it. A reply that does not fit, or an event
    /// that cannot be written, leaves the card open (RL-10).
    pub fn answer_question(&self, call_id: &str, reply: QuestionReply) -> Result<(), OpError> {
        let mut g = self.shared.lock();
        let pending = g.question_asks.get(call_id).ok_or(OpError::NoSuchAsk)?;
        let settled = settle(&pending.questions, &reply).ok_or(OpError::WrongAnswer)?;
        let record = QuestionRecord {
            conversation: g.state.conversation().to_owned(),
            device: g.device.clone(),
            question_count: pending.questions.len(),
            state: settled.state,
            answered_count: settled.answered,
        };
        self.shared
            .sink
            .question_answered(&record)
            .map_err(|_| OpError::QuestionAudit)?;
        if let Some(pending) = g.question_asks.remove(call_id) {
            // A closed receiver means the turn ended first; the reply is moot.
            let _ = pending.tx.send(settled);
        }
        Ok(())
    }

    /// Run the last turn again after an error that can be retried.
    pub fn retry(&self) -> Result<(), OpError> {
        self.check_phase_now()?;
        if !self.shared.lock().state.can_retry() {
            return Err(OpError::NotRetryable);
        }
        let (wanted, device) = self.choice();
        let res = self.resolve(device.as_deref(), wanted.as_deref())?;
        let mut g = self.shared.lock();
        check_phase(&g.state)?;
        if !g.state.can_retry() {
            return Err(OpError::NotRetryable);
        }
        let endpoint = res.endpoint.clone();
        self.control(&mut g, Control::Retry { endpoint });
        self.launch(&mut g, res);
        Ok(())
    }

    /// Go on after the step limit paused the turn.
    pub fn continue_steps(&self) -> Result<(), OpError> {
        if self.shared.lock().state.phase() != Phase::PausedAtStepLimit {
            return self.check_phase_now().and(Err(OpError::NotPaused));
        }
        let (wanted, device) = self.choice();
        let res = self.resolve(device.as_deref(), wanted.as_deref())?;
        let mut g = self.shared.lock();
        if g.state.phase() != Phase::PausedAtStepLimit {
            return Err(OpError::NotPaused);
        }
        let endpoint = res.endpoint.clone();
        self.control(&mut g, Control::ContinueSteps { endpoint });
        self.launch(&mut g, res);
        Ok(())
    }

    /// Next messages go to another endpoint. The same protocol keeps the
    /// history. Another protocol reads the open conversation again from its
    /// record for the new protocol, as `rewind` does, and starts over only when
    /// that fails (invariant 6, ADR-0060).
    pub fn switch_endpoint(&self, endpoint_id: &str) -> Result<(), OpError> {
        let device = self.choice().1;
        let res = self.resolve(device.as_deref(), Some(endpoint_id))?;
        // Waiting on `ask_user`: remember B and switch after this call has a
        // result. Any other running turn still refuses (DESIGN.md 3.6.3).
        if self.note_pending(endpoint_id) {
            return Ok(());
        }
        self.check_phase_now()?;
        let (crosses, id) = {
            let g = self.shared.lock();
            check_phase(&g.state)?;
            let crosses = g.protocol.is_some_and(|p| p != res.protocol);
            (crosses, g.state.conversation().to_owned())
        };
        // Read outside the lock; a record that cannot be carried over is `None`.
        let carried = if crosses {
            self.prepare_resume(&id, Some(endpoint_id)).ok()
        } else {
            None
        };
        let mut g = self.shared.lock();
        check_phase(&g.state)?;
        match carried {
            Some((carry, rebuilt)) => {
                let (device, web_tools) = (g.device.clone(), g.web_tools);
                self.install(&mut g, id, carry, rebuilt, false);
                g.device = device;
                g.web_tools = web_tools;
            }
            None if crosses => self.start_over(&mut g),
            None => {}
        }
        g.wanted = Some(endpoint_id.to_owned());
        g.protocol = Some(res.protocol);
        self.control(
            &mut g,
            Control::Switched {
                endpoint: res.endpoint,
            },
        );
        Ok(())
    }

    /// Remember `endpoint_id` when the turn is waiting on `ask_user`. The
    /// history stays until that call has a result (DESIGN.md 3.6.3).
    fn note_pending(&self, endpoint_id: &str) -> bool {
        let mut g = self.shared.lock();
        let asking = g.state.phase() == Phase::RunningTools && !g.question_asks.is_empty();
        if asking {
            g.pending_switch = Some(endpoint_id.to_owned());
        }
        asking
    }

    /// Open a stored conversation and go on in it (DESIGN.md 4.9.13). Reads
    /// `chat.jsonl` only; the switch itself happens under the lock, and nothing
    /// changes unless every step worked. Resuming the open conversation does
    /// nothing. The first `Send` afterwards runs the whole request path again.
    pub fn resume(
        &self,
        id: &str,
        endpoint_id: Option<&str>,
    ) -> Result<ResumeOutcome, ResumeError> {
        {
            let g = self.shared.lock();
            check_phase(&g.state).map_err(|_| ResumeError::Busy)?;
            if g.state.conversation() == id {
                return Ok(ResumeOutcome {
                    snapshot: snapshot_of(&g.state),
                    truncated_turns: 0,
                });
            }
        }
        let (res, rebuilt) = self.prepare_resume(id, endpoint_id)?;
        let note = ResumeNote {
            endpoint_id: res.endpoint.id.clone(),
            model: res.endpoint.model.clone(),
            dropped_turns: rebuilt.dropped_turns,
            dropped_blocks: rebuilt.dropped_blocks,
            fork: rebuilt.stopped_at.map(|line| Fork {
                valid_lines: rebuilt.valid_lines,
                line,
            }),
        };
        let mut g = self.shared.lock();
        check_phase(&g.state).map_err(|_| ResumeError::Busy)?;
        let new_id = self
            .shared
            .sink
            .resume(id, &note)
            .map_err(|_| ResumeError::Audit)?;
        Ok(self.install(&mut g, new_id, res, rebuilt, true))
    }

    /// Take the stored conversation `id` as the history, without telling the
    /// sink or the window it was resumed: the sink's `load` gives the lines
    /// the question may see, and the files are not opened or changed. For
    /// `/aside` only (DESIGN.md 4.9.17 (f)).
    pub fn load_aside(&self, id: &str) -> Result<(), ResumeError> {
        let (res, rebuilt) = self.prepare_resume(id, None)?;
        let mut g = self.shared.lock();
        check_phase(&g.state).map_err(|_| ResumeError::Busy)?;
        self.install(&mut g, id.to_owned(), res, rebuilt, false);
        Ok(())
    }

    /// Read the open conversation again after a rollback (T146, RL-25): `fold`
    /// marks the lines to leave out, then the record is rebuilt without them and
    /// takes the place of the history. The files stay open and nothing is written
    /// to them here. The endpoint, the device and the web tools stay as they were.
    /// Only an idle conversation can be rewound; `fold` is not called otherwise.
    pub fn rewind(
        &self,
        fold: impl FnOnce() -> Result<(), Refusal>,
    ) -> Result<ResumeOutcome, ResumeError> {
        let (id, wanted) = {
            let g = self.shared.lock();
            check_phase(&g.state).map_err(|_| ResumeError::Busy)?;
            (g.state.conversation().to_owned(), g.wanted.clone())
        };
        fold().map_err(|_| ResumeError::Audit)?;
        let (res, rebuilt) = self.prepare_resume(&id, wanted.as_deref())?;
        let mut g = self.shared.lock();
        check_phase(&g.state).map_err(|_| ResumeError::Busy)?;
        let (device, web_tools) = (g.device.clone(), g.web_tools);
        let outcome = self.install(&mut g, id, res, rebuilt, true);
        g.device = device;
        g.web_tools = web_tools;
        Ok(outcome)
    }

    /// Put a rebuilt conversation in place of the running one. The caller holds
    /// the lock and has checked the phase. `announce`: the window is told it
    /// was resumed.
    fn install(
        &self,
        g: &mut Inner,
        new_id: String,
        res: Resolved,
        rebuilt: crate::resume::Rebuilt,
        announce: bool,
    ) -> ResumeOutcome {
        self.cut(g);
        g.wanted = Some(res.endpoint.id.clone());
        g.protocol = Some(res.protocol);
        g.device = None;
        g.last_context = None;
        // The record says what the model was told about Skills: not told again.
        g.skills_told = rebuilt.skills_told.clone();
        g.skills_loaded.clear();
        g.web_tools = None;
        g.mode_notices = rebuilt.mode_notices.clone();
        let truncated_turns = rebuilt.dropped_turns;
        // In item order, so the event is the same every time for the same record.
        let mut times: Vec<ItemTime> = rebuilt
            .times
            .iter()
            .map(|(&item_id, &at_ms)| ItemTime {
                item_id,
                at_ms,
                model: rebuilt.models.get(&item_id).cloned(),
            })
            .collect();
        times.sort_unstable_by_key(|t| t.item_id);
        let data = ResumeData {
            id: new_id,
            endpoint: res.endpoint,
            history: rebuilt.history,
            items: rebuilt.items,
            times,
            used_tokens: rebuilt.used_tokens,
            dropped_turns: rebuilt.dropped_turns,
            partial_at: rebuilt.stopped_at,
            answer_seqs: rebuilt.answer_seqs,
            todos: rebuilt.todos,
            announce,
        };
        self.control(g, Control::Resume(Box::new(data)));
        ResumeOutcome {
            snapshot: snapshot_of(&g.state),
            truncated_turns,
        }
    }

    /// Everything of a resume that can fail before anything is changed.
    fn prepare_resume(
        &self,
        id: &str,
        endpoint_id: Option<&str>,
    ) -> Result<(Resolved, crate::resume::Rebuilt), ResumeError> {
        let loaded = self.shared.sink.load(id).map_err(|e| match e {
            LoadError::NotFound => ResumeError::NotFound,
            LoadError::Unreadable => ResumeError::Unreadable,
        })?;
        let wanted = endpoint_id.map(str::to_owned).or(loaded.last_endpoint);
        let res = self
            .resolve(None, wanted.as_deref())
            .map_err(|_| ResumeError::EndpointMissing { endpoint: wanted })?;
        let redactor = self
            .shared
            .outbound
            .resume_redactor()
            .map_err(|_| ResumeError::Redaction)?;
        let lines: Vec<&str> = loaded.lines.iter().map(String::as_str).collect();
        let target = Target {
            protocol: res.protocol,
            context_tokens: res.endpoint.context_tokens,
        };
        let rebuilt = rebuild_skipping(&lines, &target, &*redactor, &loaded.skipped).map_err(
            |e| match e {
                RebuildError::NotPortable => ResumeError::NotPortable,
                RebuildError::Redaction(_) => ResumeError::Redaction,
            },
        )?;
        Ok((res, rebuilt))
    }

    /// Forget the history and start over.
    pub fn new_chat(&self) {
        let mut g = self.shared.lock();
        self.cut(&mut g);
        self.control(&mut g, Control::Abort);
        self.start_over(&mut g);
    }

    /// Another conversation takes over: new id, no history, no open files.
    fn start_over(&self, g: &mut Inner) {
        self.cut(g);
        self.shared.sink.release();
        let id = self.shared.sink.fresh_id();
        self.control(g, Control::Reset { id });
        g.last_context = None;
        g.skills_told.clear();
        g.skills_loaded.clear();
        g.web_tools = None;
        g.mode_notices.clear();
    }

    /// The endpoint the person chose and the device of the last message.
    fn choice(&self) -> (Option<String>, Option<String>) {
        let g = self.shared.lock();
        (g.wanted.clone(), g.device.clone())
    }

    fn resolve(&self, device: Option<&str>, wanted: Option<&str>) -> Result<Resolved, OpError> {
        let providers = &self.shared.providers;
        providers.resolve(device, wanted).map_err(|e| match e {
            ResolveError::NoEndpoint => OpError::NoEndpoint,
            ResolveError::Unusable => OpError::EndpointUnusable,
        })
    }

    fn check_idle(&self) -> Result<(), OpError> {
        check_phase(&self.shared.lock().state)
    }

    fn check_phase_now(&self) -> Result<(), OpError> {
        self.check_idle()
    }

    fn control(&self, g: &mut Inner, op: Control) {
        let at_ms = self.shared.now_ms();
        g.apply(Step::Control { at_ms, op });
    }

    /// Cut the running turn off: flag, task. No await.
    fn cut(&self, g: &mut Inner) {
        g.cancel.store(true, Ordering::SeqCst);
        g.web_asks.clear();
        g.user_asks.clear();
        g.password_asks.clear();
        g.pending_switch = None;
        self.close_questions(g);
        if let Some(handle) = g.abort.take() {
            handle.abort();
        }
    }

    /// Close the `ask_user` cards a stop cuts off, each with its `stopped` event.
    /// A failure to write only skips the event: a stop does not wait for the log
    /// (RL-05). `reduce` gives the calls their result text.
    fn close_questions(&self, g: &mut Inner) {
        for (_, pending) in std::mem::take(&mut g.question_asks) {
            let record = QuestionRecord {
                conversation: g.state.conversation().to_owned(),
                device: g.device.clone(),
                question_count: pending.questions.len(),
                state: QuestionState::Stopped,
                answered_count: 0,
            };
            let _ = self.shared.sink.question_answered(&record);
        }
    }

    fn launch(&self, g: &mut Inner, mut res: Resolved) {
        // The first request of a conversation decides; later ones keep it.
        res.web_tools = *g.web_tools.get_or_insert(res.web_tools);
        let gen = g.state.gen();
        g.cancel = Arc::new(AtomicBool::new(false));
        let task = turn::run(self.shared.clone(), gen, res, g.cancel.clone());
        g.abort = Some(self.shared.handle.spawn(task).abort_handle());
    }
}

fn check_phase(state: &State) -> Result<(), OpError> {
    match state.phase() {
        Phase::Idle => Ok(()),
        _ => Err(OpError::Busy),
    }
}

fn snapshot_of(state: &State) -> Snapshot {
    Snapshot {
        conversation: state.conversation().to_owned(),
        seq: state.seq(),
        phase: state.phase(),
        items: state.items().to_vec(),
        can_retry: state.can_retry(),
        endpoint: state.endpoint().map(view_of),
        context_used: state.meter().used(),
        context_limit: state.meter().limit(),
        queued: state.queued(),
        todos: state.todos().to_vec(),
        suggestions: state.suggestions().to_vec(),
    }
}

pub(crate) fn view_of(e: &EndpointRef) -> EndpointView {
    EndpointView {
        id: e.id.clone(),
        name: e.name.clone(),
        model: e.model.clone(),
    }
}
