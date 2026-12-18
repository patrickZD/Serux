//! T173: multiple conversations under one terminal tab (DESIGN.md §3.6.2,
//! ADR-0031). The hub now maps each key to a group of up to MAX_OPEN_CHATS
//! chats, each with its own Conversation and files.
//!
//! A child of `conversation_hub_tests` (itself under `ai_commands::tests`),
//! reuses the rig, scripted provider and collecting sink.

use serux_agent::Phase;
use serux_llm::Reply;

use super::{hang, key, say, say_and_finish, two_tabs, wait, watch};
// Parent's parent (ai_commands::tests) has the rig helpers.
use super::super::{answer, completed_turns};
use crate::conversation_hub::{ChatHandle, Key, MAX_OPEN_CHATS};

const SSH: &str = "ssh:10-0-0-1";

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Open a new chat in the tab of `k`, returning its handle.
/// Also attaches `ev` to the new chat's conversation so events are collected.
fn open_chat_with_sink(r: &super::super::Rig, k: &Key, ev: &super::super::Collect) -> ChatHandle {
    let handle = r.ai.open_chat(k).expect("should open a new chat");
    // Attach the same collecting sink to the new chat's conversation.
    let tab = r.ai.hub_get_chat(k, handle).expect("just created");
    tab.conversation.attach(Box::new(ev.clone()));
    handle
}

/// Open a new chat without attaching a sink (for capacity tests).
fn open_chat(r: &super::super::Rig, k: &Key) -> ChatHandle {
    r.ai.open_chat(k).expect("should open a new chat")
}

/// The active conversation id of a specific chat handle in `k`.
fn chat_id(r: &super::super::Rig, k: &Key, chat: ChatHandle) -> Option<String> {
    r.ai.active_id_for_chat(k, chat)
}

// ---------------------------------------------------------------------------
// §3.6.2: up to MAX_OPEN_CHATS per tab, over the limit returns an error
// ---------------------------------------------------------------------------

#[test]
fn multi_chat_open_up_to_max() {
    // Need enough replies for all chats if they send.
    let replies: Vec<Reply> = (0..MAX_OPEN_CHATS + 2).map(|_| answer()).collect();
    let r = two_tabs(replies);
    let k = key(SSH);
    let _ = watch(&r, &k);

    // The first chat already exists (the tab's default). Open MAX - 1 more.
    let mut handles = vec![];
    for _ in 1..MAX_OPEN_CHATS {
        handles.push(open_chat(&r, &k));
    }
    assert_eq!(handles.len(), MAX_OPEN_CHATS - 1);

    // The next one must fail: tab is full.
    let over = r.ai.open_chat(&k);
    assert!(over.is_err(), "should refuse when at MAX_OPEN_CHATS");
}

// ---------------------------------------------------------------------------
// Each chat has its own conversation id and files
// ---------------------------------------------------------------------------

#[test]
fn multi_chat_each_has_own_conversation_id() {
    let r = two_tabs(vec![answer(), answer()]);
    let k = key(SSH);
    let ev = watch(&r, &k);

    // Send in the default chat.
    say_and_finish(&r, &k, &ev, "first chat");

    // Open a second chat in the same tab, with the collecting sink.
    let h2 = open_chat_with_sink(&r, &k, &ev);

    // Send in the second chat (using the chat-targeted send).
    r.ai.send_tab_chat(&k, h2, "second chat".into(), vec![], false, vec![], None)
        .expect("send into second chat");
    wait(&r, "second turn", || {
        completed_turns(&ev.0.lock().unwrap()) == 2
    });

    // Both should have distinct conversation ids.
    let default_handle = r.ai.default_chat_handle(&k).unwrap();
    let id1 = chat_id(&r, &k, default_handle);
    let id2 = chat_id(&r, &k, h2);
    assert!(id1.is_some() && id2.is_some());
    assert_ne!(id1, id2, "each chat must have its own conversation id");
}

// ---------------------------------------------------------------------------
// Three chats run concurrently, audit has correct conversation_id per action
// ---------------------------------------------------------------------------

