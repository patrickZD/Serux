//! T107, AC-37, AC-148, AC-149, AC-153, RL-05, RL-06, RL-20, ADR-0049: a
//! conversation with a real local terminal (a PTY) and a device connection
//! (`MemLink`) open at the same time. Only the model is scripted.
//!
//! This module is a child of `ai_commands::tests` so it reuses the rig.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serux_llm::{ContentBlock, Reply, StopReason, StreamEvent};
use serux_transport::ByteLink;
use serux_types::secret::WriteBytes;

use super::ai_resilience::{assert_terminal_unharmed, connect, press};
use super::{
    answer, completed_turns, private_endpoint, quote, rig, save_on_another_device,
    user_text_of_request, Rig, SAVED_CANARY,
};
use crate::local_shell::{test_item, LocalShells};
use crate::local_shell_isolation_tests::wait_for_output;
use crate::terminal::Sessions;

const LOCAL_CANARY: &str = "LOCAL-E2E-canary-81c4d2";
const CONSOLE: &str = "com:com5";

#[cfg(windows)]
const ENTER: &str = "\r";
#[cfg(not(windows))]
const ENTER: &str = "\n";

/// A command that prints without end until the terminal is closed.
#[cfg(windows)]
const FLOOD: &str = "dir /s C:\\";
#[cfg(not(windows))]
const FLOOD: &str = "yes";

/// A local terminal that has printed `LOCAL_CANARY`.
fn shell_with_canary() -> (LocalShells, Sessions, crate::local_shell::Opened, String) {
    let shells = LocalShells::default();
    let terminals = Sessions::default();
    let opened = shells
        .open(&terminals, &[test_item()], "test", (80, 24), None)
        .expect("open the local shell");
    terminals
        .write_input(
            &opened.id,
            format!("echo {LOCAL_CANARY}{ENTER}").into_bytes(),
        )
        .expect("type into the local shell");
    let seen = wait_for_output(opened.link.as_ref(), LOCAL_CANARY);
    (shells, terminals, opened, seen)
}

