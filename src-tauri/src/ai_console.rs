//! `send_keys` and `wait_for` on a connection of the device (T138, DESIGN.md
//! 4.9.2, 4.6.3). `login` is not here: it handles a credential and has its own
//! path (ADR-0051).
//!
//! `send_keys` goes through the same decision, approval and audit as a command and
//! types under the same write lease. `wait_for` only reads: it needs no lease and
//! sends nothing (RL-01).

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use serux_agent::actions::Rejection;
use serux_agent::console_actions::{ConsoleReply, KeysDone, LoggedIn};
use serux_agent::tools::{KeysArg, Login, SendKeys, WaitArg, WaitFor as WaitCall, WaitOutcome};
use serux_console::{
    wait_for, Channel as WireChannel, ConsoleState, LoginAnswer, LoginSecrets, WaitEnd, WaitError,
    WaitFor, WaitRequest,
};
use serux_policy::{
    classify_keys, parse_key, ConsoleAccepts, Key, KeyInput, KeyRefusal, KeyState, LINUX_SHELL,
};
use serux_types::risk::Risk;
use serux_types::secret::WriteBytes;
use serux_types::status::ActionStatus;

use crate::ai_approve::{approve, Gate, Proposal};
use crate::ai_exec::AiExec;
use crate::ai_exec_report::{decision_line, reject_keys, reject_login};
use crate::audit_queue::ActionAudit;
use crate::terminal::{KeysRun, LoginTry};

#[cfg(test)]
#[path = "ai_console_tests.rs"]
mod tests;

/// How long the console is given to answer keys before they are called done. A key
/// has no end signal, so this is the only thing that can be observed.
const KEYS_SETTLE: Duration = Duration::from_millis(600);

/// How long a login may take, both prompts together. The person may be typing
/// into the secure input box in this time, so it is longer than a command's.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(60);

/// The key names as typed bytes, in order, and the words the audit and the card use.
/// `None` for a name the policy does not know.
fn key_bytes(input: &KeysArg) -> Option<(Vec<u8>, String)> {
    match input {
        KeysArg::Text(text) => Some((text.clone().into_bytes(), text.clone())),
        KeysArg::Named(names) => {
            let mut bytes = Vec::new();
            for name in names {
                bytes.extend_from_slice(parse_key(name)?.bytes());
            }
            Some((bytes, names.join(" ")))
        }
    }
}

/// The policy's own view of the console state.
fn key_state(state: ConsoleState) -> KeyState {
    match state {
        ConsoleState::Unknown => KeyState::Unknown,
        ConsoleState::BootLog => KeyState::BootLog,
        ConsoleState::LoginPrompt => KeyState::LoginPrompt,
        ConsoleState::CredentialPrompt => KeyState::CredentialPrompt,
        ConsoleState::ShellIdle => KeyState::ShellIdle,
        ConsoleState::ShellDirty => KeyState::ShellDirty,
        ConsoleState::Pager => KeyState::Pager,
        ConsoleState::Busy => KeyState::Busy,
        ConsoleState::FullscreenTui => KeyState::FullscreenTui,
    }
}

/// The level of `input` while the console is in `state`.
fn keys_risk(input: &KeysArg, state: ConsoleState) -> Result<Risk, KeyRefusal> {
    let state = key_state(state);
    match input {
        KeysArg::Text(text) => classify_keys(KeyInput::Text(text), state),
        KeysArg::Named(names) => {
            let keys: Vec<Key> = names.iter().filter_map(|n| parse_key(n)).collect();
            classify_keys(KeyInput::Keys(&keys), state)
        }
    }
}

/// What the model is told when the policy takes no keys.
fn refuse_keys(refusal: KeyRefusal) -> Rejection {
    match refusal {
        KeyRefusal::State(state) => Rejection::ConsoleState(state_name(state).to_owned()),
        KeyRefusal::Empty => Rejection::SingleLine("没有按键".to_owned()),
        KeyRefusal::Text => {
            Rejection::SingleLine("文本里有换行或控制字符，换行用 enter".to_owned())
        }
    }
}