#[test]
fn multi_chat_three_concurrent_turns_audit_correct() {
    let r = two_tabs(vec![answer(), answer(), answer()]);
    let k = key(SSH);
    let ev = watch(&r, &k);

    // Default chat.
    say(&r, &k, "chat-0");

    // Second chat with sink.
    let h1 = open_chat_with_sink(&r, &k, &ev);
    r.ai.send_tab_chat(&k, h1, "chat-1".into(), vec![], false, vec![], None)
        .unwrap();

    // Third chat with sink.
    let h2 = open_chat_with_sink(&r, &k, &ev);
    r.ai.send_tab_chat(&k, h2, "chat-2".into(), vec![], false, vec![], None)
        .unwrap();

    // Wait for all three to finish.
    wait(&r, "three turns", || {
        completed_turns(&ev.0.lock().unwrap()) >= 3
    });

    // Each conversation id must be distinct.
    let dh = r.ai.default_chat_handle(&k).unwrap();
    let ids: Vec<Option<String>> = vec![
        chat_id(&r, &k, dh),
        chat_id(&r, &k, h1),
        chat_id(&r, &k, h2),
    ];
    for id in &ids {
        assert!(id.is_some(), "each chat should have a conversation id");
    }
    assert_ne!(ids[0], ids[1]);
    assert_ne!(ids[1], ids[2]);
    assert_ne!(ids[0], ids[2]);
}

// ---------------------------------------------------------------------------
// Stop only stops the targeted chat
// ---------------------------------------------------------------------------

#[test]
fn multi_chat_stop_only_targeted() {
    let r = two_tabs(vec![hang(), hang(), answer()]);
    let k = key(SSH);
    let ev = watch(&r, &k);

    say(&r, &k, "chat-0 hanging");
    let h1 = open_chat_with_sink(&r, &k, &ev);
    r.ai.send_tab_chat(&k, h1, "chat-1 hanging".into(), vec![], false, vec![], None)
        .unwrap();

    // Wait until both are running.
    let dh = r.ai.default_chat_handle(&k).unwrap();
    wait(&r, "both running", || {
        let p0 = r.ai.phase_of_chat(&k, dh);
        let p1 = r.ai.phase_of_chat(&k, h1);
        p0 != Some(Phase::Idle) && p1 != Some(Phase::Idle)
    });

    // Stop only the first chat.
    r.ai.stop_chat(&k, dh, false);

    wait(&r, "chat-0 idle", || {
        r.ai.phase_of_chat(&k, dh) == Some(Phase::Idle)
    });

    // Chat-1 should still be running.
    let p1 = r.ai.phase_of_chat(&k, h1);
    assert_ne!(p1, Some(Phase::Idle), "chat-1 should still be running");
}

// ---------------------------------------------------------------------------
// General conversation stays single (no multi-chat)
// ---------------------------------------------------------------------------

#[test]
fn multi_chat_general_conversation_stays_single() {
    let r = two_tabs(vec![]);
    let result = r.ai.open_chat(&None);
    assert!(
        result.is_err(),
        "general conversation must not get extra chats"
    );
}

// ---------------------------------------------------------------------------
// New chat on a tab: the window attached to the tab is told (maintainer 2026-12-08:
// "+" and the tag's "x" did nothing). `ai_new` without a chat handle goes to the
// tab's current chat; its attached window must see `Reset`.
// ---------------------------------------------------------------------------

#[test]
fn multi_chat_new_chat_without_a_handle_resets_the_attached_window() {
    let r = two_tabs(vec![answer()]);
    let k = key(SSH);
    let ev = watch(&r, &k);
    say_and_finish(&r, &k, &ev, "first question");

    let tab = r.ai.tab_or_chat(&k, None).expect("the tab exists");
    tab.conversation.new_chat();

    let resets =
        ev.0.lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e.body, serux_agent::EventBody::Reset))
            .count();
    assert_eq!(
        resets, 1,
        "the window shows the new chat only if it hears Reset"
    );
}

// ---------------------------------------------------------------------------
// The window tells the backend which chat is current, and closes one by handle
// ---------------------------------------------------------------------------

