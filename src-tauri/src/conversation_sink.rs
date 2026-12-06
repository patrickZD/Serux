//! The active conversation's files on disk and the app side of
//! `ConversationSink` (T72, DESIGN.md 4.9.13): `meta.json`, `chat.jsonl` and
//! `events.jsonl` under `<SERUX_HOME>/conversations/<id>/`. Nothing here lives
//! in a device's session directory.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{json, Value};
use serux_agent::ports::Refusal;
use serux_agent::prompt::person_text;
use serux_agent::question::QuestionRecord;
use serux_agent::sink::{ConversationSink, LoadError, Loaded, ResumeNote};
use serux_store::chat::{ChatTurn, ChatWriter};
use serux_store::conversation::{self, title_from, write_meta, ConversationMeta, CHAT_FILE};
use serux_store::conversation_events::ConversationEvents;
use serux_store::events::EventDraft;
use serux_types::event::{Actor, EventType};
use serux_types::ids::DeviceId;
use time::OffsetDateTime;

use crate::ai_commands::Env;
use crate::audit_queue::{AuditEntry, AuditError, AuditSink, NO_DEVICE};
use crate::chat_log::{ChatRecord, ChatSink, ChatWriteError};
use crate::checkpoint_state::CheckpointState;

/// The files of the conversation that is open.
pub(crate) struct Active {
    pub(crate) id: String,
    pub(crate) dir: PathBuf,
    pub(crate) events: ConversationEvents,
    pub(crate) chat: Option<ChatWriter>,
    meta: ConversationMeta,
    /// `conversation.started` (or `.resumed`) is written.
    started: bool,
    /// Devices of reference cards read for the request being built. Merged into
    /// `meta.device_ids` when the request goes out (DESIGN.md 4.9.13).
    staged_devices: Vec<DeviceId>,
    /// What checkpoints count (T146): tool results, device bytes, open approvals.
    pub(crate) checkpoint: CheckpointState,
    /// The `seq` of the `in` line written last, until the turn takes it (T159).
    last_in_seq: Option<u64>,
}

impl Active {
    /// Open the files of an existing directory: the event chain is verified,
    /// `meta.json` is read. A broken chain or meta is a refusal (RL-10).
    pub(crate) fn open(dir: PathBuf, id: &str, started: bool) -> Result<Self, Refusal> {
        let events = ConversationEvents::open(&dir, id).map_err(|_| Refusal::Audit)?;
        let meta = conversation::read_meta(&dir).map_err(|_| Refusal::Audit)?;
        let checkpoint = CheckpointState::load(&dir);
        Ok(Self {
            id: id.to_owned(),
            dir,
            events,
            chat: None,
            meta,
            started,
            staged_devices: Vec::new(),
            checkpoint,
            last_in_seq: None,
        })
    }
}

/// The conversation asked about is the open one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InUse;

/// At most one conversation has files open. Cheap to share.
pub struct ConversationFiles {
    home: PathBuf,
    active: Mutex<Option<Active>>,
    /// Rules of "don't ask again this session" (DESIGN.md 4.8.3). They belong to
    /// the open conversation: a new or resumed one starts without them.
    session_rules: Mutex<Vec<serux_policy::Rule>>,
    /// The modes the person switched to (T141). Shared with the app's `Env`:
    /// the owner of the book decides when it is cleared (`AppSink::release`,
    /// the resume path), not the files.
    modes: Arc<crate::mode_state::ModeBook>,
    /// The commands the model suggested in this conversation (T141).
    suggestions: crate::suggestions::SuggestionBook,
}

impl ConversationFiles {
    pub fn new(home: PathBuf) -> Self {
        Self::with_modes(home, Arc::default())
    }

    /// Files that share `modes` with other files and with the `Env`.
    pub fn with_modes(home: PathBuf, modes: Arc<crate::mode_state::ModeBook>) -> Self {
        Self {
            home,
            active: Mutex::new(None),
            session_rules: Mutex::new(Vec::new()),
            modes,
            suggestions: crate::suggestions::SuggestionBook::default(),
        }
    }

