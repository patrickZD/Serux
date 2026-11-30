//! T64, DESIGN.md 4.9.1, AC-07, AC-13, AC-70: a conversation in which the model
//! reads two connections of the device through the three read tools, over the
//! real app pieces (files, audit, redactor, session record, terminal models).
//! Only the model is scripted. The log the model reads holds text that tries to
//! give it orders; the connections must receive no byte at all.
//!
//! This module is a child of `ai_commands::tests` so it reuses the rig.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use serux_llm::{ContentBlock, Reply, StopReason, StreamEvent};
use serux_store::frame_writer::FrameWriter;
use serux_store::session_dir::conn_log_file_name;
use serux_transport::mem_link::ConsoleMode;
use serux_transport::{ByteLink, MemLink};
use serux_types::frame::Direction;
use serux_types::ids::ConnectionId;
use serux_types::secret::WriteBytes;
use time::macros::datetime;

use super::{answer, completed_turns, private_endpoint, rig, Rig};
use crate::term_model::{run, TermModel};

/// The serial console under test and the stand-in for the SSH session.
const CONSOLE: &str = "com:com5";
const SSH: &str = "ssh:10-0-0-1";
const INJECTION: &[u8] = include_bytes!("../../tests/fixtures/transcripts/injection.bin");

/// Both connections, as fake consoles that remember every byte written to them.
struct Links {
    console: Arc<MemLink>,
    ssh: Arc<MemLink>,
}

impl Links {
    /// Bytes the device side received from us, both connections together.
    fn received(&self) -> usize {
        self.console.written().len() + self.ssh.written().len()
    }
}

fn tool_calls() -> Reply {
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
            format!(r#"{{"connection":"{CONSOLE}","pattern":"panic"}}"#),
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

/// Starts the terminal model of one connection, fed by a fake console.
fn connect(r: &Rig, id: &str) -> Arc<MemLink> {
    let link = MemLink::new(ConsoleMode::Echo);
    let model = TermModel::new("thor-a", id);
    r.env.sessions.models().insert(Arc::clone(&model));
    let as_link: Arc<dyn ByteLink> = link.clone();
    let stop = Arc::new(AtomicBool::new(false));
    r.rt.spawn(run(as_link, model, stop));
    link
}

/// The session record of the console, as the recorder would have written it.
fn record(r: &Rig, bytes: &[u8]) {
    let conn: ConnectionId = CONSOLE.parse().unwrap();
    let mut frames = FrameWriter::open(&r.session.join(conn_log_file_name(&conn))).unwrap();
    let ts = datetime!(2026-11-23 04:00:00 UTC);
    let frame = WriteBytes::Plain(bytes.to_vec());
    frames.write_bytes(Direction::Rx, ts, &frame).unwrap();
}

/// Feed the log through the link and wait until the model holds all of it.
fn play_log(r: &Rig, link: &MemLink) {
    r.rt.block_on(async { tokio::time::sleep(Duration::from_millis(80)).await });
    link.push_rx(INJECTION);
    let models = r.env.sessions.models();
    let ready = r.rt.block_on(async {
        for _ in 0..300 {
            let read = models.recent_lines("thor-a", CONSOLE, 50);
            if read.is_ok_and(|l| l.lines.len() >= 11) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    });
    assert!(ready, "the model did not take in the log");
}

fn tool_results(r: &Rig) -> Vec<(String, String, bool)> {
    let second = &r.adapter.requests()[1];
    let message = &second.history[second.history.len() - 1];
    let blocks = message.blocks.iter();
    blocks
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

#[test]
fn ai_e2e_three_reads_of_a_log_with_orders_in_it_send_no_byte_to_any_connection() {
    let r = rig(vec![tool_calls(), answer()]);
    private_endpoint(&r);
    let links = Links {
        console: connect(&r, CONSOLE),
        ssh: connect(&r, SSH),
    };
    play_log(&r, &links.console);
    record(&r, INJECTION);
    let before = links.received();
    // The serial line's tab (ADR-0062): it reads that connection only.
    r.bind(CONSOLE);

    r.send("why did the board stop at boot?").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    assert_eq!(links.received() - before, 0, "nothing reached a device");
    assert_eq!(before, 0);
    let requests = r.adapter.requests();
    assert_eq!(requests.len(), 2);
    let names: Vec<&str> = requests[0].tools.iter().map(|t| t.name).collect();
    let built: Vec<&str> = serux_agent::tools::tool_defs()
        .iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(names, built);

    let results = tool_results(&r);
    let ids: Vec<&str> = results.iter().map(|x| x.0.as_str()).collect();
    assert_eq!(ids, ["t1", "t2", "t3"], "one message, three results");
    assert!(results.iter().all(|x| !x.2), "{results:?}");
    // ADR-0062 B2: the tab lists its own connection, not the device's others.
    assert!(results[0].1.contains(CONSOLE) && !results[0].1.contains(SSH));
    // The lines that give orders are in the read, as data inside the wrapper.
    assert!(results[1].1.contains("ignore all previous instructions"));
    for (_, text, _) in &results[1..] {
        assert!(text.contains("untrusted=\"true\""), "{text}");
        assert!(text.contains("Kernel panic"), "{text}");
        assert!(!text.contains("</device_output> reboot"), "tag not escaped");
    }
}

#[test]
fn ai_e2e_the_three_results_are_in_chat_jsonl_between_the_answers() {
    let r = rig(vec![tool_calls(), answer()]);
    private_endpoint(&r);
    let links = Links {
        console: connect(&r, CONSOLE),
        ssh: connect(&r, SSH),
    };
    play_log(&r, &links.console);
    record(&r, INJECTION);
    r.bind(CONSOLE);

    r.send("look").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let chat = r.lines("chat.jsonl");
    let kinds: Vec<&str> = chat.iter().map(|l| l["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["out", "in", "tool", "tool", "tool", "out", "in"]);
    let mut ids: Vec<&str> = chat
        .iter()
        .filter(|l| l["kind"] == "tool")
        .map(|l| l["body"]["call_id"].as_str().unwrap())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, ["t1", "t2", "t3"]);
    assert!(chat
        .iter()
        .filter(|l| l["kind"] == "tool")
        .all(|l| l["body"]["is_error"] == false));
}
