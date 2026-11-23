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
use serux_llm::{RedactError, Redacted};
use tokio::task::JoinSet;

use crate::budget::{allowance, Allowance, BUDGET_EXHAUSTED};
use crate::conversation::Shared;
use crate::ports::{Refusal, TurnPort};
use crate::state::{Phase, TurnStep};
use crate::tools::{ReadTool, ToolEnv, ToolOutput, READ_FAILED, REDACTION_FAILED};

/// Result for a call made in a conversation that has no device.
pub(crate) const NO_DEVICE_TEXT: &str = "当前对话没有关联设备，没有可读取的终端。";

/// One pending call: id, tool name, parsed arguments.
type Call = (String, String, Value);

/// A call that is going to run, with the bytes its result may take.
struct Run {
    call_id: String,
    tool: ReadTool,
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

/// Decide what each pending call does. `budget` is `State::tool_budget`.
/// Bytes promised to earlier calls of the same answer count as used, so the
/// results together cannot pass the turn's total however they finish.
fn plan(calls: &[Call], budget: (u64, u64, bool), has_device: bool) -> Vec<Plan> {
    let (context_tokens, mut used, near) = budget;
    let mut out = Vec::new();
    for (call_id, name, input) in calls {
        let call_id = call_id.clone();
        let tool = match ReadTool::parse(name, input) {
            Ok(tool) => tool,
            Err(e) => {
                out.push(Plan::Refuse { call_id, text: e.0 });
                continue;
            }
        };
        if !has_device {
            let text = NO_DEVICE_TEXT.to_owned();
            out.push(Plan::Refuse { call_id, text });
            continue;
        }
        match allowance(context_tokens, used, near) {
            Allowance::Exhausted => out.push(Plan::Refuse {
                call_id,
                text: BUDGET_EXHAUSTED.to_owned(),
            }),
            Allowance::Bytes(max_bytes) => {
                used = used.saturating_add(max_bytes);
                out.push(Plan::Run(Run {
                    call_id,
                    tool,
                    max_bytes,
                }));
            }
        }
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
    let plans = plan(&calls, budget, device.is_some());
    let env = tool_env(port, cancel, &plans);
    let mut set = JoinSet::new();
    for item in plans {
        match item {
            Plan::Refuse { call_id, text } => {
                finish(shared, gen, port, call_id, refused(port, &text));
            }
            Plan::Run(run) => start(&mut set, &env, run),
        }
    }
    while let Some(joined) = set.join_next().await {
        if let Ok((call_id, output)) = joined {
            finish(shared, gen, port, call_id, sealed(&env, output));
        }
    }
    close_open(shared, gen, port)
}

/// The environment of this answer's tools, built only when some call runs.
fn tool_env(
    port: &dyn TurnPort,
    cancel: &Arc<AtomicBool>,
    plans: &[Plan],
) -> Result<ToolEnv, Refusal> {
    if plans.iter().any(|p| matches!(p, Plan::Run(_))) {
        port.tool_env(cancel.clone())
    } else {
        Err(Refusal::Unavailable)
    }
}

fn start(set: &mut JoinSet<(String, ToolOutput)>, env: &Result<ToolEnv, Refusal>, run: Run) {
    let Run {
        call_id,
        tool,
        max_bytes,
    } = run;
    match env {
        Ok(env) => {
            let env = env.clone();
            set.spawn(async move {
                let output = tool.run(&env, max_bytes).await;
                (call_id, output)
            });
        }
        // The redactor could not be built: nothing is read (RL-08).
        Err(refusal) => {
            let text = match refusal {
                Refusal::Unavailable => READ_FAILED,
                _ => REDACTION_FAILED,
            };
            set.spawn(async move { (call_id, ToolOutput::error(text)) });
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
fn sealed(env: &Result<ToolEnv, Refusal>, output: ToolOutput) -> Outcome {
    let again = match env {
        Ok(env) => Redacted::through(&*env.redactor, &output.text),
        Err(_) => Err(RedactError("no redactor".into())),
    };
    match again {
        Ok(content) => Outcome {
            content,
            is_error: output.is_error,
            summary: output.summary,
        },
        Err(_) => Outcome {
            content: Redacted::fixed(REDACTION_FAILED),
            is_error: true,
            summary: REDACTION_FAILED.to_owned(),
        },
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
