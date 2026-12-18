//! `reduce(state, step) -> events`: the only code that changes a conversation
//! (DESIGN.md 4.9.10, ADR-0043 D-K). No I/O, no await, no clock: the time comes
//! in with the step.

use serux_llm::{ContentBlock, Redacted, RefusalDetails, Role, WireMessage};

use crate::assistant;
use crate::events::{AiEvent, ErrorKind, EventBody, Item, NoticeKind, ToolState, TurnError};
use crate::question::STOPPED_QUESTION_TEXT;
use crate::state::{
    Control, EndpointRef, Failure, Phase, Queued, QueuedView, Resend, ResumeData, State, Step,
    ToolSlot, TurnStep, UserInput,
};
use crate::web::ask::WebAsk;

/// The result the model gets for a call the person stopped before it ran.
pub const STOPPED_TOOL_TEXT: &str = "已被用户停止，未执行";

pub fn reduce(state: &mut State, step: Step) -> Vec<AiEvent> {
    let mut out = Vec::new();
    match step {
        Step::Control { at_ms, op } => control(state, at_ms, op, &mut out),
        Step::Turn { gen, at_ms, step } => {
            // A late step of a turn that was stopped, failed or finished.
            if gen == state.gen && state.phase.is_active() {
                turn_step(state, at_ms, step, &mut out);
            }
        }
    }
    out
}

fn control(s: &mut State, at_ms: u64, op: Control, out: &mut Vec<AiEvent>) {
    match op {
        Control::Begin { input, endpoint } if s.phase == Phase::Idle => {
            s.steps = 0;
            s.tool_bytes = 0;
            start_turn(s, at_ms, endpoint, out);
            show_user(s, input, out);
        }
        Control::Enqueue { input } if s.phase.is_active() => {
            let id = s.next_queue_id;
            s.next_queue_id += 1;
            s.queue.push(Queued { id, input });
            queue_changed(s, Vec::new(), out);
        }
        Control::Unqueue { id } => {
            if let Some(at) = s.queue.iter().position(|q| q.id == id) {
                let taken = s.queue.remove(at);
                queue_changed(s, vec![taken.view()], out);
            }
        }
        // The turn goes on: no new step count, the tool results are in the history.
        Control::Deliver if s.phase == Phase::Preparing && s.unsent.is_none() => {
            if !s.queue.is_empty() {
                let next = s.queue.remove(0);
                show_user(s, next.input, out);
                queue_changed(s, Vec::new(), out);
            }
        }
        Control::BeginQueued if s.phase == Phase::Idle && s.failure.is_none() => {
            if let (false, Some(endpoint)) = (s.queue.is_empty(), s.endpoint.clone()) {
                let next = s.queue.remove(0);
                s.steps = 0;
                s.tool_bytes = 0;
                start_turn(s, at_ms, endpoint, out);
                show_user(s, next.input, out);
                queue_changed(s, Vec::new(), out);
            }
        }
        Control::Retry { endpoint } if s.can_retry() => {
            let resend = s.failure.map(|f| f.resend);
            if resend == Some(Resend::History) {
                s.unsent = None;
            }
            start_turn(s, at_ms, endpoint, out);
        }
        Control::ContinueSteps { endpoint } if s.phase == Phase::PausedAtStepLimit => {
            s.steps = 0;
            start_turn(s, at_ms, endpoint, out);
        }
        Control::UserRan { text } => notice(s, NoticeKind::UserRun, &text, out),
        Control::Abort => stop(s, out),
        Control::Reset { id } if !s.phase.is_active() => reset(s, id, out),
        Control::Resume(data) if !s.phase.is_active() => install(s, *data, out),
        Control::Switched { endpoint } if s.phase == Phase::Idle => {
            s.meter.set_limit(endpoint.context_tokens);
            let text = endpoint.name.clone();
            let view = crate::conversation::view_of(&endpoint);
            s.endpoint = Some(endpoint);
            notice(s, NoticeKind::Switched, &text, out);
            s.emit(out, EventBody::EndpointChanged { endpoint: view });
        }
        // The tool result is already in the history. Another protocol brings a
        // history rebuilt from the record, so the next request has no open call.
        Control::Retarget { endpoint, history } if s.phase == Phase::Preparing => {
            retarget(s, endpoint, history, out);
        }
        _ => {}
    }
}

