//! Tests of the write lease (T133, AC-166, AC-08, DESIGN.md 4.7.4, ADR-0011): one
//! writer per connection, the three conditions for the AI, and a takeover that
//! needs nobody's answer.

use std::sync::atomic::Ordering;

use crate::{ConsoleState, Denied, Holder, WriteLease, USER_IDLE_MS};

fn ai(id: &str) -> Holder {
    Holder::AiAction(id.to_owned())
}

/// A lease whose person last pressed a key long ago.
fn quiet() -> WriteLease {
    let mut lease = WriteLease::new();
    lease.user_key(0).expect("the person holds it");
    lease
}

const LATER: u64 = 10 * USER_IDLE_MS;

#[test]
fn lease_a_person_holds_it_to_begin_with_and_their_keys_are_sent() {
    let mut lease = WriteLease::new();
    assert_eq!(lease.holder(), &Holder::User);
    assert_eq!(lease.user_key(5), Ok(()));
}

#[test]
fn lease_the_ai_gets_it_when_all_three_conditions_hold() {
    let mut lease = quiet();
    assert!(lease
        .acquire_ai("a1", ConsoleState::ShellIdle, LATER)
        .is_ok());
    assert_eq!(lease.holder(), &ai("a1"));
}

#[test]
fn lease_the_ai_is_refused_when_someone_else_holds_it() {
    let mut lease = quiet();
    lease
        .acquire_ai("a1", ConsoleState::ShellIdle, LATER)
        .expect("first");
    assert_eq!(
        lease
            .acquire_ai("a2", ConsoleState::ShellIdle, LATER)
            .unwrap_err(),
        Denied::Held(ai("a1"))
    );
    lease.release_ai("a1");
    lease.hold_system("stop").expect("free");
    assert_eq!(
        lease
            .acquire_ai("a3", ConsoleState::ShellIdle, LATER)
            .unwrap_err(),
        Denied::Held(Holder::System("stop".to_owned()))
    );
}

#[test]
fn lease_the_ai_is_refused_unless_the_console_is_idle() {
    for state in [
        ConsoleState::Busy,
        ConsoleState::ShellDirty,
        ConsoleState::Pager,
        ConsoleState::LoginPrompt,
        ConsoleState::Unknown,
    ] {
        let mut lease = quiet();
        let denied = lease.acquire_ai("a1", state, LATER).unwrap_err();
        assert!(
            matches!(&denied, Denied::NotIdle(n) if n.state == state),
            "{denied:?}"
        );
        assert_eq!(lease.holder(), &Holder::User, "a refusal takes nothing");
    }
}

#[test]
fn lease_the_ai_waits_until_the_person_has_stopped_typing() {
    let mut lease = WriteLease::new();
    lease.user_key(1_000).expect("key");
    let denied = lease
        .acquire_ai("a1", ConsoleState::ShellIdle, 1_000 + USER_IDLE_MS - 1)
        .unwrap_err();
    assert_eq!(denied, Denied::UserTyping { retry_in_ms: 1 });
    assert!(lease
        .acquire_ai("a1", ConsoleState::ShellIdle, 1_000 + USER_IDLE_MS)
        .is_ok());
}

#[test]
fn lease_while_the_ai_holds_it_the_keys_of_the_person_are_not_sent() {
    let mut lease = quiet();
    lease
        .acquire_ai("a1", ConsoleState::ShellIdle, LATER)
        .expect("acquire");
    assert_eq!(lease.user_key(LATER + 1), Err(ai("a1")));
    lease.release_ai("a1");
    assert_eq!(lease.user_key(LATER + 2), Ok(()));
}

#[test]
fn lease_a_key_that_was_refused_still_counts_as_the_person_being_active() {
    let mut lease = quiet();
    lease
        .acquire_ai("a1", ConsoleState::ShellIdle, LATER)
        .expect("acquire");
    let _ = lease.user_key(LATER + 100);
    lease.release_ai("a1");
    let denied = lease
        .acquire_ai("a2", ConsoleState::ShellIdle, LATER + 200)
        .unwrap_err();
    assert!(matches!(denied, Denied::UserTyping { .. }), "{denied:?}");
}

#[test]
fn lease_only_the_action_that_holds_it_can_let_it_go() {
    let mut lease = quiet();
    lease
        .acquire_ai("a1", ConsoleState::ShellIdle, LATER)
        .expect("acquire");
    assert!(!lease.release_ai("other"));
    assert_eq!(lease.holder(), &ai("a1"));
    assert!(lease.release_ai("a1"));
    assert_eq!(lease.holder(), &Holder::User);
    assert!(!lease.release_ai("a1"), "a second release changes nothing");
}

