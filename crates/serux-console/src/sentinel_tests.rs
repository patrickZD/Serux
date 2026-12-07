//! Tests of the serial sentinel (T132, AC-164, AC-10 Linux part, DESIGN.md 4.7.2):
//! the wrapping of a command, finding its output and exit code in what the shell
//! prints, and a run against the fake console.

use std::sync::Arc;
use std::time::Duration;

use serux_transport::ByteLink;
use serux_types::event::EventType;
use serux_types::status::ActionStatus;

use crate::sentinel::{wrap, Progress, Window, ASYNC_KERNEL_NOTE};
use crate::test_support::{approved, FakeLog};
use crate::testkit::FakeConsole;
use crate::{
    run_serial, Channel, ConsoleState, Holder, Profile, Reject, SerialError, SerialReport,
    SerialRun, WriteLease, MAX_SERIAL_CMD_BYTES, USER_IDLE_MS,
};

const NONCE: &str = "a1b2c3d4";

fn profile() -> Profile {
    Profile::linux_posix().expect("profile")
}

// ---- the wrapped line -------------------------------------------------------

#[test]
fn sentinel_wrap_puts_the_command_between_two_printf_and_keeps_the_leading_space() {
    let line = wrap(&profile(), "uname -a", NONCE).expect("wrap");
    assert!(
        line.starts_with(' '),
        "a leading space keeps it out of the history"
    );
    assert!(line.contains("; uname -a; "));
    assert!(line.contains("__SRX_B_%s__"));
    assert!(line.ends_with("$?"));
}

#[test]
fn sentinel_wrap_never_shows_the_expanded_markers_in_the_echo() {
    let line = wrap(&profile(), "uname -a", NONCE).expect("wrap");
    assert!(!line.contains(&format!("__SRX_B_{NONCE}__")));
    assert!(!line.contains(&format!("__SRX_E_{NONCE}_")));
}

#[test]
fn sentinel_wrap_refuses_a_nonce_that_is_not_letters_and_digits() {
    for bad in ["", "a b", "a'b", "a;b", "a\n"] {
        assert!(wrap(&profile(), "ls", bad).is_err(), "{bad:?}");
    }
}

// ---- finding the output -----------------------------------------------------

fn window() -> Window {
    Window::new(&profile(), NONCE).expect("window")
}

fn finished(w: &mut Window, chunks: &[&str]) -> Option<(String, Option<i32>)> {
    let mut last = Progress::Waiting;
    for chunk in chunks {
        last = w.push(chunk.as_bytes());
    }
    match last {
        Progress::Finished { output, exit_code } => {
            Some((String::from_utf8_lossy(&output).into_owned(), exit_code))
        }
        _ => None,
    }
}

#[test]
fn sentinel_window_output_is_what_lies_between_the_markers() {
    let mut w = window();
    let got = finished(
        &mut w,
        &[&format!(
            " printf '..%s' {NONCE}; ls; printf '..%s' {NONCE} $?\r\n\
             \r\n__SRX_B_{NONCE}__\r\nbin\r\netc\r\n\r\n__SRX_E_{NONCE}_0__\r\nroot@thor:~# "
        )],
    );
    assert_eq!(got, Some(("bin\r\netc\r\n".to_owned(), Some(0))));
}

#[test]
fn sentinel_window_output_without_a_final_newline_loses_nothing() {
    let mut w = window();
    let got = finished(
        &mut w,
        &[&format!(
            "\r\n__SRX_B_{NONCE}__\r\nx\r\n__SRX_E_{NONCE}_0__\r\n"
        )],
    );
    assert_eq!(got.map(|g| g.0), Some("x".to_owned()));
}

#[test]
fn sentinel_window_markers_split_across_chunks_are_found() {
    let mut w = window();
    let whole = format!("\r\n__SRX_B_{NONCE}__\r\nout\r\n\r\n__SRX_E_{NONCE}_7__\r\n");
    let (a, b) = whole.split_at(whole.len() / 2);
    let (c, d) = b.split_at(b.len() / 2);
    let got = finished(&mut w, &[a, c, d]);
    assert_eq!(got, Some(("out\r\n".to_owned(), Some(7))));
}