/// Point the open turn at `endpoint`. `history` replaces the wire history when
/// the protocol changed; the items stay (DESIGN.md 3.6.3).
fn retarget(
    s: &mut State,
    endpoint: EndpointRef,
    history: Option<Vec<serux_llm::WireMessage>>,
    out: &mut Vec<AiEvent>,
) {
    if let Some(history) = history {
        s.history = serux_llm::History::new();
        for message in history {
            s.history.push(message);
        }
    }
    s.meter.set_limit(endpoint.context_tokens);
    let text = endpoint.name.clone();
    let view = crate::conversation::view_of(&endpoint);
    s.endpoint = Some(endpoint);
    notice(s, NoticeKind::Switched, &text, out);
    s.emit(out, EventBody::EndpointChanged { endpoint: view });
}

/// Shows `input` as the person's message and keeps it as the next request's new message.
fn show_user(s: &mut State, input: UserInput, out: &mut Vec<AiEvent>) {
    let item = Item::User {
        item_id: s.new_item_id(),
        text: input.text.clone(),
        refs: input.refs.clone(),
    };
    s.items.push(item.clone());
    s.emit(out, EventBody::ItemCompleted { item });
    s.unsent = Some(input);
}

/// Tells the window what waits now and what left unsent.
fn queue_changed(s: &mut State, returned: Vec<QueuedView>, out: &mut Vec<AiEvent>) {
    let queued = s.queued();
    s.emit(out, EventBody::QueueChanged { queued, returned });
}

/// A stop, a failed turn or a reset empties the queue. What was typed goes back to
/// the window, so no word is lost (AC-222).
fn return_queue(s: &mut State, out: &mut Vec<AiEvent>) {
    if s.queue.is_empty() {
        return;
    }
    let returned: Vec<QueuedView> = s.queue.drain(..).map(|q| q.view()).collect();
    queue_changed(s, returned, out);
}

fn start_turn(s: &mut State, at_ms: u64, endpoint: EndpointRef, out: &mut Vec<AiEvent>) {
    s.gen += 1;
    s.turn += 1;
    s.started_ms = at_ms;
    s.phase = Phase::Preparing;
    s.failure = None;
    // Clear previous turn's suggestions (§4.9.18).
    if !s.suggestions.is_empty() {
        s.suggestions.clear();
    }
    s.meter.set_limit(endpoint.context_tokens);
    let body = EventBody::TurnStarted {
        turn: s.turn,
        endpoint: endpoint.id.clone(),
        model: endpoint.model.clone(),
    };
    s.endpoint = Some(endpoint);
    s.emit(out, body);
}

fn turn_step(s: &mut State, at_ms: u64, step: TurnStep, out: &mut Vec<AiEvent>) {
    match (s.phase, step) {
        (Phase::Preparing, TurnStep::Opened { id }) => opened(s, id, out),
        (Phase::Preparing, TurnStep::Sent { user }) => {
            s.phase = Phase::Streaming;
            if let Some(message) = user {
                s.unsent = None;
                push_message(s, message);
                assistant::note_context(s, out);
            }
        }
        (Phase::Preparing, TurnStep::SkillLoaded { text }) => {
            notice(s, NoticeKind::SkillLoaded, &text, out);
        }
        (Phase::Streaming, TurnStep::Model(event)) => assistant::on_model(s, at_ms, event, out),
        (Phase::Streaming, TurnStep::StreamRetry { attempt }) => {
            stream_retry(s, attempt, out);
        }
        (
            Phase::RunningTools,
            TurnStep::ToolDone {
                call_id,
                content,
                is_error,
                summary,
            },
        ) => tool_done(s, &call_id, (content, is_error, summary), out),
        (Phase::RunningTools, TurnStep::ToolImages { call_id, images }) => {
            if let Some(slot) = s
                .slots
                .iter_mut()
                .find(|t| t.call_id == call_id && t.result.is_none())
            {
                slot.images = images;
            }
        }
        (Phase::RunningTools, TurnStep::WebAsking { call_id, ask }) => {
            set_ask(s, &call_id, Some(ask), out);
        }
        (Phase::RunningTools, TurnStep::WebAnswered { call_id }) => set_ask(s, &call_id, None, out),
        (Phase::RunningTools, TurnStep::TodosUpdated { todos }) => {
            s.todos = todos.clone();
            s.emit(out, EventBody::TodosChanged { todos });
        }
        (_, TurnStep::Fail(error)) => fail(s, error, out),
        _ => {}
    }
}

