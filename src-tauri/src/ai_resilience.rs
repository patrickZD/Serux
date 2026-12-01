//! T67, AC-09, RL-06: while the model endpoint is down, rejects the key, times
//! out or keeps answering 429, the manual terminal goes on. The echo console
//! (`MemLink`) stands for the serial or SSH device; the keys take the same way
//! a typed key takes: a write to the link, the echo back, the terminal model.
//!
//! Latency is counted in scheduler rounds, not only in time. The model task, the
//! echo and the AI turn all run on one single-threaded runtime, so a keystroke
//! that waits behind the AI side shows up as more rounds, and the count does not
//! depend on how busy the machine is. Rounds cannot see a call that blocks the
//! thread without yielding, so every keystroke is also timed on the wall clock
//! against `INPUT_LATENCY_MS`. A round trip here takes microseconds, so the
//! limit leaves a very wide margin; if a loaded machine ever trips it, raise
//! the number of retries in `press`, not the limit.
//!
//! This module is a child of `ai_commands::tests` so it reuses the rig.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serux_agent::events::ErrorKind;
use serux_agent::{AiEvent, EventBody};
use serux_llm::{LlmError, Reply};
use serux_transport::mem_link::ConsoleMode;
use serux_transport::{ByteLink, MemLink};
use serux_types::secret::WriteBytes;

use serux_console::testkit::FakeConsole;
use serux_llm::ScriptedAdapter;

use super::ai_exec_e2e::{attach, run_call};
use super::{answer, private_endpoint, rig, Collect, Rig, Scripted};
use crate::ai_commands::Env;
use crate::exec_e2e::STREAM;
use crate::inline_chat::InlineChat;
use crate::term_model::{run, TermModel};

const DEVICE: &str = "thor-a";
const CONSOLE: &str = "com:com5";
/// v0.1 spec, AC-56. The v0.2 spec uses the same placeholder without a value.
pub(super) const INPUT_LATENCY_MS: u64 = 50;
/// A key must reach the model within this many scheduler rounds. One write, one
/// wake-up of the model task: the measured value is 1.
const ROUND_BUDGET: u32 = 3;

/// What one keystroke cost.
#[derive(Debug, Clone, Copy)]
pub(super) struct Cost {
    pub(super) rounds: u32,
    pub(super) wall: Duration,
}

