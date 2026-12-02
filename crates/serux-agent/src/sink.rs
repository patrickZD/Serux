//! Where a conversation lives on disk, as `serux-agent` sees it (DESIGN.md
//! 4.9.13). The agent knows no directory layout: the app implements this.

use crate::ports::Refusal;
use crate::question::QuestionRecord;

/// The stored lines of a conversation and the endpoint it last used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub lines: Vec<String>,
    pub last_endpoint: Option<String>,
    /// `seq` ranges of lines a rollback folded away (T146, RL-25). They stay in
    /// `lines` and are left out of the history.
    pub skipped: Vec<(u64, u64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadError {
    NotFound,
    /// `meta.json` or `chat.jsonl` cannot be read at all.
    Unreadable,
}

/// A damaged record: only the lines before `line` are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fork {
    pub valid_lines: usize,
    pub line: u64,
}

/// What the sink writes into `conversation.resumed` and the `note` line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeNote {
    pub endpoint_id: String,
    pub model: String,
    pub dropped_turns: usize,
    pub dropped_blocks: usize,
    pub fork: Option<Fork>,
}

/// The app side of the conversation's own files (`meta.json`, `chat.jsonl`,
/// `events.jsonl`). One conversation is active at a time.
pub trait ConversationSink: Send + Sync {
    /// An id for the next conversation. Nothing is created on disk yet.
    fn fresh_id(&self) -> String;

    /// First `Send` of a conversation: create its directory (a name clash gives
    /// another suffix, so the returned id may differ from `id`), merge the
    /// queued audit events, write `conversation.started`. Asked again for the
    /// conversation already open it only returns its id. Blocking (disk).
    /// Any failure is a refusal and nothing is sent (RL-10).
    fn open(&self, id: &str, device: Option<&str>) -> Result<String, Refusal>;

    /// `New`: forget the open conversation. Its files stay as they are.
    fn release(&self);

    /// Read a stored conversation (DESIGN.md 4.9.13). Blocking; touches nothing
    /// else, in particular no session directory.
    fn load(&self, _id: &str) -> Result<Loaded, LoadError> {
        Err(LoadError::NotFound)
    }

    /// Make the stored conversation the open one: with `note.fork` the valid
    /// lines are copied into a new directory first (the old one is not touched);
    /// then queued audit events are merged and `conversation.resumed` is written.
    /// Returns the id of the directory now open. Blocking. Any failure is a
    /// refusal and the open conversation does not change (RL-10).
    fn resume(&self, _id: &str, _note: &ResumeNote) -> Result<String, Refusal> {
        Err(Refusal::Unavailable)
    }

    /// Write `question.answered` for a question card that ended (DESIGN.md
    /// 4.9.16). Called before the result goes back to the model, so `Err` keeps
    /// the card open and nothing reaches the model (RL-10). A card ended by a
    /// stop writes it too; there a failure only warns (RL-05).
    fn question_answered(&self, _record: &QuestionRecord) -> Result<(), Refusal> {
        Ok(())
    }
}