/// Put the question on the card of an open call, or take it off again. A call
/// that already has its result is left alone.
fn set_ask(s: &mut State, call_id: &str, ask: Option<WebAsk>, out: &mut Vec<AiEvent>) {
    let Some(item_id) = s
        .slots
        .iter()
        .find(|t| t.call_id == call_id && t.result.is_none())
        .map(|t| t.item_id)
    else {
        return;
    };
    let asking = ask.is_some();
    if let Some(Item::ToolCall {
        state, ask: slot, ..
    }) = s.item_mut(item_id)
    {
        *state = if asking {
            ToolState::Asking
        } else {
            ToolState::Running
        };
        *slot = ask;
    }
    if let Some(item) = s.items.iter().rev().find(|i| i.id() == item_id).cloned() {
        s.emit(out, EventBody::ItemCompleted { item });
    }
}

/// Append a complete message to the wire history and count its text.
pub(crate) fn push_message(s: &mut State, message: WireMessage) {
    s.meter.add_text(assistant::text_bytes(&message));
    s.history.push(message);
}

/// The turn ended badly. What was shown stays, marked interrupted; what was
/// not complete never reaches the history (invariants 2 and 3).
pub(crate) fn fail(s: &mut State, error: TurnError, out: &mut Vec<AiEvent>) {
    wind_down(s, out);
    return_queue(s, out);
    let resend = if s.unsent.is_some() {
        Resend::FromInput
    } else {
        Resend::History
    };
    s.failure = Some(Failure {
        retryable: error.retryable,
        resend,
    });
    end_turn(
        s,
        out,
        EventBody::TurnFailed {
            turn: s.turn,
            error,
        },
    );
}

/// Leave the state consistent whatever phase the turn was in.
fn wind_down(s: &mut State, out: &mut Vec<AiEvent>) {
    assistant::interrupt_draft(s, out);
    if s.phase == Phase::RunningTools {
        stop_pending_tools(s, out);
    }
}

pub(crate) fn end_turn(s: &mut State, out: &mut Vec<AiEvent>, body: EventBody) {
    s.gen += 1;
    s.phase = Phase::Idle;
    s.emit(out, body);
}

fn stop(s: &mut State, out: &mut Vec<AiEvent>) {
    if s.phase == Phase::Idle {
        return;
    }
    wind_down(s, out);
    s.unsent = None;
    s.failure = None;
    return_queue(s, out);
    notice(s, NoticeKind::Stopped, "", out);
    let turn = s.turn;
    end_turn(s, out, EventBody::TurnStopped { turn });
}

/// Discard the incomplete answer and stay in `Streaming` for the retry
/// (DESIGN.md §4.9.10 "流中断自动重试").
fn stream_retry(s: &mut State, attempt: u32, out: &mut Vec<AiEvent>) {
    assistant::interrupt_draft(s, out);
    notice(s, NoticeKind::StreamRetry, &attempt.to_string(), out);
    // Phase stays Streaming: the turn task will rebuild the request and
    // call the adapter again.
}

/// The directory exists. The event carries the (possibly new) id.
fn opened(s: &mut State, id: String, out: &mut Vec<AiEvent>) {
    s.opened = true;
    s.conversation = id.clone();
    s.emit(out, EventBody::ConversationChanged { id });
}

/// `New`. `Reset` still carries the old id, so a window that follows one
/// conversation sees it; `ConversationChanged` carries the new one.
fn reset(s: &mut State, id: String, out: &mut Vec<AiEvent>) {
    clear(s);
    s.emit(out, EventBody::Reset);
    s.opened = false;
    s.conversation = id.clone();
    s.emit(out, EventBody::ConversationChanged { id });
}

