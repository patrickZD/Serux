//! Rebuild a conversation from its `chat.jsonl` (DESIGN.md 4.9.13, T73).
//!
//! A pure function of the lines: no file, no clock, no network. It only reads
//! the redacted `out`, `in` and `tool` lines, so nothing that was not already
//! sent can come back (RL-08, RL-16), and it runs every text through the
//! current redactor again, so settings changed since then apply to old content.

use std::collections::HashMap;

use serde_json::Value;
use serux_llm::{ContentBlock, RedactError, Redacted, Redactor, Role, WireMessage};

use crate::assistant::text_bytes;
use crate::budget::BYTES_PER_TOKEN;
use crate::events::{Item, ToolState};
use crate::ports::Protocol;
use crate::prompt::{mode_notice, person_text};
use crate::question::STOPPED_QUESTION_TEXT;
use crate::reduce::STOPPED_TOOL_TEXT;

/// The line format version this code reads (`CHAT_LINE_VERSION` in the store).
const LINE_VERSION: u64 = 1;

/// The endpoint the conversation continues on.
#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub protocol: Protocol,
    pub context_tokens: u64,
}

#[derive(Debug)]
pub enum ResumeError {
    /// A compaction block cannot be replayed on another kind of endpoint, and
    /// what came before it is no longer in the record (DESIGN.md 4.9.13).
    NotPortable,
    /// The redactor failed: nothing is sent (RL-08).
    Redaction(RedactError),
}

/// What a resume needs to install.
#[derive(Debug)]
pub struct Rebuilt {
    /// The wire history, in the order the live loop would have built it.
    pub history: Vec<WireMessage>,
    /// What the window shows: every turn, also the ones cut from the history.
    pub items: Vec<Item>,
    /// How many of the earliest turns are not in `history` (budget).
    pub dropped_turns: usize,
    /// The 1-based number of the first line that could not be read.
    pub stopped_at: Option<u64>,
    /// How many lines were read before that.
    pub valid_lines: usize,
    /// Blocks that were not text or tool calls (signed thinking and the like).
    pub dropped_blocks: usize,
    pub last_endpoint: Option<String>,
    pub last_model: Option<String>,
    /// Estimated size of `history` in tokens (3 bytes per token, 4.9.12).
    pub used_tokens: u64,
    /// When each item was written: milliseconds since the epoch, taken from the
    /// `ts` of the line it came from. An item whose line had no readable time is
    /// left out, and the window shows no time for it.
    pub times: HashMap<u64, i64>,
    /// The model each item's line recorded; items whose line named none are left out.
    pub models: HashMap<u64, String>,
    /// Modes the person switched to after the last user message: they go in
    /// front of the next one (T141).
    pub mode_notices: Vec<String>,
    /// The `seq` of the `in` line each assistant text item came from, by item id
    /// (the key of an answer's feedback, DESIGN.md 4.13.4).
    pub answer_seqs: HashMap<u64, u64>,
    /// What the stored messages told the model about Skills, so the first
    /// message after a resume does not list them again (DESIGN.md 4.9.3).
    pub skills_told: std::collections::BTreeMap<String, String>,
    /// The list of the latest successful `update_todos` call (DESIGN.md 4.9.17 (e)).
    pub todos: Vec<crate::tools::TodoItem>,
}

/// Read the `ts` the chat log writes, `YYYY-MM-DDTHH:MM:SS.mmmZ` (UTC), as
/// milliseconds since the epoch. Anything else is `None`: this is not a general
/// date parser, and a line written by another version is not guessed at.
pub fn parse_ts_ms(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    let digits = |from: usize, len: usize| -> Option<i64> {
        let part = b.get(from..from + len)?;
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| part.iter().fold(0i64, |n, d| n * 10 + i64::from(d - b'0')))
    };
    let punct_ok = b.len() == 24
        && [
            (4, b'-'),
            (7, b'-'),
            (10, b'T'),
            (13, b':'),
            (16, b':'),
            (19, b'.'),
            (23, b'Z'),
        ]
        .iter()
        .all(|&(at, c)| b[at] == c);
    if !punct_ok {
        return None;
    }
    let (y, m, d) = (digits(0, 4)?, digits(5, 2)?, digits(8, 2)?);
    let (h, mi, s, ms) = (
        digits(11, 2)?,
        digits(14, 2)?,
        digits(17, 2)?,
        digits(20, 3)?,
    );
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    let secs = days_from_civil(y, m, d) * 86_400 + h * 3_600 + mi * 60 + s;
    Some(secs * 1_000 + ms)
}