#[test]
fn sentinel_window_terminal_control_sequences_do_not_hide_the_markers() {
    let mut w = window();
    let got = finished(
        &mut w,
        &[&format!(
            "\x1b[0m\r\n__SRX_B_{NONCE}__\r\n\x1b[32mok\x1b[0m\r\n\r\n__SRX_E_{NONCE}_0__\r\n"
        )],
    );
    assert_eq!(got.map(|g| g.0), Some("ok\r\n".to_owned()));
}

#[test]
fn sentinel_window_a_marker_with_another_nonce_is_only_output() {
    let mut w = window();
    let fake = "\r\n__SRX_E_deadbeef_0__\r\n";
    let got = finished(
        &mut w,
        &[&format!(
            "\r\n__SRX_B_{NONCE}__\r\n{fake}\r\n__SRX_E_{NONCE}_1__\r\n"
        )],
    )
    .expect("finished");
    assert_eq!(got.1, Some(1), "the real end marker decides");
    assert!(
        got.0.contains("deadbeef"),
        "the fake one stays in the output"
    );
}

#[test]
fn sentinel_window_an_end_marker_before_the_begin_marker_is_ignored() {
    let mut w = window();
    assert!(matches!(
        w.push(format!("__SRX_E_{NONCE}_0__\r\n").as_bytes()),
        Progress::Waiting
    ));
}

#[test]
fn sentinel_window_waits_while_the_end_is_missing() {
    let mut w = window();
    assert!(matches!(
        w.push(format!("\r\n__SRX_B_{NONCE}__\r\npartial").as_bytes()),
        Progress::Waiting
    ));
}

#[test]
fn sentinel_window_an_exit_code_that_is_not_a_number_is_not_invented() {
    let mut w = window();
    let got = finished(
        &mut w,
        &[&format!(
            "\r\n__SRX_B_{NONCE}__\r\n\r\n__SRX_E_{NONCE}_99999999999999999999__\r\n"
        )],
    );
    assert_eq!(got.map(|g| g.1), Some(None));
}

#[test]
fn sentinel_window_output_without_bound_is_cut_off() {
    let mut w = window();
    let big = vec![b'x'; 1024 * 1024];
    let mut last = Progress::Waiting;
    for _ in 0..6 {
        last = w.push(&big);
    }
    assert!(matches!(last, Progress::Overflow));
}

// ---- a run against the fake console -----------------------------------------

pub(crate) fn run_options() -> SerialRun<'static> {
    // A second profile is not needed: leak one for the test's static lifetime.
    let profile: &'static Profile = Box::leak(Box::new(profile()));
    SerialRun {
        profile,
        nonce: NONCE,
        timeout: Duration::from_secs(5),
        grace: Duration::from_millis(400),
        takeover: None,
        channel: Channel::Serial,
        sudo: None,
    }
}

async fn run(
    console: &Arc<FakeConsole>,
    log: &FakeLog,
    command: &str,
    options: SerialRun<'_>,
) -> Result<SerialReport, SerialError> {
    run_in_state(console, log, command, ConsoleState::ShellIdle, options).await
}

async fn run_in_state(
    console: &Arc<FakeConsole>,
    log: &FakeLog,
    command: &str,
    state: ConsoleState,
    options: SerialRun<'_>,
) -> Result<SerialReport, SerialError> {
    run_serial(
        approved("act-1", command),
        command,
        state,
        &**console,
        log,
        options,
    )
    .await
}

#[tokio::test]
async fn sentinel_exit_codes_zero_one_and_127_are_read_from_the_end_marker() {
    let console = FakeConsole::new()
        .with_status("true", "", 0)
        .with_status("false", "", 1);
    for (command, status, code) in [
        ("true", ActionStatus::Succeeded, 0),
        ("false", ActionStatus::Failed, 1),
        ("no-such-command", ActionStatus::Failed, 127),
    ] {
        let log = FakeLog::new(None);
        let report = run(&console, &log, command, run_options())
            .await
            .expect(command);
        assert_eq!(report.status, status, "{command}");
        assert_eq!(report.exit_code, Some(code), "{command}");
    }
}