fn state_name(state: KeyState) -> &'static str {
    match state {
        KeyState::Unknown => "unknown",
        KeyState::BootLog => "boot_log",
        KeyState::BootloaderIdle => "bootloader_idle",
        KeyState::UefiShellIdle => "uefi_shell_idle",
        KeyState::ShellIdle => "shell_idle",
        KeyState::McuIdle => "mcu_idle",
        KeyState::Busy => "busy",
        KeyState::Pager => "pager",
        KeyState::FullscreenTui => "fullscreen_tui",
        KeyState::LoginPrompt => "login_prompt",
        KeyState::CredentialPrompt => "credential_prompt",
        KeyState::ShellDirty => "shell_dirty",
    }
}

fn wait_rejection(error: &WaitError) -> Rejection {
    match error {
        WaitError::BadPattern => Rejection::BadPattern,
    }
}

fn wait_end_name(end: WaitEnd) -> &'static str {
    match end {
        WaitEnd::Matched => "matched",
        WaitEnd::Quiet => "quiet",
        WaitEnd::TimedOut => "timed_out",
        WaitEnd::TakenOver => "taken_over",
        WaitEnd::LinkClosed => "link_closed",
    }
}

/// ADR-0068: inline credentials supplied by the user message, not from the
/// credential store. The answer is consumed on the first `ask` call; a second
/// call returns `Cancelled` (there is no dialog to retry).
struct InlineLoginSecrets {
    answer: Option<LoginAnswer>,
}

impl LoginSecrets for InlineLoginSecrets {
    async fn ask(&mut self) -> LoginAnswer {
        self.answer.take().unwrap_or(LoginAnswer::Cancelled)
    }
}

impl AiExec {
    /// `send_keys`: judge, ask when the policy says so, and type.
    pub(crate) async fn send_keys(
        &self,
        device: &str,
        call_id: &str,
        call: &SendKeys,
        cancel: Arc<AtomicBool>,
    ) -> ConsoleReply {
        match self.keys_inner(device, call_id, call, cancel).await {
            Ok(done) => ConsoleReply::Keys(done),
            Err(why) => ConsoleReply::Rejected(why),
        }
    }

    async fn keys_inner(
        &self,
        device: &str,
        call_id: &str,
        call: &SendKeys,
        cancel: Arc<AtomicBool>,
    ) -> Result<KeysDone, Rejection> {
        let id = call.connection.as_str();
        let device = self.resolve(device, id)?;
        let device = device.as_str();
        let terminals = self.terminals()?;
        let state = terminals.state_of(id).ok_or(Rejection::NoSuchConnection)?;
        let risk = keys_risk(&call.input, state).map_err(refuse_keys)?;
        let (bytes, shown) = key_bytes(&call.input)
            .ok_or_else(|| Rejection::SingleLine("有不认识的按键名".to_owned()))?;
        let channel = if self.is_ssh(id) {
            WireChannel::Terminal
        } else {
            WireChannel::Serial
        };
        let (mode, rules) = self.settings(device);
        let gate = Gate {
            mode,
            console_state: Some(state.as_str()),
            // The policy decided what the state allows; the console always takes keys.
            accepts: ConsoleAccepts::Yes,
            console_kind: LINUX_SHELL,
            rules: &rules,
            profile: &[],
            r0_only: false,
        };
        let action_id = crate::ai_exec::fresh_action_id();
        let conversation = self.conversation_id();
        let model_id = self.active_model();
        let audit = ActionAudit {
            sink: self.sessions_sink(),
            device,
            conversation: conversation.as_deref(),
            linked: self.is_linked(id),
        };
        let linked_name = self.linked_name(device, id);
        let proposal = Proposal {
            kind: "send_keys",
            call_id,
            connection: id,
            channel: match channel {
                WireChannel::Serial => "serial",
                _ => "terminal",
            },
            text: &shown,
            purpose: &call.purpose,
            expected_effect: "",
            rollback: None,
            fixed: Some(risk),
            suggestion: None,
            model: &model_id,
            linked_device: linked_name.as_deref(),
        };
        let approval = approve(
            self.book(),
            &gate,
            &action_id,
            &proposal,
            &audit,
            self.redactor(),
            self.approvals(),
            &mut crate::ai_exec::fresh_nonce,
            cancel,
        )
        .await?;
        let line = decision_line(
            &approval.decision,
            approval.approved.approver(),
            approval.approved.was_edited(),
        );
        let report = terminals
            .type_ai(KeysRun {
                id,
                approved: approval.approved,
                bytes,
                sent_text: self.redact(&shown)?,
                channel,
                settle: KEYS_SETTLE,
                log: &audit,
            })
            .await
            .map_err(|e| reject_keys(&e))?;
        Ok(KeysDone {
            action_id: report.action_id,
            status: report.status,
            state_after: report.state_after.as_str().to_owned(),
            decision: line,
        })
    }

