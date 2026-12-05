//! The mode switch and the "run" button of suggested commands (T141, ADR-0042,
//! DESIGN.md 4.8.1, 4.9.2).
//!
//! The window asks for the offers of an answer, and gets ids and the commands
//! to show. A click sends only the id. What runs is the text the backend kept,
//! decided like any command (`UserClickedSuggestion`), with its own card and its
//! own audit records.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde::Serialize;
use serux_agent::actions::Rejection;
use serux_agent::suggest::commands_in;
use serux_agent::Conversation;
use serux_policy::classify;
use serux_types::permission::Mode;
use time::OffsetDateTime;

use crate::ai_commands::{AiState, Env};
use crate::ai_exec::{fresh_action_id, suggestion_block, AiExec};
use crate::audit_queue::QueueError;
use crate::conversation_hub::{Key, Tab};
use crate::mode_state::{label, switch};
use crate::suggestions::ClaimError;

/// The mode for the next action of `device`.
pub fn mode_of(env: &dyn Env, device: &str) -> Mode {
    let default = env
        .catalog()
        .device(device)
        .ok()
        .and_then(|d| d.default_mode)
        .unwrap_or(Mode::Ask);
    env.modes().current(device, default)
}

/// Switch the mode of `device`: `mode.changed` first, then the mode, then the
/// notice for the model in each of `tabs` (one `note` line and one message
/// with the next user message). Returns the mode now in force. When the audit
/// event cannot be written nothing changes (RL-10).
pub(crate) fn set_mode(
    env: &dyn Env,
    tabs: &[Arc<Tab>],
    device: &str,
    to: Mode,
) -> Result<Mode, QueueError> {
    let default = env
        .catalog()
        .device(device)
        .ok()
        .and_then(|d| d.default_mode)
        .unwrap_or(Mode::Ask);
    let done = switch(
        env.modes(),
        env.audit_queue(),
        env.sessions(),
        device,
        default,
        to,
    )?;
    if let Some(done) = done {
        let now = OffsetDateTime::now_utc();
        for tab in tabs {
            if tab
                .files()
                .note_mode_change(now, label(done.from), label(to))
            {
                tab.conversation.note_mode(label(to));
            }
        }
    }
    Ok(to)
}

/// The switch of `ai_mode_set`: the mode first, then the cards open under the old
/// one are settled in the new one (T180, DESIGN.md 4.9.17 (b)).
pub(crate) fn switch_and_settle(
    ai: &AiState,
    desk: &crate::ai_approval::ApprovalDesk,
    device: &str,
    mode: Mode,
) -> Result<Mode, QueueError> {
    let done = set_mode(&**ai.env(), &ai.mode_tabs(device), device, mode)?;
    let keys = ai.mode_keys(device);
    desk.settle_for_mode(done, |c| c.key.as_ref().is_some_and(|k| keys.contains(k)));
    Ok(done)
}

/// What a suggestion command works on (ADR-0062): the tab's files, through
/// which its offers are kept, and the device and connection a click runs on.
pub(crate) struct Target {
    tab: Arc<Tab>,
    device: String,
    connection: String,
}

/// The tab of `key` with its device and connection (the key). `None` when
/// there is no such tab, and for the general conversation: it has no device
/// (ADR-0062 B1), so its answers offer nothing to run.
pub(crate) fn target(ai: &AiState, key: &Key) -> Option<Target> {
    let connection = key.clone()?;
    let tab = ai.tab(key).ok()?;
    let device = tab.device()?.to_owned();
    Some(Target {
        tab,
        device,
        connection,
    })
}

impl Target {
    /// The offers of the assistant item `item_id` of this tab.
    pub(crate) fn offers(&self, item_id: u64) -> Vec<OfferView> {
        let tab = &self.tab;
        offers(
            &*tab.env,
            &tab.conversation,
            item_id,
            &self.device,
            Some(&self.connection),
        )
    }

    /// The executor of this tab's clicks, the device and the connection.
    /// `None` when the redactor cannot be made.
    pub(crate) fn click_parts(self) -> Option<(Arc<AiExec>, String, String)> {
        let exec = self.tab.outbound.click_exec(&self.device)?;
        Some((exec, self.device, self.connection))
    }
}

/// One command of an answer, as the window draws its button.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OfferView {
    pub id: String,
    /// What the window matches against its code block. It is never sent back.
    pub command: String,
    /// The local level of the command, for the person to read.
    pub risk: &'static str,
    /// The button can be clicked: the id is unused and the command is not R3.
    pub open: bool,
    /// Why it cannot run now: `forbidden`, `busy`, `console_state`,
    /// `no_connection`.
    pub blocked: Option<&'static str>,
}

/// The offers of the assistant item `item_id`, cut out of its text by the
/// backend. Asked again it gives the same ids.
pub fn offers(
    env: &dyn Env,
    conversation: &Conversation,
    item_id: u64,
    device: &str,
    connection: Option<&str>,
) -> Vec<OfferView> {
    let Some(text) = conversation.assistant_text(item_id) else {
        return Vec::new();
    };
    let commands = commands_in(&text);
    let mut fresh = fresh_suggestion_id;
    let offered = env
        .conversation()
        .suggestions()
        .offer(item_id, &commands, &mut fresh);
    let lease = connection.and_then(|c| suggestion_block(env, device, c));
    offered
        .into_iter()
        .map(|o| {
            let risk = classify(&o.command).risk;
            let forbidden = risk == serux_types::risk::Risk::R3;
            OfferView {
                risk: risk.label(),
                open: o.open && !forbidden,
                blocked: if forbidden { Some("forbidden") } else { lease },
                id: o.id,
                command: o.command,
            }
        })
        .collect()
}

fn fresh_suggestion_id() -> String {
    format!("sug-{}", &fresh_action_id()[4..])
}