#[tokio::test]
async fn sentinel_a_pipeline_has_the_exit_code_of_its_last_part() {
    let console = FakeConsole::new()
        .with_status("false | true", "", 0)
        .with_status("true | false", "", 1);
    let log = FakeLog::new(None);
    let last_ok = run(&console, &log, "false | true", run_options())
        .await
        .expect("run");
    assert_eq!(last_ok.exit_code, Some(0));
    let last_bad = run(&console, &log, "true | false", run_options())
        .await
        .expect("run");
    assert_eq!(last_bad.exit_code, Some(1));
}

#[tokio::test]
async fn sentinel_the_output_of_the_command_is_returned_clean() {
    let console = FakeConsole::new().with_command("uname -a", "Linux thor 6.1.0 aarch64\r\n");
    let log = FakeLog::new(None);
    let report = run(&console, &log, "uname -a", run_options())
        .await
        .expect("run");
    assert_eq!(report.output, "Linux thor 6.1.0 aarch64\n");
    assert_eq!(report.async_kernel_lines, 0);
}

#[tokio::test]
async fn sentinel_a_wrapped_echo_does_not_confuse_the_markers() {
    let console = FakeConsole::new()
        .with_command("uname -a", "Linux thor\r\n")
        .with_echo_wrap(20);
    let log = FakeLog::new(None);
    let report = run(&console, &log, "uname -a", run_options())
        .await
        .expect("run");
    assert_eq!(report.status, ActionStatus::Succeeded);
    assert_eq!(report.output, "Linux thor\n");
}

#[tokio::test]
async fn sentinel_kernel_timestamp_lines_in_the_window_are_marked() {
    let output = "before\r\n[  123.456789] usb 1-1: new device\r\nafter\r\n";
    let console = FakeConsole::new().with_command("lsusb", output);
    let log = FakeLog::new(None);
    let report = run(&console, &log, "lsusb", run_options())
        .await
        .expect("run");
    assert_eq!(report.async_kernel_lines, 1);
    assert!(report.output.contains(&format!(
        "[  123.456789] usb 1-1: new device{ASYNC_KERNEL_NOTE}"
    )));
    assert!(!report
        .output
        .contains(&format!("before{ASYNC_KERNEL_NOTE}")));
    let finished = log
        .events
        .lock()
        .unwrap()
        .last()
        .cloned()
        .expect("finished");
    assert_eq!(finished.payload["async_kernel_lines"], 1);
}

#[tokio::test]
async fn sentinel_the_audit_holds_the_original_and_the_bytes_that_were_sent() {
    let console = FakeConsole::new().with_command("uname -a", "Linux\r\n");
    let log = FakeLog::new(None);
    run(&console, &log, "uname -a", run_options())
        .await
        .expect("run");
    assert_eq!(
        log.types(),
        vec![
            EventType::ActionApproved,
            EventType::ActionStarted,
            EventType::ActionFinished
        ]
    );
    let events = log.events.lock().unwrap();
    let sent = events[1].payload["sent"].as_str().expect("sent");
    assert!(sent.contains("; uname -a; ") && sent.contains("__SRX_B_%s__"));
    assert_eq!(events[1].payload["rewritten_from"], "uname -a");
    assert_eq!(events[2].payload["status"], "succeeded");
    // What went on the wire is that text plus the profile's line ending.
    let wire = String::from_utf8(console.written()).expect("utf8");
    assert_eq!(wire, format!("{sent}\r"));
}

