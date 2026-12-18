//! The assistant message while it streams in, and how it ends (DESIGN.md 4.9.10).

use serde_json::{json, Value};
use serux_llm::{
    ContentBlock, Redacted, RefusalDetails, Role, StopReason, StreamEvent, Usage, WireMessage,
};

use crate::events::ItemId;
use crate::events::{stop_reason_code, AiEvent, EventBody, Item, NoticeKind, ToolState};
use crate::reduce::{end_turn, fail, notice, push_message, refused};
use crate::state::{DraftBlock, ModelEcho, Phase, State, ToolSlot};

/// `<THINKING_RECORD_MAX_BYTES>`: the most thinking text one `in` line keeps (DESIGN.md 4.9.10).
pub(crate) const THINKING_RECORD_MAX_BYTES: usize = 64 * 1024;

/// Appended where the recorded thinking was cut.
const THINKING_CUT_NOTE: &str = "
…（已截断）";

/// Result for a call whose arguments were not valid JSON.
const BAD_INPUT: &str = "The tool arguments were not valid JSON.";

pub(crate) fn on_model(s: &mut State, at_ms: u64, event: StreamEvent, out: &mut Vec<AiEvent>) {
    match event {
        StreamEvent::TextDelta(t) => append_text(s, t, false, out),
        StreamEvent::ThinkingDelta(t) => append_text(s, t, true, out),
        StreamEvent::ToolCallStart { id, name } => start_tool(s, id, name, out),
        StreamEvent::ToolCallInputDelta { id, json_fragment } => {
            tool_input(s, &id, &json_fragment, out);
        }
        StreamEvent::OpaqueBlock(block) => {
            if block.raw().get("type").and_then(Value::as_str) == Some("compaction") {
                notice(s, NoticeKind::Compacted, "", out);
            }
            s.draft.push(DraftBlock::Opaque(block));
        }
        // The same 80% rule runs on the meter when the response ends.
        StreamEvent::ContextNearLimit { .. } => {}
        StreamEvent::Stop {
            reason,
            usage,
            refusal,
        } => finish(s, at_ms, (reason, refusal), usage, out),
    }
}

fn append_text(s: &mut State, text: String, thinking: bool, out: &mut Vec<AiEvent>) {
    if text.is_empty() {
        return;
    }
    let id = match (s.draft.last(), thinking) {
        (Some(DraftBlock::Thinking(id)), true) | (Some(DraftBlock::Text(id)), false) => *id,
        _ => {
            let id = s.new_item_id();
            let item = if thinking {
                Item::Reasoning {
                    item_id: id,
                    summary: String::new(),
                    interrupted: false,
                }
            } else {
                Item::Assistant {
                    item_id: id,
                    text: String::new(),
                    interrupted: false,
                }
            };
            s.items.push(item.clone());
            s.draft.push(if thinking {
                DraftBlock::Thinking(id)
            } else {
                DraftBlock::Text(id)
            });
            s.emit(out, EventBody::ItemStarted { item });
            id
        }
    };
    match s.item_mut(id) {
        Some(Item::Assistant { text: t, .. }) | Some(Item::Reasoning { summary: t, .. }) => {
            t.push_str(&text);
        }
        _ => {}
    }
    s.emit(
        out,
        EventBody::ItemDelta {
            item_id: id,
            delta: text,
        },
    );
}

fn start_tool(s: &mut State, call_id: String, name: String, out: &mut Vec<AiEvent>) {
    let id = s.new_item_id();
    let item = Item::ToolCall {
        item_id: id,
        call_id: call_id.clone(),
        name,
        input: String::new(),
        state: ToolState::Generating,
        summary: String::new(),
        result: String::new(),
        ask: None,
    };
    s.items.push(item.clone());
    s.draft.push(DraftBlock::Tool(id, call_id));
    s.emit(out, EventBody::ItemStarted { item });
}

