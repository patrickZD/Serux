//! The app side of `run_command` and `read_action_output` (T137, DESIGN.md
//! 4.9.2, 4.8.5, 4.13.3).
//!
//! `AiExec` is what the agent loop calls. For one command it finds the
//! connection, decides and (if needed) asks the person (`ai_approve`), and only
//! with an `Approved<AiAction>` in hand hands the command to an executor: an SSH
//! exec channel, or the terminal of a serial port or an SSH shell. The audit is
//! written before the bytes (RL-10) by the executors. The connection must be a
//! connection of the device the conversation is about, and the result tells the
//! model what was observed (RL-09).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serux_agent::actions::{ActionRunner, OutputFail, Ran, Rejection, RunReply, RunRequest};
use serux_agent::console_actions::{ConsoleCall, ConsoleReply, ConsoleRequest};
use serux_agent::tools::{OutputWindow, ReadActionOutput, RunChannel};
use serux_agent::web::BoxFuture;
use serux_console::{run_ssh_exec, Channel as WireChannel, ConsoleState, SendPlan};
use serux_llm::Redactor;
use serux_policy::{AiAction, ApprovalBook, ConsoleAccepts, Nonce, Rule, LINUX_SHELL};
use serux_store::action_output::{read_action_output, ActionOutputError};
use serux_store::rules::StoredRule;
use serux_transport::ssh::{ExecLimits, SshLink};
use serux_types::ids::ConnectionId;
use serux_types::permission::{Mode, RuleLayer};
use time::OffsetDateTime;

use crate::ai_approve::{approve, Approval, Approvals, Gate, Proposal};
use crate::ai_commands::Env;
use crate::ai_exec_report::{
    decision_line, ran_from_exec, ran_from_serial, reject_exec, reject_term,
};
use crate::audit_queue::ActionAudit;
use crate::terminal::TermRun;

/// Bytes kept per stream of an exec channel: the result for the model is cut to
/// `<TOOL_RESULT_MAX_BYTES>` anyway, and the rest is in the record.
const EXEC_KEEP_BYTES: usize = 16 * 1024;

/// What a command is sent through.
enum Route {
    Exec(Arc<SshLink>),
    Terminal {
        channel: WireChannel,
        state: ConsoleState,
    },
}

