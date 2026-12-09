use std::io::Write;
use std::path::Path;

use serde_json::json;

use crate::testutil::TempDir;
use crate::timeline::{Filter, Source, Timeline};

// DESIGN.md 3.1.21: the timeline reads the session record and shows four sources.

const COM: &str = "conn-com-com3.jsonl";
const SSH: &str = "conn-ssh-lab.jsonl";

fn ts(ms: i64) -> String {
    let t = time::OffsetDateTime::from_unix_timestamp_nanos(
        (1_800_000_000_000i128 + i128::from(ms)) * 1_000_000,
    )
    .expect("time");
    t.format(&time::format_description::well_known::Rfc3339)
        .expect("format")
}

fn append(dir: &Path, name: &str, lines: &[serde_json::Value]) {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(name))
        .expect("open");
    for l in lines {
        writeln!(f, "{l}").expect("write");
    }
}

fn frame(ms: i64, dir: &str, text: &str) -> serde_json::Value {
    json!({"v":1,"ts":ts(ms),"dir":dir,"kind":"data","enc":"utf8","data":text})
}

fn secret(ms: i64) -> serde_json::Value {
    json!({"v":1,"ts":ts(ms),"dir":"tx","kind":"secret_redacted"})
}

fn exec_frame(ms: i64, action: &str, text: &str) -> serde_json::Value {
    json!({"v":1,"ts":ts(ms),"dir":"rx","ch":"exec","action":action,"stream":"stdout",
           "kind":"data","enc":"utf8","data":text})
}

fn event(
    seq: u64,
    ms: i64,
    kind: &str,
    conn: &str,
    action: Option<&str>,
    payload: serde_json::Value,
) -> serde_json::Value {
    let mut v = json!({"seq":seq,"ts":ts(ms),"session_id":"s1","type":kind,"actor":"system",
                       "connection_id":conn,"payload":payload,"prev_hash":"0"});
    if let Some(a) = action {
        v["action_id"] = json!(a);
    }
    v
}

fn built(dir: &Path) -> Timeline {
    let mut t = Timeline::open(dir).expect("open");
    while t.step(10_000) > 0 {}
    t
}

fn all(t: &Timeline) -> crate::timeline::Page {
    t.page(&Filter::default(), 0, 500)
}

#[test]
fn typed_input_is_merged_up_to_enter_and_a_secret_row_has_fixed_text() {
    let tmp = TempDir::new();
    append(
        tmp.path(),
        COM,
        &[
            frame(10, "tx", "l"),
            frame(20, "tx", "s"),
            frame(30, "tx", "\r"),
            secret(100),
            frame(200, "tx", "id\n"),
        ],
    );
    let page = all(&built(tmp.path()));
    let rows: Vec<_> = page.rows.iter().collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].source, Source::Input);
    assert_eq!(rows[0].text, "ls");
    assert!(rows[1].secret);
    assert_eq!(rows[1].text, "");
    assert_eq!(rows[2].text, "id");
    assert_eq!(page.total, 3);
}

#[test]
fn receive_frames_group_by_gap_and_exec_frames_are_left_out() {
    let tmp = TempDir::new();
    append(
        tmp.path(),
        SSH,
        &[
            frame(0, "rx", "line one\r\n"),
            frame(300, "rx", "line two\r\n"),
            exec_frame(350, "a1", "AI output\n"),
            frame(1500, "rx", "later\r\n"),
        ],
    );
    let page = all(&built(tmp.path()));
    assert_eq!(page.rows.len(), 2);
    assert_eq!(page.rows[0].source, Source::Output);
    assert_eq!(page.rows[0].text, "line one");
    assert_eq!(page.rows[0].lines, 2);
    assert_eq!(page.rows[1].text, "later");
    assert!(!page.rows.iter().any(|r| r.detail.contains("AI output")));
}

