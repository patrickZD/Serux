//! The checkpoint commands for the rollback dialog (T146, DESIGN.md 4.13.3,
//! AC-30, AC-182). The window sends ids, never paths. A rollback is the open
//! conversation's: list, count and roll back all refuse another id.

use serde::Serialize;
use serux_agent::{Conversation, ResumeError, ResumeOutcome};
use serux_store::checkpoint::Impact;

use crate::checkpoint_state::CheckpointView;
use crate::conversation_commands::CommandError;
use crate::conversation_sink::ConversationFiles;
use serux_agent::ports::Refusal;

/// What `checkpoint_rollback` gives back: what was folded, and the conversation
/// as the window shows it now.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RollbackReply {
    pub impact: Impact,
    pub outcome: ResumeOutcome,
}

/// Why a rollback did not happen. Both kinds carry a `kind` field.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum RollbackError {
    /// The id, the checkpoint or the disk: nothing was folded.
    Files(CommandError),
    /// The history could not be read again (`busy` while a turn runs: nothing
    /// was folded then either, the check comes first).
    Resume(ResumeError),
}

/// Check, fold, and make the running conversation read its record again. The
/// fold happens inside `rewind`, after it saw that the conversation is idle, so
/// a turn that is running refuses the rollback before anything is written.
pub fn run_rollback(
    files: &ConversationFiles,
    conversation: &Conversation,
    id: &str,
    checkpoint: &str,
) -> Result<RollbackReply, RollbackError> {
    files
        .checkpoint_check(id, checkpoint)
        .map_err(RollbackError::Files)?;
    let mut folded = None;
    let result = conversation.rewind(|| {
        let done = files.rollback(id, checkpoint);
        let ok = done.is_ok();
        folded = Some(done);
        if ok {
            Ok(())
        } else {
            Err(Refusal::Audit)
        }
    });
    match (result, folded.take()) {
        (Ok(outcome), Some(Ok(impact))) => Ok(RollbackReply { impact, outcome }),
        // The fold itself failed: say why, not just "audit".
        (Err(ResumeError::Audit), Some(Err(why))) => Err(RollbackError::Files(why)),
        (Err(e), _) => Err(RollbackError::Resume(e)),
        (Ok(_), _) => Err(RollbackError::Files(CommandError::Failed)),
    }
}

mod commands {
    use super::*;
    use std::sync::Arc;
    use tauri::async_runtime::spawn_blocking;
    use tauri::State;

    use crate::ai_commands::AiState;

    /// The checkpoints of the open conversation, oldest first.
    #[tauri::command]
    pub async fn checkpoint_list(
        conversation_id: String,
        files: State<'_, Arc<ConversationFiles>>,
    ) -> Result<Vec<CheckpointView>, CommandError> {
        let files = files.inner().clone();
        spawn_blocking(move || files.checkpoint_list(&conversation_id))
            .await
            .unwrap_or(Err(CommandError::Failed))
    }

    /// What a rollback to one checkpoint would fold away: the numbers of the
    /// dialog (AC-182).
    #[tauri::command]
    pub async fn checkpoint_impact(
        conversation_id: String,
        checkpoint_id: String,
        files: State<'_, Arc<ConversationFiles>>,
    ) -> Result<Impact, CommandError> {
        let files = files.inner().clone();
        spawn_blocking(move || files.checkpoint_impact(&conversation_id, &checkpoint_id))
            .await
            .unwrap_or(Err(CommandError::Failed))
    }

    /// Roll back to a checkpoint. Needs an idle conversation: a running turn or
    /// a pending approval is stopped first (T147).
    #[tauri::command]
    pub async fn checkpoint_rollback(
        conversation_id: String,
        checkpoint_id: String,
        files: State<'_, Arc<ConversationFiles>>,
        ai: State<'_, AiState>,
    ) -> Result<RollbackReply, RollbackError> {
        let files = files.inner().clone();
        let conversation = ai.conversation();
        spawn_blocking(move || {
            run_rollback(&files, &conversation, &conversation_id, &checkpoint_id)
        })
        .await
        .unwrap_or(Err(RollbackError::Files(CommandError::Failed)))
    }
}

pub use commands::*;