#[tokio::test]
async fn sentinel_a_console_that_is_not_idle_is_refused_before_anything_is_recorded_or_sent() {
    let console = FakeConsole::new();
    for state in [
        ConsoleState::Busy,
        ConsoleState::ShellDirty,
        ConsoleState::Pager,
        ConsoleState::LoginPrompt,
        ConsoleState::Unknown,
    ] {
        let log = FakeLog::new(None);
        let refused = run_in_state(&console, &log, "ls", state, run_options())
            .await
            .expect_err("refused");
        assert!(
            matches!(&refused, SerialError::NotIdle(n) if n.state == state),
            "{refused:?}"
        );
        assert!(log.types().is_empty());
    }
    assert!(console.written().is_empty());
}

#[tokio::test]
async fn sentinel_a_command_that_fails_the_line_check_is_refused_with_its_reason() {
    let console = FakeConsole::new();
    let cases = [
        ("ls # all", Reject::Comment),
        ("sleep 5 &", Reject::Background),
        ("cat <<EOF", Reject::Heredoc),
        ("echo \\", Reject::Continuation),
        (&*"a".repeat(MAX_SERIAL_CMD_BYTES + 1), Reject::TooLong),
    ];
    for (command, why) in cases {
        let log = FakeLog::new(None);
        let refused = run(&console, &log, command, run_options())
            .await
            .expect_err("refused");
        assert!(
            matches!(&refused, SerialError::Rejected(r) if *r == why),
            "{refused:?}"
        );
        assert!(log.types().is_empty());
    }
    assert!(console.written().is_empty());
}

#[tokio::test]
async fn sentinel_an_unusable_nonce_sends_nothing() {
    let console = FakeConsole::new();
    let log = FakeLog::new(None);
    let options = SerialRun {
        nonce: "bad nonce",
        ..run_options()
    };
    let refused = run(&console, &log, "ls", options)
        .await
        .expect_err("refused");
    assert!(matches!(refused, SerialError::BadNonce));
    assert!(console.written().is_empty());
}

#[tokio::test]
async fn sentinel_without_an_audit_record_the_console_receives_no_byte() {
    for fail_at in [1, 2] {
        let console = FakeConsole::new();
        let log = FakeLog::new(Some(fail_at));
        let refused = run(&console, &log, "ls", run_options())
            .await
            .expect_err("refused");
        assert!(matches!(refused, SerialError::Audit));
        assert!(console.written().is_empty(), "fail_at {fail_at}");
    }
}

#[tokio::test]
async fn sentinel_a_command_that_runs_too_long_is_interrupted_once_and_is_timed_out() {
    let console = FakeConsole::new().with_hang("sleep 600", false);
    let log = FakeLog::new(None);
    let options = SerialRun {
        timeout: Duration::from_millis(200),
        ..run_options()
    };
    let report = run(&console, &log, "sleep 600", options)
        .await
        .expect("run");
    assert_eq!(report.status, ActionStatus::TimedOut);
    assert_eq!(report.reason.as_deref(), Some("timeout"));
    assert_eq!(
        report.exit_code, None,
        "no end marker, no exit code (RL-09)"
    );
    assert!(!report.release_write_lease);
    let wire = console.written();
    assert_eq!(
        wire.iter().filter(|b| **b == 0x03).count(),
        1,
        "one interrupt"
    );
}

// The person and the model must see what a command printed before it was cut off:
// a pager waiting at its prompt, the lines of a `tail` before the timeout. Without it
// the model sees an empty result and decides blind (maintainer 2026-12-04, board
// `systemctl cat` stuck in `less`).
#[tokio::test]
async fn sentinel_what_a_command_printed_before_its_timeout_is_kept() {
    let console = FakeConsole::new().with_hang_output(
        "systemctl cat gdm.service",
        false,
        "# /lib/systemd/system/gdm.service\r\n[Unit]\r\nDescription=GNOME\r\n(END)",
    );
    let log = FakeLog::new(None);
    let options = SerialRun {
        timeout: Duration::from_millis(200),
        ..run_options()
    };
    let report = run(&console, &log, "systemctl cat gdm.service", options)
        .await
        .expect("run");
    assert_eq!(report.status, ActionStatus::TimedOut);
    assert_eq!(report.exit_code, None, "still no exit code (RL-09)");
    assert!(report.output.contains("[Unit]"), "{:?}", report.output);
    assert!(report.output.contains("(END)"), "{:?}", report.output);
    let finished = log
        .events
        .lock()
        .unwrap()
        .last()
        .cloned()
        .expect("finished");
    assert_eq!(finished.payload["output_bytes"], report.output.len() as u64);
}