/// What a click came to, for the window.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClickReply {
    pub ok: bool,
    /// `ran`, or why not: `unknown`, `used`, `forbidden`, `rule`, `rejected`,
    /// `console_state`, `busy`, `audit`, `no_connection`, `stopped`,
    /// `unavailable`.
    pub code: &'static str,
}

fn refused(code: &'static str) -> ClickReply {
    ClickReply { ok: false, code }
}

fn code_of(why: &Rejection) -> &'static str {
    match why {
        Rejection::Forbidden => "forbidden",
        Rejection::RuleDenied(_) => "rule",
        Rejection::RejectedByUser(_) => "rejected",
        Rejection::ConsoleState(_) => "console_state",
        Rejection::Busy => "busy",
        Rejection::AuditFailed => "audit",
        Rejection::NoSuchConnection | Rejection::NotThisConversation => "no_connection",
        _ => "unavailable",
    }
}

/// What a finished click leaves for the record (AC-44).
pub(crate) struct ClickRun {
    command: String,
    exit_code: Option<i32>,
    duration_ms: u64,
}

/// Run the suggestion `id` on `connection`. Only the id comes from the window.
pub async fn run_click(
    exec: Arc<AiExec>,
    device: String,
    connection: String,
    id: String,
) -> ClickReply {
    click_inner(exec, device, connection, id).await.0
}

/// `run_click`, then the click is written to the tab's record and shown in its
/// window (AC-44). Nothing is noted when the command did not run.
pub(crate) async fn run_click_noted(
    tab: Arc<Tab>,
    exec: Arc<AiExec>,
    device: String,
    connection: String,
    id: String,
) -> ClickReply {
    let (reply, ran) = click_inner(exec, device, connection, id).await;
    if let Some(ran) = ran {
        note_click(&tab, &ran);
    }
    reply
}

/// The record first, then the window: a click that is not on disk is not shown.
fn note_click(tab: &Tab, ran: &ClickRun) {
    let now = OffsetDateTime::now_utc();
    if !tab
        .files()
        .note_user_run(now, &ran.command, ran.exit_code, ran.duration_ms)
    {
        return;
    }
    // Tabs and newlines would break the fields of the notice text.
    let command = ran.command.replace(['\t', '\n', '\r'], " ");
    let exit = ran.exit_code.map(|c| c.to_string()).unwrap_or_default();
    tab.conversation
        .note_user_run(&format!("{command}\t{exit}\t{}", ran.duration_ms));
}

async fn click_inner(
    exec: Arc<AiExec>,
    device: String,
    connection: String,
    id: String,
) -> (ClickReply, Option<ClickRun>) {
    let book = exec.suggestions();
    let command = match book.claim(&id) {
        Ok(command) => command,
        Err(ClaimError::Unknown) => return (refused("unknown"), None),
        Err(ClaimError::Used) => return (refused("used"), None),
    };
    let task = {
        let (exec, id) = (exec.clone(), id.clone());
        tokio::spawn(async move {
            let cancel = Arc::new(AtomicBool::new(false));
            let ran = exec
                .run_suggestion(&device, &connection, (&id, &command), cancel)
                .await;
            (ran, command)
        })
    };
    book.register(&id, task.abort_handle());
    match task.await {
        Ok((Ok(ran), command)) => {
            book.settle(&id, true);
            let run = ClickRun {
                command,
                exit_code: ran.outcome.exit_code,
                duration_ms: ran.duration_ms,
            };
            (
                ClickReply {
                    ok: true,
                    code: "ran",
                },
                Some(run),
            )
        }
        Ok((Err(why), _)) => {
            book.settle(&id, false);
            (refused(code_of(&why)), None)
        }
        Err(_) => {
            book.settle(&id, false);
            (refused("stopped"), None)
        }
    }
}

mod commands {
    use tauri::State;

    use super::*;

    /// The mode for the next action of `device`.
    #[tauri::command]
    pub fn ai_mode_get(device: String, ai: State<'_, AiState>) -> &'static str {
        label(mode_of(&**ai.env(), &device))
    }

    /// Switch the mode of `device` (F-PERM-01). `Err` when the audit event could
    /// not be written: the mode is as it was. Every open conversation of the
    /// device is told (ADR-0062 B11).
    #[tauri::command]
    pub fn ai_mode_set(
        device: String,
        mode: Mode,
        ai: State<'_, AiState>,
        desk: State<'_, Arc<crate::ai_approval::ApprovalDesk>>,
    ) -> Result<&'static str, String> {
        switch_and_settle(&ai, &desk, &device, mode)
            .map(label)
            .map_err(|_| "audit".to_owned())
    }

    /// The commands of an assistant item the person may run, on the tab's own
    /// device and connection. Empty for the general conversation, which has
    /// no device. A `device` or `connection` the window still sends is ignored.
    #[tauri::command]
    pub fn ai_suggestions(
        key: Option<String>,
        item_id: u64,
        ai: State<'_, AiState>,
    ) -> Vec<OfferView> {
        match target(&ai, &key) {
            Some(t) => t.offers(item_id),
            None => Vec::new(),
        }
    }

    /// The click on a suggestion. Only the id comes from the window; the device
    /// and connection as for `ai_suggestions`.
    #[tauri::command]
    pub async fn ai_run_suggestion(
        key: Option<String>,
        id: String,
        ai: State<'_, AiState>,
    ) -> Result<ClickReply, String> {
        let t = target(&ai, &key).ok_or_else(|| "unavailable".to_owned())?;
        let tab = t.tab.clone();
        let (exec, device, connection) = t.click_parts().ok_or_else(|| "unavailable".to_owned())?;
        Ok(run_click_noted(tab, exec, device, connection, id).await)
    }
}

pub use commands::*;
