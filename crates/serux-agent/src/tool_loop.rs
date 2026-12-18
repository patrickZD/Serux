//! Running the tool calls of one answer (DESIGN.md 4.9.1, 4.9.12, AC-76).
//!
//! The calls of one answer are checked one by one, then the read-only ones run
//! side by side. Each result is recorded and handed to `reduce` as it arrives;
//! `reduce` sends them back in one message once the last one is in. Nothing
//! here writes to a device (RL-01), and what a tool read is data, never an
//! instruction (RL-04).

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::{json, Value};
use serux_llm::{Redacted, Redactor};
use tokio::task::JoinSet;

use crate::actions::{
    output_fail_text, ran_output, rejection_output, RunReply, RunRequest, EXEC_UNAVAILABLE,
};
use crate::budget::{allowance, Allowance, BUDGET_EXHAUSTED};
use crate::console_actions::{console_output, ConsoleCall, ConsoleRequest};
use crate::conversation::{Shared, ToolScope};
use crate::ports::{Refusal, TodoCounts, TurnPort, WebDecision};
use crate::skill_load::{self, Via};
use crate::state::{Phase, TurnStep};
use crate::tools::{
    action_output_window, parse_ask_user, parse_exec, parse_load_skill, parse_update_todos,
    AskUser, ExecTool, LoadSkill, ReadActionOutput, ReadTool, RequestUserAction, RunCommand,
    TodoStatus, ToolEnv, ToolOutput, UpdateTodos, READ_FAILED, REDACTION_FAILED,
};
use crate::web::admit::{admit, Admission};
use crate::web::args::{self as web_args, is_web_tool, WebCall};
use crate::web::ask::{UserReply, WebAnswer, WebAsk, WebAskKind};
use crate::web::gate::{AskKind, Consent};
use crate::web::run::run as web_run;
use crate::web::text as web_text;
use crate::web::{AuditFailed, WebEnv, WebEventKind};

mod ask;
mod pdf;

/// Result for a call made in a conversation that has no device.
pub(crate) const NO_DEVICE_TEXT: &str =
    "错误：no_device。这条消息发送时当前标签页不是设备（可能是本机终端或主页），没有设备连接，也不能在这台电脑上运行命令。问的是这台电脑本身，就写出命令，请用户在本机终端里运行，选中输出后点“发送到对话”；问的是设备，就请用户切到设备的标签页再发一次。不要说连接断开了。";

/// Result for a tool the conversation does not offer, named by the model anyway:
/// an execution tool in the inline chat (T149, spec Q15). Nothing ran.
pub(crate) const NOT_OFFERED_TEXT: &str =
    "错误：not_offered。这个对话只能读取终端和联网搜索，不能在设备上执行命令或操作。请把要执行的命令写成建议；FAE 点“转到 AI 对话”后可以在那里执行。";

/// One pending call: id, tool name, parsed arguments.
type Call = (String, String, Value);

/// What a call does once it is checked.
enum Work {
    Read(ReadTool),
    Exec(ExecTool),
    Web(WebCall),
    Skill(LoadSkill),
    Ask(AskUser),
    Todo(UpdateTodos),
}

/// The tools `parse_exec` checks: the ones that run through the app's runner.
pub(crate) fn is_exec_tool(name: &str) -> bool {
    matches!(
        name,
        "run_command"
            | "read_action_output"
            | "send_keys"
            | "wait_for"
            | "login"
            | "request_user_action"
    )
}

/// A call that sends, waits or logs in on a connection, one at a time.
fn is_console_call(tool: &ExecTool) -> bool {
    matches!(
        tool,
        ExecTool::SendKeys(_) | ExecTool::WaitFor(_) | ExecTool::Login(_)
    )
}

/// A call that is going to run, with the bytes its result may take.
struct Run {
    call_id: String,
    work: Work,
    max_bytes: u64,
}

/// What one call turned into before anything ran.
enum Plan {
    Run(Run),
    /// Not run: this text is the result, and it is an error.
    Refuse {
        call_id: String,
        text: String,
    },
    /// A web call the person has to answer first; it is checked again after.
    Ask(Run),
}