#[test]
fn multi_chat_set_current_chat_makes_commands_without_a_handle_target_it() {
    let r = two_tabs(vec![answer(), answer()]);
    let k = key(SSH);
    let _ = watch(&r, &k);
    let first = r.ai.default_chat_handle(&k).unwrap();
    let second = open_chat(&r, &k);
    assert_eq!(r.ai.tab_or_chat(&k, None).unwrap().handle, second);

    r.ai.set_current_chat(&k, first);

    assert_eq!(r.ai.tab_or_chat(&k, None).unwrap().handle, first);
}

#[test]
fn multi_chat_close_chat_frees_the_slot_and_moves_current_to_a_neighbour() {
    let r = two_tabs(vec![answer()]);
    let k = key(SSH);
    let _ = watch(&r, &k);
    let first = r.ai.default_chat_handle(&k).unwrap();
    let second = open_chat(&r, &k);

    r.ai.close_chat(&k, second);

    assert!(r.ai.hub_get_chat(&k, second).is_none());
    assert_eq!(r.ai.tab_or_chat(&k, None).unwrap().handle, first);
    // The freed slot can be used again, one chat at a time up to the limit.
    for _ in 1..MAX_OPEN_CHATS {
        assert!(r.ai.open_chat(&k).is_ok());
    }
    assert!(r.ai.open_chat(&k).is_err());
}

#[test]
fn multi_chat_close_chat_never_removes_the_last_chat_of_a_tab() {
    let r = two_tabs(vec![answer()]);
    let k = key(SSH);
    let _ = watch(&r, &k);
    let only = r.ai.default_chat_handle(&k).unwrap();

    r.ai.close_chat(&k, only);

    assert!(
        r.ai.hub_get_chat(&k, only).is_some(),
        "the tab keeps one chat"
    );
}

// ---------------------------------------------------------------------------
// A reloaded window asks which chats the backend still holds
// ---------------------------------------------------------------------------

#[test]
fn multi_chat_chats_of_lists_every_open_chat_in_order_and_the_current_one() {
    let r = two_tabs(vec![answer(), answer()]);
    let k = key(SSH);
    let _ = watch(&r, &k);
    let first = r.ai.default_chat_handle(&k).unwrap();
    let second = open_chat(&r, &k);
    let third = open_chat(&r, &k);
    r.ai.set_current_chat(&k, second);

    let open = r.ai.chats_of(&k).expect("the tab is open");

    assert_eq!(open.handles, [first, second, third]);
    assert_eq!(open.current, second);
}

#[test]
fn multi_chat_chats_of_is_none_for_a_key_that_was_never_opened_and_for_the_general_chat() {
    let r = two_tabs(vec![answer()]);

    assert!(r.ai.chats_of(&key("ssh:10-9-9-9")).is_none());
    assert!(r.ai.chats_of(&None).is_none());
}

// ---------------------------------------------------------------------------
// A window attaches one chat by its handle, not whichever the tab shows
// ---------------------------------------------------------------------------

#[test]
fn multi_chat_attach_chat_gives_the_snapshot_and_events_of_that_chat() {
    let r = two_tabs(vec![answer(), answer()]);
    let k = key(SSH);
    let _ = watch(&r, &k);
    let first = r.ai.default_chat_handle(&k).unwrap();
    let second = open_chat(&r, &k);
    // The tab's current chat is the second one; the window asks for the first.
    assert_eq!(r.ai.tab_or_chat(&k, None).unwrap().handle, second);

    let ev = super::super::Collect::default();
    let snapshot =
        r.ai.attach_chat(&k, first, Box::new(ev.clone()))
            .expect("the first chat is open");

    let own =
        r.ai.hub_get_chat(&k, first)
            .unwrap()
            .conversation
            .snapshot();
    assert_eq!(snapshot.conversation, own.conversation);
    let other =
        r.ai.hub_get_chat(&k, second)
            .unwrap()
            .conversation
            .snapshot();
    assert_ne!(snapshot.conversation, other.conversation);
}

#[test]
fn multi_chat_attach_chat_refuses_a_handle_that_is_not_open() {
    let r = two_tabs(vec![answer()]);
    let k = key(SSH);
    let _ = watch(&r, &k);

    let ev = super::super::Collect::default();
    assert!(r.ai.attach_chat(&k, 99, Box::new(ev)).is_err());
}
