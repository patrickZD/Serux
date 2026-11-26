//! Tests of the uncommitted-input state (T131, AC-165 second half): when a person
//! has typed something and not pressed Enter, the console is `shell_dirty` and an
//! AI command waits. Only the person's own bytes and the device's output decide
//! this, never anything a model said (RL-04).

use std::sync::Arc;

use serux_transport::ByteLink;
use serux_types::secret::WriteBytes;

use crate::testkit::FakeConsole;
use crate::{ConsoleState, Profile, StateMachine};

/// A machine that is at an idle prompt.
fn idle() -> StateMachine {
    let mut m = StateMachine::new(Profile::linux_posix().expect("profile"));
    m.feed(b"root@thor:~# ", 0);
    assert_eq!(m.state(), ConsoleState::ShellIdle);
    m
}

#[test]
fn dirty_typing_without_enter_makes_the_console_dirty_and_run_command_wait() {
    let mut m = idle();
    assert_eq!(m.user_input(b"ls"), Some(ConsoleState::ShellDirty));
    assert!(m.uncommitted_input());
    let refused = m.state().check_run_command().unwrap_err();
    assert_eq!(refused.state, ConsoleState::ShellDirty);
    assert!(
        refused.waits(),
        "a dirty console is waited for, not refused for good"
    );
}

#[test]
fn dirty_other_refusals_do_not_ask_to_wait() {
    let refused = ConsoleState::Busy.check_run_command().unwrap_err();
    assert!(!refused.waits());
}

#[test]
fn dirty_enter_returns_to_idle_and_the_output_that_follows_is_busy() {
    let mut m = idle();
    m.user_input(b"ls");
    assert_eq!(m.user_input(b"\r"), Some(ConsoleState::ShellIdle));
    assert!(!m.uncommitted_input());
    assert_eq!(m.feed(b"ls\r\nbin  etc\r\n", 10), Some(ConsoleState::Busy));
    assert_eq!(m.feed(b"root@thor:~# ", 20), Some(ConsoleState::ShellIdle));
}

#[test]
fn dirty_the_echo_of_what_was_typed_does_not_change_the_state() {
    let mut m = idle();
    m.user_input(b"ls");
    assert_eq!(m.feed(b"ls", 5), None);
    assert_eq!(m.state(), ConsoleState::ShellDirty);
}

#[test]
fn dirty_deleting_everything_returns_to_idle_and_deleting_part_does_not() {
    let mut m = idle();
    m.user_input(b"abc");
    assert_eq!(m.user_input(b"\x7f"), None);
    assert_eq!(m.user_input(b"\x7f\x08"), Some(ConsoleState::ShellIdle));
    assert_eq!(m.user_input(b"\x7f"), None, "nothing left to delete");
}

#[test]
fn dirty_interrupt_and_kill_line_clear_the_input() {
    for clear in [&b"\x03"[..], b"\x15"] {
        let mut m = idle();
        m.user_input(b"half a command");
        assert_eq!(
            m.user_input(clear),
            Some(ConsoleState::ShellIdle),
            "{clear:?}"
        );
    }
}

#[test]
fn dirty_a_multibyte_character_counts_once() {
    let mut m = idle();
    m.user_input("中".as_bytes());
    assert_eq!(m.user_input(b"\x7f"), Some(ConsoleState::ShellIdle));
}

#[test]
fn dirty_recalling_history_with_the_arrow_keys_fills_the_line() {
    let mut m = idle();
    assert_eq!(m.user_input(b"\x1b[A"), Some(ConsoleState::ShellDirty));
    let mut m = idle();
    assert_eq!(m.user_input(b"\x1bOA"), Some(ConsoleState::ShellDirty));
}

#[test]
fn dirty_moving_the_cursor_adds_nothing() {
    let mut m = idle();
    assert_eq!(m.user_input(b"\x1b[D\x1b[C\x1b[H"), None);
    assert_eq!(m.state(), ConsoleState::ShellIdle);
}

#[test]
fn dirty_tab_on_an_empty_line_adds_nothing() {
    let mut m = idle();
    assert_eq!(m.user_input(b"\t"), None);
    m.user_input(b"l");
    assert_eq!(
        m.user_input(b"\t"),
        None,
        "completion may add text; still dirty"
    );
    assert_eq!(m.state(), ConsoleState::ShellDirty);
}

#[test]
fn dirty_typing_into_a_running_program_or_a_pager_is_not_uncommitted_input() {
    let mut busy = idle();
    busy.feed(b"sleep 5\r\n", 10);
    assert_eq!(busy.state(), ConsoleState::Busy);
    assert_eq!(busy.user_input(b"abc"), None);
    assert!(!busy.uncommitted_input());

    let mut vim = idle();
    vim.feed(b"\x1b[?1049h", 10);
    assert_eq!(vim.user_input(b"ihello"), None);
    vim.feed(b"\x1b[?1049lroot@thor:~# ", 20);
    assert_eq!(vim.state(), ConsoleState::ShellIdle);
}

#[test]
fn dirty_a_prompt_printed_by_the_device_means_the_line_was_cleared() {
    let mut m = idle();
    m.user_input(b"ls");
    assert_eq!(
        m.feed(b"^C\r\nroot@thor:~# ", 5),
        Some(ConsoleState::ShellIdle)
    );
    assert!(!m.uncommitted_input());
    // The count starts again from nothing.
    m.user_input(b"x");
    assert_eq!(m.user_input(b"\x7f"), Some(ConsoleState::ShellIdle));
}

#[test]
fn dirty_a_fake_console_shows_the_whole_round() {
    let console: Arc<FakeConsole> = FakeConsole::new().with_command("uname", "Linux\r\n");
    let mut rx = console.subscribe();
    let mut m = StateMachine::new(Profile::linux_posix().expect("profile"));
    let mut clock = 0;
    let mut pump = |m: &mut StateMachine| {
        while let Ok(chunk) = rx.try_recv() {
            clock += 10;
            m.feed(&chunk.bytes, clock);
        }
    };
    console.show_entry_prompt();
    pump(&mut m);
    assert_eq!(m.state(), ConsoleState::ShellIdle);

    // The person types four characters; the machine hears them before the echo.
    m.user_input(b"unam");
    console
        .write(WriteBytes::Plain(b"unam".to_vec()))
        .expect("write");
    pump(&mut m);
    assert_eq!(m.state(), ConsoleState::ShellDirty);

    m.user_input(b"e\r");
    console
        .write(WriteBytes::Plain(b"e\r".to_vec()))
        .expect("write");
    pump(&mut m);
    assert_eq!(m.state(), ConsoleState::ShellIdle);
}