    pub fn suggestions(&self) -> &crate::suggestions::SuggestionBook {
        &self.suggestions
    }

    /// The `note` line that tells a reader of `chat.jsonl` the person switched
    /// the permission mode (T141, DESIGN.md 4.13.3). `false` when there is no
    /// open conversation or the line could not be written: the model is then
    /// not told either, so the record and the live history stay the same.
    pub fn note_mode_change(&self, now: OffsetDateTime, from: &str, to: &str) -> bool {
        let (turn, endpoint, model) = {
            let guard = self.lock();
            let Some(a) = guard.as_ref() else {
                return false;
            };
            (
                a.meta.turns,
                a.meta.last_endpoint_id.clone().unwrap_or_default(),
                a.meta.last_model.clone().unwrap_or_default(),
            )
        };
        let body = json!({"what": "mode_changed", "from": from, "to": to, "scope": "session"});
        let turn = serux_store::chat::ChatTurn {
            ts: now,
            turn,
            endpoint: &endpoint,
            model: &model,
        };
        self.put_chat(NO_DEVICE, &turn, &ChatRecord::Note { body: &body }, &[])
            .is_ok()
    }

    /// The `note` line for a command the person ran with a suggestion's "run"
    /// button (AC-44). `exit_code` is `None` when none was seen: it is never
    /// written as 0 (RL-09). The command goes through the secret check of the
    /// writer like every other line. `false` when nothing was written.
    pub fn note_user_run(
        &self,
        now: OffsetDateTime,
        command: &str,
        exit_code: Option<i32>,
        duration_ms: u64,
    ) -> bool {
        let (turn, endpoint, model) = {
            let guard = self.lock();
            let Some(a) = guard.as_ref() else {
                return false;
            };
            (
                a.meta.turns,
                a.meta.last_endpoint_id.clone().unwrap_or_default(),
                a.meta.last_model.clone().unwrap_or_default(),
            )
        };
        let body = json!({
            "what": "user_run",
            "command": command,
            "exit_code": exit_code,
            "duration_ms": duration_ms,
        });
        let turn = serux_store::chat::ChatTurn {
            ts: now,
            turn,
            endpoint: &endpoint,
            model: &model,
        };
        self.put_chat(NO_DEVICE, &turn, &ChatRecord::Note { body: &body }, &[])
            .is_ok()
    }

    /// The book these files were given, for the connection-state observer.
    /// Everything else reads the modes through `Env::modes`.
    pub(crate) fn mode_book(&self) -> &crate::mode_state::ModeBook {
        &self.modes
    }

    /// The shared book itself, for the files of another tab (ADR-0062).
    pub(crate) fn modes_arc(&self) -> Arc<crate::mode_state::ModeBook> {
        Arc::clone(&self.modes)
    }

    pub(crate) fn lock(&self) -> MutexGuard<'_, Option<Active>> {
        self.active.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The id of the open conversation, if any.
    pub fn active_id(&self) -> Option<String> {
        self.lock().as_ref().map(|a| a.id.clone())
    }

    /// The model id of the last turn, if any.
    pub fn active_model(&self) -> Option<String> {
        self.lock().as_ref().and_then(|a| a.meta.last_model.clone())
    }

    /// The line number of the answer written last, once: the turn binds it to the
    /// answer's items so a rating can find the line again (T159).
    pub(crate) fn take_in_seq(&self) -> Option<u64> {
        self.lock().as_mut().and_then(|a| a.last_in_seq.take())
    }

    /// The id and directory of the open conversation, if any.
    pub(crate) fn open_dir(&self) -> Option<(String, PathBuf)> {
        self.lock().as_ref().map(|a| (a.id.clone(), a.dir.clone()))
    }