#[tokio::test]
async fn sentinel_what_a_stuck_command_printed_is_kept_when_the_prompt_never_comes_back() {
    let console = FakeConsole::new().with_hang_output("stuck", true, "half a line");
    let log = FakeLog::new(None);
    let options = SerialRun {
        timeout: Duration::from_millis(150),
        grace: Duration::from_millis(150),
        ..run_options()
    };
    let report = run(&console, &log, "stuck", options).await.expect("run");
    assert_eq!(report.reason.as_deref(), Some("no_prompt_after_interrupt"));
    assert!(report.output.contains("half a line"), "{:?}", report.output);
}

#[tokio::test]
async fn sentinel_what_came_before_the_cable_was_pulled_is_kept() {
    let console = FakeConsole::new().with_hang_output("slow", false, "first part");
    let log = FakeLog::new(None);
    let options = SerialRun {
        timeout: Duration::from_secs(5),
        ..run_options()
    };
    let pull = {
        let console = console.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            console.disconnect();
        })
    };
    let report = run(&console, &log, "slow", options).await.expect("run");
    pull.await.expect("task");
    assert_eq!(report.reason.as_deref(), Some("link_closed"));
    assert!(report.output.contains("first part"), "{:?}", report.output);
}

#[tokio::test]
async fn sentinel_a_console_that_does_not_come_back_is_unknown_and_gives_the_lease_back() {
    let console = FakeConsole::new().with_hang("stuck", true);
    let log = FakeLog::new(None);
    let options = SerialRun {
        timeout: Duration::from_millis(150),
        grace: Duration::from_millis(250),
        ..run_options()
    };
    let report = run(&console, &log, "stuck", options).await.expect("run");
    assert_eq!(report.status, ActionStatus::Unknown);
    assert_eq!(report.reason.as_deref(), Some("no_prompt_after_interrupt"));
    assert!(report.release_write_lease);
    let finished = log
        .events
        .lock()
        .unwrap()
        .last()
        .cloned()
        .expect("finished");
    assert_eq!(finished.payload["status"], "unknown");
}

#[tokio::test]
async fn sentinel_a_cable_pulled_during_the_run_is_unknown() {
    let console = FakeConsole::new().with_hang("slow", false);
    let log = FakeLog::new(None);
    let options = SerialRun {
        timeout: Duration::from_secs(5),
        ..run_options()
    };
    let pull = {
        let console = console.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            console.disconnect();
        })
    };
    let report = run(&console, &log, "slow", options).await.expect("run");
    pull.await.expect("task");
    assert_eq!(report.status, ActionStatus::Unknown);
    assert_eq!(report.reason.as_deref(), Some("link_closed"));
    assert!(report.release_write_lease);
}

/// A link whose first write is refused by the port while the link stays open, as a write
/// time-out on a busy serial line does. Later writes go through and are kept.
struct StalledOnce {
    inner: Arc<FakeConsole>,
    refused: std::sync::atomic::AtomicBool,
    sent: std::sync::Mutex<Vec<Vec<u8>>>,
}

impl ByteLink for StalledOnce {
    fn write(
        &self,
        bytes: serux_types::secret::WriteBytes,
    ) -> Result<(), serux_transport::LinkError> {
        use std::sync::atomic::Ordering;
        if !self.refused.swap(true, Ordering::SeqCst) {
            return Err(serux_transport::LinkError::Io(
                "the port took no data".into(),
            ));
        }
        self.sent.lock().unwrap().push(bytes.as_slice().to_vec());
        self.inner.write(bytes)
    }
    fn subscribe(&self) -> tokio::sync::broadcast::Receiver<serux_transport::RxChunk> {
        self.inner.subscribe()
    }
    fn state(&self) -> serux_transport::LinkState {
        self.inner.state()
    }
}

