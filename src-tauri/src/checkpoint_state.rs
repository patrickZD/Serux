//! Checkpoints of the open conversation (T146, DESIGN.md 4.13.3, ADR-0030,
//! RL-25): when one is taken, what the counters are, and the rollback itself.
//!
//! A checkpoint is taken before the line of a new user message is written and
//! before an action that needs approval is shown. It is best effort: a
//! checkpoint that cannot be written leaves the message or action as it was,
//! because a missing rollback point must not stop the person's work. The files
//! hold counters only (RL-03, RL-23). A rollback never changes `chat.jsonl` or
//! the audit of a device, and sends no byte (RL-25).

use std::collections::HashSet;
use std::path::Path;

use serde::Serialize;
use serde_json::{json, Value};
use serux_store::checkpoint::{self, Checkpoint, Impact, NewCheckpoint, Reason};
use serux_store::events::EventDraft;
use serux_types::event::{Actor, EventType};
use time::OffsetDateTime;

use crate::chat_log::ChatRecord;
use crate::conversation_commands::{from_store, CommandError};
use crate::conversation_sink::{user_text_of, Active, ConversationFiles};
use serux_store::chat::ChatTurn;

#[cfg(test)]
#[path = "checkpoint_state_tests.rs"]
mod tests;

/// What the checkpoints of the open conversation count.
#[derive(Debug, Default)]
pub(crate) struct CheckpointState {
    /// `tool` lines written so far.
    pub(crate) tool_calls: u64,
    /// Bytes the AI sent to devices (`action.started`, `sent_len`).
    pub(crate) device_bytes: u64,
    /// The turn of the last line, for a checkpoint taken between lines.
    last_turn: u64,
    /// Actions that asked for approval and have no answer yet.
    pending: HashSet<String>,
}

impl CheckpointState {
    /// Read the numbers back when a conversation is opened. Tool lines come from
    /// `chat.jsonl`. Device bytes come from the newest checkpoint: the audit of
    /// the actions is in the device's session, so a byte sent after the last
    /// checkpoint of an earlier run is not counted again.
    pub(crate) fn load(dir: &Path) -> Self {
        let (_, tool_calls) = checkpoint::chat_counts(dir);
        let device_bytes = checkpoint::list(dir)
            .iter()
            .map(|c| c.device_bytes_sent)
            .max()
            .unwrap_or(0);
        Self {
            tool_calls,
            device_bytes,
            ..Self::default()
        }
    }
}

impl Active {
    /// Take a checkpoint at the current end of `chat.jsonl`. Best effort.
    pub(crate) fn take_checkpoint(&mut self, now: OffsetDateTime, reason: Reason) {
        let message_count = match &self.chat {
            Some(writer) => writer.next_seq(),
            None => checkpoint::chat_counts(&self.dir).0,
        };
        let new = NewCheckpoint {
            created_at: now,
            turn: self.checkpoint.last_turn,
            reason,
            message_count,
            tool_call_count: self.checkpoint.tool_calls,
            device_bytes_sent: self.checkpoint.device_bytes,
        };
        let _ = checkpoint::create(&self.dir, &new);
    }

    /// Called before a `chat.jsonl` line is written: a new user message gets a
    /// checkpoint, a request that only carries tool results does not.
    pub(crate) fn checkpoint_before_line(&mut self, turn: &ChatTurn<'_>, record: &ChatRecord<'_>) {
        self.checkpoint.last_turn = turn.turn;
        if let ChatRecord::Out { body, .. } = record {
            if user_text_of(body).is_some() {
                self.take_checkpoint(turn.ts, Reason::UserMessage);
            }
        }
    }
}

/// Told about the audit events of device actions, which go to the device's
/// session and not to the conversation.
pub trait ActionObserver: Send + Sync {
    /// Before the event is written.
    fn before(&self, event_type: EventType, payload: &Value);
    /// After it was written.
    fn after(&self, event_type: EventType, payload: &Value);
    /// A connection of `device` changed state (T141): `auto` does not outlive
    /// a link going away or coming back.
    fn connection_state(&self, _device: &str) {}
    /// The connection `connection` was closed (ADR-0062): the conversation
    /// bound to it ends. Called with no device-session lock held.
    fn connection_closed(&self, _connection: &str) {}
}

fn action_id(payload: &Value) -> Option<String> {
    payload["action_id"].as_str().map(str::to_owned)
}

impl ActionObserver for ConversationFiles {
    fn connection_state(&self, device: &str) {
        self.mode_book().connection_changed(device);
    }

    fn before(&self, event_type: EventType, payload: &Value) {
        let asks = matches!(payload["verdict"].as_str(), Some("ask" | "ask_strong"));
        if event_type != EventType::ActionDecided || !asks {
            return;
        }
        let mut guard = self.lock();
        let Some(a) = guard.as_mut() else { return };
        a.take_checkpoint(OffsetDateTime::now_utc(), Reason::PendingAction);
        if let Some(id) = action_id(payload) {
            a.checkpoint.pending.insert(id);
        }
    }

