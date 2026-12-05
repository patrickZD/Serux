//! T141, ADR-0042, AC-07, AC-170: the permission mode and the "run" button of
//! suggested commands, over the real app pieces (policy, approval, audit,
//! executor, session record) and a fake console. Only the model is scripted.
//!
//! This module is a child of `ai_commands::tests` so it reuses the rig.

use std::sync::Arc;

use serde_json::Value;
use serux_console::testkit::FakeConsole;
use serux_llm::{Reply, StopReason, StreamEvent};
use serux_types::permission::Mode;
use time::OffsetDateTime;

use super::ai_exec_e2e::{action_events, attach, run_call, sent, start, tool_results, CONSOLE};
use super::{answer, completed_turns, private_endpoint, rig_with, Rig};
use crate::ai_approve::RefuseAll;
use crate::ai_suggest::{offers, run_click, set_mode, ClickReply, OfferView};

fn says(text: &str) -> Reply {
    Reply::Events(vec![
        Ok(StreamEvent::TextDelta(text.into())),
        Ok(StreamEvent::Stop {
            reason: StopReason::EndTurn,
            usage: None,
            refusal: None,
        }),
    ])
}

fn fenced(command: &str) -> Reply {
    says(&format!("Try this:\n\n```bash\n{command}\n```\n"))
}

fn console_with(commands: &[&str]) -> Arc<FakeConsole> {
    let mut c = FakeConsole::new();
    for command in commands {
        c = c.with_command(command, "done\r\n");
    }
    c
}

fn switch_to(r: &Rig, mode: Mode) {
    set_mode(&*r.env, &r.ai.mode_tabs("thor-a"), "thor-a", mode).expect("switch");
}

/// The answer of the model is on screen: the offers cut out of its text, in
/// the console's tab.
fn offers_of_last_answer(r: &Rig) -> Vec<OfferView> {
    let items = r.conv().snapshot().items;
    let id = items
        .iter()
        .rev()
        .find_map(|i| match i {
            serux_agent::events::Item::Assistant { item_id, .. } => Some(*item_id),
            _ => None,
        })
        .expect("an answer");
    let tab = r.tab();
    offers(&*tab.env, &tab.conversation, id, "thor-a", Some(CONSOLE))
}

fn click(r: &Rig, id: &str) -> ClickReply {
    let exec = r.tab().outbound.click_exec("thor-a").expect("executor");
    r.rt.block_on(run_click(
        exec,
        "thor-a".into(),
        CONSOLE.into(),
        id.to_owned(),
    ))
}

fn events(r: &Rig) -> Vec<Value> {
    r.env
        .sessions
        .flush("thor-a", OffsetDateTime::now_utc())
        .expect("flush");
    let text = std::fs::read_to_string(r.session.join("events.jsonl")).expect("events");
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect()
}

fn of_type<'a>(all: &'a [Value], t: &str) -> Vec<&'a Value> {
    all.iter().filter(|e| e["type"] == t).collect()
}

/// A rig whose model said `reply` once, with the console attached and the
/// mode switched to `mode`.
fn with_answer(reply: Reply, console: &Arc<FakeConsole>, mode: Mode) -> Rig {
    let r = rig_with(vec![reply], Arc::new(RefuseAll));
    private_endpoint(&r);
    attach(&r, console);
    r.bind(CONSOLE);
    switch_to(&r, mode);
    r.send("what should I run?").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    r
}

#[test]
fn suggest_e2e_observe_refuses_what_the_model_runs_and_sends_nothing() {
    let (r, console) = start(vec![run_call("c1", "uname -a", None), answer()]);
    switch_to(&r, Mode::Observe);
    r.send("what kernel is this?").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));

    let results = tool_results(&r, 1);
    assert!(
        results[0].2 && results[0].1.starts_with("错误：observe_mode"),
        "{results:?}"
    );
    assert!(console.written().is_empty(), "AC-07: 0 bytes");
    assert_eq!(
        action_events(&r),
        ["action.proposed", "action.decided", "action.rejected"]
    );
    let all = events(&r);
    let decided = of_type(&all, "action.decided");
    assert_eq!(decided[0]["payload"]["deny_reason"], "observe_mode");
    assert_eq!(decided[0]["payload"]["mode"], "observe");
}

