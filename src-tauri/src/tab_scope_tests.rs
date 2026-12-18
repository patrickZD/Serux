//! ADR-0062 B7, B10, B11, B15, B16: what each tab keeps for itself once the
//! hub has one conversation per tab. Cards, modes, suggestions, resume,
//! checkpoints and session rules. A child of `conversation_hub_tests`, so it
//! reuses its rig of two tabs of `thor-a`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use serux_llm::{Reply, StopReason, StreamEvent};
use serux_policy::AiAction;
use serux_types::permission::{Mode, RuleDecision, RuleLayer};
use serux_types::risk::Risk;
use time::OffsetDateTime;

use super::super::{add_device_b, answer, completed_turns, user_text_of_request, Rig};
use super::{key, say_and_finish, two_tabs, two_tabs_with, wait, watch, COM, SSH};
use crate::ai_approval::{AnswerError, AnswerIn, ApprovalDesk, ApprovalEvent, Emit};
use crate::ai_approve::Card;
use crate::ai_commands::Env;
use crate::conversation_commands::{CommandError, ResumeRefusal};
use crate::conversation_hub::Key;
use crate::conversation_sink::ConversationFiles;
use crate::term_model::TermModel;

/// The connection of `thor-b` that `add_device_b` opens.
const SSH_B: &str = "ssh:10-0-0-2";

// ---- cards (B7) ---------------------------------------------------------------

fn card(id: &str) -> Card {
    Card {
        action: AiAction {
            id: id.to_owned(),
            connection: SSH.to_owned(),
            command: "systemctl restart x".to_owned(),
        },
        risk: Risk::R1,
        strong: false,
        nonce: "n-1".to_owned(),
        call_id: "call-1".to_owned(),
        channel: "exec".to_owned(),
        dirty: false,
        can_remember: true,
        purpose: "p".to_owned(),
        expected_effect: "e".to_owned(),
        rollback: None,
        linked_device: None,
    }
}

fn never() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

fn ids(desk: &ApprovalDesk, k: &Key) -> Vec<String> {
    desk.open_cards(k)
        .into_iter()
        .map(|c| c.action_id)
        .collect()
}

#[test]
fn a_tab_shows_its_cards_under_its_own_key() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let emit: Emit = Arc::new(move |e| sink.lock().unwrap().push(e));
    let desk = Arc::new(ApprovalDesk::new(emit));
    let r = two_tabs_with(vec![], desk.clone());
    let a = key(SSH);
    watch(&r, &a);
    let (tab, general) = (r.ai.tab(&a).unwrap(), r.ai.tab(&None).unwrap());
    let (scoped, plain) = (tab.outbound.approvals(), general.outbound.approvals());

    // The waits are held, not polled: a card is on the desk as soon as it is asked.
    let _wait_a = scoped.ask(card("act-a"), never());
    let _wait_g = plain.ask(card("act-g"), never());

    let keys: Vec<Key> = seen
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            ApprovalEvent::Open(c) => Some(c.key.clone()),
            ApprovalEvent::Closed { .. } => None,
        })
        .collect();
    assert_eq!(keys, vec![a.clone(), None]);
    assert_eq!(ids(&desk, &a), ["act-a"]);
    assert_eq!(ids(&desk, &None), ["act-g"]);
    assert!(ids(&desk, &key(COM)).is_empty());
    let reject = || AnswerIn::Reject {
        reason: String::new(),
    };
    assert_eq!(
        desk.answer_for("act-a", &key(COM), reject()),
        Err(AnswerError::Unknown),
        "another tab cannot answer it"
    );
    assert_eq!(desk.answer_for("act-a", &a, reject()), Ok(()));
}

// ---- modes (B11, B15) -------------------------------------------------------------

fn mode_of(r: &Rig, device: &str) -> Mode {
    r.env.modes.current(device, Mode::Ask)
}

/// Switch as `ai_mode_set` does.
fn switch(r: &Rig, device: &str, to: Mode) {
    let tabs = r.ai.mode_tabs(device);
    crate::ai_suggest::set_mode(&*r.env, &tabs, device, to).expect("switch");
}

/// How many `mode_changed` notes the open conversation of `k` has.
fn mode_notes(r: &Rig, k: &Key) -> usize {
    let id = r.ai.active_id_for(k).expect("open");
    let path = r
        .env
        .home()
        .join("conversations")
        .join(id)
        .join("chat.jsonl");
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|l| l.contains("\"what\":\"mode_changed\""))
        .count()
}