#[test]
fn input_echo_does_not_split_an_output_group_or_an_input_group() {
    let tmp = TempDir::new();
    append(
        tmp.path(),
        COM,
        &[
            frame(0, "tx", "p"),
            frame(5, "rx", "p"),
            frame(10, "tx", "w"),
            frame(15, "rx", "w"),
            frame(20, "tx", "\r"),
        ],
    );
    let page = all(&built(tmp.path()));
    let inputs: Vec<_> = page
        .rows
        .iter()
        .filter(|r| r.source == Source::Input)
        .collect();
    let outputs: Vec<_> = page
        .rows
        .iter()
        .filter(|r| r.source == Source::Output)
        .collect();
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].text, "pw");
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].text, "pw");
}

#[test]
fn one_action_is_one_row_with_its_decision_and_result() {
    let tmp = TempDir::new();
    let c = "ssh:lab";
    append(
        tmp.path(),
        "events.jsonl",
        &[
            event(
                1,
                1000,
                "action.proposed",
                c,
                Some("a1"),
                json!({"command":"df -h","conversation_id":"conv-1"}),
            ),
            event(
                2,
                1010,
                "action.decided",
                c,
                Some("a1"),
                json!({"risk":"R1","verdict":"ask"}),
            ),
            event(
                3,
                1900,
                "action.approved",
                c,
                Some("a1"),
                json!({"by":"user","edited":false}),
            ),
            event(
                4,
                2500,
                "action.finished",
                c,
                Some("a1"),
                json!({"status":"succeeded","exit_code":0,"duration_ms":600}),
            ),
        ],
    );
    let page = all(&built(tmp.path()));
    assert_eq!(page.rows.len(), 1);
    let a = page.rows[0].action.as_ref().expect("action row");
    assert_eq!(page.rows[0].source, Source::Action);
    assert_eq!(page.rows[0].text, "df -h");
    assert_eq!(a.conversation_id.as_deref(), Some("conv-1"));
    assert_eq!(a.risk, "R1");
    assert_eq!(a.verdict, "ask");
    assert_eq!(a.approver, "user");
    assert_eq!(a.exit_code, Some(0));
    assert_eq!(a.status, "succeeded");
    assert_eq!(a.duration_ms, Some(600));
    assert_eq!(page.rows[0].connection, "ssh:lab");
}

#[test]
fn an_action_without_a_conversation_id_has_none() {
    let tmp = TempDir::new();
    append(
        tmp.path(),
        "events.jsonl",
        &[event(
            1,
            0,
            "action.proposed",
            "ssh:lab",
            Some("a1"),
            json!({"command":"ls"}),
        )],
    );
    let page = all(&built(tmp.path()));
    assert_eq!(
        page.rows[0].action.as_ref().expect("a").conversation_id,
        None
    );
}

#[test]
fn action_carries_model_from_proposed_payload() {
    let tmp = TempDir::new();
    append(
        tmp.path(),
        "events.jsonl",
        &[
            event(
                1,
                0,
                "action.proposed",
                "ssh:lab",
                Some("a1"),
                json!({"command":"ls","model":"claude-sonnet-4-20250514"}),
            ),
            event(
                2,
                10,
                "action.decided",
                "ssh:lab",
                Some("a1"),
                json!({"risk":"R0","verdict":"allow"}),
            ),
        ],
    );
    let page = all(&built(tmp.path()));
    assert_eq!(
        page.rows[0].action.as_ref().expect("a").model,
        "claude-sonnet-4-20250514"
    );
}

#[test]
fn action_model_is_empty_when_not_in_payload() {
    let tmp = TempDir::new();
    append(
        tmp.path(),
        "events.jsonl",
        &[event(
            1,
            0,
            "action.proposed",
            "ssh:lab",
            Some("a1"),
            json!({"command":"ls"}),
        )],
    );
    let page = all(&built(tmp.path()));
    assert_eq!(page.rows[0].action.as_ref().expect("a").model, "");
}