fn tool_input(s: &mut State, call_id: &str, fragment: &str, out: &mut Vec<AiEvent>) {
    let found = s.draft.iter().find_map(|b| match b {
        DraftBlock::Tool(id, c) if c == call_id => Some(*id),
        _ => None,
    });
    let Some(id) = found else { return };
    if let Some(Item::ToolCall { input, .. }) = s.item_mut(id) {
        input.push_str(fragment);
    }
    s.emit(
        out,
        EventBody::ItemDelta {
            item_id: id,
            delta: fragment.to_owned(),
        },
    );
}

/// Show what arrived as interrupted and drop it: an incomplete message never
/// enters the history (invariants 2 and 3).
pub(crate) fn interrupt_draft(s: &mut State, out: &mut Vec<AiEvent>) {
    let draft = std::mem::take(&mut s.draft);
    for block in draft {
        let id = match block {
            DraftBlock::Text(id) | DraftBlock::Thinking(id) | DraftBlock::Tool(id, _) => id,
            DraftBlock::Opaque(_) => continue,
        };
        match s.item_mut(id) {
            Some(Item::Assistant { interrupted, .. } | Item::Reasoning { interrupted, .. }) => {
                *interrupted = true;
            }
            Some(Item::ToolCall { state, .. }) => *state = ToolState::Failed,
            _ => {}
        }
        if let Some(item) = s.items.iter().rev().find(|i| i.id() == id).cloned() {
            s.emit(out, EventBody::ItemCompleted { item });
        }
    }
}

fn finish(
    s: &mut State,
    at_ms: u64,
    (reason, refusal): (StopReason, Option<RefusalDetails>),
    usage: Option<Usage>,
    out: &mut Vec<AiEvent>,
) {
    if reason == StopReason::Refusal {
        fail(s, refused(refusal), out);
        return;
    }
    if let Some(u) = usage {
        s.meter
            .measured(u.input_tokens.saturating_add(u.cache_read_tokens));
    }
    s.pending_answers = s
        .draft
        .iter()
        .filter_map(|b| match b {
            DraftBlock::Text(id) => Some(*id),
            _ => None,
        })
        .collect();
    let thoughts = recorded_thinking(s);
    let (message, slots) = complete_draft(s, out);
    let mut body = message_body(&message);
    insert_thinking(&mut body, thoughts);
    s.last_response = Some(body);
    push_message(s, message);
    let has_tools = !slots.is_empty();
    s.slots = slots;
    note_context(s, out);
    if has_tools {
        s.phase = Phase::RunningTools;
        if s.slots.iter().all(|t| t.result.is_some()) {
            // Every call had unreadable arguments: nothing is left to run.
            crate::reduce::complete_tools(s, out);
        }
        return;
    }
    // DESIGN.md §4.9.18: extract suggested follow-ups from the last assistant text
    // before the turn ends, so the window gets them with the completed event.
    extract_suggestions(s, out);
    // DESIGN.md 4.9.1: an answer cut by the output limit says so, so it is not read as finished.
    if reason == StopReason::MaxTokens {
        crate::reduce::notice(s, NoticeKind::OutputLimit, "", out);
    }

    let body = EventBody::TurnCompleted {
        turn: s.turn,
        stop_reason: stop_reason_code(reason).to_owned(),
        usage: usage.map(Into::into),
        elapsed_ms: at_ms.saturating_sub(s.started_ms),
    };
    end_turn(s, out, body);
}

