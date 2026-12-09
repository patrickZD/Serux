//! The rows a timeline page shows and the entries of its index (DESIGN.md 3.1.21).
//!
//! The index keeps a time, a source, a connection and a file position per entry, never the
//! text of a line: the text is read again from the file for the rows a page shows.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Where a row comes from: the four sources of DESIGN.md 3.1.21.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// What the person typed, up to Enter. A credential is a row with fixed text.
    Input,
    /// One AI action, from its `action.*` events.
    Action,
    /// What the device sent, frames less than the gap apart as one row.
    Output,
    /// `mode.changed`, `connection.state`, `takeover`, `stop`.
    System,
}

/// The decision and the result of an AI action, as the audit log recorded them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionRow {
    /// The conversation that proposed it; `None` before v0.3.1, which did not write it.
    pub conversation_id: Option<String>,
    /// The model id of the endpoint that proposed it; empty when not recorded.
    pub model: String,
    pub risk: String,
    pub verdict: String,
    /// `user`, `policy` or `mode_switch`; empty while nobody decided.
    pub approver: String,
    /// The rule that matched, if one did (a remembered choice is a rule).
    pub rule_id: Option<String>,
    pub exit_code: Option<i32>,
    pub status: String,
    pub duration_ms: Option<u64>,
}

/// One row of the list. Every text is plain text (RL-15).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// Unix time in milliseconds.
    pub ms: i64,
    pub source: Source,
    /// `com:<slug>` or `ssh:<slug>`; empty for an event that names no connection.
    pub connection: String,
    /// The first line.
    pub text: String,
    /// Lines in the row, for "1 line, expand".
    pub lines: u32,
    /// The whole text, cut at a fixed size.
    pub detail: String,
    /// A credential was typed here; there is no text and no length (AC-50).
    pub secret: bool,
    pub action: Option<ActionRow>,
}

/// What a page shows. All empty is everything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Filter {
    pub connections: Vec<String>,
    pub sources: Vec<Source>,
    pub query: Option<String>,
    /// Keeps only the AI actions of this conversation; rows of the other sources stay.
    pub conversation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub rows: Vec<Row>,
    /// Rows that pass the filter.
    pub matched: usize,
    /// Rows without a filter.
    pub total: usize,
    /// The index is still being built; the rows are what is read so far.
    pub indexing: bool,
    /// Lines that could not be read and were skipped.
    pub unreadable: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FileKind {
    Events,
    Conn,
}

/// A file being read, and how far.
pub(super) struct FileState {
    pub(super) path: PathBuf,
    pub(super) kind: FileKind,
    pub(super) conn: u16,
    /// Bytes consumed: whole lines only.
    pub(super) offset: u64,
    /// The typed group that has not seen Enter yet (entry id).
    pub(super) input: Option<usize>,
    /// The received group that can still grow (entry id, time of its last frame).
    pub(super) output: Option<(usize, i64)>,
}

pub(super) enum What {
    /// The frames of one direction from `pos`, `frames` of them.
    Frames {
        file: usize,
        pos: u64,
        frames: u32,
    },
    Secret,
    Event {
        file: usize,
        pos: u64,
    },
    Action(Box<Agg>),
}

/// What the events of one action add up to.
#[derive(Default)]
pub(super) struct Agg {
    /// Where `action.proposed` is, to read the command from.
    pub(super) proposed: Option<(usize, u64)>,
    pub(super) conversation_id: Option<String>,
    /// The model id from `action.proposed`; empty when not recorded.
    pub(super) model: String,
    pub(super) risk: String,
    pub(super) verdict: String,
    pub(super) approver: String,
    pub(super) rule_id: Option<String>,
    pub(super) exit_code: Option<i32>,
    pub(super) status: String,
    pub(super) duration_ms: Option<u64>,
}

pub(super) struct Entry {
    pub(super) ms: i64,
    pub(super) source: Source,
    pub(super) conn: u16,
    pub(super) what: What,
}
