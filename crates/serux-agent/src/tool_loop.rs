//! Running the tool calls of one answer (DESIGN.md 4.9.1, 4.9.12, AC-76).
//!
//! The calls of one answer are checked one by one, then the read-only ones run
//! side by side. Each result is recorded and handed to `reduce` as it arrives;
//! `reduce` sends them back in one message once the last one is in. Nothing
//! here writes to a device (RL-01), and what a tool read is data, never an
//! instruction (RL-04).

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::Value;
use serux_llm::{Redacted, Redactor};
use tokio::task::JoinSet;

use crate::budget::{allowance, Allowance, BUDGET_EXHAUSTED};
use crate::conversation::Shared;
use crate::ports::{Refusal, TurnPort};
use crate::state::{Phase, TurnStep};
use crate::tools::{ReadTool, ToolEnv, ToolOutput, READ_FAILED, REDACTION_FAILED};
use crate::web::admit::admit;
use crate::web::args::{self as web_args, is_web_tool, WebCall};
use crate::web::run::run as web_run;
use crate::web::text as web_text;
use crate::web::WebEnv;

/// Result for a call made in a conversation that has no device.
pub(crate) const NO_DEVICE_TEXT: &str = "当前对话没有关联设备，没有可读取的终端。";

/// One pending call: id, tool name, parsed arguments.
type Call = (String, String, Value);

/// What a call does once it is checked.
enum Work {
    Read(ReadTool),
    Web(WebCall),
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
}

/// Check the input of one call. A read tool needs a device, a web tool does not.
fn parse_work(name: &str, input: &Value, has_device: bool) -> Result<Work, String> {
    if is_web_tool(name) {
        return web_args::parse(name, input).map(Work::Web).map_err(|e| e.0);
    }
    let tool = ReadTool::parse(name, input).map_err(|e| e.0)?;
    if !has_device {
        return Err(NO_DEVICE_TEXT.to_owned());
    }
    Ok(Work::Read(tool))
}

/// A web call counts against the turn's limits once it may run; without a web
/// environment it is refused as disabled.
fn admit_work(work: &Work, web: Option<&WebEnv>) -> Result<(), String> {
    match (work, web) {
        (Work::Web(call), Some(env)) => admit(call, env).map_err(str::to_owned),
        (Work::Web(_), None) => Err(web_text::DISABLED.to_owned()),
        (Work::Read(_), _) => Ok(()),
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
) -> Vec<Plan> {
    let (context_tokens, mut used, near) = budget;
    let mut out = Vec::new();
    for (call_id, name, input) in calls {
        let call_id = call_id.clone();
        let refuse = |text: String| Plan::Refuse {
            call_id: call_id.clone(),
            text,
        };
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
        if let Err(text) = admit_work(&work, web) {
            out.push(refuse(text));
            continue;
        }
        used = used.saturating_add(max_bytes);
        out.push(Plan::Run(Run {
            call_id,
            work,
            max_bytes,
        }));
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
    let plans = plan(&calls, budget, device.is_some(), web.as_ref());
    let env = tool_env(port, cancel, &plans);
    let mut set = JoinSet::new();
    for item in plans {
        match item {
            Plan::Refuse { call_id, text } => {
                finish(shared, gen, port, call_id, refused(port, &text));
            }
            Plan::Run(run) => start(&mut set, &env, web.as_ref(), run),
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
                work: Work::Read(_),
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

/// What goes back to the model and into the card.
struct Outcome {
    content: Redacted,
    is_error: bool,
    summary: String,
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
