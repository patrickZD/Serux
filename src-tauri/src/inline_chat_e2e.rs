//! T149, spec Q14, Q15, DESIGN.md 4.9.2, AC-177: the inline chat over the real app
//! pieces next to the side panel's conversation. Only the model is scripted.
//! The two write to directories of their own; the inline one offers `run_command`
//! (read-only commands only, T183) and no other tool that acts on a device; "move to the side panel" opens it there and the panel's
//! previous conversation stays in the history.

use std::sync::Arc;

use serux_agent::{AiEvent, EventBody, Phase};
use serux_llm::{Reply, ScriptedAdapter};

use super::{add_device_b, answer, has, rig, Collect, Rig, Scripted};
use crate::ai_commands::Env;
use crate::conversation_commands::{delete_conversation_in, CommandError};
use crate::conversation_hub::Key;
use crate::inline_chat::{InlineChat, MoveError};
use crate::term_model::TermModel;

struct Inline {
    chat: InlineChat,
    adapter: ScriptedAdapter,
    events: Collect,
}

/// The inline chat on the rig's environment, with a model of its own.
fn inline(r: &Rig, replies: Vec<Reply>) -> Inline {
    let adapter = ScriptedAdapter::sequence(replies);
    let base: Arc<dyn crate::ai_commands::Env> = r.env.clone();
    let chat = InlineChat::scripted(
        base,
        r.rt.handle().clone(),
        Arc::new(Scripted(adapter.clone(), Default::default())),
    );
    let events = Collect::default();
    chat.conversation().attach(Box::new(events.clone()));
    Inline {
        chat,
        adapter,
        events,
    }
}

fn completed(e: &[AiEvent]) -> bool {
    has(e, |b| matches!(b, EventBody::TurnCompleted { .. }))
}

fn ask(r: &Rig, i: &Inline, text: &str) {
    i.chat
        .conversation()
        .send(text.into(), vec![], Some("thor-a".into()), false)
        .unwrap();
    let events = i.events.clone();
    assert!(
        r.until(move |_| completed(&events.0.lock().unwrap())),
        "inline turn"
    );
}

fn chat_text(r: &Rig, id: &str) -> String {
    let path = r
        .env
        .home()
        .join("conversations")
        .join(id)
        .join("chat.jsonl");
    std::fs::read_to_string(path).unwrap_or_default()
}

#[test]
fn inline_a_turn_has_a_directory_of_its_own_and_leaves_the_panel_alone() {
    let r = rig(vec![answer()]);
    r.send("panel question").unwrap();
    assert!(r.until(completed));
    let panel_id = r.env.files.active_id().unwrap();

    let i = inline(&r, vec![answer()]);
    ask(&r, &i, "inline question");
    let inline_id = i.chat.files().active_id().unwrap();

    assert_ne!(inline_id, panel_id);
    assert_eq!(
        r.env.files.active_id().as_deref(),
        Some(panel_id.as_str()),
        "the panel keeps its own"
    );
    assert!(chat_text(&r, &inline_id).contains("inline question"));
    assert!(!chat_text(&r, &panel_id).contains("inline question"));
    assert!(!chat_text(&r, &inline_id).contains("panel question"));
}

#[test]
fn inline_the_model_is_offered_run_command_and_no_other_tool_that_acts_on_a_device() {
    let r = rig(vec![]);
    let i = inline(&r, vec![answer()]);
    ask(&r, &i, "what does this mean?");
    let names: Vec<&str> = i.adapter.requests()[0]
        .tools
        .iter()
        .map(|t| t.name)
        .collect();
    assert_eq!(
        names,
        [
            "list_connections",
            "read_terminal",
            "search_terminal",
            "read_attachment",
            "search_attachment",
            "read_pdf",
            // T183: read-only (R0) commands only; the rest stay out.
            "run_command"
        ]
    );
}

#[test]
fn inline_moving_to_the_panel_opens_it_there_and_keeps_the_panels_one_in_the_history() {
    let r = rig(vec![answer()]);
    r.send("panel question").unwrap();
    assert!(r.until(completed));
    let panel_id = r.env.files.active_id().unwrap();
    let i = inline(&r, vec![answer()]);
    ask(&r, &i, "inline question");
    let inline_id = i.chat.files().active_id().unwrap();

    let moved = i.chat.move_to(&r.ai, &None).unwrap();

    assert_eq!(moved.snapshot.conversation, inline_id);
    assert_eq!(r.env.files.active_id().as_deref(), Some(inline_id.as_str()));
    assert_eq!(
        i.chat.files().active_id(),
        None,
        "the inline chat let its files go"
    );
    let fresh = i.chat.conversation().snapshot();
    assert_ne!(fresh.conversation, inline_id, "the inline chat starts over");
    assert!(fresh.items.is_empty());
    assert!(
        chat_text(&r, &panel_id).contains("panel question"),
        "still in the history"
    );
}

