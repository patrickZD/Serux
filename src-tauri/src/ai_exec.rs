//! The app side of `run_command` and `read_action_output` (T137, DESIGN.md
//! 4.9.2, 4.8.5, 4.13.3).
//!
//! `AiExec` is what the agent loop calls. For one command it finds the
//! connection, decides and (if needed) asks the person (`ai_approve`), and only
//! with an `Approved<AiAction>` in hand hands the command to an executor: an SSH
//! exec channel, or the terminal of a serial port or an SSH shell. The audit is
//! written before the bytes (RL-10) by the executors. The connection must be the
//! one the conversation is bound to (ADR-0062 B14; the general conversation: a
//! connection of its device), and the result tells the model what was observed
//! (RL-09).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use serux_agent::actions::{ActionRunner, OutputFail, Ran, Rejection, RunReply, RunRequest};
use serux_agent::console_actions::{ConsoleCall, ConsoleReply, ConsoleRequest};
use serux_agent::tools::{OutputWindow, ReadActionOutput, RunChannel};
use serux_agent::web::BoxFuture;
use serux_console::{
    run_ssh_exec, ActionEvent, ActionLog, Channel as WireChannel, ConsoleState, SendPlan,
    SudoSupport,
};
use serux_llm::Redactor;
use serux_policy::{AiAction, ApprovalBook, ConsoleAccepts, Nonce, ProfileRule, Rule, LINUX_SHELL};
use serux_store::action_output::{read_action_output, ActionOutputError};
use serux_store::rules::StoredRule;
use serux_transport::ssh::{ExecLimits, SshLink};
use serux_types::event::{Actor, EventType};
use serux_types::ids::ConnectionId;
use serux_types::permission::{Mode, RuleLayer};
use time::OffsetDateTime;

use crate::ai_approve::{approve, Approval, Approvals, Gate, Proposal};
use crate::ai_commands::Env;
use crate::ai_exec_report::{
    busy_to_other_chat, decision_line, ran_from_exec, ran_from_serial, reject_exec, reject_term,
};
use crate::audit_queue::ActionAudit;
use crate::terminal::{SudoSource, TermRun};

/// How often the wait for a half-typed line looks at the console state.
const DIRTY_POLL: Duration = Duration::from_millis(50);

/// Bytes kept per stream of an exec channel: the result for the model is cut to
/// `<TOOL_RESULT_MAX_BYTES>` anyway, and the rest is in the record.
const EXEC_KEEP_BYTES: usize = 16 * 1024;

/// What a command is sent through.
enum Route {
    Exec(Arc<SshLink>),
    Terminal {
        channel: WireChannel,
        state: ConsoleState,
        /// The `classify` entries of the session's console profile.
        rules: Vec<ProfileRule>,
    },
}

impl Route {
    /// The `channel` of the card and of `action.proposed` (DESIGN.md 4.13.3):
    /// the way the bytes really go. The model's `channel` argument only picks
    /// between exec and the shell of an SSH connection; a serial line is
    /// `serial` whatever it asked for.
    fn label(&self) -> &'static str {
        match self {
            Route::Exec(_) => "exec",
            Route::Terminal {
                channel: WireChannel::Serial,
                ..
            } => "serial",
            Route::Terminal { .. } => "terminal",
        }
    }
}

pub struct AiExec {
    env: Arc<dyn Env>,
    redactor: Arc<dyn Redactor + Send + Sync>,
    approvals: Arc<dyn Approvals>,
    book: Mutex<ApprovalBook>,
}

impl AiExec {
    pub fn new(
        env: Arc<dyn Env>,
        redactor: Arc<dyn Redactor + Send + Sync>,
        approvals: Arc<dyn Approvals>,
    ) -> Self {
        Self {
            env,
            redactor,
            approvals,
            book: Mutex::new(ApprovalBook::default()),
        }
    }

