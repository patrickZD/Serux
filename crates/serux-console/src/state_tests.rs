//! Tests of the console state machine (T130, AC-165, DESIGN.md 4.6.3): recorded
//! output is replayed and the states must match the ones a person marked, and
//! `run_command` is only taken in `shell_idle`.

use serde_json::Value;

use crate::{ConsoleState, NotIdle, Profile, StateMachine, STATE_TIMEOUT_MS};

fn machine() -> StateMachine {
    StateMachine::new(Profile::linux_posix().expect("profile"))
}

fn name_of(state: ConsoleState) -> &'static str {
    state.as_str()
}

/// Replay a fixture: each `rx` line is fed as one chunk, each `expect` line is the
/// state a person marked at that point. Returns the states seen at the marks.
fn replay(fixture: &str) -> Vec<String> {
    let mut m = machine();
    let mut now = 0;
    let mut seen = Vec::new();
    for (n, line) in fixture.lines().enumerate() {
        let v: Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("line {}: {e}", n + 1));
        if let Some(rx) = v.get("rx").and_then(Value::as_str) {
            now += 50;
            m.feed(rx.as_bytes(), now);
        } else if let Some(want) = v.get("expect").and_then(Value::as_str) {
            assert_eq!(name_of(m.state()), want, "fixture line {}", n + 1);
            seen.push(want.to_owned());
        }
    }
    seen
}

#[test]
fn state_replay_boot_login_and_shell() {
    let seen = replay(include_str!(
        "../../../tests/fixtures/console/boot-login-shell.jsonl"
    ));
    assert_eq!(seen.first().map(String::as_str), Some("unknown"));
    assert_eq!(seen.last().map(String::as_str), Some("shell_idle"));
    for needed in ["boot_log", "login_prompt", "credential_prompt", "busy"] {
        assert!(seen.iter().any(|s| s == needed), "{needed} never seen");
    }
}

#[test]
fn state_replay_pager_beats_the_timestamps_on_its_page() {
    replay(include_str!("../../../tests/fixtures/console/pager.jsonl"));
}

#[test]
fn state_replay_vim_is_fullscreen_and_leaving_it_is_busy_until_the_prompt() {
    replay(include_str!("../../../tests/fixtures/console/vim.jsonl"));
}

#[test]
fn state_starts_unknown_and_stays_so_without_a_feature() {
    let mut m = machine();
    assert_eq!(m.state(), ConsoleState::Unknown);
    assert_eq!(m.feed(b"some text with no feature\r\n", 10), None);
    assert_eq!(m.state(), ConsoleState::Unknown);
}

#[test]
fn state_feed_reports_a_change_and_only_a_change() {
    let mut m = machine();
    assert_eq!(m.feed(b"root@thor:~# ", 1), Some(ConsoleState::ShellIdle));
    assert_eq!(m.feed(b"", 2), None);
    assert_eq!(
        m.feed(b"\x1b[0m", 3),
        None,
        "control bytes alone change nothing"
    );
}

#[test]
fn state_a_prompt_split_across_chunks_is_found_when_it_is_whole() {
    let mut m = machine();
    assert_eq!(m.feed(b"root@th", 1), None);
    assert_eq!(m.feed(b"or:~# ", 2), Some(ConsoleState::ShellIdle));
}

#[test]
fn state_a_prompt_redrawn_with_carriage_return_is_still_a_prompt() {
    let mut m = machine();
    m.feed(b"root@thor:~# ls", 1);
    assert_eq!(m.state(), ConsoleState::Unknown);
    assert_eq!(m.feed(b"\rroot@thor:~# ", 2), Some(ConsoleState::ShellIdle));
}

#[test]
fn state_backspace_removes_the_last_character_of_the_line() {
    let mut m = machine();
    m.feed(b"root@thor:~# x", 1);
    assert_eq!(m.feed(b"\x08\x1b[K", 2), Some(ConsoleState::ShellIdle));
}

#[test]
fn state_the_alternate_screen_sequence_split_across_chunks_is_found() {
    let mut m = machine();
    m.feed(b"root@thor:~# ", 1);
    assert_eq!(m.feed(b"\x1b[?10", 2), None);
    assert_eq!(m.feed(b"49h", 3), Some(ConsoleState::FullscreenTui));
}

