//! The disk side of `Resume` (T74, DESIGN.md 4.9.13): reading a stored
//! conversation, forking a damaged one, and switching the open files to it.
//! Only the conversation's own directory is read; no session directory, no
//! `conn-*.jsonl`.

use std::path::Path;

use serde_json::json;
use serux_agent::ports::Refusal;
use serux_agent::sink::{Fork, LoadError, Loaded, ResumeNote};
use serux_store::chat::ChatTurn;
use serux_store::checkpoint;
use serux_store::conversation::{self, ConversationDir, ResumedFrom, CHAT_FILE};
use serux_types::event::{Actor, EventType};
use time::OffsetDateTime;

use crate::ai_commands::Env;
use crate::audit_queue::{AuditEntry, AuditSink, NO_DEVICE};
use crate::chat_log::{ChatRecord, ChatSink};
use crate::conversation_sink::{Active, ConversationFiles};

/// Read the lines of a stored conversation. An id that is not an id, or a
/// directory that is not there, is `NotFound`; a `meta.json` that cannot be
/// read (or is newer than this program) makes the conversation unreadable.
pub(crate) fn load(files: &ConversationFiles, id: &str) -> Result<Loaded, LoadError> {
    let dir = conversation::conversation_path(files.home(), id).map_err(|_| LoadError::NotFound)?;
    if !dir.is_dir() {
        return Err(LoadError::NotFound);
    }
    let meta = conversation::read_meta(&dir).map_err(|_| LoadError::Unreadable)?;
    let lines = read_lines(&dir)?;
    // Lines a rollback folded stay in the record and out of the history (T146).
    let skipped = checkpoint::skipped_ranges(&checkpoint::list(&dir));
    Ok(Loaded {
        lines,
        last_endpoint: meta.last_endpoint_id,
        skipped,
    })
}

/// A directory without a `chat.jsonl` has had no request yet: no lines.
fn read_lines(dir: &Path) -> Result<Vec<String>, LoadError> {
    match std::fs::read(dir.join(CHAT_FILE)) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .map(str::to_owned)
            .collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(LoadError::Unreadable),
    }
}

/// Switch the open files to the stored conversation `id` (or to a fork of its
/// valid part), merge queued events and write `conversation.resumed`. When any
/// step fails the files that were open stay open (RL-10).
pub(crate) fn resume(env: &dyn Env, id: &str, note: &ResumeNote) -> Result<String, Refusal> {
    let files = env.conversation();
    let now = OffsetDateTime::now_utc();
    let src =
        conversation::conversation_path(files.home(), id).map_err(|_| Refusal::Unavailable)?;
    let (path, open_id, from) = match note.fork {
        Some(fork) => {
            let forked = fork_of(files.home(), &src, id, fork, now)?;
            (
                forked.path,
                forked.id,
                Some(ResumedFrom {
                    id: id.to_owned(),
                    line: fork.line,
                }),
            )
        }
        None => (src, id.to_owned(), None),
    };
    let active = Active::open(path, &open_id, true)?;
    let previous = files.swap(Some(active));
    // A conversation switch starts from the device defaults again, except where
    // another open tab of the device still uses its mode (ADR-0062 B15).
    env.modes().reset_for(env.bound_connection().as_deref());
    match announce(env, note, from.as_ref(), now) {
        Ok(()) => Ok(open_id),
        Err(refusal) => {
            files.swap(previous);
            env.modes().reset_for(env.bound_connection().as_deref());
            Err(refusal)
        }
    }
}

fn announce(
    env: &dyn Env,
    note: &ResumeNote,
    from: Option<&ResumedFrom>,
    now: OffsetDateTime,
) -> Result<(), Refusal> {
    let files = env.conversation();
    env.audit_queue().flush(files).map_err(|_| Refusal::Audit)?;
    let mut payload = json!({
        "endpoint_id": note.endpoint_id,
        "model": note.model,
        "dropped_turns": note.dropped_turns,
    });
    if let Some(from) = from {
        payload["resumed_from"] = json!({ "id": from.id, "line": from.line });
    }
    let entry = AuditEntry {
        ts: now,
        event_type: EventType::ConversationResumed,
        actor: Actor::User,
        payload,
    };
    files.append(NO_DEVICE, entry).map_err(|_| Refusal::Audit)?;
    if note.dropped_blocks > 0 {
        write_note(files, note, now);
    }
    Ok(())
}

/// A `note` line says why the history differs from what was recorded: blocks
/// that cannot be replayed were left out. A failure only warns.
fn write_note(files: &ConversationFiles, note: &ResumeNote, now: OffsetDateTime) {
    let body = json!({
        "what": "resume_dropped_blocks",
        "count": note.dropped_blocks,
    });
    let turn = ChatTurn {
        ts: now,
        turn: 0,
        endpoint: &note.endpoint_id,
        model: &note.model,
    };
    let _ = files.put_chat(NO_DEVICE, &turn, &ChatRecord::Note { body: &body }, &[]);
}

/// A new directory holding the lines before the damaged one. The old
/// directory is only read.
fn fork_of(
    home: &Path,
    src: &Path,
    id: &str,
    fork: Fork,
    now: OffsetDateTime,
) -> Result<ConversationDir, Refusal> {
    let mut meta = conversation::read_meta(src).map_err(|_| Refusal::Unavailable)?;
    let lines = read_lines(src).map_err(|_| Refusal::Unavailable)?;
    let dir = conversation::create_named(home, &conversation::new_id(now), now)
        .map_err(|_| Refusal::Audit)?;
    let mut text = lines
        .into_iter()
        .take(fork.valid_lines)
        .collect::<Vec<_>>()
        .join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    std::fs::write(dir.path.join(CHAT_FILE), text).map_err(|_| Refusal::Audit)?;
    // The folds go along, or the folded lines would come back in the fork.
    checkpoint::copy_all(src, &dir.path).map_err(|_| Refusal::Audit)?;
    meta.id = dir.id.clone();
    meta.created_at = now;
    meta.updated_at = now;
    meta.resumed_from = Some(ResumedFrom {
        id: id.to_owned(),
        line: fork.line,
    });
    conversation::write_meta(&dir.path, &meta).map_err(|_| Refusal::Audit)?;
    Ok(dir)
}