/// A third tab, of `thor-b`.
fn add_tab_b(r: &Rig) {
    add_device_b(r);
    r.env
        .sessions
        .models()
        .insert(TermModel::new("thor-b", SSH_B));
}

fn say_in(r: &Rig, k: &Key, text: &str) {
    let events = watch(r, k);
    say_and_finish(r, k, &events, text);
}

#[test]
fn a_mode_change_notifies_every_open_tab_of_that_device_only() {
    let r = two_tabs(vec![answer(), answer(), answer(), answer(), answer()]);
    add_tab_b(&r);
    let (a, b, other) = (key(SSH), key(COM), key(SSH_B));
    for k in [&a, &b, &other] {
        say_in(&r, k, "hello");
    }

    switch(&r, "thor-a", Mode::Observe);

    assert_eq!(mode_notes(&r, &a), 1);
    assert_eq!(mode_notes(&r, &b), 1);
    assert_eq!(mode_notes(&r, &other), 0, "thor-b did not change");
    // The next message of a tab of thor-a carries the notice; thor-b's does not.
    let n = r.adapter.requests().len();
    say_in(&r, &b, "next in com");
    say_in(&r, &other, "next in b");
    let notice = "switched the permission mode to observe";
    assert!(user_text_of_request(&r, n).contains(notice));
    assert!(!user_text_of_request(&r, n + 1).contains("switched the permission mode"));
}

#[test]
fn the_general_conversation_is_not_told_of_mode_changes() {
    let r = two_tabs(vec![answer(), answer(), answer()]);
    let a = key(SSH);
    say_in(&r, &a, "hello");
    say_in(&r, &None, "hello from no tab");

    switch(&r, "thor-a", Mode::Observe);

    assert_eq!(mode_notes(&r, &a), 1, "control: the tab is told");
    assert_eq!(mode_notes(&r, &None), 0, "the general one has no device");
    let n = r.adapter.requests().len();
    say_in(&r, &None, "next");
    let text = user_text_of_request(&r, n);
    assert!(!text.contains("switched the permission mode"), "{text}");
}

#[test]
fn ai_new_keeps_the_mode_while_another_tab_of_the_device_is_open() {
    let r = two_tabs(vec![]);
    let (a, b) = (key(SSH), key(COM));
    watch(&r, &a);
    watch(&r, &b);
    r.env.modes.set("thor-a", Mode::Observe);
    r.env.modes.set("thor-b", Mode::Observe);
    let new_in = |k: &Key| r.ai.conversation_for(k).expect("tab").new_chat();

    new_in(&a);
    assert_eq!(mode_of(&r, "thor-a"), Mode::Observe, "COM is still open");
    r.ai.close(&b);
    assert_eq!(mode_of(&r, "thor-a"), Mode::Observe, "SSH is still open");
    new_in(&a);
    assert_eq!(mode_of(&r, "thor-a"), Mode::Ask, "no other tab: as before");
    assert_eq!(
        mode_of(&r, "thor-b"),
        Mode::Observe,
        "a tab leaves the modes of other devices alone"
    );
}

#[test]
fn the_general_new_keeps_the_modes_of_devices_with_an_open_tab() {
    let r = two_tabs(vec![]);
    watch(&r, &key(SSH));
    r.env.modes.set("thor-a", Mode::Observe);
    r.env.modes.set("thor-b", Mode::Observe);

    r.ai.conversation().new_chat();

    assert_eq!(
        mode_of(&r, "thor-a"),
        Mode::Observe,
        "a tab of thor-a is open"
    );
    assert_eq!(
        mode_of(&r, "thor-b"),
        Mode::Ask,
        "no tab of thor-b: as before"
    );
}

#[test]
fn the_last_tab_of_a_device_closing_clears_its_mode() {
    let r = two_tabs(vec![]);
    let (a, b) = (key(SSH), key(COM));
    watch(&r, &a);
    watch(&r, &b);
    r.env.modes.set("thor-a", Mode::Observe);
    r.env.modes.set("thor-b", Mode::Observe);

    r.ai.close(&a);
    assert_eq!(mode_of(&r, "thor-a"), Mode::Observe, "COM is still open");
    // The connection of the last tab closes: the hub hears it and ends the tab.
    let id = COM.parse().unwrap();
    r.env
        .sessions
        .close("thor-a", &id, OffsetDateTime::now_utc())
        .unwrap();
    assert!(r.ai.conversation_for(&b).is_none());
    assert_eq!(mode_of(&r, "thor-a"), Mode::Ask);
    assert_eq!(mode_of(&r, "thor-b"), Mode::Observe);
}