    /// Run `write` on the `chat.jsonl` writer of the open conversation `id`, the
    /// same writer the turns use, so line numbers stay in one run. `None` when
    /// `id` is not the open conversation any more.
    pub(crate) fn with_chat<T>(
        &self,
        id: &str,
        write: impl FnOnce(&mut ChatWriter) -> Result<T, serux_store::StoreError>,
    ) -> Option<Result<T, serux_store::StoreError>> {
        let mut guard = self.lock();
        let a = guard.as_mut().filter(|a| a.id == id)?;
        if a.chat.is_none() {
            match ChatWriter::open(&a.dir.join(CHAT_FILE)) {
                Ok(w) => a.chat = Some(w),
                Err(e) => return Some(Err(e)),
            }
        }
        a.chat.as_mut().map(write)
    }

    /// Create the directory for `id` (or another name on a clash) and open its
    /// event log. Asked again while that conversation is open it changes nothing.
    pub fn activate(&self, id: &str, now: OffsetDateTime) -> Result<String, Refusal> {
        let mut guard = self.lock();
        if let Some(a) = guard.as_ref().filter(|a| a.id == id) {
            return Ok(a.id.clone());
        }
        let dir = conversation::create_named(&self.home, id, now).map_err(|_| Refusal::Audit)?;
        *guard = Some(Active::open(dir.path, &dir.id, false)?);
        Ok(dir.id)
    }

    /// The directory of the open conversation, if any.
    pub fn active_dir(&self) -> Option<PathBuf> {
        self.lock().as_ref().map(|a| a.dir.clone())
    }

    /// `conversation.started`, once per conversation.
    pub fn write_started(&self, device: &str, now: OffsetDateTime) -> Result<(), Refusal> {
        let entry = AuditEntry {
            ts: now,
            event_type: EventType::ConversationStarted,
            actor: Actor::System,
            payload: json!({}),
        };
        {
            let guard = self.lock();
            if guard.as_ref().is_some_and(|a| a.started) {
                return Ok(());
            }
        }
        self.append(device, entry).map_err(|_| Refusal::Audit)?;
        if let Some(a) = self.lock().as_mut() {
            a.started = true;
        }
        Ok(())
    }

    /// A reference card of `device` was read for the request being built. The
    /// device joins `meta.device_ids` once the request goes out, so a request
    /// that is refused leaves the list alone.
    pub fn stage_device(&self, device: &str) {
        let Ok(device) = DeviceId::new(device) else {
            return;
        };
        let mut guard = self.lock();
        let Some(a) = guard.as_mut() else { return };
        if !a.staged_devices.contains(&device) {
            a.staged_devices.push(device);
        }
    }

    /// Update `meta.json` after a request went out (DESIGN.md 4.9.13). A write
    /// failure only warns: resume reads `chat.jsonl`, not this file.
    pub fn note_request(&self, req: &RequestNote<'_>) {
        let mut guard = self.lock();
        let Some(a) = guard.as_mut() else { return };
        if let Some(text) = user_text_of(req.body) {
            if a.meta.turns == 0 && a.meta.title.is_empty() {
                a.meta.title = title_from(person_text(&text));
            }
            a.meta.turns += 1;
        }
        a.meta.updated_at = req.now;
        a.meta.last_endpoint_id = Some(req.endpoint_id.to_owned());
        a.meta.last_model = Some(req.model.to_owned());
        if let Ok(device) = DeviceId::new(req.device) {
            a.meta.add_device(&device);
        }
        for device in std::mem::take(&mut a.staged_devices) {
            a.meta.add_device(&device);
        }
        let _ = write_meta(&a.dir, &a.meta);
    }
}

/// What `note_request` needs to know about one request.
pub struct RequestNote<'a> {
    pub device: &'a str,
    pub endpoint_id: &'a str,
    pub model: &'a str,
    /// The `out` body: `{"messages": [...]}`, already redacted.
    pub body: &'a Value,
    pub now: OffsetDateTime,
}