#[test]
fn system_events_become_rows_and_other_events_do_not() {
    let tmp = TempDir::new();
    append(
        tmp.path(),
        "events.jsonl",
        &[
            event(
                1,
                0,
                "mode.changed",
                "ssh:lab",
                None,
                json!({"from":"ask","to":"observe"}),
            ),
            event(
                2,
                5,
                "connection.state",
                "ssh:lab",
                None,
                json!({"status":"connected"}),
            ),
            event(3, 9, "takeover", "ssh:lab", None, json!({})),
            event(4, 12, "stop", "ssh:lab", None, json!({})),
            event(5, 15, "feedback.set", "ssh:lab", None, json!({})),
        ],
    );
    let page = all(&built(tmp.path()));
    assert_eq!(page.rows.len(), 4);
    assert!(page.rows.iter().all(|r| r.source == Source::System));
    assert!(page.rows[0].text.starts_with("mode.changed"));
    assert!(page.rows[0].text.contains("to=observe"));
}

#[test]
fn rows_from_all_files_come_out_in_time_order() {
    let tmp = TempDir::new();
    append(tmp.path(), COM, &[frame(50, "tx", "a\r")]);
    append(
        tmp.path(),
        SSH,
        &[frame(10, "rx", "b\r\n"), frame(900, "tx", "c\r")],
    );
    append(
        tmp.path(),
        "events.jsonl",
        &[event(1, 30, "stop", "com:com3", None, json!({}))],
    );
    let page = all(&built(tmp.path()));
    let ms: Vec<i64> = page.rows.iter().map(|r| r.ms).collect();
    let mut sorted = ms.clone();
    sorted.sort_unstable();
    assert_eq!(ms, sorted);
    assert_eq!(page.rows.len(), 4);
}

#[test]
fn filters_by_connection_source_and_text_and_reports_counts() {
    let tmp = TempDir::new();
    append(tmp.path(), COM, &[frame(0, "tx", "reboot\r")]);
    append(
        tmp.path(),
        SSH,
        &[
            frame(10, "tx", "ls\r"),
            frame(2000, "rx", "Reboot done\r\n"),
        ],
    );
    let t = built(tmp.path());

    let only_ssh = t.page(
        &Filter {
            connections: vec!["ssh:lab".into()],
            ..Filter::default()
        },
        0,
        500,
    );
    assert_eq!((only_ssh.matched, only_ssh.total), (2, 4 - 1));
    let input = t.page(
        &Filter {
            sources: vec![Source::Input],
            ..Filter::default()
        },
        0,
        500,
    );
    assert_eq!(input.matched, 2);
    let text = t.page(
        &Filter {
            query: Some("reboot".into()),
            ..Filter::default()
        },
        0,
        500,
    );
    assert_eq!(text.matched, 2);
    assert_eq!(text.total, 3);
}

#[test]
fn a_page_returns_the_window_asked_for_and_caps_the_limit() {
    let tmp = TempDir::new();
    let lines: Vec<_> = (0..30)
        .map(|i| frame(i * 1000, "tx", &format!("c{i}\r")))
        .collect();
    append(tmp.path(), COM, &lines);
    let t = built(tmp.path());
    let page = t.page(&Filter::default(), 10, 5);
    assert_eq!(page.rows.len(), 5);
    assert_eq!(page.rows[0].text, "c10");
    assert_eq!(page.matched, 30);
    assert_eq!(t.page(&Filter::default(), 0, 100_000).rows.len(), 30);
}

#[test]
fn bad_lines_are_skipped_and_counted_and_a_cut_tail_is_ignored() {
    let tmp = TempDir::new();
    append(tmp.path(), COM, &[frame(0, "tx", "ok\r")]);
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(tmp.path().join(COM))
        .expect("open");
    f.write_all(b"not json\n").expect("w");
    f.write_all(b"{\"v\":1,\"ts\":").expect("w");
    let t = built(tmp.path());
    let page = all(&t);
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.unreadable, 1);
}

#[test]
fn a_session_with_no_files_is_empty_and_a_missing_event_log_is_fine() {
    let tmp = TempDir::new();
    let page = all(&built(tmp.path()));
    assert_eq!((page.rows.len(), page.total), (0, 0));
}