/// Check the input of one call. A read tool needs a device, a web tool does not.
fn parse_work(name: &str, input: &Value, has_device: bool) -> Result<Work, String> {
    if is_web_tool(name) {
        return web_args::parse(name, input).map(Work::Web).map_err(|e| e.0);
    }
    // A Skill does not depend on a device, and neither does a question to the person.
    if name == "load_skill" {
        return parse_load_skill(input).map(Work::Skill).map_err(|e| e.0);
    }
    if name == "ask_user" {
        return parse_ask_user(input).map(Work::Ask).map_err(|e| e.0);
    }
    if name == "update_todos" {
        return parse_update_todos(input).map(Work::Todo).map_err(|e| e.0);
    }
    let work = if is_exec_tool(name) {
        Work::Exec(parse_exec(name, input).map_err(|e| e.0)?)
    } else {
        Work::Read(ReadTool::parse(name, input).map_err(|e| e.0)?)
    };
    // Asking the person to do something needs no connection.
    // An attachment is the FAE's own file: no device is needed to read it.
    let needs_device = !matches!(
        work,
        Work::Exec(ExecTool::RequestUserAction(_))
            | Work::Read(
                ReadTool::ReadAttachment(_) | ReadTool::SearchAttachment(_) | ReadTool::ReadPdf(_)
            )
    );
    if needs_device && !has_device {
        return Err(NO_DEVICE_TEXT.to_owned());
    }
    Ok(work)
}

/// A web call counts against the turn's limits once it may run; without a web
/// environment it is refused as disabled.
fn admit_work(work: &Work, web: Option<&WebEnv>) -> Admission {
    match (work, web) {
        (Work::Web(call), Some(env)) => admit(call, env),
        (Work::Web(_), None) => Admission::Refuse(web_text::DISABLED),
        (Work::Read(_) | Work::Exec(_) | Work::Skill(_) | Work::Ask(_) | Work::Todo(_), _) => {
            Admission::Run
        }
    }
}

/// Decide what each pending call does. `budget` is `State::tool_budget`.
/// Bytes promised to earlier calls of the same answer count as used, so the
/// results together cannot pass the turn's total however they finish. The
/// budget is looked at before the web limits, so a call the budget refuses does
/// not use up a search.
fn plan(
    calls: &[Call],
    budget: (u64, u64, bool),
    has_device: bool,
    web: Option<&WebEnv>,
    scope: ToolScope,
) -> Vec<Plan> {
    let (context_tokens, mut used, near) = budget;
    let mut out = Vec::new();
    for (call_id, name, input) in calls {
        let call_id = call_id.clone();
        let refuse = |text: String| Plan::Refuse {
            call_id: call_id.clone(),
            text,
        };
        if !scope.offers(name) {
            out.push(refuse(NOT_OFFERED_TEXT.to_owned()));
            continue;
        }
        let work = match parse_work(name, input, has_device) {
            Ok(work) => work,
            Err(text) => {
                out.push(refuse(text));
                continue;
            }
        };
        let max_bytes = match allowance(context_tokens, used, near) {
            Allowance::Exhausted => {
                out.push(refuse(BUDGET_EXHAUSTED.to_owned()));
                continue;
            }
            Allowance::Bytes(max_bytes) => max_bytes,
        };
        let admission = admit_work(&work, web);
        if let Admission::Refuse(text) = admission {
            out.push(refuse(text.to_owned()));
            continue;
        }
        used = used.saturating_add(max_bytes);
        let run = Run {
            call_id,
            work,
            max_bytes,
        };
        out.push(match admission {
            Admission::Ask(_) => Plan::Ask(run),
            _ => Plan::Run(run),
        });
    }
    out
}