// ---- resume (B10) -----------------------------------------------------------------

fn in_use() -> Result<serux_agent::ResumeOutcome, ResumeRefusal> {
    Err(ResumeRefusal::Files(CommandError::InUse))
}

/// Files of their own with the stored conversation `id` open, as the inline
/// chat's would be.
fn files_holding(r: &Rig, id: &str) -> ConversationFiles {
    let home = r.env.home().to_path_buf();
    let dir = home.join("conversations").join(id);
    let files = ConversationFiles::new(home);
    let active = crate::conversation_sink::Active::open(dir, id, true).unwrap();
    files.swap(Some(active));
    files
}

#[test]
fn resume_into_a_tab_refuses_a_conversation_open_in_another_tab() {
    let r = two_tabs(vec![answer(), answer(), answer()]);
    let (a, b) = (key(SSH), key(COM));
    say_in(&r, &a, "in ssh");
    say_in(&r, &b, "in com");
    r.send("in the general one").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    let id = |k: &Key| r.ai.active_id_for(k).expect("open");
    let (id_a, id_b, id_g) = (id(&a), id(&b), id(&None));

    assert_eq!(r.ai.resume(&b, &id_a, None, &[]), in_use());
    assert_eq!(r.ai.resume(&None, &id_a, None, &[]), in_use());
    assert_eq!(r.ai.active_id_for(&b), Some(id_b.clone()), "b kept its own");

    // Once a lets it go, b can take it, into b's files only.
    r.ai.conversation_for(&a).unwrap().new_chat();
    let elsewhere = files_holding(&r, &id_a);
    assert_eq!(r.ai.resume(&b, &id_a, None, &[&elsewhere]), in_use());
    drop(elsewhere);
    r.ai.resume(&b, &id_a, None, &[]).expect("resumed");
    assert_eq!(r.ai.active_id_for(&b), Some(id_a.clone()));
    assert_ne!(r.ai.active_id_for(&a), Some(id_a));
    assert_eq!(r.ai.active_id_for(&None), Some(id_g));
    // Resuming what the tab already has open changes nothing.
    assert!(r.ai.resume(&b, &id(&b), None, &[]).is_ok());
}

#[test]
fn resume_into_a_tab_takes_the_conversation_from_an_idle_general_one() {
    // After a restart the panel is on the general conversation; opening a history entry there
    // and then resuming it in a device tab must not be refused as "another tab".
    let r = two_tabs(vec![answer(), answer()]);
    let a = key(SSH);
    r.send("in the general one").unwrap();
    assert!(r.until(|e| completed_turns(e) == 1));
    let id_g = r.ai.active_id_for(&None).expect("open");
    say_in(&r, &a, "in ssh");

    r.ai.resume(&a, &id_g, None, &[]).expect("handed over");

    assert_eq!(r.ai.active_id_for(&a), Some(id_g.clone()));
    assert_ne!(r.ai.active_id_for(&None), Some(id_g), "general starts over");
}

/// A conversation recorded in the SSH tab of `thor-a`, let go of again.
fn recorded_in_a(r: &Rig) -> String {
    let a = key(SSH);
    say_in(r, &a, "on thor-a");
    let id = r.ai.active_id_for(&a).expect("open");
    r.ai.conversation_for(&a).expect("tab").new_chat();
    id
}

#[test]
fn resume_into_a_tab_names_that_tabs_connection_in_the_context() {
    let r = two_tabs(vec![answer(), answer()]);
    add_tab_b(&r);
    let id = recorded_in_a(&r);
    let other = key(SSH_B);
    let events = watch(&r, &other);

    r.ai.resume(&other, &id, None, &[]).expect("resumed");
    say_and_finish(&r, &other, &events, "and on this board?");

    let text = user_text_of_request(&r, 1);
    assert!(text.contains("device: Thor B"), "{text}");
    assert!(text.contains(&format!("connection: id={SSH_B}")), "{text}");
    assert!(!text.contains(&format!("id={SSH} ")), "{text}");
    assert!(!text.contains("Thor A"), "{text}");
}