/// The text of the new user message in an `out` body, if it carries one.
pub(crate) fn user_text_of(body: &Value) -> Option<String> {
    let messages = body.get("messages")?.as_array()?;
    let user = messages.iter().find(|m| m["role"] == "user")?;
    user["content"]
        .as_array()?
        .iter()
        .find_map(|b| (b["type"] == "text").then(|| b["text"].as_str().map(str::to_owned))?)
}

impl AuditSink for ConversationFiles {
    fn append(&self, device: &str, entry: AuditEntry) -> Result<(), AuditError> {
        let mut guard = self.lock();
        let a = guard.as_mut().ok_or(AuditError::NoSession)?;
        let mut payload = entry.payload;
        if let Some(map) = payload.as_object_mut() {
            let who = (device != NO_DEVICE).then_some(device);
            map.insert("device".into(), json!(who));
        }
        let draft = EventDraft {
            ts: entry.ts,
            event_type: entry.event_type,
            actor: entry.actor,
            connection_id: None,
            action_id: None,
            payload,
        };
        a.events
            .append(draft)
            .map(|_| ())
            .map_err(|_| AuditError::Failed)
    }
}

impl ChatSink for ConversationFiles {
    fn put_chat(
        &self,
        _device: &str,
        turn: &ChatTurn<'_>,
        record: &ChatRecord<'_>,
        secrets: &[&str],
    ) -> Result<(), ChatWriteError> {
        let mut guard = self.lock();
        let a = guard.as_mut().ok_or(ChatWriteError::NoSession)?;
        if a.chat.is_none() {
            let writer = ChatWriter::open(&a.dir.join(CHAT_FILE));
            a.chat = Some(writer.map_err(|_| ChatWriteError::Failed)?);
        }
        a.checkpoint_before_line(turn, record);
        let writer = a.chat.as_mut().ok_or(ChatWriteError::Failed)?;
        let done = match record {
            ChatRecord::Out {
                prompt_version,
                body,
            } => writer.append_out(turn, prompt_version, body, secrets),
            ChatRecord::In { body, usage } => writer.append_in(turn, body, *usage, secrets),
            ChatRecord::Tool { body } => writer.append_tool(turn, body, secrets),
            ChatRecord::Note { body } => writer.append_note(turn, body, secrets),
        };
        if done.is_ok() && matches!(record, ChatRecord::Tool { .. }) {
            a.checkpoint.tool_calls += 1;
        }
        if let (Ok(seq), ChatRecord::In { .. }) = (&done, record) {
            a.last_in_seq = Some(*seq);
        }
        done.map(|_| ()).map_err(|e| match e {
            serux_store::StoreError::ChatLineHoldsCredential => ChatWriteError::Credential,
            _ => ChatWriteError::Failed,
        })
    }
}

impl ConversationFiles {
    pub(crate) fn home(&self) -> &std::path::Path {
        &self.home
    }

    /// Put another conversation's files in place; the old ones come back so a
    /// failed step can restore them.
    pub(crate) fn swap(&self, new: Option<Active>) -> Option<Active> {
        self.clear_session_rules();
        self.suggestions.clear();
        std::mem::replace(&mut *self.lock(), new)
    }