    /// The connection must be the one this conversation is bound to, and one of
    /// this device's; the general conversation may use any of the device's.
    /// Out of scope and unknown get the same refusal, so the model cannot learn
    /// which other connections exist (ADR-0062 B14). Checked before anything is
    /// proposed: no audit event, no card, no byte.
    pub(crate) fn own_connection(&self, device: &str, id: &str) -> Result<(), Rejection> {
        self.resolve(device, id).map(|_| ())
    }

    /// The device `id` belongs to for this conversation. A connection the person
    /// linked with `@` (ADR-0069) may belong to another device: its mode, rules,
    /// audit and credentials are that device's, taken from the connection and
    /// never from the model. Anything else is the conversation's own `device`.
    /// Out of scope and unknown get the same refusal.
    /// The name the cards show for the device of a linked connection; `None`
    /// for the conversation's own connection (ADR-0069).
    pub(crate) fn linked_name(&self, device: &str, id: &str) -> Option<String> {
        if !self.is_linked(id) {
            return None;
        }
        let name = self.env.catalog().snapshot_of(device).map(|s| s.name);
        Some(name.unwrap_or_else(|_| device.to_owned()))
    }

    pub(crate) fn is_linked(&self, id: &str) -> bool {
        self.env.bound_connection().as_deref() != Some(id)
            && self.env.linked_connections().iter().any(|l| l == id)
    }

    pub(crate) fn resolve(&self, device: &str, id: &str) -> Result<String, Rejection> {
        let bound = self.env.bound_connection();
        let linked =
            bound.as_deref() != Some(id) && self.env.linked_connections().iter().any(|l| l == id);
        if bound.is_some_and(|b| b != id) && !linked {
            return Err(Rejection::NotThisConversation);
        }
        let target = if linked {
            self.env
                .sessions()
                .models()
                .device_of(id)
                .ok_or(Rejection::NotThisConversation)?
        } else {
            device.to_owned()
        };
        let own = self.env.sessions().models().list(&target);
        if own.iter().any(|c| c.id == id) {
            Ok(target)
        } else {
            Err(Rejection::NotThisConversation)
        }
    }

    /// A bound conversation reads only the output of actions it proposed
    /// (ADR-0062 B17): another conversation's id and an unknown id are the same
    /// `NoSuchAction`. The general conversation reads its device's, as before.
    fn may_read(&self, action_id: &str) -> bool {
        if self.env.bound_connection().is_none() {
            return true;
        }
        let Some(conversation) = self.conversation_id() else {
            return false;
        };
        let ledger = self.env.sessions().actions();
        ledger.proposed_by(action_id, &conversation)
    }

    pub(crate) fn terminals(&self) -> Result<&crate::terminal::Sessions, Rejection> {
        self.env.terminals().ok_or(Rejection::NoSuchConnection)
    }

    pub(crate) fn is_ssh(&self, id: &str) -> bool {
        self.env.ssh().is_some_and(|s| s.is_ssh(id))
    }

    pub(crate) fn env_login_source(
        &self,
        device: &str,
        connection: &str,
        credential_ref: &str,
    ) -> Option<Box<dyn crate::serial_login::LoginSource>> {
        self.env.login_source(device, connection, credential_ref)
    }

    /// The conversation the audit events of an action are tagged with.
    pub(crate) fn conversation_id(&self) -> Option<String> {
        self.env.conversation().active_id()
    }

    /// The model id of the last turn, for the timeline source label.
    pub(crate) fn active_model(&self) -> String {
        self.env.conversation().active_model().unwrap_or_default()
    }

    pub(crate) fn sessions_sink(&self) -> &crate::device_session::DeviceSessions {
        self.env.sessions()
    }

    /// The suggested commands of the open conversation (T141).
    pub(crate) fn suggestions(&self) -> &crate::suggestions::SuggestionBook {
        self.env.conversation().suggestions()
    }

    pub(crate) fn book(&self) -> &Mutex<ApprovalBook> {
        &self.book
    }