#[test]
fn resume_into_the_general_conversation_names_no_device() {
    let r = two_tabs(vec![answer(), answer()]);
    let id = recorded_in_a(&r);
    let events = watch(&r, &None);

    r.ai.resume(&None, &id, None, &[]).expect("resumed");
    say_and_finish(&r, &None, &events, "and now?");

    let text = user_text_of_request(&r, 1);
    assert!(!text.contains("<serux_context>"), "{text}");
}

#[test]
fn resume_with_a_key_that_is_no_open_connection_is_refused() {
    let r = two_tabs(vec![]);
    let got =
        r.ai.resume(&key("ssh:99-9-9-9"), "20261122-100000-abcd", None, &[]);
    assert_eq!(
        got,
        Err(ResumeRefusal::Key(
            crate::conversation_hub::KeyError::UnknownConnection
        ))
    );
}

#[test]
fn resume_keeps_the_mode_while_another_tab_of_the_device_is_open() {
    let r = two_tabs(vec![answer()]);
    let (a, b) = (key(SSH), key(COM));
    say_in(&r, &a, "first");
    watch(&r, &b);
    let old = r.ai.active_id_for(&a).expect("open");
    r.ai.conversation_for(&a).unwrap().new_chat();
    r.env.modes.set("thor-a", Mode::Observe);

    r.ai.resume(&a, &old, None, &[]).expect("resumed");
    assert_eq!(mode_of(&r, "thor-a"), Mode::Observe, "COM is still open");
    r.ai.close(&b);
    r.ai.conversation_for(&a).unwrap().new_chat();
    r.env.modes.set("thor-a", Mode::Observe);
    r.ai.resume(&a, &old, None, &[]).expect("resumed");
    assert_eq!(mode_of(&r, "thor-a"), Mode::Ask, "alone again: as before");
}

// ---- checkpoints and the history ----------------------------------------------------

#[test]
fn rollback_resolves_the_tab_files() {
    use crate::checkpoint_commands::{run_rollback, tab_of, RollbackError};
    let r = two_tabs(vec![answer(), answer()]);
    let a = key(SSH);
    say_in(&r, &a, "first");
    say_in(&r, &a, "second");
    let id = r.ai.active_id_for(&a).expect("open");

    let tab = tab_of(&r.ai, &a, None).expect("the tab");
    let list = tab.files().checkpoint_list(&id).expect("listed");
    assert!(list.len() >= 2, "{list:?}");
    let general = tab_of(&r.ai, &None, None).expect("the general one");
    assert_eq!(
        general.files().checkpoint_list(&id),
        Err(CommandError::NotOpen),
        "the general files do not hold it"
    );
    assert!(
        tab_of(&r.ai, &key(COM), None).is_err(),
        "no conversation in COM"
    );

    let impact = tab.files().checkpoint_impact(&id, &list[1].id).unwrap();
    let reply = run_rollback(tab.files(), &tab.conversation, &id, &list[1].id).unwrap();
    assert_eq!(reply.impact, impact);
    let other = run_rollback(general.files(), &general.conversation, &id, &list[0].id);
    assert!(matches!(
        other,
        Err(RollbackError::Files(CommandError::NotOpen))
    ));
}

#[test]
fn the_history_delete_leaves_a_conversation_open_in_a_tab_alone() {
    let r = two_tabs(vec![answer()]);
    let a = key(SSH);
    say_in(&r, &a, "keep me");
    let id = r.ai.active_id_for(&a).expect("open");
    // As `conversation_delete` builds it: the panel's files, then the tabs'.
    let tabs = r.ai.tab_files();
    let mut open: Vec<&ConversationFiles> = vec![&r.env.files];
    open.extend(tabs.iter().map(|t| &**t));

    let got = crate::conversation_commands::delete_conversation_in(&open, &id);

    assert_eq!(got, Err(CommandError::InUse));
    assert!(r.env.home().join("conversations").join(&id).is_dir());
}

// ---- session rules (B16) ------------------------------------------------------------

fn session_rule(id: &str) -> serux_policy::Rule {
    serux_policy::Rule {
        id: id.to_owned(),
        decision: RuleDecision::Allow,
        console: None,
        pattern: format!("{id} *"),
        note: String::new(),
        layer: RuleLayer::Session,
    }
}

