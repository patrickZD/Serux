//! The risk of `send_keys` by console state (DESIGN.md 4.6.3, 4.8.2; matrix
//! approved 2026-11-27). Every cell of the matrix has a case.

use serux_types::risk::Risk;

use crate::keys::{
    classify_keys, parse_key, Key, KeyInput, KeyRefusal, KeyState, MAX_FUNCTION_KEY,
};

const USABLE: [KeyState; 7] = [
    KeyState::Unknown,
    KeyState::BootLog,
    KeyState::BootloaderIdle,
    KeyState::UefiShellIdle,
    KeyState::ShellIdle,
    KeyState::McuIdle,
    KeyState::Busy,
];

const NAMED: [Key; 7] = [
    Key::Enter,
    Key::CtrlC,
    Key::Esc,
    Key::Q,
    Key::Up,
    Key::Down,
    Key::Right,
];

fn risk_of(keys: &[Key], state: KeyState) -> Risk {
    classify_keys(KeyInput::Keys(keys), state).expect("accepted")
}

#[test]
fn a_named_key_is_r1_in_every_usable_state() {
    for state in USABLE {
        for key in NAMED {
            assert_eq!(risk_of(&[key], state), Risk::R1, "{key:?} in {state:?}");
        }
    }
}

#[test]
fn q_at_a_pager_is_the_only_r0() {
    assert_eq!(risk_of(&[Key::Q], KeyState::Pager), Risk::R0);
    for key in [Key::Enter, Key::CtrlC, Key::Esc, Key::Up, Key::Down] {
        assert_eq!(risk_of(&[key], KeyState::Pager), Risk::R1, "{key:?}");
    }
    // Everywhere else q is just a key.
    assert_eq!(risk_of(&[Key::Q], KeyState::ShellIdle), Risk::R1);
}

#[test]
fn a_function_key_is_u_wherever_it_is_accepted() {
    for state in USABLE.into_iter().chain([KeyState::Pager]) {
        assert_eq!(risk_of(&[Key::F(1)], state), Risk::U, "{state:?}");
        assert_eq!(risk_of(&[Key::F(12)], state), Risk::U, "{state:?}");
    }
}

#[test]
fn a_full_screen_program_makes_every_key_u() {
    for key in NAMED {
        assert_eq!(risk_of(&[key], KeyState::FullscreenTui), Risk::U, "{key:?}");
    }
    assert_eq!(risk_of(&[Key::Q], KeyState::FullscreenTui), Risk::U);
}

#[test]
fn a_sequence_takes_the_highest_level_of_its_keys() {
    assert_eq!(risk_of(&[Key::Q, Key::Enter], KeyState::Pager), Risk::R1);
    assert_eq!(risk_of(&[Key::Up, Key::F(2)], KeyState::ShellIdle), Risk::U);
    assert_eq!(risk_of(&[Key::Q, Key::Q], KeyState::Pager), Risk::R0);
}

#[test]
fn some_states_take_no_keys_at_all() {
    for state in [
        KeyState::LoginPrompt,
        KeyState::CredentialPrompt,
        KeyState::ShellDirty,
    ] {
        assert_eq!(
            classify_keys(KeyInput::Keys(&[Key::Enter]), state),
            Err(KeyRefusal::State(state))
        );
        assert_eq!(
            classify_keys(KeyInput::Text("ls"), state),
            Err(KeyRefusal::State(state))
        );
    }
}

#[test]
fn no_keys_is_refused() {
    assert_eq!(
        classify_keys(KeyInput::Keys(&[]), KeyState::ShellIdle),
        Err(KeyRefusal::Empty)
    );
    assert_eq!(
        classify_keys(KeyInput::Text(""), KeyState::ShellIdle),
        Err(KeyRefusal::Empty)
    );
}

#[test]
fn text_is_at_least_u_and_never_lower_than_what_it_would_be_as_a_command() {
    for state in USABLE {
        let got = classify_keys(KeyInput::Text("ls"), state).expect("text");
        assert_eq!(got, Risk::U, "{state:?}");
    }
    // As a command this is R3; typed into a prompt it is no less.
    assert_eq!(
        classify_keys(KeyInput::Text("rm -rf /"), KeyState::ShellIdle),
        Ok(Risk::R3)
    );
    assert_eq!(
        classify_keys(KeyInput::Text("reboot"), KeyState::Busy),
        Ok(Risk::R2)
    );
    assert_eq!(
        classify_keys(KeyInput::Text("ls"), KeyState::FullscreenTui),
        Ok(Risk::U)
    );
}

#[test]
fn text_with_a_line_break_or_a_control_character_is_refused() {
    for text in ["ls\n", "ls\r", "a\u{1b}[A", "a\u{0}b", "a\u{3}"] {
        assert_eq!(
            classify_keys(KeyInput::Text(text), KeyState::ShellIdle),
            Err(KeyRefusal::Text),
            "{text:?}"
        );
    }
    // A tab is text.
    assert!(classify_keys(KeyInput::Text("a\tb"), KeyState::ShellIdle).is_ok());
}

#[test]
fn key_names_round_trip_and_only_the_fixed_set_parses() {
    for key in NAMED {
        assert_eq!(parse_key(&key.name()), Some(key));
    }
    for n in 1..=MAX_FUNCTION_KEY {
        let name = format!("f{n}");
        assert_eq!(parse_key(&name), Some(Key::F(n)));
        assert_eq!(Key::F(n).name(), name);
    }
    for bad in [
        "f0", "f13", "F1", "Enter", "ctrl_d", "left ", "", "ctrl-c", "f01",
    ] {
        assert_eq!(parse_key(bad), None, "{bad:?}");
    }
    assert_eq!(parse_key("left"), Some(Key::Left));
}

#[test]
fn each_key_has_the_bytes_a_terminal_sends() {
    assert_eq!(Key::Enter.bytes(), b"\r");
    assert_eq!(Key::CtrlC.bytes(), b"\x03");
    assert_eq!(Key::Esc.bytes(), b"\x1b");
    assert_eq!(Key::Q.bytes(), b"q");
    assert_eq!(Key::Up.bytes(), b"\x1b[A");
    assert_eq!(Key::Down.bytes(), b"\x1b[B");
    assert_eq!(Key::Right.bytes(), b"\x1b[C");
    assert_eq!(Key::Left.bytes(), b"\x1b[D");
    assert_eq!(Key::F(1).bytes(), b"\x1bOP");
    assert_eq!(Key::F(5).bytes(), b"\x1b[15~");
    assert_eq!(Key::F(12).bytes(), b"\x1b[24~");
}