pub struct AiExec {
    env: Arc<dyn Env>,
    redactor: Arc<dyn Redactor + Send + Sync>,
    approvals: Arc<dyn Approvals>,
    book: Mutex<ApprovalBook>,
    /// Rules from "don't ask again this session": memory only, gone with the app
    /// (DESIGN.md 4.8.3, session layer).
    session_rules: Mutex<Vec<Rule>>,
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
            session_rules: Mutex::new(Vec::new()),
        }
    }

    /// The connection must be one of this device's.
    pub(crate) fn own_connection(&self, device: &str, id: &str) -> Result<(), Rejection> {
        let own = self.env.sessions().models().list(device);
        if own.iter().any(|c| c.id == id) {
            Ok(())
        } else {
            Err(Rejection::NoSuchConnection)
        }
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

    pub(crate) fn sessions_sink(&self) -> &crate::device_session::DeviceSessions {
        self.env.sessions()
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
        let own = self.env.sessions().models().list(&req.device);
        if !own.iter().any(|c| c.id == id) {
            return Err(Rejection::NoSuchConnection);
        }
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
        })
    }

    /// The person's mode for the device (`ask` unless the device says otherwise;
    /// the session switch is T141) and the rules of the user and the device.
    pub(crate) fn settings(&self, device: &str) -> (Mode, Vec<Rule>) {
        let mut rules = Vec::new();
        if let Ok(loaded) = serux_store::rules::load(self.env.home()) {
            rules.extend(loaded.rules.iter().map(|r| to_rule(r, RuleLayer::User)));
        }
        rules.extend(
            self.session_rules
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .cloned(),
        );
        let mut mode = Mode::Ask;
        if let Ok(d) = self.env.catalog().device(device) {
            rules.extend(d.rules.iter().map(|r| to_rule(r, RuleLayer::Device)));
            mode = d.default_mode.unwrap_or(Mode::Ask);
        }
        (mode, rules)
    }

    async fn run_inner(&self, req: RunRequest) -> Result<Ran, Rejection> {
        let route = self.route(&req)?;
        let (mode, rules) = self.settings(&req.device);
        let (accepts, state_name) = match &route {
            Route::Exec(_) => (ConsoleAccepts::Yes, None),
            Route::Terminal { state, .. } => (
                if *state == ConsoleState::ShellIdle {
                    ConsoleAccepts::Yes
                } else {
                    ConsoleAccepts::No
                },
                Some(state.as_str()),
            ),
        };
        let gate = Gate {
            mode,
            console_state: state_name,
            accepts,
            console_kind: LINUX_SHELL,
            rules: &rules,
            profile: &[],
        };
        let action_id = fresh_action_id();
        let audit = ActionAudit {
            sink: self.env.sessions(),
            device: &req.device,
        };
        let approval = approve(
            &self.book,
            &gate,
            &action_id,
            &Proposal::command(&req.call),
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
                    let mut rules = self
                        .session_rules
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    rules.retain(|r| r.id != stored.id);
                    rules.push(to_rule(&stored, layer));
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
                let nonce = fresh_sentinel();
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
                    })
                    .await
                    .map_err(|e| reject_term(&e))?;
                Ok(ran_from_serial(&report, connection, line))
            }
        }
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
        let mut on_output = |stream, bytes: &[u8]| {
            let now = OffsetDateTime::now_utc();
            sessions.record_exec(device, &id, &action_id, stream, now, bytes);
        };
        let limits = ExecLimits {
            timeout,
            max_output: EXEC_KEEP_BYTES,
        };
        run_ssh_exec(approved, plan, link, audit, limits, &mut on_output, None)
            .await
            .map_err(|e| reject_exec(&e))
    }
}

impl ActionRunner for AiExec {
    /// `send_keys`, `wait_for` and `login`.
    fn console<'a>(&'a self, request: ConsoleRequest) -> BoxFuture<'a, ConsoleReply> {
        Box::pin(async move {
            let ConsoleRequest {
                device,
                call,
                cancel,
                ..
            } = request;
            match call {
                ConsoleCall::SendKeys(keys) => self.send_keys(&device, &keys, cancel).await,
                ConsoleCall::WaitFor(wait) => self.wait(&device, &wait, cancel).await,
                ConsoleCall::Login(login) => self.login(&device, &login, cancel).await,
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
        let sessions = self.env.sessions();
        // Output still in the writer's buffer is read too.
        let _ = sessions.flush(device, OffsetDateTime::now_utc());
        let dir = sessions.dir_of(device).ok_or(OutputFail::NoSuchAction)?;
        let mut found = Err(OutputFail::NoSuchAction);
        for info in sessions.models().list(device) {
            let Ok(id) = info.id.parse::<ConnectionId>() else {
                continue;
            };
            let path = dir.join(serux_store::session_dir::conn_log_file_name(&id));
            let Ok(file) = std::fs::File::open(path) else {
                continue;
            };
            let max = usize::try_from(call.max_bytes).unwrap_or(usize::MAX);
            let read = read_action_output(
                std::io::BufReader::new(file),
                &call.action_id,
                call.offset,
                max,
            );
            match read {
                Ok(w) => {
                    return Ok(OutputWindow {
                        action_id: call.action_id.clone(),
                        connection: info.id,
                        bytes: w.bytes,
                        offset: w.offset,
                        total_bytes: w.total_bytes,
                        has_more: w.has_more,
                    })
                }
                Err(ActionOutputError::NoSuchAction) => {}
                Err(ActionOutputError::OffsetOutOfRange { .. }) => {
                    return Err(OutputFail::OffsetOutOfRange)
                }
                Err(ActionOutputError::Store(_)) => found = Err(OutputFail::Unavailable),
            }
        }
        found
    }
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
fn fresh_sentinel() -> String {
    random_bytes()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