/// Days from 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's
/// `days_from_civil`). A day past the end of its month rolls into the next one.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// One line that passed the checks.
struct Line {
    seq: u64,
    kind: String,
    endpoint: String,
    model: String,
    /// `ts` in milliseconds, when it could be read.
    at_ms: Option<i64>,
    body: Value,
}

fn parse_line(raw: &str, expect_seq: u64) -> Option<Line> {
    let v: Value = serde_json::from_str(raw).ok()?;
    if v["v"].as_u64()? != LINE_VERSION || v["seq"].as_u64()? != expect_seq {
        return None;
    }
    let kind = v["kind"].as_str()?.to_owned();
    if !matches!(kind.as_str(), "out" | "in" | "tool" | "note" | "feedback") {
        return None;
    }
    Some(Line {
        seq: expect_seq,
        kind,
        endpoint: v["endpoint"].as_str().unwrap_or_default().to_owned(),
        model: v["model"].as_str().unwrap_or_default().to_owned(),
        at_ms: v["ts"].as_str().and_then(parse_ts_ms),
        body: v["body"].clone(),
    })
}

/// A user turn: from one new user message to the last message it caused.
#[derive(Default)]
struct Turn {
    messages: Vec<WireMessage>,
    items: Vec<Item>,
}

struct Builder<'a> {
    redactor: &'a dyn Redactor,
    turns: Vec<Turn>,
    /// Calls of the last assistant message that have no result message yet.
    calls: Vec<(String, usize)>,
    results: HashMap<String, (String, bool)>,
    next_item: u64,
    dropped_blocks: usize,
    compaction: bool,
    /// The time of the line being fed; every item it makes gets it.
    line_at_ms: Option<i64>,
    times: HashMap<u64, i64>,
    line_model: Option<String>,
    models: HashMap<u64, String>,
    /// `note` lines of a mode switch not yet placed in front of a user message.
    notices: Vec<String>,
    /// The `seq` of the line being fed, and the lines the answer items came from.
    line_seq: u64,
    answer_seqs: HashMap<u64, u64>,
    skills_told: std::collections::BTreeMap<String, String>,
    todos: Vec<crate::tools::TodoItem>,
    /// Calls of `read_pdf` whose page images were sent (a `pdf_page_image` note).
    pdf_images: std::collections::HashSet<String>,
}

impl<'a> Builder<'a> {
    fn new(redactor: &'a dyn Redactor) -> Self {
        Self {
            redactor,
            turns: Vec::new(),
            calls: Vec::new(),
            results: HashMap::new(),
            next_item: 1,
            dropped_blocks: 0,
            compaction: false,
            line_at_ms: None,
            times: HashMap::new(),
            line_model: None,
            models: HashMap::new(),
            notices: Vec::new(),
            line_seq: 0,
            answer_seqs: HashMap::new(),
            skills_told: std::collections::BTreeMap::new(),
            todos: Vec::new(),
            pdf_images: std::collections::HashSet::new(),
        }
    }

    /// The next item number. Every item is made through here, so this is where
    /// it takes the time of the line it came from.
    fn item_id(&mut self) -> u64 {
        let id = self.next_item;
        self.next_item += 1;
        if let Some(at) = self.line_at_ms {
            self.times.insert(id, at);
        }
        if let Some(m) = &self.line_model {
            self.models.insert(id, m.clone());
        }
        id
    }

    fn text(&self, raw: &str) -> Result<Redacted, ResumeError> {
        Redacted::through(self.redactor, raw).map_err(ResumeError::Redaction)
    }

    fn turn(&mut self) -> &mut Turn {
        if self.turns.is_empty() {
            self.turns.push(Turn::default());
        }
        let last = self.turns.len() - 1;
        &mut self.turns[last]
    }

    fn feed(&mut self, line: &Line) -> Result<(), ResumeError> {
        self.line_at_ms = line.at_ms;
        self.line_model = Some(line.model.clone()).filter(|m| !m.is_empty());
        self.line_seq = line.seq;
        match line.kind.as_str() {
            "out" => self.out(&line.body),
            "in" => self.assistant(&line.body),
            "tool" => {
                self.tool(&line.body);
                Ok(())
            }
            "note" => self.note(&line.body),
            // A rating of an answer is for the window and never part of the history.
            _ => Ok(()),
        }
    }