#[test]
fn lease_a_takeover_gives_it_back_at_once_and_tells_the_action_to_stop() {
    let mut lease = quiet();
    let stop = lease
        .acquire_ai("a1", ConsoleState::ShellIdle, LATER)
        .expect("acquire");
    assert!(!stop.load(Ordering::SeqCst));
    assert_eq!(lease.takeover(), Some(ai("a1")));
    assert_eq!(lease.holder(), &Holder::User);
    assert!(
        stop.load(Ordering::SeqCst),
        "the running action sees it without asking anyone"
    );
}

#[test]
fn lease_a_takeover_by_the_person_who_already_holds_it_changes_nothing() {
    let mut lease = quiet();
    assert_eq!(lease.takeover(), None);
    assert_eq!(lease.holder(), &Holder::User);
}

#[test]
fn lease_the_flag_of_an_old_action_does_not_stop_the_next_one() {
    let mut lease = quiet();
    let first = lease
        .acquire_ai("a1", ConsoleState::ShellIdle, LATER)
        .expect("acquire");
    lease.takeover();
    let second = lease
        .acquire_ai("a2", ConsoleState::ShellIdle, 2 * LATER)
        .expect("acquire again");
    assert!(first.load(Ordering::SeqCst));
    assert!(!second.load(Ordering::SeqCst));
}

#[test]
fn lease_the_system_holds_it_to_send_the_interrupt_of_a_stop() {
    let mut lease = quiet();
    lease
        .acquire_ai("a1", ConsoleState::ShellIdle, LATER)
        .expect("acquire");
    assert_eq!(
        lease.hold_system("stop"),
        Err(ai("a1")),
        "the action ends first"
    );
    lease.release_ai("a1");
    assert_eq!(lease.hold_system("stop"), Ok(()));
    assert_eq!(
        lease.user_key(LATER + 5),
        Err(Holder::System("stop".to_owned()))
    );
    assert!(lease.release_system("stop"));
    assert_eq!(lease.holder(), &Holder::User);
}

// --- keys: the same lease, without the shell prompt (T138) ------------------------

#[test]
fn lease_keys_are_taken_in_any_state_the_policy_accepts_them_in() {
    for state in [
        ConsoleState::Unknown,
        ConsoleState::BootLog,
        ConsoleState::ShellIdle,
        ConsoleState::Pager,
        ConsoleState::Busy,
        ConsoleState::FullscreenTui,
    ] {
        let mut lease = quiet();
        assert!(lease.acquire_ai_keys("k1", LATER).is_ok(), "{state:?}");
        assert_eq!(lease.holder(), &ai("k1"));
    }
}

#[test]
fn lease_keys_still_wait_for_the_person_and_for_other_holders() {
    let mut lease = WriteLease::new();
    lease.user_key(100).expect("the person holds it");
    assert!(matches!(
        lease.acquire_ai_keys("k1", 100 + USER_IDLE_MS - 1),
        Err(Denied::UserTyping { .. })
    ));
    let mut lease = quiet();
    lease
        .acquire_ai("a1", ConsoleState::ShellIdle, LATER)
        .expect("a command holds it");
    assert_eq!(
        lease.acquire_ai_keys("k1", LATER).unwrap_err(),
        Denied::Held(ai("a1"))
    );
}

#[test]
fn lease_a_takeover_stops_keys_like_any_action() {
    let mut lease = quiet();
    let flag = lease.acquire_ai_keys("k1", LATER).expect("keys");
    assert!(!flag.load(Ordering::SeqCst));
    assert_eq!(lease.takeover(), Some(ai("k1")));
    assert!(flag.load(Ordering::SeqCst));
    assert_eq!(lease.holder(), &Holder::User);
}

#[test]
fn lease_typing_quiet_in_counts_down_to_zero_after_a_key() {
    let mut lease = WriteLease::new();
    assert_eq!(lease.typing_quiet_in_ms(0), 0, "no key yet");
    lease.user_key(100).expect("the person holds it");
    assert_eq!(lease.typing_quiet_in_ms(100), USER_IDLE_MS);
    assert_eq!(
        lease.typing_quiet_in_ms(100 + USER_IDLE_MS / 2),
        USER_IDLE_MS - USER_IDLE_MS / 2
    );
    assert_eq!(lease.typing_quiet_in_ms(100 + USER_IDLE_MS), 0);
}