    pub(crate) fn redactor(&self) -> &(dyn Redactor + Sync) {
        &*self.redactor
    }

    pub(crate) fn approvals(&self) -> &dyn Approvals {
        &*self.approvals
    }

    /// `text` as the audit may keep it. A redactor that fails refuses the action.
    pub(crate) fn redact(&self, text: &str) -> Result<String, Rejection> {
        self.redactor
            .redact(text)
            .map_err(|_| Rejection::AuditFailed)
    }

    /// The newest text of the connection's screen, so a pattern that is already
    /// there matches at once.
    pub(crate) fn screen_tail(&self, device: &str, id: &str) -> String {
        self.env
            .sessions()
            .models()
            .screen(device, id)
            .map(|read| read.snapshot.text())
            .unwrap_or_default()
    }

    /// Finds how the command gets to `connection`, or why it cannot.
    fn route(&self, req: &RunRequest) -> Result<Route, Rejection> {
        let id = req.call.connection.as_str();
        self.own_connection(&req.device, id)?;
        let is_ssh = self.env.ssh().is_some_and(|s| s.is_ssh(id));
        if is_ssh && req.call.channel == RunChannel::Exec {
            let link = self.env.ssh().and_then(|s| s.exec_link(id));
            return link
                .map(Route::Exec)
                .ok_or_else(|| Rejection::ConsoleState("disconnected".to_owned()));
        }
        let session = self
            .env
            .terminals()
            .and_then(|t| t.get(id))
            .ok_or(Rejection::NoSuchConnection)?;
        let channel = if is_ssh {
            WireChannel::Terminal
        } else {
            WireChannel::Serial
        };
        Ok(Route::Terminal {
            channel,
            state: session.console_state(),
            rules: session.classify_rules().to_vec(),
        })
    }

    /// The person's mode for the device (their switch of this conversation, else
    /// the device's `default_mode`, else `ask`; T141) and the rules of the user,
    /// the device and the session.
    pub(crate) fn settings(&self, device: &str) -> (Mode, Vec<Rule>) {
        let mut rules = Vec::new();
        if let Ok(loaded) = serux_store::rules::load(self.env.home()) {
            rules.extend(loaded.rules.iter().map(|r| to_rule(r, RuleLayer::User)));
        }
        rules.extend(self.env.conversation().session_rules());
        let mut default = Mode::Ask;
        if let Ok(d) = self.env.catalog().device(device) {
            rules.extend(d.rules.iter().map(|r| to_rule(r, RuleLayer::Device)));
            default = d.default_mode.unwrap_or(Mode::Ask);
        }
        let mode = self.env.modes().current(device, default);
        (mode, rules)
    }

