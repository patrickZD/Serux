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

use super::{private_endpoint, rig, Rig};
use crate::ai_commands::Env;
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
    let link = MemLink::new(ConsoleMode::Echo);
    let model = TermModel::new(DEVICE, CONSOLE);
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
        stop,
        typed: String::new(),
        costs: Vec::new(),
    }
}

/// The text on the unfinished last line of the console, as the model holds it.
fn last_line(r: &Rig) -> String {
    let models = r.env.sessions.models();
    let read = models.recent_lines(DEVICE, CONSOLE, 4);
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
        while last_line(r) != t.typed && rounds < 1000 {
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
    for _ in 0..3000 {
        if failures(&r.events.0.lock().unwrap()).len() >= n {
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
    assert_eq!(last_line(r), t.typed, "the screen shows what was typed");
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
        r.ai.conversation().retry().unwrap();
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
    r.ai.conversation().stop();
    r.rt.block_on(press(&r, &mut t, 5));
    assert_terminal_unharmed(&r, &t);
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