/// The console under test: the link, the stop flag of the model task, and the
/// keys typed so far.
pub(super) struct Terminal {
    pub(super) link: Arc<MemLink>,
    /// The connection id of the console.
    id: &'static str,
    stop: Arc<AtomicBool>,
    typed: String,
    pub(super) costs: Vec<Cost>,
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub(super) fn connect(r: &Rig) -> Terminal {
    connect_on(r, CONSOLE)
}

/// As `connect`, as the connection `id` of the device.
pub(super) fn connect_on(r: &Rig, id: &'static str) -> Terminal {
    let link = MemLink::new(ConsoleMode::Echo);
    let model = TermModel::new(DEVICE, id);
    r.env.sessions.models().insert(Arc::clone(&model));
    let as_link: Arc<dyn ByteLink> = link.clone();
    let stop = Arc::new(AtomicBool::new(false));
    r.rt.spawn(run(as_link, model, Arc::clone(&stop)));
    // Let the model task subscribe to the link before the first key goes out.
    r.rt.block_on(async {
        for _ in 0..3 {
            tokio::task::yield_now().await;
        }
    });
    Terminal {
        link,
        id,
        stop,
        typed: String::new(),
        costs: Vec::new(),
    }
}

/// The text on the unfinished last line of the console `id`, as the model
/// holds it.
fn last_line(r: &Rig, id: &str) -> String {
    let models = r.env.sessions.models();
    let read = models.recent_lines(DEVICE, id, 4);
    let lines = read.map(|l| l.lines).unwrap_or_default();
    lines.last().map(|l| l.text.clone()).unwrap_or_default()
}

/// Type `n` more keys, one at a time, and wait for each echo to reach the model.
pub(super) async fn press(r: &Rig, t: &mut Terminal, n: usize) {
    for _ in 0..n {
        let key = char::from(b'a' + (t.typed.len() % 26) as u8);
        t.typed.push(key);
        let began = Instant::now();
        let bytes = WriteBytes::Plain(key.to_string().into_bytes());
        t.link.write(bytes).expect("the console accepts the key");
        let mut rounds = 0;
        while last_line(r, t.id) != t.typed && rounds < 1000 {
            tokio::task::yield_now().await;
            rounds += 1;
        }
        let wall = began.elapsed();
        t.costs.push(Cost { rounds, wall });
    }
}

fn failures(events: &[AiEvent]) -> Vec<ErrorKind> {
    let mut out = Vec::new();
    for e in events {
        if let EventBody::TurnFailed { error, .. } = &e.body {
            out.push(error.kind);
        }
    }
    out
}

/// Wait until `n` turns have failed, typing keys while the turn is in flight.
async fn type_until_failed(r: &Rig, t: &mut Terminal, n: usize) {
    type_until_failed_in(r, t, &r.events, n).await;
}

/// As `type_until_failed`, for the conversation whose events `events` collects.
async fn type_until_failed_in(r: &Rig, t: &mut Terminal, events: &Collect, n: usize) {
    for _ in 0..3000 {
        if failures(&events.0.lock().unwrap()).len() >= n {
            return;
        }
        press(r, t, 1).await;
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("turn {n} did not fail");
}

/// The manual terminal after the AI side went wrong: every key reached the
/// device, nothing else did, the screen shows exactly the keys, and no key
/// waited behind the AI side.
pub(super) fn assert_terminal_unharmed(r: &Rig, t: &Terminal) {
    assert!(t.typed.len() <= 60, "the line must not wrap");
    assert_eq!(
        t.link.written(),
        t.typed.as_bytes(),
        "the device got the keys and nothing else"
    );
    assert_eq!(
        last_line(r, t.id),
        t.typed,
        "the screen shows what was typed"
    );
    for (i, c) in t.costs.iter().enumerate() {
        assert!(c.rounds <= ROUND_BUDGET, "key {i} took {} rounds", c.rounds);
        let ms = c.wall.as_millis() as u64;
        assert!(ms <= INPUT_LATENCY_MS, "key {i} took {ms} ms");
    }
}

fn rate_limited() -> LlmError {
    LlmError::RateLimited {
        retry_after_s: Some(30),
    }
}

#[test]
fn ai_resilience_keys_keep_their_latency_through_down_401_timeout_and_429() {
    let script = [
        LlmError::Network,
        LlmError::Auth,
        LlmError::Timeout,
        rate_limited(),
    ];
    let replies = script.into_iter().map(Reply::StartError).collect();
    let r = rig(replies);
    private_endpoint(&r);
    let mut t = connect(&r);
    r.rt.block_on(press(&r, &mut t, 3));

    for (i, _) in script_kinds().iter().enumerate() {
        r.send("why is the board silent?").unwrap();
        r.rt.block_on(type_until_failed(&r, &mut t, i + 1));
        r.rt.block_on(press(&r, &mut t, 3));
    }

    let kinds = failures(&r.events.0.lock().unwrap());
    assert_eq!(kinds, script_kinds(), "each AI error really happened");
    assert_eq!(r.adapter.requests().len(), 4);
    assert_terminal_unharmed(&r, &t);
}

fn script_kinds() -> Vec<ErrorKind> {
    vec![
        ErrorKind::Network,
        ErrorKind::Unauthorized,
        ErrorKind::Timeout,
        ErrorKind::RateLimited,
    ]
}

#[test]
fn ai_resilience_a_429_that_never_stops_leaves_the_terminal_alone() {
    let r = rig(vec![Reply::StartError(rate_limited())]);
    private_endpoint(&r);
    let mut t = connect(&r);

    r.send("first").unwrap();
    r.rt.block_on(type_until_failed(&r, &mut t, 1));
    for round in 2..=6 {
        // The retry button, pressed again and again against a server that
        // answers 429 every time.
        r.conv().retry().unwrap();
        r.rt.block_on(type_until_failed(&r, &mut t, round));
        r.rt.block_on(press(&r, &mut t, 2));
    }

    let kinds = failures(&r.events.0.lock().unwrap());
    assert_eq!(kinds, vec![ErrorKind::RateLimited; 6]);
    assert_terminal_unharmed(&r, &t);
}

#[test]
fn ai_resilience_an_endpoint_that_never_answers_does_not_hold_the_keys() {
    let r = rig(vec![Reply::Hang(Vec::new())]);
    private_endpoint(&r);
    let mut t = connect(&r);

    r.send("anyone there?").unwrap();
    r.rt.block_on(async {
        // The request is out and the stream stays silent while the person types.
        for _ in 0..200 {
            if !r.adapter.requests().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        press(&r, &mut t, 20).await;
    });
    assert_eq!(r.adapter.requests().len(), 1, "the request is waiting");
    assert!(failures(&r.events.0.lock().unwrap()).is_empty());
    assert_terminal_unharmed(&r, &t);

    // Stopping does not wait for the model either (RL-05), and the keys go on.
    r.conv().stop();
    r.rt.block_on(press(&r, &mut t, 5));
    assert_terminal_unharmed(&r, &t);
}

/// The second console of the device, typed on while the AI works on the first.
const OTHER: &str = "com:com6";

/// The holder of the write lease of the first console.
fn holder(r: &Rig) -> Option<&'static str> {
    r.env.terminals.lease_view(CONSOLE).map(|l| l.holder)
}

/// T150, AC-09 (v0.3): the side panel's turn has a command running on one
/// console (it never ends by itself), and the endpoint fails in the four ways
/// for the inline chat, the other conversation. Keys typed on another console
/// keep their latency the whole time, and the command is still running after.
#[test]
fn ai_resilience_keys_on_another_connection_keep_their_latency_while_an_ai_command_runs() {
    let console = FakeConsole::new().with_hang(STREAM, false);
    let r = rig(vec![run_call("c1", STREAM, None), answer()]);
    private_endpoint(&r);
    attach(&r, &console);
    r.bind(CONSOLE);
    let mut t = connect_on(&r, OTHER);
    r.send("follow the log").unwrap();
    r.rt.block_on(async {
        while !String::from_utf8_lossy(&console.written()).contains(STREAM) {
            press(&r, &mut t, 1).await;
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    });
    assert_eq!(
        holder(&r),
        Some("ai_action"),
        "the AI holds the first console"
    );
    // Until the command is out, the AI side writes its audit records, each one
    // stored before the next step (RL-10). On this test's one thread a key then
    // waits for the disk, which the app's runtime, with more than one thread,
    // does not make it do; so these keys count in rounds only.
    let before: Vec<Cost> = std::mem::take(&mut t.costs);
    assert!(
        before.iter().all(|c| c.rounds <= ROUND_BUDGET),
        "{before:?}"
    );

    let failing = [
        LlmError::Network,
        LlmError::Auth,
        LlmError::Timeout,
        rate_limited(),
        rate_limited(),
        rate_limited(),
    ];
    let other = scripted_inline(&r, failing.into_iter().map(Reply::StartError).collect());
    for n in 1..=4 {
        other
            .chat
            .conversation()
            .send("why?".into(), vec![], Some(DEVICE.into()), false)
            .unwrap();
        r.rt.block_on(type_until_failed_in(&r, &mut t, &other.events, n));
        r.rt.block_on(press(&r, &mut t, 2));
    }
    for n in 5..=6 {
        // 429 again and again: the retry button against a server that keeps saying no.
        other.chat.conversation().retry().unwrap();
        r.rt.block_on(type_until_failed_in(&r, &mut t, &other.events, n));
        r.rt.block_on(press(&r, &mut t, 2));
    }

    let mut kinds = script_kinds();
    kinds.extend([ErrorKind::RateLimited; 2]);
    assert_eq!(failures(&other.events.0.lock().unwrap()), kinds);
    assert_eq!(holder(&r), Some("ai_action"), "the command still runs");
    assert!(failures(&r.events.0.lock().unwrap()).is_empty());
    assert_terminal_unharmed(&r, &t);
    assert!(!t.link.written().is_empty() && !console.written().is_empty());
}

/// The inline chat, the conversation that is not the side panel's, with a model
/// of its own.
struct Other {
    chat: InlineChat,
    events: Collect,
}

fn scripted_inline(r: &Rig, replies: Vec<Reply>) -> Other {
    let base: Arc<dyn Env> = r.env.clone();
    let adapter = ScriptedAdapter::sequence(replies);
    let chat = InlineChat::scripted(
        base,
        r.rt.handle().clone(),
        Arc::new(Scripted(adapter, Default::default())),
    );
    let events = Collect::default();
    chat.conversation().attach(Box::new(events.clone()));
    Other { chat, events }
}

#[test]
fn ai_resilience_the_manual_path_has_no_dependency_on_the_ai_side_to_write() {
    // No conversation is open and no endpoint is configured at all.
    let r = rig(Vec::new());
    std::fs::remove_file(r.env.home().join("endpoints.toml")).unwrap();
    let mut t = connect(&r);

    r.rt.block_on(press(&r, &mut t, 10));

    assert_terminal_unharmed(&r, &t);
}