    /// The person clicked "run" on a command the model suggested (ADR-0042).
    /// `command` is the text the backend kept for `suggestion`, never text from
    /// the window. It goes through the same classification, decision, card and
    /// audit as a command of the model, with its own source.
    pub async fn run_suggestion(
        &self,
        device: &str,
        connection: &str,
        suggestion: (&str, &str),
        cancel: Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<Ran, Rejection> {
        let (id, command) = suggestion;
        let call = serux_agent::tools::RunCommand {
            connection: connection.to_owned(),
            command: command.to_owned(),
            purpose: String::new(),
            expected_effect: String::new(),
            rollback: None,
            timeout_s: serux_agent::tools::EXEC_TIMEOUT_S,
            channel: RunChannel::Exec,
        };
        let req = RunRequest {
            call_id: id.to_owned(),
            device: device.to_owned(),
            call,
            cancel,
        };
        self.run_with(req, Some(id)).await
    }

    async fn run_inner(&self, req: RunRequest) -> Result<Ran, Rejection> {
        self.run_with(req, None).await
    }

    async fn run_with(
        &self,
        mut req: RunRequest,
        suggestion: Option<&str>,
    ) -> Result<Ran, Rejection> {
        req.device = self.resolve(&req.device, &req.call.connection)?;
        let route = self.route(&req)?;
        let (mode, rules) = self.settings(&req.device);
        let (accepts, state_name) = match &route {
            Route::Exec(_) => (ConsoleAccepts::Yes, None),
            // A half-typed line is waited out after the approval (DESIGN.md 4.6.3).
            Route::Terminal { state, .. } => (
                if matches!(state, ConsoleState::ShellIdle | ConsoleState::ShellDirty) {
                    ConsoleAccepts::Yes
                } else {
                    ConsoleAccepts::No
                },
                Some(state.as_str()),
            ),
        };
        // An exec channel has no session; it is a Linux shell, so the built-in
        // profile's entries apply to it.
        let exec_rules;
        let profile: &[ProfileRule] = match &route {
            Route::Terminal { rules, .. } => rules,
            Route::Exec(_) => {
                exec_rules = builtin_rules();
                &exec_rules
            }
        };
        let gate = Gate {
            mode,
            console_state: state_name,
            accepts,
            console_kind: LINUX_SHELL,
            rules: &rules,
            profile,
            r0_only: self.env.r0_only(),
        };
        let action_id = fresh_action_id();
        let conversation = self.conversation_id();
        let audit = ActionAudit {
            sink: self.env.sessions(),
            device: &req.device,
            conversation: conversation.as_deref(),
            linked: self.is_linked(&req.call.connection),
        };
        let mut proposal = match suggestion {
            Some(id) => Proposal::suggestion(&req.call, id),
            None => Proposal::command(&req.call, &req.call_id),
        };
        proposal.channel = route.label();
        let linked_name = self.linked_name(&req.device, &req.call.connection);
        proposal.linked_device = linked_name.as_deref();
        let model_id = self.active_model();
        proposal.model = &model_id;
        let approval = approve(
            &self.book,
            &gate,
            &action_id,
            &proposal,
            &audit,
            &*self.redactor,
            &*self.approvals,
            &mut fresh_nonce,
            req.cancel.clone(),
        )
        .await?;
        self.keep_choice(&req, &approval, &audit);
        self.execute(&req, route, approval, &audit).await
    }

    /// What the person asked to remember on the card. A rule that cannot be made
    /// or written is dropped: the command they approved still runs.
    fn keep_choice(&self, req: &RunRequest, approval: &Approval, audit: &ActionAudit<'_>) {
        let Some(scope) = approval.remember else {
            return;
        };
        let action = approval.approved.action();
        let _ = crate::ai_remember::remember(
            scope,
            &action.command,
            audit,
            &action.id,
            &action.connection,
            |stored, layer| match layer {
                RuleLayer::Device => {
                    let id = serux_types::ids::DeviceId::new(&req.device).map_err(|_| ())?;
                    self.env
                        .catalog()
                        .add_device_rule(&id, stored)
                        .map_err(|_| ())
                }
                _ => {
                    self.env
                        .conversation()
                        .add_session_rule(to_rule(&stored, layer));
                    Ok(())
                }
            },
        );
    }

    async fn execute(
        &self,
        req: &RunRequest,
        route: Route,
        approval: Approval,
        audit: &ActionAudit<'_>,
    ) -> Result<Ran, Rejection> {
        let Approval {
            approved, decision, ..
        } = approval;
        let line = decision_line(&decision, approved.approver(), approved.was_edited());
        let command = approved.action().command.clone();
        let timeout = Duration::from_secs(req.call.timeout_s);
        let connection = req.call.connection.as_str();
        match route {
            Route::Exec(link) => {
                let report = self
                    .run_exec(req, approved, &command, &link, audit, timeout)
                    .await?;
                Ok(ran_from_exec(&report, connection, line))
            }
            Route::Terminal { channel, .. } => {
                self.wait_for_prompt(connection, &approved.action().id, &req.cancel, audit)
                    .await?;
                let nonce = fresh_sentinel();
                let sudo_nonce = fresh_sentinel();
                let secret = self.env.sudo_secret(&req.device, connection);
                let terminals = self.env.terminals().ok_or(Rejection::NoSuchConnection)?;
                let report = terminals
                    .run_ai(TermRun {
                        id: connection,
                        approved,
                        command: &command,
                        timeout,
                        nonce: &nonce,
                        channel,
                        log: audit,
                        sudo: secret.map(|secret| SudoSource {
                            nonce: &sudo_nonce,
                            secret,
                        }),
                    })
                    .await
                    .map_err(|e| {
                        let r = reject_term(&e);
                        busy_to_other_chat(
                            r,
                            &e,
                            self.conversation_id().as_deref(),
                            self.env.sessions().actions(),
                        )
                    })?;
                Ok(ran_from_serial(&report, connection, line))
            }
        }
    }

    /// DESIGN.md 4.6.3, AC-165: while the person has typed a line and not
    /// pressed Enter, the approved command waits, up to `Env::dirty_wait`, for
    /// them to send or clear it and to stop typing. Another state ends the wait
    /// with that state. Nothing is sent here; a stop drops this future, and the
    /// flag is checked as well. Only a serial console or an SSH shell comes here.
    async fn wait_for_prompt(
        &self,
        id: &str,
        action_id: &str,
        cancel: &std::sync::atomic::AtomicBool,
        audit: &ActionAudit<'_>,
    ) -> Result<(), Rejection> {
        let session = self
            .terminals()?
            .get(id)
            .ok_or(Rejection::NoSuchConnection)?;
        let limit = self.env.dirty_wait();
        let begun = std::time::Instant::now();
        let mut waited = false;
        let refused = loop {
            let state = session.console_state();
            match state {
                ConsoleState::ShellIdle if !waited => return Ok(()),
                ConsoleState::ShellIdle if session.typing_quiet_in_ms() == 0 => return Ok(()),
                ConsoleState::ShellIdle => {}
                ConsoleState::ShellDirty => waited = true,
                other => break Rejection::ConsoleState(other.as_str().to_owned()),
            }
            if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                break Rejection::RejectedByUser("stopped".to_owned());
            }
            if begun.elapsed() >= limit {
                break if state == ConsoleState::ShellIdle {
                    Rejection::Busy
                } else {
                    Rejection::ConsoleState(state.as_str().to_owned())
                };
            }
            tokio::time::sleep(DIRTY_POLL).await;
        };
        // Best effort: the action is refused whether or not this lands.
        let _ = audit.append(ActionEvent {
            action_id: action_id.to_owned(),
            connection: id.to_owned(),
            event_type: EventType::ActionRejected,
            actor: Actor::System,
            payload: json!({"by": "system", "reason": "console_state_wait"}),
        });
        Err(refused)
    }