    fn after(&self, event_type: EventType, payload: &Value) {
        let mut guard = self.lock();
        let Some(a) = guard.as_mut() else { return };
        match event_type {
            EventType::ActionStarted => {
                a.checkpoint.device_bytes += payload["sent_len"].as_u64().unwrap_or(0);
            }
            EventType::ActionApproved | EventType::ActionRejected | EventType::ActionFinished => {
                if let Some(id) = action_id(payload) {
                    a.checkpoint.pending.remove(&id);
                }
            }
            _ => {}
        }
    }
}

/// One checkpoint as the window shows it (camelCase on the wire).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointView {
    pub id: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub turn: u64,
    pub reason: Reason,
    pub message_count: u64,
    pub tool_call_count: u64,
    pub device_bytes_sent: u64,
    pub skipped_through: Option<u64>,
    /// Lies inside a range another rollback folded: it is not a place to go to.
    pub skipped: bool,
}

fn view_of(all: &[Checkpoint], c: &Checkpoint) -> CheckpointView {
    CheckpointView {
        id: c.id.clone(),
        created_at: c.created_at,
        turn: c.turn,
        reason: c.reason,
        message_count: c.message_count,
        tool_call_count: c.tool_call_count,
        device_bytes_sent: c.device_bytes_sent,
        skipped_through: c.skipped_through,
        skipped: checkpoint::is_skipped(all, c),
    }
}

impl ConversationFiles {
    /// Run `f` on the open conversation `id`; any other id is `NotOpen`.
    fn with_open<R>(
        &self,
        id: &str,
        f: impl FnOnce(&mut Active) -> Result<R, CommandError>,
    ) -> Result<R, CommandError> {
        let mut guard = self.lock();
        match guard.as_mut() {
            Some(a) if a.id == id => f(a),
            _ => Err(CommandError::NotOpen),
        }
    }

    /// The checkpoints of the open conversation, oldest first.
    pub fn checkpoint_list(&self, id: &str) -> Result<Vec<CheckpointView>, CommandError> {
        self.with_open(id, |a| {
            let all = checkpoint::list(&a.dir);
            Ok(all.iter().map(|c| view_of(&all, c)).collect())
        })
    }

    /// What a rollback to `cp` would fold away.
    pub fn checkpoint_impact(&self, id: &str, cp: &str) -> Result<Impact, CommandError> {
        self.with_open(id, |a| {
            let (bytes, pending) = (a.checkpoint.device_bytes, a.checkpoint.pending.len());
            checkpoint::impact(&a.dir, cp, bytes, pending as u64).map_err(from_store)
        })
    }

    /// Whether a rollback to `cp` may be tried: the conversation is the open
    /// one and the checkpoint exists and is not inside a folded range.
    pub fn checkpoint_check(&self, id: &str, cp: &str) -> Result<(), CommandError> {
        self.with_open(id, |a| {
            let one = checkpoint::read(&a.dir, cp).map_err(from_store)?;
            if checkpoint::is_skipped(&checkpoint::list(&a.dir), &one) {
                return Err(CommandError::InvalidInput {
                    field: "checkpoint".to_owned(),
                });
            }
            Ok(())
        })
    }

    /// Fold what follows `cp`: write `checkpoint.rollback` to the conversation's
    /// audit first, then set `skipped_through`. When the event cannot be written
    /// nothing is folded (RL-10). `chat.jsonl` and device sessions are not touched.
    pub fn rollback(&self, id: &str, cp: &str) -> Result<Impact, CommandError> {
        self.checkpoint_check(id, cp)?;
        self.with_open(id, |a| {
            let (bytes, pending) = (a.checkpoint.device_bytes, a.checkpoint.pending.len() as u64);
            let found = checkpoint::impact(&a.dir, cp, bytes, pending).map_err(from_store)?;
            let draft = EventDraft {
                ts: OffsetDateTime::now_utc(),
                event_type: EventType::CheckpointRollback,
                actor: Actor::User,
                connection_id: None,
                action_id: None,
                payload: json!({
                    "checkpoint_id": cp,
                    "skipped_messages": found.messages,
                    "skipped_tool_calls": found.tool_calls,
                    "device_bytes_sent": found.device_bytes_sent,
                    "pending_actions": found.pending_actions,
                }),
            };
            a.events.append(draft).map_err(|_| CommandError::Failed)?;
            checkpoint::mark_rolled_back(&a.dir, cp, bytes, pending).map_err(from_store)?;
            // The window cancels what waits for approval (T147); none is waiting now.
            a.checkpoint.pending.clear();
            Ok(found)
        })
    }
}
