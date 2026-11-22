//! Where a conversation lives on disk, as `serux-agent` sees it (DESIGN.md
//! 4.9.13). The agent knows no directory layout: the app implements this.

use crate::ports::Refusal;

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
}