/// Turn the draft into the wire message and the tool slots, completing its items.
fn complete_draft(s: &mut State, out: &mut Vec<AiEvent>) -> (WireMessage, Vec<ToolSlot>) {
    let mut blocks = Vec::new();
    let mut slots = Vec::new();
    for block in std::mem::take(&mut s.draft) {
        match block {
            DraftBlock::Text(id) => {
                let text = item_text(s, id);
                blocks.push(ContentBlock::Text(echo(&text)));
                complete_item(s, id, out);
            }
            DraftBlock::Thinking(id) => complete_item(s, id, out),
            DraftBlock::Opaque(o) => blocks.push(ContentBlock::Opaque(o)),
            DraftBlock::Tool(id, call_id) => {
                let slot = tool_slot(s, id, &call_id);
                blocks.push(ContentBlock::ToolCall {
                    id: call_id,
                    name: slot.name.clone(),
                    input: slot.input.clone(),
                });
                complete_item(s, id, out);
                slots.push(slot);
            }
        }
    }
    let message = WireMessage {
        role: Role::Assistant,
        blocks,
    };
    (message, slots)
}

/// The thinking of the draft with the place each one has among the blocks `message_body`
/// writes (signed blocks are not written, so they take no place).
fn recorded_thinking(s: &State) -> Vec<(usize, String)> {
    let mut at = 0;
    let mut out = Vec::new();
    for block in &s.draft {
        match block {
            DraftBlock::Thinking(id) => {
                if let Some(Item::Reasoning { summary, .. }) =
                    s.items.iter().rev().find(|i| i.id() == *id)
                {
                    out.push((at, cut_thinking(summary)));
                }
            }
            DraftBlock::Opaque(_) => {}
            _ => at += 1,
        }
    }
    out
}

/// At most `THINKING_RECORD_MAX_BYTES`, cut at a character boundary and marked.
fn cut_thinking(text: &str) -> String {
    if text.len() <= THINKING_RECORD_MAX_BYTES {
        return text.to_owned();
    }
    let mut end = THINKING_RECORD_MAX_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{THINKING_CUT_NOTE}", &text[..end])
}

/// Put the thinking back into the `in` body at the places it had. Empty ones are not kept.
fn insert_thinking(body: &mut Value, thoughts: Vec<(usize, String)>) {
    let Some(blocks) = body["content"].as_array_mut() else {
        return;
    };
    let kept = thoughts.into_iter().filter(|(_, t)| !t.is_empty());
    for (added, (at, text)) in kept.enumerate() {
        blocks.insert(at + added, json!({"type": "thinking", "text": text}));
    }
}

fn echo(text: &str) -> Redacted {
    // `ModelEcho` cannot fail.
    Redacted::through(&ModelEcho, text).unwrap_or_else(|_| Redacted::fixed(""))
}

fn item_text(s: &State, id: ItemId) -> String {
    match s.items.iter().rev().find(|i| i.id() == id) {
        Some(Item::Assistant { text, .. }) => text.clone(),
        _ => String::new(),
    }
}

/// Parse the collected arguments. Unreadable ones get their error result now,
/// so nothing is executed with them.
fn tool_slot(s: &mut State, id: ItemId, call_id: &str) -> ToolSlot {
    let (name, raw) = match s.items.iter().rev().find(|i| i.id() == id) {
        Some(Item::ToolCall { name, input, .. }) => (name.clone(), input.clone()),
        _ => (String::new(), String::new()),
    };
    let parsed = if raw.trim().is_empty() {
        Some(json!({}))
    } else {
        serde_json::from_str::<Value>(&raw).ok()
    };
    let bad = parsed.is_none();
    if let Some(Item::ToolCall { state, result, .. }) = s.item_mut(id) {
        *state = if bad {
            BAD_INPUT.clone_into(result);
            ToolState::Failed
        } else {
            ToolState::Running
        };
    }
    ToolSlot {
        call_id: call_id.to_owned(),
        item_id: id,
        name,
        input: parsed.unwrap_or(Value::Null),
        result: bad.then(|| (Redacted::fixed(BAD_INPUT), true)),
        images: Vec::new(),
    }
}

fn complete_item(s: &mut State, id: ItemId, out: &mut Vec<AiEvent>) {
    if let Some(item) = s.items.iter().rev().find(|i| i.id() == id).cloned() {
        s.emit(out, EventBody::ItemCompleted { item });
    }
}

