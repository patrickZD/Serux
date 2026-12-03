//! The inline chat under a terminal selection (T149, spec Q14, Q15, DESIGN.md
//! 4.9.2): a second conversation next to the side panel's. It has files of its
//! own, so the two never write into each other's directory, and only the read
//! and web tools. It saves to the history like any conversation; "move to the
//! side panel" opens it there and leaves the panel's previous one in the history.
//!
//! Nothing here touches the turn ledger, the approval desk or the permission
//! modes of the side panel: an inline turn cannot act on a device, so it has
//! nothing to list, approve or take over.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use serux_agent::ports::Providers;
use serux_agent::{Conversation, Phase, ResumeError, ResumeOutcome, ToolScope};
use serux_store::credential::{CredentialError, CredentialVault};
use tokio::runtime::Handle;

use crate::ai_commands::{AiState, AppOutbound, AppProviders, Env};
use crate::audit_queue::AuditQueue;
use crate::catalog::CatalogState;
use crate::conversation_commands::{CommandError, ResumeRefusal};
use crate::conversation_hub::Key;
use crate::conversation_sink::{AppSink, ConversationFiles};
use crate::device_session::DeviceSessions;

/// The app's environment with a conversation directory of its own. It has the
/// terminals and SSH connections, for `run_command` of read-only (R0) commands
/// only (DESIGN.md 4.9.17 (c)), and no login source: `login` and `send_keys`
/// are not offered and would find nothing to use (defence in depth behind
/// `ToolScope`).
struct InlineEnv {
    base: Arc<dyn Env>,
    files: Arc<ConversationFiles>,
    /// Its own book, as its own files had before: the inline chat does not see
    /// the modes of the side panel.
    modes: Arc<crate::mode_state::ModeBook>,
    /// The connection of the selection this chat was opened under; it reads and
    /// runs on that one only (ADR-0062 B2, B14). Set before each question.
    bound: Arc<Mutex<Option<String>>>,
}

impl InlineEnv {
    fn over(base: Arc<dyn Env>) -> (Arc<ConversationFiles>, Arc<dyn Env>, Binding) {
        let modes = Arc::new(crate::mode_state::ModeBook::default());
        let home = base.home().to_path_buf();
        let files = Arc::new(ConversationFiles::with_modes(home, Arc::clone(&modes)));
        let bound = Arc::new(Mutex::new(None));
        let env: Arc<dyn Env> = Arc::new(InlineEnv {
            base,
            files: files.clone(),
            modes,
            bound: bound.clone(),
        });
        (files, env, Binding(bound))
    }
}

impl Env for InlineEnv {
    fn home(&self) -> &Path {
        self.base.home()
    }
    fn catalog(&self) -> &CatalogState {
        self.base.catalog()
    }
    fn audit_queue(&self) -> &AuditQueue {
        self.base.audit_queue()
    }
    fn sessions(&self) -> &DeviceSessions {
        self.base.sessions()
    }
    fn conversation(&self) -> &ConversationFiles {
        &self.files
    }
    fn modes(&self) -> &crate::mode_state::ModeBook {
        &self.modes
    }
    fn vault(&self) -> Result<CredentialVault, CredentialError> {
        self.base.vault()
    }
    fn terminals(&self) -> Option<&crate::terminal::Sessions> {
        self.base.terminals()
    }
    fn ssh(&self) -> Option<&crate::ssh_commands::SshConnections> {
        self.base.ssh()
    }
    fn r0_only(&self) -> bool {
        true
    }
    fn bound_connection(&self) -> Option<String> {
        self.bound
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    #[cfg(test)]
    fn redactor_fault(&self) -> Option<serux_agent::redact::FaultSwitch> {
        self.base.redactor_fault()
    }
}

/// The slot `InlineEnv` reads its bound connection from.
#[derive(Clone)]
struct Binding(Arc<Mutex<Option<String>>>);

/// Why "move to the side panel" did not happen.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MoveError {
    /// The inline chat's turn is running: stop it first.
    InlineBusy,
    /// Nothing was sent yet, so there is no conversation to move.
    Empty,
    /// The side panel's turn is running.
    PanelBusy,
    /// The side panel could not open it. It stays in the history.
    Failed,
    /// Another tab has the conversation open (ADR-0062 B10). Nothing moved.
    InUse,
}

/// What the hub's refusal means for the move. A key that is no open
/// connection (the tab closed meanwhile) fails like any other resume error.
fn move_error(refusal: ResumeRefusal) -> MoveError {
    match refusal {
        ResumeRefusal::Files(CommandError::InUse) => MoveError::InUse,
        ResumeRefusal::Resume(ResumeError::Busy) => MoveError::PanelBusy,
        _ => MoveError::Failed,
    }
}

/// The one inline chat of the running app.
#[derive(Clone)]
pub struct InlineChat {
    files: Arc<ConversationFiles>,
    conversation: Conversation,
    binding: Binding,
}

impl InlineChat {
    pub fn new(base: Arc<dyn Env>, handle: Handle) -> Self {
        let (files, env, binding) = InlineEnv::over(base);
        let providers = Arc::new(AppProviders::new(env.clone()));
        Self::with_parts(env, (files, binding), handle, providers)
    }

    /// The same with the model scripted. Tests only.
    #[cfg(test)]
    pub fn scripted(base: Arc<dyn Env>, handle: Handle, providers: Arc<dyn Providers>) -> Self {
        let (files, env, binding) = InlineEnv::over(base);
        Self::with_parts(env, (files, binding), handle, providers)
    }

