use serux_agent::actions::Rejection;
use serux_agent::tools::KeysArg;
use serux_console::ConsoleState;
use serux_policy::{KeyRefusal, KeyState};
use serux_types::risk::Risk;

use super::{key_bytes, key_state, keys_risk, refuse_keys, wait_rejection};

#[test]
fn every_name_the_model_may_use_is_a_key_the_policy_knows_and_has_bytes_for() {
    // The two lists live in different crates; this keeps them from drifting.
    for name in serux_agent::tools::KEY_NAMES {
        let key = serux_policy::parse_key(name).unwrap_or_else(|| panic!("{name} is unknown"));
        assert_eq!(key.name(), name);
        assert!(!key.bytes().is_empty(), "{name} has no bytes");
    }
}

#[test]
fn named_keys_become_the_bytes_a_terminal_sends_in_order() {
    let named = KeysArg::Named(vec!["up".into(), "enter".into(), "f5".into()]);
    let (bytes, shown) = key_bytes(&named).expect("known names");
    assert_eq!(bytes, b"\x1b[A\r\x1b[15~");
    assert_eq!(shown, "up enter f5");
}

#[test]
fn text_is_sent_as_it_is_and_shown_as_it_is() {
    let (bytes, shown) = key_bytes(&KeysArg::Text("root".into())).expect("text");
    assert_eq!(bytes, b"root");
    assert_eq!(shown, "root");
}

#[test]
fn an_unknown_name_is_refused_even_though_the_loop_checked_it_already() {
    let named = KeysArg::Named(vec!["ctrl_d".into()]);
    assert!(key_bytes(&named).is_none());
}

#[test]
fn every_console_state_has_a_key_state_and_nothing_is_lost_on_the_way() {
    use ConsoleState as C;
    use KeyState as K;
    for (state, want) in [
        (C::Unknown, K::Unknown),
        (C::BootLog, K::BootLog),
        (C::LoginPrompt, K::LoginPrompt),
        (C::CredentialPrompt, K::CredentialPrompt),
        (C::ShellIdle, K::ShellIdle),
        (C::ShellDirty, K::ShellDirty),
        (C::Pager, K::Pager),
        (C::Busy, K::Busy),
        (C::FullscreenTui, K::FullscreenTui),
    ] {
        assert_eq!(key_state(state), want, "{state:?}");
    }
}

#[test]
fn the_level_of_keys_comes_from_the_policy_for_the_state_the_console_is_in() {
    let q = KeysArg::Named(vec!["q".into()]);
    assert_eq!(keys_risk(&q, ConsoleState::Pager), Ok(Risk::R0));
    assert_eq!(keys_risk(&q, ConsoleState::ShellIdle), Ok(Risk::R1));
    let text = KeysArg::Text("ls".into());
    assert_eq!(keys_risk(&text, ConsoleState::ShellIdle), Ok(Risk::U));
    let danger = KeysArg::Text("rm -rf /".into());
    assert_eq!(keys_risk(&danger, ConsoleState::Busy), Ok(Risk::R3));
}

#[test]
fn refusals_of_the_policy_have_the_model_facing_names() {
    assert_eq!(
        refuse_keys(KeyRefusal::State(KeyState::LoginPrompt)),
        Rejection::ConsoleState("login_prompt".into())
    );
    assert_eq!(
        refuse_keys(KeyRefusal::State(KeyState::CredentialPrompt)),
        Rejection::ConsoleState("credential_prompt".into())
    );
    assert_eq!(
        refuse_keys(KeyRefusal::State(KeyState::ShellDirty)),
        Rejection::ConsoleState("shell_dirty".into())
    );
    assert!(matches!(
        refuse_keys(KeyRefusal::Text),
        Rejection::SingleLine(_)
    ));
    assert!(matches!(
        refuse_keys(KeyRefusal::Empty),
        Rejection::SingleLine(_)
    ));
}

#[test]
fn a_bad_pattern_is_the_models_to_fix() {
    assert_eq!(
        wait_rejection(&serux_console::WaitError::BadPattern),
        Rejection::BadPattern
    );
}

#[test]
fn the_waits_end_reasons_are_named() {
    use serux_console::WaitEnd as E;
    for (end, name) in [
        (E::Matched, "matched"),
        (E::Quiet, "quiet"),
        (E::TimedOut, "timed_out"),
        (E::TakenOver, "taken_over"),
        (E::LinkClosed, "link_closed"),
    ] {
        assert_eq!(super::wait_end_name(end), name);
    }
}