#[test]
fn new_lines_are_picked_up_by_a_later_step_and_a_group_can_grow() {
    let tmp = TempDir::new();
    append(tmp.path(), COM, &[frame(0, "tx", "ab")]);
    let mut t = built(tmp.path());
    assert_eq!(all(&t).rows[0].text, "ab");
    append(
        tmp.path(),
        COM,
        &[frame(50, "tx", "c\r"), frame(60, "rx", "x\r\n")],
    );
    t.refresh_files().expect("refresh");
    while t.step(100) > 0 {}
    let page = all(&t);
    assert_eq!(page.rows.len(), 2);
    assert_eq!(page.rows[0].text, "abc");
}

#[test]
fn building_does_not_write_any_file() {
    let tmp = TempDir::new();
    append(tmp.path(), COM, &[frame(0, "tx", "a\r")]);
    let before: Vec<_> = std::fs::read_dir(tmp.path())
        .expect("dir")
        .map(|e| e.expect("e").file_name())
        .collect();
    let _ = all(&built(tmp.path()));
    let after: Vec<_> = std::fs::read_dir(tmp.path())
        .expect("dir")
        .map(|e| e.expect("e").file_name())
        .collect();
    assert_eq!(before, after);
}

#[test]
fn fifty_thousand_rows_open_to_a_first_page_quickly() {
    let tmp = TempDir::new();
    let mut lines = Vec::with_capacity(25_000);
    for i in 0..25_000i64 {
        lines.push(frame(i * 1000, "tx", &format!("cmd{i}\r")));
    }
    append(tmp.path(), COM, &lines);
    let mut ev = Vec::with_capacity(25_000);
    for i in 0..25_000u64 {
        ev.push(event(
            i,
            i as i64 * 1000 + 1,
            "stop",
            "com:com3",
            None,
            json!({}),
        ));
    }
    append(tmp.path(), "events.jsonl", &ev);
    let start = std::time::Instant::now();
    let t = built(tmp.path());
    let page = t.page(&Filter::default(), 0, 100);
    assert_eq!(page.total, 50_000);
    assert_eq!(page.rows.len(), 100);
    // AC-215: the first screen in 500 ms; the budget here is the debug-build share of it.
    assert!(
        start.elapsed() < std::time::Duration::from_millis(5000),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_conversation_filter_keeps_only_that_conversations_actions_and_every_other_source() {
    // DESIGN.md 3.1.21: the panel shows one conversation; input, output and system rows
    // belong to the connection, so the filter only narrows AI actions.
    let tmp = TempDir::new();
    let c = "ssh:lab";
    append(
        tmp.path(),
        "events.jsonl",
        &[
            event(
                1,
                1000,
                "action.proposed",
                c,
                Some("a1"),
                json!({"command":"one","conversation_id":"conv-1"}),
            ),
            event(
                2,
                2000,
                "action.proposed",
                c,
                Some("a2"),
                json!({"command":"two","conversation_id":"conv-2"}),
            ),
            event(
                3,
                3000,
                "action.proposed",
                c,
                Some("a3"),
                json!({"command":"old"}),
            ),
            event(
                4,
                4000,
                "mode.changed",
                c,
                None,
                json!({"from":"ask","to":"observe"}),
            ),
        ],
    );
    append(tmp.path(), SSH, &[frame(1500, "rx", "device says hi\n")]);
    let t = built(tmp.path());

    let page = t.page(
        &Filter {
            conversation: Some("conv-1".to_owned()),
            ..Filter::default()
        },
        0,
        500,
    );

    let texts: Vec<&str> = page.rows.iter().map(|r| r.text.as_str()).collect();
    assert!(texts.contains(&"one"), "{texts:?}");
    assert!(!texts.contains(&"two"), "{texts:?}");
    assert!(!texts.contains(&"old"), "{texts:?}");
    assert!(page.rows.iter().any(|r| r.source == Source::Output));
    assert!(page.rows.iter().any(|r| r.source == Source::System));
    assert_eq!(page.matched, page.rows.len());
}