    async fn run_exec(
        &self,
        req: &RunRequest,
        approved: serux_policy::Approved<AiAction>,
        command: &str,
        link: &SshLink,
        audit: &ActionAudit<'_>,
        timeout: Duration,
    ) -> Result<serux_console::ExecReport, Rejection> {
        let sent_text = self
            .redactor
            .redact(command)
            .map_err(|_| Rejection::AuditFailed)?;
        let plan = SendPlan {
            channel: WireChannel::Exec,
            wire: command.as_bytes().to_vec(),
            sent_text,
            write_owner: "ai".to_owned(),
        };
        let id: ConnectionId = req
            .call
            .connection
            .parse()
            .map_err(|_| Rejection::NoSuchConnection)?;
        let action_id = approved.action().id.clone();
        let sessions = self.env.sessions();
        let device = req.device.as_str();
        // The mirror strip gets a display copy after the record has its bytes (RL-16); it never
        // changes what is recorded or returned, and it flushes when the action ends or is dropped.
        let conversation = self.conversation_id().unwrap_or_default();
        let mirror = self.env.mirror();
        let _flush = mirror.map(|m| m.guard(&action_id, &req.call_id));
        let connection = id.to_string();
        let mut on_output = |stream, bytes: &[u8]| {
            let now = OffsetDateTime::now_utc();
            sessions.record_exec(device, &id, &action_id, stream, now, bytes);
            if let Some(m) = mirror {
                m.push(
                    &connection,
                    &action_id,
                    &conversation,
                    stream,
                    bytes,
                    std::time::Instant::now(),
                );
            }
        };
        let limits = ExecLimits {
            timeout,
            max_output: EXEC_KEEP_BYTES,
        };
        // ADR-0058: a `sudo` command's prompt is answered from the saved login password or the
        // secure input box. `credential.filled` is written before the password is fetched, and
        // a failed write gives no password (RL-03, RL-10).
        let sudo_nonce = fresh_sentinel();
        let secret = self.env.sudo_secret(req.device.as_str(), &connection);
        let mut ask = secret.map(|secret| sudo_asker(secret, audit, &action_id, &connection));
        let sudo = ask.as_mut().map(|password| SudoSupport {
            nonce: &sudo_nonce,
            password,
        });
        run_ssh_exec(approved, plan, link, audit, limits, &mut on_output, sudo)
            .await
            .map_err(|e| reject_exec(&e))
    }
}