    /// A `note` is read for what it says it is: a mode switch waits for the next
    /// user message. A note of a kind this code does not know is skipped, as an
    /// older reader skips this one (T141, DESIGN.md 4.13.3).
    fn note(&mut self, body: &Value) -> Result<(), ResumeError> {
        if body["what"] == "mode_changed" {
            if let Some(to) = body["to"].as_str().filter(|t| mode_notice(t).is_some()) {
                self.notices.push(to.to_owned());
            }
        } else if body["what"] == "user_run" {
            self.user_run(body)?;
        } else if body["what"] == "pdf_page_image" {
            if let Some(id) = body["call_id"].as_str() {
                self.pdf_images.insert(id.to_owned());
            }
        }
        Ok(())
    }

    /// A command the person ran with a suggestion's "run" button (T168, AC-44). It is a row for
    /// the window only and never part of the wire history, so it goes on the items of the last
    /// turn, after the answer it came from. Before any message there is nothing to put it after.
    fn user_run(&mut self, body: &Value) -> Result<(), ResumeError> {
        let Some(command) = body["command"].as_str().filter(|c| !c.is_empty()) else {
            return Ok(());
        };
        if self.turns.is_empty() {
            return Ok(());
        }
        // The note was redacted when it was written; the reader redacts again like any text.
        let command = self
            .text(command)?
            .as_str()
            .replace(['\t', '\n', '\r'], " ");
        // No exit code seen stays empty; it is never read as a zero (RL-09).
        let exit = body["exit_code"]
            .as_i64()
            .map(|c| c.to_string())
            .unwrap_or_default();
        let ms = body["duration_ms"].as_u64().unwrap_or(0);
        let item = Item::Notice {
            item_id: self.item_id(),
            notice: crate::events::NoticeKind::UserRun,
            text: format!("{command}\t{exit}\t{ms}"),
        };
        self.turn().items.push(item);
        Ok(())
    }

    fn tool(&mut self, body: &Value) {
        let (Some(id), Some(content)) = (body["call_id"].as_str(), body["content"].as_str()) else {
            return;
        };
        let is_error = body["is_error"].as_bool().unwrap_or(false);
        self.results
            .insert(id.to_owned(), (content.to_owned(), is_error));
    }
}

/// What the model reads where a stored message had an image (ADR-0063 I4).
pub const IMAGE_NOT_KEPT: &str = "[An image was attached here. It was not saved.]";

/// What the model reads where a stored `read_pdf` result was (DESIGN.md 4.17.6).
/// The record keeps facts about the text, never the text.
pub const PDF_NOT_KEPT: &str = "[A PDF was read here. The text was not saved.]";

/// The same, for a read whose page images were also sent (ADR-0070 G3): the
/// record keeps their names and hashes, never the pixels.
pub const PDF_IMAGES_NOT_KEPT: &str =
    "[A PDF was read here. The text was not saved.] [Pages of it were sent as images. They were not saved.]";