    /// The session rules, for the decision of the next command.
    pub fn session_rules(&self) -> Vec<serux_policy::Rule> {
        self.session_rules
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Keep a session rule; one with the same id is replaced.
    pub fn add_session_rule(&self, rule: serux_policy::Rule) {
        let mut rules = self
            .session_rules
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        rules.retain(|r| r.id != rule.id);
        rules.push(rule);
    }

    /// Drop a session rule. `false` when there is none with this id.
    pub fn remove_session_rule(&self, id: &str) -> bool {
        let mut rules = self
            .session_rules
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let before = rules.len();
        rules.retain(|r| r.id != id);
        rules.len() != before
    }

    fn clear_session_rules(&self) {
        self.session_rules
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// Run `f` while `id` is not the open conversation, and keep it so: the
    /// lock is held, so a resume cannot open `id` between the check and `f`
    /// (the delete commands, DESIGN.md 4.9.13). Appends to the open
    /// conversation wait for `f`, so keep it short.
    pub(crate) fn with_inactive<R>(&self, id: &str, f: impl FnOnce() -> R) -> Result<R, InUse> {
        let guard = self.lock();
        if guard.as_ref().is_some_and(|a| a.id == id) {
            return Err(InUse);
        }
        Ok(f())
    }

    /// `New`: forget the open conversation. Its files stay as they are.
    pub fn release(&self) {
        self.clear_session_rules();
        self.suggestions.clear();
        *self.lock() = None;
    }
}

/// `ConversationSink` for the running app: opens the files, merges what was
/// queued while there was no conversation, and writes `conversation.started`
/// (DESIGN.md 4.9.13). Any failure refuses the turn (RL-10).
pub struct AppSink {
    env: Arc<dyn Env>,
}

impl AppSink {
    pub fn new(env: Arc<dyn Env>) -> Self {
        Self { env }
    }
}

impl ConversationSink for AppSink {
    fn fresh_id(&self) -> String {
        conversation::new_id(OffsetDateTime::now_utc())
    }

    fn open(&self, id: &str, device: Option<&str>) -> Result<String, Refusal> {
        let now = OffsetDateTime::now_utc();
        let files = self.env.conversation();
        let id = files.activate(id, now)?;
        self.env
            .audit_queue()
            .flush(files)
            .map_err(|_| Refusal::Audit)?;
        files.write_started(device.unwrap_or(NO_DEVICE), now)?;
        Ok(id)
    }

    fn release(&self) {
        self.env.conversation().release();
        // A new conversation starts from the device defaults again, except
        // where another open tab of the device still uses its mode (B15).
        self.env
            .modes()
            .reset_for(self.env.bound_connection().as_deref());
    }

    fn load(&self, id: &str) -> Result<Loaded, LoadError> {
        crate::conversation_resume::load(self.env.conversation(), id)
    }

    fn resume(&self, id: &str, note: &ResumeNote) -> Result<String, Refusal> {
        crate::conversation_resume::resume(&*self.env, id, note)
    }

    fn question_answered(&self, record: &QuestionRecord) -> Result<(), Refusal> {
        let device = record.device.as_deref().unwrap_or(NO_DEVICE);
        crate::chat_log::question_answered(
            self.env.conversation(),
            device,
            OffsetDateTime::now_utc(),
            record,
        )
        // The only way it fails is that the event could not be written.
        .map_err(|_| Refusal::Audit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session_rule(id: &str) -> serux_policy::Rule {
        serux_policy::Rule {
            id: id.to_owned(),
            decision: serux_types::permission::RuleDecision::Allow,
            console: None,
            pattern: "mkdir *".to_owned(),
            note: String::new(),
            layer: serux_types::permission::RuleLayer::Session,
        }
    }

    #[test]
    fn session_rules_replace_by_id_and_go_when_the_conversation_is_released() {
        let files = ConversationFiles::new(std::env::temp_dir());
        files.add_session_rule(session_rule("a"));
        files.add_session_rule(session_rule("a"));
        files.add_session_rule(session_rule("b"));
        assert_eq!(files.session_rules().len(), 2);
        files.release();
        assert!(files.session_rules().is_empty());
    }

    #[test]
    fn a_body_without_a_user_message_has_no_user_text() {
        assert_eq!(user_text_of(&json!({"messages": []})), None);
        let body =
            json!({"messages": [{"role": "user", "content": [{"type": "text", "text": "hi"}]}]});
        assert_eq!(user_text_of(&body).as_deref(), Some("hi"));
    }
}