/// Everything a conversation holds, emptied.
fn clear(s: &mut State) {
    s.items.clear();
    s.answer_seqs.clear();
    s.pending_answers.clear();
    s.history = serux_llm::History::new();
    s.draft.clear();
    s.slots.clear();
    s.unsent = None;
    s.queue.clear();
    s.todos.clear();
    s.failure = None;
    s.steps = 0;
    s.tool_bytes = 0;
    s.meter.clear();
    s.phase = Phase::Idle;
}

/// `Resume`: a stored conversation replaces the open one. The window gets
/// `Reset` under the old id, `ConversationChanged`, every item, then the
/// notices (resumed, cut turns, damaged record).
fn install(s: &mut State, d: ResumeData, out: &mut Vec<AiEvent>) {
    clear(s);
    s.emit(out, EventBody::Reset);
    s.conversation = d.id.clone();
    s.opened = true;
    s.emit(out, EventBody::ConversationChanged { id: d.id });
    s.next_item = d.items.iter().map(Item::id).max().unwrap_or(0) + 1;
    s.answer_seqs = d.answer_seqs;
    if !d.todos.is_empty() {
        s.todos = d.todos.clone();
        s.emit(out, EventBody::TodosChanged { todos: d.todos });
    }
    // The times go first, so the window has them when each item arrives.
    if !d.times.is_empty() {
        s.emit(out, EventBody::ItemTimes { times: d.times });
    }
    let mut items = d.items;
    let suggestions = restore_followups(&mut items);
    for item in items {
        s.items.push(item.clone());
        s.emit(out, EventBody::ItemCompleted { item });
    }
    if !suggestions.is_empty() {
        s.suggestions.clone_from(&suggestions);
        s.emit(out, EventBody::SuggestionsChanged { suggestions });
    }
    for message in d.history {
        s.history.push(message);
    }
    s.meter.set_limit(d.endpoint.context_tokens);
    let bytes = d.used_tokens.saturating_mul(crate::budget::BYTES_PER_TOKEN);
    s.meter
        .add_text(usize::try_from(bytes).unwrap_or(usize::MAX));
    s.endpoint = Some(d.endpoint);
    if d.announce {
        notice(s, NoticeKind::Resumed, "", out);
    }
    if d.dropped_turns > 0 {
        notice(
            s,
            NoticeKind::ResumeTruncated,
            &d.dropped_turns.to_string(),
            out,
        );
    }
    if let Some(line) = d.partial_at {
        notice(s, NoticeKind::ResumePartial, &line.to_string(), out);
    }
}

/// DESIGN.md 4.9.18: the follow-ups of the last answer of a stored conversation. Only a
/// finished answer that ends the record counts; the tag is taken out of its text.
fn restore_followups(items: &mut [Item]) -> Vec<String> {
    let Some(Item::Assistant {
        text,
        interrupted: false,
        ..
    }) = items.last_mut()
    else {
        return Vec::new();
    };
    let extracted = crate::followups::extract(text);
    *text = extracted.text;
    extracted.suggestions
}

pub(crate) fn notice(s: &mut State, kind: NoticeKind, text: &str, out: &mut Vec<AiEvent>) {
    let item = Item::Notice {
        item_id: s.new_item_id(),
        notice: kind,
        text: text.to_owned(),
    };
    s.items.push(item.clone());
    s.emit(out, EventBody::ItemCompleted { item });
}

/// Tool calls are asked for results in order, but they may finish in any order.
fn tool_done(
    s: &mut State,
    call_id: &str,
    (content, is_error, summary): (Redacted, bool, String),
    out: &mut Vec<AiEvent>,
) {
    let Some(slot) = s
        .slots
        .iter_mut()
        .find(|t| t.call_id == call_id && t.result.is_none())
    else {
        return;
    };
    let text = content.as_str().to_owned();
    slot.result = Some((content, is_error));
    // ADR-0068 L2: scrub the inline password from the tool call input so it
    // does not enter subsequent model requests, the conversation file or the
    // frontend state.
    if slot.name == "login" {
        if let Some(obj) = slot.input.as_object_mut() {
            if obj.contains_key("password") {
                obj.insert(
                    "password".to_owned(),
                    serde_json::Value::String("[REDACTED]".to_owned()),
                );
                // Also patch the wire history so the password is gone from
                // future model requests.
                s.history
                    .redact_tool_input(&slot.call_id, "password", "[REDACTED]");
            }
        }
    }
    let item_id = slot.item_id;
    if !is_error {
        let bytes = u64::try_from(text.len()).unwrap_or(u64::MAX);
        s.tool_bytes = s.tool_bytes.saturating_add(bytes);
    }
    finish_tool_item(s, item_id, (is_error, summary, text), out);
    if s.slots.iter().all(|t| t.result.is_some()) {
        complete_tools(s, out);
    }
}