    /// `login`: judged and asked about like keys (R1, DESIGN.md 4.8.2); the user and
    /// the password come from the saved login the model named or from the person at
    /// the secure input box, and go to the console as a secret. The model gets the
    /// state afterwards and nothing of what was typed (RL-03, ADR-0051).
    pub(crate) async fn login(
        &self,
        device: &str,
        call_id: &str,
        call: &Login,
        cancel: Arc<AtomicBool>,
    ) -> ConsoleReply {
        match self.login_inner(device, call_id, call, cancel).await {
            Ok(done) => ConsoleReply::LoggedIn(done),
            Err(why) => ConsoleReply::Rejected(why),
        }
    }

    async fn login_inner(
        &self,
        device: &str,
        call_id: &str,
        call: &Login,
        cancel: Arc<AtomicBool>,
    ) -> Result<LoggedIn, Rejection> {
        let id = call.connection.as_str();
        let device = self.resolve(device, id)?;
        let device = device.as_str();
        let terminals = self.terminals()?;
        let state = terminals.state_of(id).ok_or(Rejection::NoSuchConnection)?;
        // States that may transition to LoginPrompt (Busy, BootLog, Unknown)
        // are let through: login_ai polls for the prompt (ADR-0068). Other
        // states that cannot lead to a login prompt are rejected early.
        match state {
            ConsoleState::LoginPrompt
            | ConsoleState::Busy
            | ConsoleState::BootLog
            | ConsoleState::Unknown => {}
            other => return Err(Rejection::ConsoleState(other.as_str().to_owned())),
        }
        // ADR-0068 L1: credential_ref takes priority; inline username/password
        // is the fallback when no saved credential is referenced.
        let credential_ref_str: String;
        let mut inline_secrets: Option<InlineLoginSecrets> = None;
        let mut source_box: Option<Box<dyn crate::serial_login::LoginSource>> = None;
        if let Some(ref cref) = call.credential_ref {
            credential_ref_str = cref.clone();
            source_box = self.env_login_source(device, id, cref);
            if source_box.is_none() {
                return Err(Rejection::Unavailable("login".to_owned()));
            }
        } else if let Some(ref user) = call.username {
            credential_ref_str = format!("inline:{user}");
            let password = call.password.clone().unwrap_or_default();
            inline_secrets = Some(InlineLoginSecrets {
                answer: Some(LoginAnswer::Credentials {
                    user: user.clone(),
                    password: WriteBytes::secret(password.into_bytes()),
                    saved: false,
                }),
            });
        } else {
            return Err(Rejection::Unavailable("login".to_owned()));
        }
        let (mode, rules) = self.settings(device);
        let gate = Gate {
            mode,
            console_state: Some(state.as_str()),
            accepts: ConsoleAccepts::Yes,
            console_kind: LINUX_SHELL,
            rules: &rules,
            profile: &[],
            r0_only: false,
        };
        let action_id = crate::ai_exec::fresh_action_id();
        let conversation = self.conversation_id();
        let model_id = self.active_model();
        let audit = ActionAudit {
            sink: self.sessions_sink(),
            device,
            conversation: conversation.as_deref(),
            linked: self.is_linked(id),
        };
        let linked_name = self.linked_name(device, id);
        let proposal = Proposal {
            kind: "login",
            call_id,
            connection: id,
            channel: if self.is_ssh(id) {
                "terminal"
            } else {
                "serial"
            },
            text: &credential_ref_str,
            purpose: "log in",
            expected_effect: "",
            rollback: None,
            fixed: Some(Risk::R1),
            suggestion: None,
            model: &model_id,
            linked_device: linked_name.as_deref(),
        };
        let approval = approve(
            self.book(),
            &gate,
            &action_id,
            &proposal,
            &audit,
            self.redactor(),
            self.approvals(),
            &mut crate::ai_exec::fresh_nonce,
            cancel,
        )
        .await?;
        let line = decision_line(
            &approval.decision,
            approval.approved.approver(),
            approval.approved.was_edited(),
        );
        // ADR-0068 L1: use inline secrets or the store-backed source.
        let report = if let Some(ref mut secrets) = inline_secrets {
            terminals
                .login_ai(
                    LoginTry {
                        id,
                        approved: approval.approved,
                        credential_ref: &credential_ref_str,
                        timeout: LOGIN_TIMEOUT,
                        log: &audit,
                    },
                    secrets,
                )
                .await
                .map_err(|e| reject_login(&e))?
        } else if let Some(ref mut source) = source_box {
            let report = terminals
                .login_ai(
                    LoginTry {
                        id,
                        approved: approval.approved,
                        credential_ref: &credential_ref_str,
                        timeout: LOGIN_TIMEOUT,
                        log: &audit,
                    },
                    source,
                )
                .await
                .map_err(|e| reject_login(&e))?;
            source.finished(report.status == ActionStatus::Succeeded);
            report
        } else {
            return Err(Rejection::Unavailable("login".to_owned()));
        };
        Ok(LoggedIn {
            action_id: report.action_id,
            status: report.status,
            state_after: report.state_after.as_str().to_owned(),
            reason: report.reason,
            decision: line,
        })
    }