    fn with_parts(
        env: Arc<dyn Env>,
        (files, binding): (Arc<ConversationFiles>, Binding),
        handle: Handle,
        providers: Arc<dyn Providers>,
    ) -> Self {
        // No approval desk: a command that needs the person is refused, though
        // none is offered in the first place.
        let outbound = Arc::new(AppOutbound::new(env.clone()));
        let sink = Arc::new(AppSink::new(env));
        let conversation =
            Conversation::with_scope(handle, outbound, providers, sink, ToolScope::InlineRun);
        Self {
            files,
            conversation,
            binding,
        }
    }

    /// Binds the chat to the connection of the selection (`None` for a local
    /// terminal or none). Called before each question, so a chat opened under
    /// another tab never reads or runs on this one.
    pub fn bind(&self, connection: Option<String>) {
        *self
            .binding
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = connection;
    }

    pub fn conversation(&self) -> Conversation {
        self.conversation.clone()
    }

    /// The inline chat's files, so a delete leaves its open conversation alone.
    pub fn files(&self) -> &ConversationFiles {
        &self.files
    }

    /// Open the inline chat's conversation in the side panel of the tab `key`
    /// (spec Q14): the tab the selection was made in, or the general
    /// conversation for a local terminal (ADR-0062 B13). It goes through the
    /// hub's resume gate: another tab holding it is `InUse`, a running tab is
    /// `PanelBusy`, and only then are the inline chat's files let go, so the
    /// two never write to one directory and no tab takes it in between. The
    /// tab resumes it with the model the inline chat used; the inline chat
    /// starts over.
    pub fn move_to(&self, ai: &AiState, key: &Key) -> Result<ResumeOutcome, MoveError> {
        let snapshot = self.conversation.snapshot();
        if snapshot.phase != Phase::Idle {
            return Err(MoveError::InlineBusy);
        }
        if self.files.active_id().as_deref() != Some(snapshot.conversation.as_str()) {
            return Err(MoveError::Empty);
        }
        let endpoint = snapshot.endpoint.map(|e| e.id);
        let release = || self.conversation.new_chat();
        ai.resume_then(key, &snapshot.conversation, endpoint.as_deref(), release)
            .map_err(move_error)
    }
}

mod commands {
    use super::*;
    use crate::ai_commands::ChannelSink;
    use serux_agent::{AiEvent, Card, OpError, Snapshot};
    use tauri::ipc::Channel;
    use tauri::State;

    /// The snapshot of the inline chat, and the channel its events go to.
    #[tauri::command]
    pub fn inline_attach(on_event: Channel<AiEvent>, inline: State<'_, InlineChat>) -> Snapshot {
        inline
            .conversation()
            .attach(Box::new(ChannelSink(on_event)))
    }

    #[tauri::command]
    pub fn inline_detach(channel_id: u32, inline: State<'_, InlineChat>) {
        inline.conversation().detach(channel_id);
    }

    /// `device` is the device of the tab the selection came from, if any, and
    /// `connection` the connection of that tab: the chat reads and runs on it only.
    #[tauri::command]
    pub fn inline_send(
        device: Option<String>,
        connection: Option<String>,
        text: String,
        refs: Vec<Card>,
        confirm_large: bool,
        inline: State<'_, InlineChat>,
    ) -> Result<(), OpError> {
        let device = device.filter(|d| !d.is_empty());
        inline.bind(connection.filter(|c| !c.is_empty() && device.is_some()));
        inline
            .conversation()
            .send(text, refs, device, confirm_large)
    }

    /// Stop the inline turn. Only the conversation: no ledger, no takeover.
    #[tauri::command]
    pub fn inline_stop(inline: State<'_, InlineChat>) {
        inline.conversation().stop();
    }

    #[tauri::command]
    pub fn inline_retry(inline: State<'_, InlineChat>) -> Result<(), OpError> {
        inline.conversation().retry()
    }

    #[tauri::command]
    pub fn inline_switch_endpoint(
        endpoint_id: String,
        inline: State<'_, InlineChat>,
    ) -> Result<(), OpError> {
        inline.conversation().switch_endpoint(&endpoint_id)
    }

    /// The person's answer to a web question in the inline chat.
    #[tauri::command]
    pub fn inline_answer_web(
        call_id: String,
        answer: serux_agent::web::ask::WebAnswer,
        inline: State<'_, InlineChat>,
    ) -> Result<(), OpError> {
        inline.conversation().answer_web(&call_id, answer)
    }

    /// A new inline conversation: the box was opened again, or closed.
    #[tauri::command]
    pub fn inline_new(inline: State<'_, InlineChat>) {
        inline.conversation().new_chat();
    }

    /// "Move to the side panel" (spec Q14), into the tab `key` the inline chat
    /// belongs to; none is the general conversation.
    #[tauri::command]
    pub async fn inline_to_panel(
        key: Option<String>,
        inline: State<'_, InlineChat>,
        ai: State<'_, AiState>,
    ) -> Result<ResumeOutcome, MoveError> {
        let (ai, inline) = (ai.inner().clone(), inline.inner().clone());
        tauri::async_runtime::spawn_blocking(move || inline.move_to(&ai, &key))
            .await
            .unwrap_or(Err(MoveError::Failed))
    }
}

pub use commands::*;