/// The `in` line of `chat.jsonl`: the complete blocks of the answer.
pub(crate) fn message_body(message: &WireMessage) -> Value {
    let blocks: Vec<Value> = message
        .blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::Text(t) => Some(json!({"type": "text", "text": t.as_str()})),
            // The record keeps no pixels: a placeholder with facts only (ADR-0063 I4).
            ContentBlock::Image(i) => Some(json!({
                "kind": "image",
                "id": i.id,
                "media_type": i.media_type,
                "bytes": i.bytes,
                "sha256": i.sha256,
            })),
            ContentBlock::ToolCall { id, name, input } => {
                Some(json!({"type": "tool_use", "id": id, "name": name, "input": input}))
            }
            ContentBlock::ToolResult {
                id,
                content,
                is_error,
            } => Some(
                json!({"type": "tool_result", "id": id, "content": content.as_str(), "is_error": is_error}),
            ),
            ContentBlock::Opaque(_) => None,
        })
        .collect();
    let role = if message.role == Role::User {
        "user"
    } else {
        "assistant"
    };
    json!({ "role": role, "content": blocks })
}

/// Bytes of text in a message, for the context estimate.
pub(crate) fn text_bytes(message: &WireMessage) -> usize {
    message
        .blocks
        .iter()
        .map(|b| match b {
            ContentBlock::Text(t) => t.as_str().len(),
            ContentBlock::ToolResult { content, .. } => content.as_str().len(),
            ContentBlock::ToolCall { input, .. } => input.to_string().len(),
            // The budget counts bytes at 3 per token (DESIGN.md 4.9.8).
            ContentBlock::Image(i) => {
                usize::try_from(i.tokens.saturating_mul(3)).unwrap_or(usize::MAX)
            }
            ContentBlock::Opaque(_) => 0,
        })
        .sum()
}

/// One `context_near` notice when the meter crosses 80%.
pub(crate) fn note_context(s: &mut State, out: &mut Vec<AiEvent>) {
    if s.meter.should_warn() {
        notice(s, NoticeKind::ContextNear, "", out);
    }
}

/// DESIGN.md §4.9.18: parse `<suggested_followups>` from the last assistant item,
/// strip the tag from the display text, store suggestions, and emit the event.
/// Called only for turns that complete normally (no tools to run).
fn extract_suggestions(s: &mut State, out: &mut Vec<AiEvent>) {
    // Find the last assistant text item (the final answer of this turn).
    let last_id = s.items.iter().rev().find_map(|i| match i {
        Item::Assistant { item_id, .. } => Some(*item_id),
        _ => None,
    });
    let Some(id) = last_id else {
        // No assistant text in this turn — clear and move on.
        s.suggestions.clear();
        s.emit(
            out,
            EventBody::SuggestionsChanged {
                suggestions: Vec::new(),
            },
        );
        return;
    };

    let text = item_text(s, id);
    if text.is_empty() {
        s.suggestions.clear();
        s.emit(
            out,
            EventBody::SuggestionsChanged {
                suggestions: Vec::new(),
            },
        );
        return;
    }

    let extracted = crate::followups::extract(&text);
    s.suggestions = extracted.suggestions.clone();

    // If the text changed (tag was stripped), update the item and re-emit
    // ItemCompleted so the window sees the cleaned text.
    let corrected = if extracted.text != text {
        let mut patched = None;
        if let Some(item) = s.items.iter_mut().rev().find(|i| i.id() == id) {
            if let Item::Assistant {
                text: ref mut t, ..
            } = item
            {
                *t = extracted.text;
                patched = Some(item.clone());
            }
        }
        patched
    } else {
        None
    };
    if let Some(item) = corrected {
        s.emit(out, EventBody::ItemCompleted { item });
    }

    s.emit(
        out,
        EventBody::SuggestionsChanged {
            suggestions: extracted.suggestions,
        },
    );
}