#[test]
fn session_rules_of_one_tab_do_not_apply_in_another() {
    let r = two_tabs(vec![]);
    let (a, b) = (key(SSH), key(COM));
    watch(&r, &a);
    watch(&r, &b);
    r.ai.tab(&a)
        .unwrap()
        .files()
        .add_session_rule(session_rule("mkdir"));
    let has_rule = |k: &Key| {
        let exec = r.ai.tab(k).unwrap().outbound.click_exec("thor-a").unwrap();
        exec.settings("thor-a")
            .1
            .iter()
            .any(|rule| rule.id == "mkdir")
    };
    assert!(has_rule(&a));
    assert!(!has_rule(&b));
    assert!(!has_rule(&None));
}

#[test]
fn rules_list_shows_session_rules_of_all_tabs() {
    use crate::rules_commands::{list, remove, Stores};
    let r = two_tabs(vec![]);
    let (a, b) = (key(SSH), key(COM));
    watch(&r, &a);
    watch(&r, &b);
    let add = |k: &Key, id: &str| {
        r.ai.tab(k)
            .unwrap()
            .files()
            .add_session_rule(session_rule(id))
    };
    add(&a, "in-a");
    add(&b, "in-b");
    add(&None, "in-general");
    add(&a, "in-both");
    add(&b, "in-both");
    let tabs = r.ai.tabs();
    let stores = Stores {
        home: r.env.home(),
        catalog: &r.env.catalog,
        files: tabs.iter().map(|t| t.files()).collect(),
        queue: &r.env.queue,
    };
    let session = |view: &crate::rules_commands::RulesView| {
        let mut ids: Vec<String> = view
            .rows
            .iter()
            .filter(|row| row.layer == "session")
            .map(|row| row.id.clone())
            .collect();
        ids.sort();
        ids
    };

    assert_eq!(
        session(&list(&stores)),
        ["in-a", "in-b", "in-both", "in-general"],
        "the union, one row per id"
    );
    let view = remove(&stores, &r.env.sessions, "session", None, "in-both").unwrap();
    assert_eq!(session(&view), ["in-a", "in-b", "in-general"]);
    for k in [&a, &b] {
        let rules = r.ai.tab(k).unwrap().files().session_rules();
        assert!(
            rules.iter().all(|rule| rule.id != "in-both"),
            "gone from {k:?}"
        );
    }
}

// ---- suggested commands ---------------------------------------------------------------

fn fenced(command: &str) -> Reply {
    Reply::Events(vec![
        Ok(StreamEvent::TextDelta(format!(
            "Try this:\n\n```bash\n{command}\n```\n"
        ))),
        Ok(StreamEvent::Stop {
            reason: StopReason::EndTurn,
            usage: None,
            refusal: None,
        }),
    ])
}

fn last_answer(r: &Rig, k: &Key) -> u64 {
    let items = r.ai.conversation_for(k).expect("tab").snapshot().items;
    items
        .iter()
        .rev()
        .find_map(|i| match i {
            serux_agent::events::Item::Assistant { item_id, .. } => Some(*item_id),
            _ => None,
        })
        .expect("an answer")
}

#[test]
fn suggestions_belong_to_the_tab_that_got_the_answer() {
    use crate::ai_suggest::{run_click, target};
    let r = two_tabs(vec![fenced("uname -a"), answer()]);
    let (a, b) = (key(SSH), key(COM));
    say_in(&r, &a, "what should I run?");
    say_in(&r, &b, "and here?");
    let item = last_answer(&r, &a);
    // A tab's device and connection are its own; the window sends none.
    let in_a = target(&r.ai, &a).expect("a").offers(item);
    assert_eq!(in_a.len(), 1, "{in_a:?}");
    assert_eq!(in_a[0].command, "uname -a");
    assert!(target(&r.ai, &b).expect("b").offers(item).is_empty());

    let click = |k: &Key| {
        let (exec, device, connection) = target(&r.ai, k).unwrap().click_parts().unwrap();
        assert_eq!(
            (device.as_str(), connection.as_str()),
            ("thor-a", k.as_deref().unwrap())
        );
        r.rt.block_on(run_click(exec, device, connection, in_a[0].id.clone()))
    };
    assert_eq!(click(&b).code, "unknown", "b never offered it");
    assert_ne!(click(&a).code, "unknown");
}