// A write the port refused is not a closed link: the link is open and the next command
// works. It is told apart so the person is not sent looking for a cable, and the line is
// cleared because part of the command may already be on it (2026-12-04, board with a
// camera node printing all the time).
#[tokio::test]
async fn sentinel_a_refused_write_is_write_failed_not_link_closed_and_the_line_is_cleared() {
    let link = StalledOnce {
        inner: FakeConsole::new().with_command("ls", ""),
        refused: false.into(),
        sent: Default::default(),
    };
    let log = FakeLog::new(None);
    let report = run_serial(
        approved("act-1", "ls"),
        "ls",
        ConsoleState::ShellIdle,
        &link,
        &log,
        run_options(),
    )
    .await
    .expect("run");
    assert_eq!(report.status, ActionStatus::Unknown);
    assert_eq!(report.reason.as_deref(), Some("write_failed"));
    assert!(report.release_write_lease);
    let sent = link.sent.lock().unwrap().clone();
    assert_eq!(sent, vec![b"".to_vec()], "one interrupt, nothing else");
}

#[test]
fn sentinel_the_link_trait_is_all_the_executor_needs() {
    fn takes(_: &dyn ByteLink) {}
    takes(&*FakeConsole::new());
}

#[tokio::test]
async fn sentinel_takeover_ends_the_run_at_once_without_sending_anything_more() {
    let console = FakeConsole::new().with_hang("sleep 600", false);
    let log = FakeLog::new(None);
    let mut lease = WriteLease::new();
    let flag = lease
        .acquire_ai("act-1", ConsoleState::ShellIdle, 10 * USER_IDLE_MS)
        .expect("lease");
    let lease = std::sync::Arc::new(std::sync::Mutex::new(lease));
    let options = SerialRun {
        takeover: Some(flag),
        ..run_options()
    };
    let take = {
        let lease = lease.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            lease.lock().unwrap().takeover()
        })
    };
    let begun = std::time::Instant::now();
    let report = run(&console, &log, "sleep 600", options)
        .await
        .expect("run");
    let took = begun.elapsed();
    assert_eq!(
        take.await.expect("task"),
        Some(Holder::AiAction("act-1".to_owned()))
    );
    assert!(
        took < Duration::from_millis(100 + 200),
        "takeover took {took:?} to end the run"
    );
    assert_eq!(report.status, ActionStatus::Unknown);
    assert_eq!(report.reason.as_deref(), Some("taken_over"));
    assert_eq!(report.exit_code, None);
    assert!(!report.release_write_lease, "the person already has it");
    assert!(
        !console.written().contains(&0x03),
        "no interrupt unless the person asks"
    );
    let finished = log
        .events
        .lock()
        .unwrap()
        .last()
        .cloned()
        .expect("finished");
    assert_eq!(finished.payload["status"], "unknown");
}

#[tokio::test]
async fn sentinel_a_takeover_before_the_first_byte_cancels_the_action() {
    let console = FakeConsole::new();
    let log = FakeLog::new(None);
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let options = SerialRun {
        takeover: Some(flag),
        ..run_options()
    };
    let refused = run(&console, &log, "ls", options)
        .await
        .expect_err("cancelled");
    assert!(matches!(refused, SerialError::Cancelled));
    assert!(console.written().is_empty());
    assert!(log.types().is_empty());
}

#[tokio::test]
async fn sentinel_the_report_says_which_channel_the_command_ran_on() {
    let console = FakeConsole::new().with_command("uname -a", "Linux\r\n");
    let log = FakeLog::new(None);
    let serial = run(&console, &log, "uname -a", run_options())
        .await
        .expect("run");
    assert_eq!(
        serial.channel,
        Channel::Serial,
        "the default is the serial line"
    );

    let terminal = SerialRun {
        channel: Channel::Terminal,
        ..run_options()
    };
    let on_ssh = run(&console, &log, "uname -a", terminal)
        .await
        .expect("run");
    assert_eq!(on_ssh.channel, Channel::Terminal);
    assert_eq!(on_ssh.status, ActionStatus::Succeeded);
    assert_eq!(
        on_ssh.output, "Linux\n",
        "same markers, same output on either channel"
    );
}