impl Builder<'_> {
    /// `out` line: the new user message(s) of a request. A request that only
    /// continues after tool results carries none.
    fn out(&mut self, body: &Value) -> Result<(), ResumeError> {
        self.close_calls()?;
        for message in body["messages"].as_array().into_iter().flatten() {
            if message["role"] != "user" {
                continue;
            }
            let mut blocks = Vec::new();
            let mut shown = None;
            for to in std::mem::take(&mut self.notices) {
                if let Some(text) = mode_notice(&to) {
                    blocks.push(ContentBlock::Text(Redacted::fixed(text)));
                }
            }
            let notices = blocks.len();
            let mut refs = Vec::new();
            let mut skill_row = None;
            for block in message["content"].as_array().into_iter().flatten() {
                // A stored image is a placeholder: the model gets one fixed
                // sentence for that spot, never pixels (ADR-0063 I4).
                if block["kind"] == "image" {
                    let id = block["id"].as_str().unwrap_or_default();
                    refs.push(crate::Card::Image(crate::file_ref::ImageRef::new(id)));
                    blocks.push(ContentBlock::Text(Redacted::fixed(IMAGE_NOT_KEPT)));
                    continue;
                }
                let Some(raw) = block["text"].as_str().filter(|_| block["type"] == "text") else {
                    continue;
                };
                self.skills_told.extend(crate::skill_context::told_in(raw));
                skill_row = skill_row.or_else(|| crate::skill_context::loaded_row_in(raw));
                let text = self.text(raw)?;
                shown.get_or_insert_with(|| person_text(text.as_str()).to_owned());
                blocks.push(ContentBlock::Text(text));
            }
            if blocks.len() == notices {
                continue;
            }
            let item = Item::User {
                item_id: self.item_id(),
                text: shown.unwrap_or_default(),
                refs,
            };
            let mut items = vec![item];
            // The row of a `/<name>` message, as the live conversation showed it.
            if let Some(text) = skill_row {
                items.push(Item::Notice {
                    item_id: self.item_id(),
                    notice: crate::events::NoticeKind::SkillLoaded,
                    text,
                });
            }
            self.turns.push(Turn {
                messages: vec![WireMessage {
                    role: Role::User,
                    blocks,
                }],
                items,
            });
        }
        Ok(())
    }

    /// `in` line: the complete assistant message. Blocks that are not text or
    /// tool calls cannot be replayed (they carry signatures only their model
    /// accepts, and the record does not keep them), so they are counted.
    fn assistant(&mut self, body: &Value) -> Result<(), ResumeError> {
        self.close_calls()?;
        let mut blocks = Vec::new();
        let mut items = Vec::new();
        let mut calls = Vec::new();
        for block in body["content"].as_array().into_iter().flatten() {
            match block["type"].as_str() {
                Some("text") => {
                    let text = self.text(block["text"].as_str().unwrap_or_default())?;
                    let item_id = self.item_id();
                    self.answer_seqs.insert(item_id, self.line_seq);
                    items.push(Item::Assistant {
                        item_id,
                        text: text.as_str().to_owned(),
                        interrupted: false,
                    });
                    blocks.push(ContentBlock::Text(text));
                }
                Some("tool_use") => {
                    let id = block["id"].as_str().unwrap_or_default().to_owned();
                    let name = block["name"].as_str().unwrap_or_default().to_owned();
                    let input = block["input"].clone();
                    let item_id = self.item_id();
                    items.push(Item::ToolCall {
                        item_id,
                        call_id: id.clone(),
                        name: name.clone(),
                        input: input.to_string(),
                        state: ToolState::Done,
                        summary: String::new(),
                        result: String::new(),
                        ask: None,
                    });
                    calls.push((id.clone(), items.len() - 1));
                    blocks.push(ContentBlock::ToolCall { id, name, input });
                }
                // Kept for display only: no signature was recorded, so it never goes back
                // to the model (DESIGN.md 4.9.10).
                Some("thinking") => {
                    items.push(Item::Reasoning {
                        item_id: self.item_id(),
                        summary: block["text"].as_str().unwrap_or_default().to_owned(),
                        interrupted: false,
                    });
                }
                other => {
                    self.dropped_blocks += 1;
                    self.compaction |= other == Some("compaction");
                }
            }
        }
        if blocks.is_empty() {
            return Ok(());
        }
        let turn = self.turn();
        let base = turn.items.len();
        turn.items.extend(items);
        turn.messages.push(WireMessage {
            role: Role::Assistant,
            blocks,
        });
        self.calls = calls.into_iter().map(|(id, at)| (id, base + at)).collect();
        Ok(())
    }

    /// What a call with no recorded result is told: the same text `reduce` writes
    /// when the person stops the turn, so a resumed record reads like a live one.
    fn stopped_text(&mut self, at: usize) -> &'static str {
        match self.turn().items.get(at) {
            Some(Item::ToolCall { name, .. }) if name == "ask_user" => STOPPED_QUESTION_TEXT,
            _ => STOPPED_TOOL_TEXT,
        }
    }

    /// The user message that answers the last assistant message's tool calls.
    /// A call with no recorded result was stopped or cut off: it gets the fixed
    /// "stopped" result, so every call has one (invariant 1).
    fn close_calls(&mut self) -> Result<(), ResumeError> {
        if self.calls.is_empty() {
            return Ok(());
        }
        let calls = std::mem::take(&mut self.calls);
        let mut blocks = Vec::new();
        let mut failed = Vec::new();
        let mut texts = Vec::new();
        let mut done = Vec::new();
        for (id, at) in calls {
            let (content, is_error) = match self.results.remove(&id) {
                Some((text, false)) if text == PDF_NOT_KEPT && self.pdf_images.contains(&id) => {
                    (Redacted::fixed(PDF_IMAGES_NOT_KEPT), false)
                }
                Some((text, is_error)) => (self.text(&text)?, is_error),
                None => (Redacted::fixed(self.stopped_text(at)), true),
            };
            if is_error {
                failed.push(at);
            } else {
                done.push(at);
            }
            texts.push((at, content.as_str().to_owned()));
            blocks.push(ContentBlock::ToolResult {
                id,
                content,
                is_error,
            });
        }
        self.results.clear();
        let turn = self.turn();
        // The card shows what the model was given back.
        for (at, text) in texts {
            if let Some(Item::ToolCall { result, .. }) = turn.items.get_mut(at) {
                *result = text;
            }
        }
        // The latest successful `update_todos` is the list; the input was checked
        // when it was made, and is checked again here (an old record is data).
        let mut latest = None;
        for at in done {
            if let Some(Item::ToolCall { name, input, .. }) = turn.items.get(at) {
                if name == "update_todos" {
                    let parsed = serde_json::from_str::<Value>(input)
                        .ok()
                        .and_then(|v| crate::tools::parse_update_todos(&v).ok());
                    if let Some(call) = parsed {
                        latest = Some(call.todos);
                    }
                }
            }
        }
        if let Some(todos) = latest {
            self.todos = todos;
        }
        let turn = self.turn();
        for at in failed {
            if let Some(Item::ToolCall { state, .. }) = turn.items.get_mut(at) {
                *state = ToolState::Failed;
            }
        }
        turn.messages.push(WireMessage {
            role: Role::User,
            blocks,
        });
        Ok(())
    }
}