/// The card of a finished call: its state, the one-line summary and what the
/// model was given back.
fn finish_tool_item(
    s: &mut State,
    item_id: u64,
    (is_error, line, text): (bool, String, String),
    out: &mut Vec<AiEvent>,
) {
    let state = if is_error {
        ToolState::Failed
    } else {
        ToolState::Done
    };
    if let Some(Item::ToolCall {
        state: slot_state,
        summary,
        result,
        ask,
        ..
    }) = s.item_mut(item_id)
    {
        *ask = None;
        *slot_state = state;
        *summary = line;
        *result = text;
    }
    if let Some(item) = s.items.iter().rev().find(|i| i.id() == item_id).cloned() {
        s.emit(out, EventBody::ItemCompleted { item });
    }
}

/// Put the results of the last assistant message into one user message.
/// Returns how many calls it answered.
fn push_results(s: &mut State) -> usize {
    let slots: Vec<ToolSlot> = std::mem::take(&mut s.slots);
    let blocks: Vec<ContentBlock> = slots
        .iter()
        .filter_map(|t| {
            t.result
                .as_ref()
                .map(|(content, is_error)| ContentBlock::ToolResult {
                    id: t.call_id.clone(),
                    content: content.clone(),
                    is_error: *is_error,
                })
        })
        .collect();
    // The page images the person confirmed follow all the results.
    let images = slots
        .iter()
        .flat_map(|t| t.images.iter().cloned().map(ContentBlock::Image));
    let blocks: Vec<ContentBlock> = blocks.into_iter().chain(images).collect();
    push_message(
        s,
        WireMessage {
            role: Role::User,
            blocks,
        },
    );
    slots.len()
}

/// All results are in: send them back in one message, then pause at the step
/// limit or get ready for the next request.
pub(crate) fn complete_tools(s: &mut State, out: &mut Vec<AiEvent>) {
    let answered = push_results(s);
    s.steps += u32::try_from(answered).unwrap_or(u32::MAX);
    if s.steps >= s.max_steps {
        s.gen += 1;
        s.phase = Phase::PausedAtStepLimit;
        notice(s, NoticeKind::StepLimit, "", out);
        let body = EventBody::StepLimit {
            turn: s.turn,
            steps: s.steps,
        };
        s.emit(out, body);
    } else {
        s.phase = Phase::Preparing;
    }
}

/// Invariant 4: calls that did not finish get an error result, so every
/// `ToolUse` in the history has its `ToolResult`.
fn stop_pending_tools(s: &mut State, out: &mut Vec<AiEvent>) {
    let open: Vec<(u64, &'static str)> = s
        .slots
        .iter_mut()
        .filter(|t| t.result.is_none())
        .map(|t| {
            // A question card that was open has its own fixed text (DESIGN.md 4.9.16).
            let text = if t.name == "ask_user" {
                STOPPED_QUESTION_TEXT
            } else {
                STOPPED_TOOL_TEXT
            };
            t.result = Some((Redacted::fixed(text), true));
            (t.item_id, text)
        })
        .collect();
    for (item_id, text) in open {
        let stopped = (true, String::new(), text.to_owned());
        finish_tool_item(s, item_id, stopped, out);
    }
    push_results(s);
}

/// The error for a refusal. `details` come from the endpoint and are already
/// bounded by `serux-llm`; the message stays a fixed sentence.
pub(crate) fn refused(details: Option<RefusalDetails>) -> TurnError {
    let mut error = TurnError::new(ErrorKind::Refused, false, "the model declined to answer");
    if let Some(d) = details {
        error.category = d.category;
        error.explanation = d.explanation;
    }
    error
}