/// When a device reboots during command execution, boot log output appears on the
/// serial line. The sentinel wait detects the BootLog state via its internal state
/// machine and returns early instead of waiting for the full timeout (RL-09).
#[tokio::test]
async fn sentinel_boot_log_during_wait_returns_reboot_detected() {
    // A command that hangs forever (simulates `reboot` — the shell never comes back).
    let console = FakeConsole::new().with_hang("reboot", true);
    let log = FakeLog::new(None);
    let options = SerialRun {
        timeout: Duration::from_secs(30),
        ..run_options()
    };
    // After a short delay, push boot log bytes as if the device restarted.
    let boot = {
        let console = console.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            console.boot();
        })
    };
    let before = std::time::Instant::now();
    let report = run(&console, &log, "reboot", options).await.expect("run");
    boot.await.expect("task");
    let elapsed = before.elapsed();
    assert_eq!(report.status, ActionStatus::Unknown);
    assert_eq!(report.reason.as_deref(), Some("reboot_detected"));
    assert_eq!(
        report.exit_code, None,
        "no end marker, no exit code (RL-09)"
    );
    assert!(report.release_write_lease, "lease released for login");
    // The key point: it finished well before the 30 s timeout.
    assert!(
        elapsed < Duration::from_secs(5),
        "should return early, not wait for timeout; took {elapsed:?}"
    );
    // Audit: action.finished was written.
    let finished = log
        .events
        .lock()
        .unwrap()
        .iter()
        .find(|e| e.event_type == EventType::ActionFinished)
        .cloned()
        .expect("action.finished recorded");
    assert_eq!(finished.payload["status"], "unknown");
    assert_eq!(finished.payload["reason"], "reboot_detected");
}

/// A board that keeps printing driver lines with kernel timestamps while a command
/// runs is not rebooting: the command still ends with its marker and its exit code.
#[tokio::test]
async fn sentinel_async_kernel_lines_during_a_command_are_not_a_reboot() {
    let console = FakeConsole::new().with_command("brctl show", "bridge name\r\nbr0\r\n");
    let log = FakeLog::new(None);
    // Driver noise that arrives on its own, between the command and its output.
    let noise = {
        let console = console.clone();
        tokio::spawn(async move {
            for n in 0..3 {
                tokio::time::sleep(Duration::from_millis(1)).await;
                console.say(&format!(
                    "[ 2090.76{n}] [schedu][0x7c9e7bd4] wlan: [2039:E:QDF] qdf_mc_timer_start\r\n"
                ));
            }
        })
    };
    let report = run(&console, &log, "brctl show", run_options())
        .await
        .expect("run");
    noise.await.expect("task");
    assert_eq!(report.status, ActionStatus::Succeeded, "{report:?}");
    assert_eq!(report.exit_code, Some(0));
    assert_ne!(report.reason.as_deref(), Some("reboot_detected"));
}

/// Session 20261207-024258: a command that has printed nothing yet and meets one
/// asynchronous kernel line (uptime 2090 s) is still running, not rebooting.
#[tokio::test]
async fn sentinel_lone_late_kernel_line_is_not_a_reboot() {
    let console = FakeConsole::new().with_hang("reboot", true);
    let log = FakeLog::new(None);
    let options = SerialRun {
        timeout: Duration::from_millis(800),
        ..run_options()
    };
    let noise = {
        let console = console.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            console.say("[ 2090.764768] [schedu][0x7c9e7bd4] wlan: [2039:E:QDF]\r\n");
        })
    };
    let report = run(&console, &log, "reboot", options).await.expect("run");
    noise.await.expect("task");
    assert_ne!(
        report.reason.as_deref(),
        Some("reboot_detected"),
        "{report:?}"
    );
}