#[test]
fn state_the_older_alternate_screen_codes_count_too() {
    for enter in ["\x1b[?47h", "\x1b[?1047h"] {
        let mut m = machine();
        m.feed(b"root@thor:~# ", 1);
        m.feed(enter.as_bytes(), 2);
        assert_eq!(m.state(), ConsoleState::FullscreenTui, "{enter:?}");
    }
}

#[test]
fn state_silence_during_boot_goes_back_to_unknown_after_the_timeout() {
    let mut m = machine();
    m.feed(b"[    0.000000] Booting Linux\r\n", 1_000);
    assert_eq!(m.state(), ConsoleState::BootLog);
    assert_eq!(m.tick(1_000 + STATE_TIMEOUT_MS - 1), None);
    assert_eq!(
        m.tick(1_000 + STATE_TIMEOUT_MS),
        Some(ConsoleState::Unknown)
    );
}

#[test]
fn state_a_long_command_in_silence_stays_busy() {
    let mut m = machine();
    m.feed(b"root@thor:~# ", 0);
    m.feed(b"sleep 600\r\n", 10);
    assert_eq!(m.state(), ConsoleState::Busy);
    assert_eq!(m.tick(10 + 10 * STATE_TIMEOUT_MS), None);
    assert_eq!(m.state(), ConsoleState::Busy);
}

#[test]
fn state_a_line_without_end_cannot_grow_without_bound() {
    let mut m = machine();
    m.feed(&vec![b'a'; 1_000_000], 1);
    assert_eq!(m.feed(b"root@thor:~# ", 2), Some(ConsoleState::ShellIdle));
}

#[test]
fn state_run_command_is_taken_in_shell_idle_only() {
    for state in [
        ConsoleState::Unknown,
        ConsoleState::BootLog,
        ConsoleState::LoginPrompt,
        ConsoleState::CredentialPrompt,
        ConsoleState::ShellDirty,
        ConsoleState::Pager,
        ConsoleState::Busy,
        ConsoleState::FullscreenTui,
    ] {
        assert_eq!(
            state.check_run_command(),
            Err(NotIdle { state }),
            "{state:?}"
        );
    }
    assert_eq!(ConsoleState::ShellIdle.check_run_command(), Ok(()));
}

#[test]
fn state_the_nine_states_use_the_names_of_the_design() {
    let all = [
        (ConsoleState::Unknown, "unknown"),
        (ConsoleState::BootLog, "boot_log"),
        (ConsoleState::LoginPrompt, "login_prompt"),
        (ConsoleState::CredentialPrompt, "credential_prompt"),
        (ConsoleState::ShellIdle, "shell_idle"),
        (ConsoleState::ShellDirty, "shell_dirty"),
        (ConsoleState::Pager, "pager"),
        (ConsoleState::Busy, "busy"),
        (ConsoleState::FullscreenTui, "fullscreen_tui"),
    ];
    for (state, name) in all {
        assert_eq!(state.as_str(), name);
    }
}

/// Session 20261207-032330: after login the board prints async kernel driver lines
/// (wlan, cnss). The state must stay shell_idle, not flip to busy.
#[test]
fn state_async_kernel_lines_after_a_prompt_stay_idle() {
    let mut m = machine();
    // Arrive at the prompt.
    m.feed(b"user@ms-1826:~$ ", 0);
    assert_eq!(m.state(), ConsoleState::ShellIdle);
    // Async wlan driver line arrives on the same screen line as the prompt.
    m.feed(
        b"[ 2090.764768] [schedu][0x7c9e7bd4][01:35:24.902571] wlan: [2039:E:QDF]\r\n",
        100,
    );
    assert_eq!(
        m.state(),
        ConsoleState::ShellIdle,
        "one kernel line must not flip idle to busy"
    );
    // Multiple lines in one chunk.
    m.feed(
        b"[   17.450299] cnss: mhi_reg_write_remap ioaddr 00000000da58851b\r\n\
          [   17.450301] cnss: mhi_reg_write_remap ioaddr 00000000da58851b\r\n",
        200,
    );
    assert_eq!(
        m.state(),
        ConsoleState::ShellIdle,
        "multiple kernel lines must not flip idle to busy"
    );
}

/// A real command output after the prompt is still detected as busy.
#[test]
fn state_non_kernel_output_after_prompt_is_busy() {
    let mut m = machine();
    m.feed(b"user@ms-1826:~$ ", 0);
    assert_eq!(m.state(), ConsoleState::ShellIdle);
    m.feed(b"some command output\r\n", 100);
    assert_eq!(m.state(), ConsoleState::Busy);
}