/// Run every call of the last answer that has no result yet. Returns the phase
/// the conversation is in afterwards.
pub(crate) async fn run_pending(
    shared: &Shared,
    gen: u64,
    port: &dyn TurnPort,
    cancel: &Arc<AtomicBool>,
) -> Phase {
    let (calls, budget, device) = {
        let g = shared.lock();
        let calls: Vec<Call> = g
            .state
            .tools_to_run()
            .iter()
            .map(|t| (t.call_id.clone(), t.name.clone(), t.input.clone()))
            .collect();
        (calls, g.state.tool_budget(), g.device.clone())
    };
    // Built only when the answer has a web call; a failure leaves the call
    // refused as disabled.
    let web = calls
        .iter()
        .any(|c| is_web_tool(&c.1))
        .then(|| port.web_env(cancel.clone()).ok())
        .flatten();
    let plans = plan(&calls, budget, device.is_some(), web.as_ref(), shared.scope);
    let env = tool_env(port, cancel, &plans);
    let mut set = JoinSet::new();
    for item in plans {
        match item {
            Plan::Refuse { call_id, text } => {
                finish(shared, gen, port, call_id, refused(port, &text));
            }
            // A command that sends bytes runs here, one at a time and in the
            // order of the calls; the turn waits for it (DESIGN.md 4.9.1).
            Plan::Run(Run {
                call_id,
                work: Work::Exec(ExecTool::RunCommand(call)),
                max_bytes,
            }) => {
                let outcome = run_command(&env, &call_id, call, max_bytes).await;
                finish(shared, gen, port, call_id, outcome);
            }
            Plan::Run(Run {
                call_id,
                work: Work::Skill(call),
                max_bytes,
            }) => {
                let outcome = load_skill(shared, port, call, max_bytes);
                finish(shared, gen, port, call_id, outcome);
            }
            Plan::Run(Run {
                call_id,
                work: Work::Todo(call),
                ..
            }) => {
                let outcome = update_todos(shared, gen, port, call);
                finish(shared, gen, port, call_id, outcome);
            }
            Plan::Run(Run {
                call_id,
                work: Work::Ask(call),
                ..
            }) => {
                let ctx = Ctx { shared, gen, port };
                let outcome = ask::ask_user(&ctx, &call_id, call).await;
                finish(shared, gen, port, call_id, outcome);
            }
            // A PDF read that may draw its pages waits for the person mid-turn,
            // so it runs here and not in a spawned task (ADR-0070 G3).
            Plan::Run(Run {
                call_id,
                work: Work::Read(ReadTool::ReadPdf(call)),
                max_bytes,
            }) => {
                let ctx = Ctx { shared, gen, port };
                let outcome = pdf::read_with_images(&ctx, &env, &call_id, call, max_bytes).await;
                finish(shared, gen, port, call_id, outcome);
            }
            Plan::Run(Run {
                call_id,
                work: Work::Exec(ExecTool::RequestUserAction(call)),
                ..
            }) => {
                let ctx = Ctx { shared, gen, port };
                let outcome = user_action(&ctx, &call_id, call).await;
                finish(shared, gen, port, call_id, outcome);
            }
            Plan::Run(Run {
                call_id,
                work: Work::Exec(tool),
                max_bytes,
            }) if is_console_call(&tool) => {
                let outcome = console_call(&env, &call_id, tool, max_bytes).await;
                finish(shared, gen, port, call_id, outcome);
            }
            Plan::Run(run) => start(&mut set, &env, web.as_ref(), run),
            Plan::Ask(run) => {
                let ctx = Ctx { shared, gen, port };
                ask_then_start(&ctx, &mut set, &env, web.as_ref(), run).await;
            }
        }
    }
    while let Some(joined) = set.join_next().await {
        if let Ok((call_id, outcome)) = joined {
            finish(shared, gen, port, call_id, outcome);
        }
    }
    close_open(shared, gen, port)
}

/// The environment of this answer's read tools, built only when one runs.
fn tool_env(
    port: &dyn TurnPort,
    cancel: &Arc<AtomicBool>,
    plans: &[Plan],
) -> Result<ToolEnv, Refusal> {
    let reads = plans.iter().any(|p| {
        matches!(
            p,
            Plan::Run(Run {
                work: Work::Read(_) | Work::Exec(_),
                ..
            })
        )
    });
    if reads {
        port.tool_env(cancel.clone())
    } else {
        Err(Refusal::Unavailable)
    }
}

type Task = JoinSet<(String, Outcome)>;

/// What a step of this answer needs from the turn.
struct Ctx<'a> {
    shared: &'a Shared,
    gen: u64,
    port: &'a dyn TurnPort,
}

/// Ask the person, wait for the answer, then run or refuse the call. The turn
/// waits here; a stop ends the task, which ends the wait (RL-05). The call is
/// looked at again first (an earlier answer of this turn may settle it) and
/// again after the answer.
async fn ask_then_start(
    ctx: &Ctx<'_>,
    set: &mut Task,
    env: &Result<ToolEnv, Refusal>,
    web: Option<&WebEnv>,
    run: Run,
) {
    let mut admission = admit_work(&run.work, web);
    if let (Admission::Ask(kind), Some(env_web)) = (&admission, web) {
        let answer = ask(ctx, env_web, &run.call_id, kind).await;
        if apply_answer(ctx.port, env_web, kind, answer).is_err() {
            // The answer cannot be written down: nothing goes out (RL-10).
            let failed = refused(ctx.port, web_text::AUDIT_FAILED);
            finish(ctx.shared, ctx.gen, ctx.port, run.call_id, failed);
            return;
        }
        admission = admit_work(&run.work, web);
    }
    match admission {
        Admission::Run => start(set, env, web, run),
        Admission::Refuse(text) => {
            finish(
                ctx.shared,
                ctx.gen,
                ctx.port,
                run.call_id,
                refused(ctx.port, text),
            );
        }
        // Still not settled after an answer: it counts as refused.
        Admission::Ask(_) => {
            let denied = refused(ctx.port, web_text::USER_DENIED);
            finish(ctx.shared, ctx.gen, ctx.port, run.call_id, denied);
        }
    }
}