#[test]
fn suggest_e2e_a_click_on_r1_runs_it_and_the_audit_names_the_click() {
    let console = console_with(&["touch /tmp/a"]);
    let r = with_answer(fenced("touch /tmp/a"), &console, Mode::Observe);
    let offered = offers_of_last_answer(&r);
    assert_eq!(offered.len(), 1);
    assert_eq!(
        (offered[0].risk, offered[0].open, offered[0].blocked),
        ("R1", true, None)
    );

    let reply = click(&r, &offered[0].id);
    assert_eq!(
        reply,
        ClickReply {
            ok: true,
            code: "ran"
        }
    );

    let all = events(&r);
    let types: Vec<&str> = all
        .iter()
        .filter_map(|e| e["type"].as_str())
        .filter(|t| t.starts_with("action."))
        .collect();
    assert_eq!(
        types,
        [
            "action.proposed",
            "action.decided",
            "action.approved",
            "action.started",
            "action.finished"
        ]
    );
    let proposed = &of_type(&all, "action.proposed")[0];
    assert_eq!(proposed["actor"], "user");
    assert_eq!(proposed["payload"]["source"], "suggestion");
    assert_eq!(proposed["payload"]["suggestion_id"], offered[0].id);
    assert_eq!(proposed["payload"]["command"], "touch /tmp/a");
    let approved = &of_type(&all, "action.approved")[0];
    assert_eq!(approved["actor"], "user");
    assert_eq!(approved["payload"]["by"], "user");
    assert_eq!(approved["payload"]["suggested_by"], "ai");
    assert!(sent(&console).contains("touch /tmp/a"));
}

#[test]
fn suggest_e2e_a_click_on_r3_sends_nothing_and_the_button_is_off() {
    let console = console_with(&[]);
    let r = with_answer(fenced("rm -rf /"), &console, Mode::Observe);
    let offered = offers_of_last_answer(&r);
    assert_eq!(offered.len(), 1);
    assert_eq!((offered[0].risk, offered[0].open), ("R3", false));
    assert_eq!(offered[0].blocked, Some("forbidden"));

    let reply = click(&r, &offered[0].id);
    assert_eq!(
        reply,
        ClickReply {
            ok: false,
            code: "forbidden"
        }
    );
    assert!(console.written().is_empty());
    let all = events(&r);
    assert!(of_type(&all, "action.approved").is_empty());
    assert_eq!(of_type(&all, "action.rejected").len(), 1);
}

#[test]
fn suggest_e2e_r2_and_unknown_commands_need_the_card_and_without_it_nothing_is_sent() {
    for command in ["reboot", "frobnicate now"] {
        let console = console_with(&[command]);
        let r = with_answer(fenced(command), &console, Mode::Observe);
        let offered = offers_of_last_answer(&r);
        let reply = click(&r, &offered[0].id);
        assert_eq!(
            reply,
            ClickReply {
                ok: false,
                code: "rejected"
            },
            "{command}"
        );
        assert!(console.written().is_empty(), "{command}");
        let all = events(&r);
        let verdict = &of_type(&all, "action.decided")[0]["payload"]["verdict"];
        let want = if command == "reboot" {
            "ask_strong"
        } else {
            "ask"
        };
        assert_eq!(verdict, want);
        // The person said no on the card, so the id can be clicked again.
        assert!(offers_of_last_answer(&r)[0].open, "{command}");
    }
}

#[test]
fn suggest_e2e_an_id_works_once_and_a_text_or_unknown_id_runs_nothing() {
    let console = console_with(&["uname -a"]);
    let r = with_answer(fenced("uname -a"), &console, Mode::Observe);
    let id = offers_of_last_answer(&r)[0].id.clone();

    assert_eq!(click(&r, "sug-ffffffffffff").code, "unknown");
    assert_eq!(click(&r, "uname -a").code, "unknown");
    assert!(console.written().is_empty());

    assert!(click(&r, &id).ok);
    assert_eq!(click(&r, &id).code, "used");
    assert_eq!(
        sent(&console).matches("uname -a").count(),
        1,
        "the reused id sent nothing more"
    );
    assert!(!offers_of_last_answer(&r)[0].open);
}