    /// `wait_for`: reads the connection and sends nothing, so it needs no approval
    /// and no lease. Stop ends it (RL-05); a takeover does not, because the wait
    /// holds nothing the person is taking back.
    pub(crate) async fn wait(
        &self,
        device: &str,
        call: &WaitCall,
        cancel: Arc<AtomicBool>,
    ) -> ConsoleReply {
        match self.wait_inner(device, call, cancel).await {
            Ok(outcome) => ConsoleReply::Waited(outcome),
            Err(why) => ConsoleReply::Rejected(why),
        }
    }

    async fn wait_inner(
        &self,
        device: &str,
        call: &WaitCall,
        cancel: Arc<AtomicBool>,
    ) -> Result<WaitOutcome, Rejection> {
        let id = call.connection.as_str();
        let device = self.resolve(device, id)?;
        let device = device.as_str();
        let terminals = self.terminals()?;
        let link = terminals.wait_link(id).ok_or(Rejection::NoSuchConnection)?;
        let what = match &call.what {
            WaitArg::Pattern(p) => WaitFor::Pattern(p.clone()),
            WaitArg::QuietMs(ms) => WaitFor::Quiet(Duration::from_millis(*ms)),
        };
        let screen_tail = self.screen_tail(device, id);
        let waited = wait_for(
            &*link,
            WaitRequest {
                what,
                timeout: Duration::from_secs(call.timeout_s),
                screen_tail: &screen_tail,
                // Stop and takeover both end the wait (RL-05).
                takeover: Some(cancel),
            },
        )
        .await
        .map_err(|e| wait_rejection(&e))?;
        Ok(WaitOutcome {
            connection: id.to_owned(),
            matched: waited.matched,
            ended: wait_end_name(waited.ended).to_owned(),
            state: terminals
                .state_of(id)
                .map_or("unknown", ConsoleState::as_str)
                .to_owned(),
            output_tail: waited.output_tail,
            waited_ms: u64::try_from(waited.waited.as_millis()).unwrap_or(u64::MAX),
        })
    }
}