/// Put the question on the card and wait for the answer.
async fn ask(ctx: &Ctx<'_>, web: &WebEnv, call_id: &str, kind: &AskKind) -> WebAnswer {
    let view = match kind {
        AskKind::FirstUse => WebAsk {
            kind: WebAskKind::FirstUse,
            subject: web.settings().provider_name.clone(),
            detail: None,
            questions: Vec::new(),
            images: Vec::new(),
        },
        AskKind::Domain { domain } => WebAsk {
            kind: WebAskKind::Domain,
            subject: domain.clone(),
            detail: None,
            questions: Vec::new(),
            images: Vec::new(),
        },
    };
    let waiting = ctx.shared.open_ask(call_id, view.kind);
    ctx.shared.turn_step(
        ctx.gen,
        TurnStep::WebAsking {
            call_id: call_id.to_owned(),
            ask: view,
        },
    );
    // A dropped question (the window went away, a stop) is a refusal.
    let answer = waiting.await.unwrap_or(WebAnswer::Deny);
    ctx.shared.turn_step(
        ctx.gen,
        TurnStep::WebAnswered {
            call_id: call_id.to_owned(),
        },
    );
    answer
}

/// What the answer changes for the rest of the turn, and what the app is asked
/// to remember. Refusing a service lasts for this turn only.
fn apply_answer(
    port: &dyn TurnPort,
    web: &WebEnv,
    kind: &AskKind,
    answer: WebAnswer,
) -> Result<(), AuditFailed> {
    let turn = web.turn();
    match (kind, answer) {
        (AskKind::FirstUse, answer) => {
            let granted = answer == WebAnswer::Allow;
            let id = web.settings().provider_id.clone();
            // The answer goes into the log before anything depends on it.
            let result = if granted { "granted" } else { "denied" };
            let scope = if web.settings().has_device {
                "device"
            } else {
                "conversation"
            };
            web.audit().record(
                WebEventKind::Consent,
                json!({ "provider": id, "scope": scope, "result": result }),
            )?;
            if granted {
                turn.set_consent(Consent::Granted);
                let _ = port.web_decision(WebDecision::ConsentGranted { provider_id: id });
            } else {
                turn.set_consent(Consent::Denied);
            }
        }
        (AskKind::Domain { domain }, WebAnswer::AllowOnce) => turn.allow_once(domain),
        (AskKind::Domain { domain }, WebAnswer::AllowDomain) => {
            // Allowed now whether or not the app could write it down.
            turn.allow_added(domain);
            let domain = domain.clone();
            let _ = port.web_decision(WebDecision::DomainAdded { domain });
        }
        (AskKind::Domain { domain }, _) => turn.deny(domain),
    }
    Ok(())
}

fn start(set: &mut Task, env: &Result<ToolEnv, Refusal>, web: Option<&WebEnv>, run: Run) {
    let Run {
        call_id,
        work,
        max_bytes,
    } = run;
    match (work, env, web) {
        (Work::Read(tool), Ok(env), _) => {
            let env = env.clone();
            set.spawn(async move {
                let output = tool.run(&env, max_bytes).await;
                (call_id, sealed(&*env.redactor, output))
            });
        }
        (Work::Exec(ExecTool::ReadActionOutput(call)), Ok(env), _) => {
            let env = env.clone();
            set.spawn(async move {
                let output = read_output(&env, call, max_bytes).await;
                (call_id, sealed(&*env.redactor, output))
            });
        }
        (Work::Web(call), _, Some(env)) => {
            let env = env.clone();
            set.spawn(async move {
                let output = web_run(&call, &env, max_bytes).await;
                (call_id, sealed(env.seal(), output))
            });
        }
        // The redactor could not be built: nothing is read (RL-08). A web call
        // is only planned with an environment, so it cannot get here.
        _ => {
            set.spawn(async move { (call_id, failed()) });
        }
    }
}