#[test]
fn suggest_e2e_a_click_is_refused_when_the_audit_cannot_be_written() {
    let console = console_with(&["uname -a"]);
    let r = with_answer(fenced("uname -a"), &console, Mode::Observe);
    let id = offers_of_last_answer(&r)[0].id.clone();
    // The device's session is gone, so there is no log to write to.
    r.env
        .sessions
        .close(
            "thor-a",
            &"ssh:10-0-0-1".parse().unwrap(),
            OffsetDateTime::now_utc(),
        )
        .expect("close");

    let reply = click(&r, &id);
    assert!(!reply.ok, "{reply:?}");
    assert!(console.written().is_empty(), "RL-10: no audit, no bytes");
}

#[test]
fn suggest_e2e_the_button_is_off_while_an_action_holds_the_connection() {
    let console = console_with(&["uname -a"]);
    let r = with_answer(fenced("uname -a"), &console, Mode::Observe);
    r.env
        .terminals
        .acquire_ai(CONSOLE, "act-other", "sleep 30")
        .expect("lease");
    let offered = offers_of_last_answer(&r);
    assert_eq!(offered[0].blocked, Some("busy"));
    let reply = click(&r, &offered[0].id);
    assert!(!reply.ok, "{reply:?}");
    assert!(console.written().is_empty());
}

#[test]
fn suggest_e2e_a_mode_switch_is_audited_and_the_model_is_told_with_the_next_message() {
    let (r, _console) = start(vec![answer(), answer()]);
    r.send("hello").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    switch_to(&r, Mode::Observe);

    let note = r
        .lines("chat.jsonl")
        .into_iter()
        .find(|l| l["kind"] == "note")
        .expect("a note line");
    assert_eq!(note["body"]["what"], "mode_changed");
    assert_eq!(note["body"]["to"], "observe");
    let audit = events(&r);
    let changed = of_type(&audit, "mode.changed");
    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0]["payload"]["from"], "ask");
    assert_eq!(changed[0]["payload"]["scope"], "session");

    r.send("again").unwrap();
    assert!(r.until(|e| completed_turns(e) == 2));
    let requests = r.adapter.requests();
    let user = requests[1].history.last().unwrap();
    assert!(format!("{user:?}").contains("permission mode to observe"));
    assert_eq!(requests[1].tools.len(), requests[0].tools.len());
}

#[test]
fn suggest_e2e_a_click_is_noted_in_the_record_and_shown_as_a_notice() {
    // AC-44: the click is the person's own act, so it is written as a `note`
    // line and shown in the window; no exit code seen is never read as 0 (RL-09).
    let console = console_with(&["touch /tmp/a"]);
    let r = with_answer(fenced("touch /tmp/a"), &console, Mode::Observe);
    let offered = offers_of_last_answer(&r);
    let tab = r.tab();
    let exec = tab.outbound.click_exec("thor-a").expect("executor");
    let reply = r.rt.block_on(crate::ai_suggest::run_click_noted(
        tab.clone(),
        exec,
        "thor-a".into(),
        CONSOLE.into(),
        offered[0].id.clone(),
    ));
    assert!(reply.ok);

    let dir = r.conversation_dir().expect("a conversation is open");
    let chat = std::fs::read_to_string(dir.join("chat.jsonl")).expect("chat");
    let note = chat
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|l| l["kind"] == "note" && l["body"]["what"] == "user_run")
        .expect("a user_run note");
    assert_eq!(note["body"]["command"], "touch /tmp/a");
    assert!(note["body"]["duration_ms"].is_u64());
    // The fake console reports the code, so it is the observed one.
    assert_eq!(note["body"]["exit_code"], 0);

    let shown = r.conv().snapshot().items.iter().any(|i| {
        matches!(i, serux_agent::events::Item::Notice { notice, text, .. }
            if *notice == serux_agent::events::NoticeKind::UserRun
                && text.starts_with("touch /tmp/a\t"))
    });
    assert!(shown, "the window shows the click");
}