#[test]
fn inline_nothing_to_move_before_the_first_question() {
    let r = rig(vec![]);
    let i = inline(&r, vec![]);
    assert_eq!(i.chat.move_to(&r.ai, &None), Err(MoveError::Empty));
}

#[test]
fn inline_a_running_inline_turn_is_not_moved() {
    let r = rig(vec![]);
    let i = inline(&r, vec![Reply::Hang(vec![])]);
    i.chat
        .conversation()
        .send("q".into(), vec![], Some("thor-a".into()), false)
        .unwrap();
    assert_ne!(i.chat.conversation().snapshot().phase, Phase::Idle);
    assert_eq!(i.chat.move_to(&r.ai, &None), Err(MoveError::InlineBusy));
}

#[test]
fn inline_the_panel_running_a_turn_keeps_the_inline_chat_where_it_is() {
    let r = rig(vec![Reply::Hang(vec![])]);
    r.send("panel question").unwrap();
    let i = inline(&r, vec![answer()]);
    ask(&r, &i, "inline question");
    let inline_id = i.chat.files().active_id().unwrap();

    assert_eq!(i.chat.move_to(&r.ai, &None), Err(MoveError::PanelBusy));
    assert_eq!(
        i.chat.files().active_id().as_deref(),
        Some(inline_id.as_str()),
        "untouched"
    );
}

#[test]
fn inline_the_history_does_not_delete_the_open_inline_conversation() {
    let r = rig(vec![]);
    let i = inline(&r, vec![answer()]);
    ask(&r, &i, "inline question");
    let inline_id = i.chat.files().active_id().unwrap();

    let open = [&r.env.files, i.chat.files()];
    assert_eq!(
        delete_conversation_in(&open, &inline_id),
        Err(CommandError::InUse)
    );
    assert!(r.env.home().join("conversations").join(&inline_id).exists());
}

/// RL-26, AC-177: a local terminal's selection in the inline chat is redacted
/// before it leaves and is marked as quoted from this computer's terminal.
#[test]
fn inline_a_local_terminal_quote_is_redacted_and_marked_human_pty() {
    let r = rig(vec![]);
    let i = inline(&r, vec![answer()]);
    let quote = serux_agent::Card::Text(serux_agent::text_ref::TextRef::new(
        "Local pwsh",
        "PS> $env:TOKEN\nsk-live-123456",
    ));
    i.chat
        .conversation()
        .send("what is this?".into(), vec![quote], None, false)
        .unwrap();
    let events = i.events.clone();
    assert!(r.until(move |_| completed(&events.0.lock().unwrap())));

    let sent = format!("{:?}", i.adapter.requests()[0].history);
    assert!(
        !sent.contains("sk-live-123456"),
        "redacted before it left: {sent}"
    );
    assert!(sent.contains("source=\\\"human-pty\\\""), "{sent}");
}

// ---- the tab the inline chat belongs to (ADR-0062 B10, B13) ---------------------

const SSH: &str = "ssh:10-0-0-1";
const SSH_B: &str = "ssh:10-0-0-2";

/// The rig's connection of `thor-a` and one of `thor-b`, each with a terminal
/// model, so each can have a tab.
fn two_tabs(r: &Rig) -> (Key, Key) {
    add_device_b(r);
    let models = r.env.sessions.models();
    models.insert(TermModel::new("thor-a", SSH));
    models.insert(TermModel::new("thor-b", SSH_B));
    (Some(SSH.to_owned()), Some(SSH_B.to_owned()))
}

#[test]
fn going_from_the_inline_chat_lands_in_the_tab_it_belongs_to() {
    let r = rig(vec![]);
    let (a, _) = two_tabs(&r);
    let i = inline(&r, vec![answer()]);
    ask(&r, &i, "inline question");
    let inline_id = i.chat.files().active_id().unwrap();

    let moved = i.chat.move_to(&r.ai, &a).unwrap();

    assert_eq!(moved.snapshot.conversation, inline_id);
    assert_eq!(r.ai.active_id_for(&a), Some(inline_id.clone()));
    assert_ne!(
        r.env.files.active_id(),
        Some(inline_id),
        "not the general conversation"
    );
    assert_eq!(i.chat.files().active_id(), None, "the inline chat let go");
}

#[test]
fn going_from_the_inline_chat_to_the_panel_respects_in_use() {
    let r = rig(vec![]);
    let (a, b) = two_tabs(&r);
    let i = inline(&r, vec![answer()]);
    ask(&r, &i, "inline question");
    let inline_id = i.chat.files().active_id().unwrap();
    // Tab b opened it behind the inline chat's back, as a resume slipping in
    // between the inline chat letting go and the move would.
    r.ai.resume(&b, &inline_id, None, &[]).expect("b opened it");

    assert_eq!(i.chat.move_to(&r.ai, &a), Err(MoveError::InUse));
    assert_eq!(
        i.chat.files().active_id(),
        Some(inline_id.clone()),
        "the inline chat keeps it"
    );
    assert_ne!(r.ai.active_id_for(&a), Some(inline_id));
}