/// Hand a validated command to the app and wait for what came of it. This
/// crate holds no way to send bytes: the runner classifies, decides, asks the
/// person, writes the audit record and sends (RL-01, RL-02, RL-10).
async fn run_command(
    env: &Result<ToolEnv, Refusal>,
    call_id: &str,
    call: RunCommand,
    max_bytes: u64,
) -> Outcome {
    let Ok(env) = env else {
        return failed();
    };
    let Some(runner) = env.actions.clone() else {
        return Outcome {
            content: Redacted::fixed(EXEC_UNAVAILABLE),
            is_error: true,
            summary: EXEC_UNAVAILABLE.to_owned(),
        };
    };
    let request = RunRequest {
        call_id: call_id.to_owned(),
        device: env.device.clone(),
        call,
        cancel: env.cancel.clone(),
    };
    let output = match runner.run(request).await {
        RunReply::Ran(ran) => ran_output(&ran, &*env.redactor, max_bytes),
        RunReply::Rejected(why) => rejection_output(&why),
    };
    sealed(&*env.redactor, output)
}

/// Longest reply of the person passed on to the model, in characters.
const MAX_REPLY_CHARS: usize = 2000;

/// `request_user_action`: put the card on the call, wait for the person, and hand
/// their words back. The turn waits here; a stop ends the task, which ends the
/// wait (RL-05). Nothing is sent to a device, and the reply is the person's own
/// words, redacted like everything else that goes to the model (RL-08).
async fn user_action(ctx: &Ctx<'_>, call_id: &str, call: RequestUserAction) -> Outcome {
    // Opened before the card shows the question, so a reply cannot come too early.
    let waiting = ctx.shared.open_user_ask(call_id);
    let ask = WebAsk {
        kind: WebAskKind::UserAction,
        subject: call.instruction,
        detail: Some(call.expected_observation),
        questions: Vec::new(),
        images: Vec::new(),
    };
    ctx.shared.turn_step(
        ctx.gen,
        TurnStep::WebAsking {
            call_id: call_id.to_owned(),
            ask,
        },
    );
    // A dropped card (the window went away, a stop) counts as "can't do it".
    let reply = waiting.await.unwrap_or(UserReply {
        done: false,
        text: String::new(),
    });
    ctx.shared.turn_step(
        ctx.gen,
        TurnStep::WebAnswered {
            call_id: call_id.to_owned(),
        },
    );
    let status = if reply.done { "done" } else { "declined" };
    let said: String = reply.text.trim().chars().take(MAX_REPLY_CHARS).collect();
    let said = if said.is_empty() {
        "（没有补充）".to_owned()
    } else {
        said
    };
    let text = format!("状态：{status}\n用户回复：{said}");
    let content = Redacted::through(ctx.port.redactor(), &text)
        .unwrap_or_else(|_| Redacted::fixed(REDACTION_FAILED));
    Outcome {
        content,
        is_error: false,
        summary: if reply.done {
            "已完成".to_owned()
        } else {
            "无法完成".to_owned()
        },
    }
}

/// `send_keys`, `wait_for` or `login`, handed to the app like a command. The
/// answer is what the model reads; this crate cannot tell what was sent.
async fn console_call(
    env: &Result<ToolEnv, Refusal>,
    call_id: &str,
    tool: ExecTool,
    max_bytes: u64,
) -> Outcome {
    let Ok(env) = env else {
        return failed();
    };
    let Some(runner) = env.actions.clone() else {
        return Outcome {
            content: Redacted::fixed(EXEC_UNAVAILABLE),
            is_error: true,
            summary: EXEC_UNAVAILABLE.to_owned(),
        };
    };
    let call = match tool {
        ExecTool::SendKeys(k) => ConsoleCall::SendKeys(k),
        ExecTool::WaitFor(w) => ConsoleCall::WaitFor(w),
        ExecTool::Login(l) => ConsoleCall::Login(l),
        _ => return failed(),
    };
    let request = ConsoleRequest {
        call_id: call_id.to_owned(),
        device: env.device.clone(),
        call,
        cancel: env.cancel.clone(),
    };
    let reply = runner.console(request).await;
    sealed(
        &*env.redactor,
        console_output(&reply, &*env.redactor, max_bytes),
    )
}

/// A window of the saved output of an earlier action, read on a blocking
/// thread (it reads a file).
async fn read_output(env: &ToolEnv, call: ReadActionOutput, max_bytes: u64) -> ToolOutput {
    let Some(runner) = env.actions.clone() else {
        return ToolOutput::error(EXEC_UNAVAILABLE);
    };
    let (device, redactor) = (env.device.clone(), env.redactor.clone());
    let max = call.max_bytes.min(max_bytes);
    let read = tokio::task::spawn_blocking(move || {
        runner
            .read_output(&device, &call)
            .map(|window| action_output_window(&window, &*redactor, max))
    })
    .await;
    match read {
        Ok(Ok(output)) => output,
        Ok(Err(fail)) => output_fail_text(fail),
        Err(_) => ToolOutput::error(READ_FAILED),
    }
}