fn tokens(bytes: u64) -> u64 {
    bytes.div_ceil(BYTES_PER_TOKEN)
}

/// Rebuild from the lines of a `chat.jsonl`, in file order. Stops at the first
/// line that cannot be read (bad JSON, unknown version or kind, `seq` not one
/// more than the line before) and says where. Texts go through `redactor`.
pub fn rebuild(
    lines: &[&str],
    target: &Target,
    redactor: &dyn Redactor,
) -> Result<Rebuilt, ResumeError> {
    rebuild_skipping(lines, target, redactor, &[])
}

/// A `seq` range of lines a rollback folded away, both ends included.
pub type SkippedRange = (u64, u64);

/// As `rebuild`, but the lines in `skipped` (T146, RL-25) are read and checked
/// like the others and then left out: they are not in the history, the items or
/// the times. `chat.jsonl` itself is never changed, so the record stays whole.
pub fn rebuild_skipping(
    lines: &[&str],
    target: &Target,
    redactor: &dyn Redactor,
    skipped: &[SkippedRange],
) -> Result<Rebuilt, ResumeError> {
    let mut b = Builder::new(redactor);
    let mut stopped_at = None;
    let mut valid = 0usize;
    let mut parsed = 0u64;
    let (mut endpoint, mut model) = (None, None);
    for (index, raw) in lines.iter().enumerate() {
        if raw.trim().is_empty() {
            continue;
        }
        let Some(line) = parse_line(raw, parsed) else {
            stopped_at = Some(index as u64 + 1);
            break;
        };
        // `parse_line` made sure the `seq` of this line is `parsed`.
        let folded = skipped.iter().any(|(a, z)| (*a..=*z).contains(&parsed));
        if !folded {
            b.feed(&line)?;
            if line.kind == "out" {
                endpoint = Some(line.endpoint);
                model = Some(line.model);
            }
        }
        parsed += 1;
        valid = index + 1;
    }
    b.close_calls()?;
    if b.compaction && target.protocol != Protocol::Anthropic {
        return Err(ResumeError::NotPortable);
    }
    Ok(finish(b, target, valid, stopped_at, endpoint, model))
}

fn finish(
    b: Builder<'_>,
    target: &Target,
    valid: usize,
    stopped_at: Option<u64>,
    last_endpoint: Option<String>,
    last_model: Option<String>,
) -> Rebuilt {
    let sizes: Vec<u64> = b
        .turns
        .iter()
        .map(|t| t.messages.iter().map(|m| text_bytes(m) as u64).sum())
        .collect();
    let mut total: u64 = sizes.iter().sum();
    let limit = target.context_tokens / 2;
    let mut dropped = 0;
    // Whole turns, oldest first; the newest turn stays even when it is alone
    // over the limit: cutting it would leave nothing to talk about.
    while dropped + 1 < b.turns.len() && tokens(total) > limit {
        total -= sizes[dropped];
        dropped += 1;
    }
    let dropped_blocks = b.dropped_blocks;
    let times = b.times;
    let models = b.models;
    let mode_notices = b.notices;
    let answer_seqs = b.answer_seqs;
    let skills_told = b.skills_told;
    let todos = b.todos;
    let mut history = Vec::new();
    let mut items = Vec::new();
    for (i, turn) in b.turns.into_iter().enumerate() {
        items.extend(turn.items);
        if i >= dropped {
            history.extend(turn.messages);
        }
    }
    Rebuilt {
        history,
        items,
        dropped_turns: dropped,
        stopped_at,
        valid_lines: valid,
        dropped_blocks,
        last_endpoint,
        last_model,
        used_tokens: tokens(total),
        times,
        models,
        mode_notices,
        answer_seqs,
        skills_told,
        todos,
    }
}
