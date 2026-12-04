//! `/aside`: one read-only side question about the main conversation (T186,
//! DESIGN.md 4.9.17 (f), AC-224).
//!
//! The question runs in a throwaway [`Conversation`] that has the read and web
//! tools only, at most `ASIDE_MAX_STEPS` tool calls, and the finished round
//! trips of the main conversation as its history. It writes nothing to the
//! main conversation's `chat.jsonl` or `meta.json`; its only trace is the
//! `side_question.asked` audit event (and the web events, marked `aside`),
//! appended before the request leaves. Nothing here reaches a device.

use std::sync::{Arc, Mutex, PoisonError};

use serux_agent::aside::finished_prefix;
use serux_agent::ports::{Providers, Refusal};
use serux_agent::question::QuestionRecord;
use serux_agent::sink::{ConversationSink, LoadError, Loaded, ResumeNote};
use serux_agent::{Conversation, OpError, Snapshot};
use tokio::runtime::Handle;

use crate::ai_commands::{AppOutbound, Env};
use crate::conversation_resume;

/// The files of the main conversation, read and never written: `load` hands
/// out the finished part of its record, everything else is a no-op.
struct AsideSink {
    env: Arc<dyn Env>,
}

impl ConversationSink for AsideSink {
    fn fresh_id(&self) -> String {
        "aside".to_owned()
    }

    fn open(&self, id: &str, _device: Option<&str>) -> Result<String, Refusal> {
        Ok(id.to_owned())
    }

    fn release(&self) {}

    fn load(&self, id: &str) -> Result<Loaded, LoadError> {
        let mut loaded = conversation_resume::load(self.env.conversation(), id)?;
        let keep = finished_prefix(&loaded.lines, &loaded.skipped);
        loaded.lines.truncate(keep);
        Ok(loaded)
    }

    fn resume(&self, _id: &str, _note: &ResumeNote) -> Result<String, Refusal> {
        Err(Refusal::Unavailable)
    }

    fn question_answered(&self, _record: &QuestionRecord) -> Result<(), Refusal> {
        Ok(())
    }
}

/// Why a side question was not started.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AsideError {
    /// Another side question is running: one at a time.
    Busy,
    /// The main conversation has no record yet, so there is nothing to ask about.
    NoConversation,
    /// The conversation's own refusal (no endpoint, too large, audit, ...).
    Refused { code: OpError },
}

/// The running side question, so a stop of the main turn can cancel it.
#[derive(Default)]
pub struct AsideChat {
    running: Mutex<Option<Conversation>>,
}

impl AsideChat {
    /// The conversation of the side question that runs now, if any.
    pub fn current(&self) -> Option<Conversation> {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Stop the side question, if one runs. No wait (RL-05).
    pub fn stop(&self) {
        if let Some(conv) = self.current() {
            conv.stop();
        }
    }

    /// Forget the finished or discarded question.
    pub fn clear(&self) {
        *self.running.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Start a side question about the conversation of `env`. `device` is the
    /// device of the tab, `outbound` the tab's outbound turned into a side one.
    pub fn ask(
        &self,
        parts: AsideParts,
        question: String,
        confirm_large: bool,
        events: Box<dyn serux_agent::ports::EventSink>,
    ) -> Result<Snapshot, AsideError> {
        let mut slot = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(old) = slot.as_ref() {
            if old.snapshot().phase != serux_agent::Phase::Idle {
                return Err(AsideError::Busy);
            }
        }
        let id = parts
            .env
            .conversation()
            .active_id()
            .ok_or(AsideError::NoConversation)?;
        let sink = Arc::new(AsideSink {
            env: parts.env.clone(),
        });
        let conv = Conversation::aside(parts.handle, parts.outbound, parts.providers, sink);
        conv.load_aside(&id).map_err(|_| AsideError::Refused {
            code: OpError::Closed,
        })?;
        // The channel is attached before the send, so no event is missed.
        let snapshot = conv.attach(events);
        *slot = Some(conv.clone());
        drop(slot);
        let sent = conv.send(question, Vec::new(), parts.device, confirm_large);
        match sent {
            Ok(()) => Ok(snapshot),
            Err(code) => {
                self.clear();
                Err(AsideError::Refused { code })
            }
        }
    }
}

/// What a side question is made of.
pub struct AsideParts {
    pub env: Arc<dyn Env>,
    pub handle: Handle,
    pub outbound: Arc<AppOutbound>,
    pub providers: Arc<dyn Providers>,
    pub device: Option<String>,
}

mod commands {
    use super::*;
    use crate::ai_commands::{AiState, ChannelSink};
    use serux_agent::web::ask::WebAnswer;
    use serux_agent::AiEvent;
    use tauri::ipc::Channel;
    use tauri::State;

    /// Ask `question` about the conversation of the tab `key`. The answer
    /// arrives on `on_event`, a channel of this question only; the snapshot is
    /// what it shows at the start.
    #[tauri::command]
    pub fn aside_ask(
        key: Option<String>,
        question: String,
        confirm_large: bool,
        on_event: Channel<AiEvent>,
        aside: State<'_, AsideChat>,
        ai: State<'_, AiState>,
    ) -> Result<Snapshot, AsideError> {
        let parts = ai
            .aside_parts(&key)
            .map_err(|code| AsideError::Refused { code })?;
        aside.ask(
            parts,
            question,
            confirm_large,
            Box::new(ChannelSink(on_event)),
        )
    }

    /// Stop the side question. The main turn is not touched.
    ///
    /// Stopping the main turn (`ai_stop`) stops it as well.
    #[tauri::command]
    pub fn aside_stop(aside: State<'_, AsideChat>) {
        aside.stop();
    }

    /// The answer to a web question of the side question (a domain card).
    #[tauri::command]
    pub fn aside_answer_web(
        call_id: String,
        answer: WebAnswer,
        aside: State<'_, AsideChat>,
    ) -> Result<(), OpError> {
        let conv = aside.current().ok_or(OpError::Closed)?;
        conv.answer_web(&call_id, answer)
    }

    /// The side question is discarded: closed by the person, the conversation
    /// changed, or the window went away.
    #[tauri::command]
    pub fn aside_close(aside: State<'_, AsideChat>) {
        aside.stop();
        aside.clear();
    }
}

pub use commands::*;