impl ActionRunner for AiExec {
    /// `send_keys`, `wait_for` and `login`.
    fn console<'a>(&'a self, request: ConsoleRequest) -> BoxFuture<'a, ConsoleReply> {
        Box::pin(async move {
            let ConsoleRequest {
                call_id,
                device,
                call,
                cancel,
            } = request;
            match call {
                ConsoleCall::SendKeys(keys) => {
                    self.send_keys(&device, &call_id, &keys, cancel).await
                }
                ConsoleCall::WaitFor(wait) => self.wait(&device, &wait, cancel).await,
                ConsoleCall::Login(login) => self.login(&device, &call_id, &login, cancel).await,
            }
        })
    }

    fn run<'a>(&'a self, request: RunRequest) -> BoxFuture<'a, RunReply> {
        Box::pin(async move {
            match self.run_inner(request).await {
                Ok(ran) => RunReply::Ran(Box::new(ran)),
                Err(why) => RunReply::Rejected(why),
            }
        })
    }

    fn read_output(
        &self,
        device: &str,
        call: &ReadActionOutput,
    ) -> Result<OutputWindow, OutputFail> {
        if !self.may_read(&call.action_id) {
            return Err(OutputFail::NoSuchAction);
        }
        let sessions = self.env.sessions();
        // Output still in the writer's buffer is read too.
        let _ = sessions.flush(device, OffsetDateTime::now_utc());
        let dir = sessions.dir_of(device).ok_or(OutputFail::NoSuchAction)?;
        let bound = self.env.bound_connection();
        let mut found = Err(OutputFail::NoSuchAction);
        for info in sessions.models().list(device) {
            // A bound conversation reads its own connection's record only.
            if bound.as_deref().is_some_and(|b| b != info.id) {
                continue;
            }
            match window_in(&dir, &info.id, call) {
                None => {}
                Some(Err(OutputFail::Unavailable)) => found = Err(OutputFail::Unavailable),
                Some(done) => return done,
            }
        }
        found
    }
}