fn read_calls(local_id: &str) -> Reply {
    let calls = [
        ("t1", "list_connections", "{}".to_owned()),
        (
            "t2",
            "read_terminal",
            format!(r#"{{"connection":"{CONSOLE}","view":"lines","last_n":50}}"#),
        ),
        (
            "t3",
            "search_terminal",
            format!(r#"{{"connection":"{CONSOLE}","pattern":"LOCAL"}}"#),
        ),
        (
            "t4",
            "read_terminal",
            format!(r#"{{"connection":"{local_id}","view":"lines","last_n":50}}"#),
        ),
    ];
    let mut events = Vec::new();
    for (id, name, json) in calls {
        events.push(Ok(StreamEvent::ToolCallStart {
            id: id.into(),
            name: name.into(),
        }));
        events.push(Ok(StreamEvent::ToolCallInputDelta {
            id: id.into(),
            json_fragment: json,
        }));
    }
    events.push(Ok(StreamEvent::Stop {
        reason: StopReason::ToolUse,
        usage: None,
        refusal: None,
    }));
    Reply::Events(events)
}

/// (call id, text, is_error) of the tool results the model got back.
fn tool_results(r: &Rig) -> Vec<(String, String, bool)> {
    let second = &r.adapter.requests()[1];
    let message = &second.history[second.history.len() - 1];
    message
        .blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::ToolResult {
                id,
                content,
                is_error,
            } => Some((id.clone(), content.as_str().to_owned(), *is_error)),
            _ => None,
        })
        .collect()
}

/// AC-148, RL-20: the three read tools see the device and nothing of the local
/// terminal, and a read that names the local terminal's id is an error.
#[test]
fn local_shell_e2e_the_read_tools_never_return_the_local_terminal() {
    let (shells, _terminals, opened, seen) = shell_with_canary();
    assert!(seen.contains(LOCAL_CANARY), "control: the shell printed it");

    let r = rig(vec![read_calls(&opened.id), answer()]);
    private_endpoint(&r);
    let device = connect(&r);
    device.link.push_rx(b"device line one\r\n");
    r.rt.block_on(async { tokio::time::sleep(Duration::from_millis(80)).await });
    // The device's tab: its tools read the device and never the local shell.
    r.bind(CONSOLE);

    r.send("what is on the boards?").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let results = tool_results(&r);
    let ids: Vec<&str> = results.iter().map(|x| x.0.as_str()).collect();
    assert_eq!(ids, ["t1", "t2", "t3", "t4"]);
    assert!(
        results[0].1.contains(CONSOLE),
        "control: the device is listed"
    );
    for (id, text, _) in &results {
        assert!(!text.contains(LOCAL_CANARY), "{id}: {text}");
        assert!(!text.contains("pty:"), "{id}: {text}");
        assert!(!text.contains("Local test"), "{id}: {text}");
    }
    assert!(results[3].2, "a read of the local id is an error");
    shells.close_all();
}

/// ADR-0062 B1, RL-20, RL-26: a local terminal tab uses the general
/// conversation, which has no device. Every read is `no_device` and none
/// returns the local terminal's text, whatever device the general
/// conversation is handed.
#[test]
fn the_general_conversation_cannot_read_a_local_shell() {
    let (shells, _terminals, opened, seen) = shell_with_canary();
    assert!(seen.contains(LOCAL_CANARY), "control: the shell printed it");
    let r = rig(vec![read_calls(&opened.id), answer()]);
    private_endpoint(&r);
    let device = connect(&r);
    device.link.push_rx(b"device line one\r\n");
    r.rt.block_on(async { tokio::time::sleep(Duration::from_millis(80)).await });

    r.ai.conversation()
        .send(
            "what is on this computer?".into(),
            vec![],
            Some("thor-a".into()),
            false,
        )
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let results = tool_results(&r);
    assert_eq!(results.len(), 4, "{results:?}");
    for (id, text, is_error) in &results {
        assert!(*is_error, "{id}: {text}");
        assert!(text.starts_with("错误：no_device。"), "{id}: {text}");
        assert!(!text.contains(LOCAL_CANARY), "{id}: {text}");
    }
    shells.close_all();
}

/// AC-149, AC-37: a selection the user sends is the only way local text reaches
/// the model. What leaves is the redacted text, and it is the only copy on disk.
#[test]
fn local_shell_e2e_a_sent_selection_reaches_the_request_redacted() {
    let shells = LocalShells::default();
    let terminals = Sessions::default();
    let opened = shells
        .open(&terminals, &[test_item()], "test", (80, 24), None)
        .expect("open the local shell");
    terminals
        .write_input(
            &opened.id,
            format!("echo {SAVED_CANARY}{ENTER}").into_bytes(),
        )
        .expect("type into the local shell");
    let selection = wait_for_output(opened.link.as_ref(), SAVED_CANARY);

    let r = rig(vec![answer()]);
    save_on_another_device(&r);
    r.ai.conversation()
        .send("what is this?".into(), vec![quote(&selection)], None, false)
        .unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let sent = user_text_of_request(&r, 0);
    assert!(sent.contains("source=\"human-pty\""), "{sent}");
    assert!(sent.contains("echo"), "the selected text is there: {sent}");
    assert!(!sent.contains(SAVED_CANARY), "{sent}");
    for entry in std::fs::read_dir(r.conversation_dir().unwrap())
        .unwrap()
        .flatten()
        // `checkpoints/` holds counters only (T146); the files are text.
        .filter(|e| e.path().is_file())
    {
        let text = String::from_utf8_lossy(&std::fs::read(entry.path()).unwrap()).into_owned();
        assert!(!text.contains(SAVED_CANARY), "{}", entry.path().display());
    }
    shells.close_all();
}

/// AC-153, RL-05, RL-06: a local terminal that prints without end does not slow
/// the keys of a device connection.
#[test]
fn local_shell_e2e_a_flooding_local_terminal_does_not_slow_the_device_keys() {
    let shells = LocalShells::default();
    let terminals = Sessions::default();
    let opened = shells
        .open(&terminals, &[test_item()], "test", (80, 24), None)
        .expect("open the local shell");
    let drained = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let reader = {
        let (link, drained, stop) = (opened.link.clone(), drained.clone(), stop.clone());
        let mut rx = link.subscribe();
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match rx.try_recv() {
                    Ok(chunk) => {
                        drained.fetch_add(chunk.bytes.len(), Ordering::Relaxed);
                        if chunk.bytes.windows(4).any(|w| w == b"\x1b[6n") {
                            let _ = link.write(WriteBytes::Plain(b"\x1b[1;1R".to_vec()));
                        }
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(1)),
                }
            }
        })
    };
    terminals
        .write_input(&opened.id, format!("{FLOOD}{ENTER}").into_bytes())
        .expect("start the flood");

    let r = rig(vec![answer()]);
    let mut device = connect(&r);
    r.rt.block_on(async {
        // Keys are typed only once the flood is running. How long the shell takes
        // to start depends on the machine, so wait for the bytes, not for time.
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while drained.load(Ordering::Relaxed) <= 64 * 1024 && std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        for _ in 0..40 {
            press(&r, &mut device, 1).await;
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });

    assert!(
        drained.load(Ordering::Relaxed) > 64 * 1024,
        "control: the flood really ran ({} bytes)",
        drained.load(Ordering::Relaxed)
    );
    assert_terminal_unharmed(&r, &device);
    stop.store(true, Ordering::Relaxed);
    shells.close_all();
    reader.join().expect("reader thread");
}

/// AC-153: while an AI turn is in flight, the local terminal still answers.
#[test]
fn local_shell_e2e_the_local_terminal_answers_while_a_turn_runs() {
    let (shells, terminals, opened, _) = shell_with_canary();
    let r = rig(vec![answer()]);

    r.send("is the board up?").unwrap();
    terminals
        .write_input(
            &opened.id,
            format!("echo STILL-HERE-3b7{ENTER}").into_bytes(),
        )
        .expect("type while the turn runs");
    wait_for_output(opened.link.as_ref(), "STILL-HERE-3b7");

    assert!(r.until(|e| completed_turns(e) == 1));
    shells.close_all();
}