/// What goes back to the model and into the card.
struct Outcome {
    content: Redacted,
    is_error: bool,
    summary: String,
}

/// `load_skill`: read the file, write `skill.loaded`, then redact and return it.
/// Runs here, one call at a time, so the audit event of each file comes before
/// its content (RL-10).
fn load_skill(shared: &Shared, port: &dyn TurnPort, call: LoadSkill, max_bytes: u64) -> Outcome {
    let loaded = skill_load::load(port, &call.name, call.file.as_deref(), Via::Ai, max_bytes);
    let text = match loaded {
        Ok(text) => text,
        Err(fail) => return refused(port, fail.text()),
    };
    match Redacted::through(port.redactor(), &skill_load::block_of(&text)) {
        Ok(content) => {
            shared.note_skill_loaded(&text.name, text.version.clone());
            Outcome {
                content,
                is_error: false,
                summary: text.name,
            }
        }
        Err(_) => failed(),
    }
}

/// `update_todos`: write `todo.updated`, then replace the list and answer. A failed
/// audit leaves the list as it was and the model is told (RL-10).
fn update_todos(shared: &Shared, gen: u64, port: &dyn TurnPort, call: UpdateTodos) -> Outcome {
    let count = |s: TodoStatus| call.todos.iter().filter(|t| t.status == s).count();
    let counts = TodoCounts {
        total: call.todos.len(),
        pending: count(TodoStatus::Pending),
        in_progress: count(TodoStatus::InProgress),
        completed: count(TodoStatus::Completed),
    };
    if port.audit_todo_updated(&counts).is_err() {
        return refused(port, "任务清单没有更新：审计写入失败。");
    }
    shared.turn_step(gen, TurnStep::TodosUpdated { todos: call.todos });
    let summary = format!("{} 项，已完成 {}", counts.total, counts.completed);
    match Redacted::through(port.redactor(), "Task list updated.") {
        Ok(content) => Outcome {
            content,
            is_error: false,
            summary,
        },
        Err(_) => failed(),
    }
}

/// A fixed or short reason, passed through the turn's redactor anyway.
fn refused(port: &dyn TurnPort, text: &str) -> Outcome {
    let content = Redacted::through(port.redactor(), text)
        .unwrap_or_else(|_| Redacted::fixed(REDACTION_FAILED));
    Outcome {
        content,
        is_error: true,
        summary: text.to_owned(),
    }
}

/// A tool's output, passed through the tool's own redactor once more: only a
/// `Redacted` can enter the history, whatever the tool did (RL-03, RL-08).
fn sealed(redactor: &dyn Redactor, output: ToolOutput) -> Outcome {
    match Redacted::through(redactor, &output.text) {
        Ok(content) => Outcome {
            content,
            is_error: output.is_error,
            summary: output.summary,
        },
        Err(_) => failed(),
    }
}

fn failed() -> Outcome {
    Outcome {
        content: Redacted::fixed(REDACTION_FAILED),
        is_error: true,
        summary: REDACTION_FAILED.to_owned(),
    }
}

/// Record the result, then let `reduce` have it (the `tool` line comes first,
/// like every other record of the turn).
fn finish(shared: &Shared, gen: u64, port: &dyn TurnPort, call_id: String, o: Outcome) -> Phase {
    port.record_tool(&call_id, o.content.as_str(), o.is_error);
    shared.turn_step(
        gen,
        TurnStep::ToolDone {
            call_id,
            content: o.content,
            is_error: o.is_error,
            summary: o.summary,
        },
    )
}

/// A call whose task died has no result yet: it gets a fixed error, so the
/// answer is never left half answered (invariant 4).
fn close_open(shared: &Shared, gen: u64, port: &dyn TurnPort) -> Phase {
    let open: Vec<String> = {
        let g = shared.lock();
        let slots = g.state.tools_to_run();
        slots.iter().map(|t| t.call_id.clone()).collect()
    };
    let mut phase = shared.lock().state.phase();
    for call_id in open {
        let o = refused(port, READ_FAILED);
        phase = finish(shared, gen, port, call_id, o);
    }
    phase
}