/// The window of `call` in the record of `connection`. `None` when the record
/// cannot be opened or has no such action, so the next record is looked at.
fn window_in(
    dir: &std::path::Path,
    connection: &str,
    call: &ReadActionOutput,
) -> Option<Result<OutputWindow, OutputFail>> {
    let id = connection.parse::<ConnectionId>().ok()?;
    let path = dir.join(serux_store::session_dir::conn_log_file_name(&id));
    let file = std::fs::File::open(path).ok()?;
    let max = usize::try_from(call.max_bytes).unwrap_or(usize::MAX);
    let reader = std::io::BufReader::new(file);
    match read_action_output(reader, &call.action_id, call.offset, max) {
        Ok(w) => Some(Ok(OutputWindow {
            action_id: call.action_id.clone(),
            connection: connection.to_owned(),
            bytes: w.bytes,
            offset: w.offset,
            total_bytes: w.total_bytes,
            has_more: w.has_more,
        })),
        Err(ActionOutputError::NoSuchAction) => None,
        Err(ActionOutputError::OffsetOutOfRange { .. }) => Some(Err(OutputFail::OffsetOutOfRange)),
        Err(ActionOutputError::Store(_)) => Some(Err(OutputFail::Unavailable)),
    }
}

/// Why a suggestion cannot be run on `connection` now, if it cannot: the
/// write lease is held by an action, or the console is not at a prompt. An SSH
/// connection that has an exec channel has neither limit.
pub(crate) fn suggestion_block(
    env: &dyn Env,
    device: &str,
    connection: &str,
) -> Option<&'static str> {
    let own = env.sessions().models().list(device);
    if !own.iter().any(|c| c.id == connection) {
        return Some("no_connection");
    }
    let ssh = env.ssh();
    if ssh.is_some_and(|s| s.is_ssh(connection) && s.exec_link(connection).is_some()) {
        return None;
    }
    let terminals = env.terminals()?;
    let Some(view) = terminals.lease_view(connection) else {
        return Some("no_connection");
    };
    if view.holder != "user" {
        return Some("busy");
    }
    let state = terminals.get(connection)?.console_state();
    (state != ConsoleState::ShellIdle).then_some("console_state")
}

fn to_rule(stored: &StoredRule, layer: RuleLayer) -> Rule {
    Rule {
        id: stored.id.clone(),
        decision: stored.decision,
        console: stored.console.clone(),
        pattern: stored.pattern.clone(),
        note: stored.note.clone().unwrap_or_default(),
        layer,
    }
}

/// The `classify` entries of the built-in Linux profile (none today). A profile
/// that fails to load is a bug the tests catch; the table of `serux-policy`
/// still classifies without it.
fn builtin_rules() -> Vec<ProfileRule> {
    serux_console::Profile::linux_posix()
        .map(|p| p.classify_rules().to_vec())
        .unwrap_or_default()
}

fn random_bytes() -> [u8; 16] {
    use rand::RngExt;
    rand::rng().random()
}

/// `act-` and 12 hex digits. Not a secret, but not guessable either, so one
/// device's `read_action_output` cannot be pointed at another action by counting.
pub(crate) fn fresh_action_id() -> String {
    let bytes = random_bytes();
    let hex: String = bytes[..6].iter().map(|b| format!("{b:02x}")).collect();
    format!("act-{hex}")
}

pub(crate) fn fresh_nonce() -> Nonce {
    Nonce::from_random(random_bytes())
}

/// The sentinel nonce of a terminal command: letters and digits only.
/// The password callback of an SSH `sudo`: record `credential.filled`, then fetch.
fn sudo_asker<'a>(
    secret: crate::sudo_secret::SudoSecret,
    audit: &'a ActionAudit<'_>,
    action_id: &'a str,
    connection: &'a str,
) -> impl FnMut() -> serux_transport::ssh::SecretFuture + Send + 'a {
    move || {
        let filled = ActionEvent {
            action_id: action_id.to_owned(),
            connection: connection.to_owned(),
            event_type: EventType::CredentialFilled,
            actor: Actor::System,
            payload: json!({"purpose": "ssh_sudo", "credential_ref": secret.credential_ref()}),
        };
        if audit.append(filled).is_err() {
            return Box::pin(async { None });
        }
        let mut secret = secret.clone();
        Box::pin(async move { secret.fetch().await })
    }
}

fn fresh_sentinel() -> String {
    random_bytes()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