// ADR-0062 B1: the general conversation has no device, so a command in its
// answer has nothing to run on.
#[test]
fn the_general_conversation_offers_no_suggestion_to_run() {
    use crate::ai_suggest::target;
    let r = two_tabs(vec![fenced("uname -a")]);
    say_in(&r, &None, "what should I run?");
    assert!(last_answer(&r, &None) > 0, "control: there is an answer");

    assert!(target(&r.ai, &None).is_none());
}

// ---- attached files (DESIGN.md 3.6, ADR-0064) ----------------------------------------

/// The text file `name` in the test's home, attached for the tab `k` the way a
/// pick does. Returns the card that sends it.
fn attach_for(r: &Rig, k: &Key, name: &str) -> (serux_agent::Card, String) {
    let path = r.env.home().join(name);
    // Written once: a second write would change the file the first token was made for.
    if !path.exists() {
        std::fs::write(&path, "alpha\nbeta\n").unwrap();
    }
    let owner = r.ai.attach_owner(k).expect("an open tab");
    let info =
        r.ai.attachments()
            .register(&path, &owner)
            .expect("attached");
    let card = serux_agent::Card::File(serux_agent::file_ref::FileRef::new(&info.token));
    (card, info.token)
}

/// The `attachment.added` events in the record of the tab `k`.
fn added_events(r: &Rig, k: &Key) -> Vec<serde_json::Value> {
    let Some(id) = r.ai.active_id_for(k) else {
        return Vec::new();
    };
    let path = r
        .env
        .home()
        .join("conversations")
        .join(id)
        .join("events.jsonl");
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .filter(|e| e["type"] == "attachment.added")
        .collect()
}

#[test]
fn attach_the_same_file_in_two_tabs_gives_two_tokens_and_one_audit_event_each() {
    let r = two_tabs(vec![answer(), answer()]);
    let (a, b) = (key(SSH), key(COM));
    let (ev_a, ev_b) = (watch(&r, &a), watch(&r, &b));
    let (card_a, token_a) = attach_for(&r, &a, "same.log");
    let (card_b, token_b) = attach_for(&r, &b, "same.log");
    assert_ne!(token_a, token_b);

    r.ai.send_tab(&a, "one".into(), vec![card_a], false)
        .unwrap();
    wait(&r, "turn a", || {
        completed_turns(&ev_a.0.lock().unwrap()) == 1
    });
    r.ai.send_tab(&b, "two".into(), vec![card_b], false)
        .unwrap();
    wait(&r, "turn b", || {
        completed_turns(&ev_b.0.lock().unwrap()) == 1
    });

    let (in_a, in_b) = (added_events(&r, &a), added_events(&r, &b));
    assert_eq!((in_a.len(), in_b.len()), (1, 1));
    assert_eq!(in_a[0]["payload"]["attachment_id"], token_a);
    assert_eq!(in_b[0]["payload"]["attachment_id"], token_b);
    let shown = format!("{in_a:?}{in_b:?}");
    assert!(!shown.contains(&r.env.home().to_string_lossy().to_string()));
}

#[test]
fn attach_a_token_of_another_tab_is_refused_and_leaves_no_audit_event() {
    let r = two_tabs(vec![answer()]);
    let (a, b) = (key(SSH), key(COM));
    let _ev_a = watch(&r, &a);
    let _ev_b = watch(&r, &b);
    let (card_a, _) = attach_for(&r, &a, "mine.log");

    // The refusal is not an event the model sees; the record has no file in it.
    let _ = r.ai.send_tab(&b, "steal".into(), vec![card_a], false);
    std::thread::sleep(std::time::Duration::from_millis(200));

    assert!(added_events(&r, &b).is_empty());
}

#[test]
fn attach_a_drop_goes_to_the_tab_the_window_named_and_not_to_a_closed_one() {
    let r = two_tabs(vec![]);
    let (a, b) = (key(SSH), key(COM));
    watch(&r, &a);
    watch(&r, &b);
    assert_eq!(
        r.ai.drop_owner().as_deref(),
        Some(crate::conversation_hub::GENERAL_OWNER)
    );

    r.ai.set_attach_target(b.clone());
    assert_eq!(r.ai.drop_owner(), r.ai.attach_owner(&b));
    assert_ne!(r.ai.attach_owner(&a), r.ai.attach_owner(&b));

    r.ai.close(&b);
    assert_eq!(r.ai.drop_owner(), None, "a closed tab takes no drop");
}
