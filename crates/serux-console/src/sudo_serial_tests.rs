//! `sudo` on a serial console (DESIGN.md 4.8.5, ADR-0058 D3, D4, D7, T176).
//!
//! The password goes out only when the prompt that this action made sudo print
//! shows up, only after `credential.filled` is on record, and only on a console
//! that does not echo it. The console is the fake one, with a `sudo` that asks.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serux_transport::ssh::SecretFuture;
use serux_types::event::EventType;
use serux_types::status::ActionStatus;

use crate::sentinel_tests::run_options;
use crate::sudo::password_line;
use crate::test_support::{approved, FakeLog};
use crate::testkit::FakeConsole;
use crate::{run_serial, SerialReport, SerialSudo};

const PASSWORD: &str = "canary-pw-93f1";

/// What a run on a console that wants `password` ends with, and how many times the
/// password source was asked.
async fn run_sudo(
    console: &Arc<FakeConsole>,
    log: &FakeLog,
    command: &str,
    password: Option<&'static str>,
) -> (SerialReport, u32) {
    let asked = Arc::new(AtomicU32::new(0));
    let counter = asked.clone();
    let mut source = move || -> SecretFuture {
        counter.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { password.map(|p| password_line(p.as_bytes())) })
    };
    let options = crate::SerialRun {
        sudo: Some(SerialSudo {
            nonce: "sd9f3a",
            credential_ref: "cred://thor/login",
            password: &mut source,
        }),
        ..run_options()
    };
    let report = run_serial(
        approved("act-1", command),
        command,
        crate::ConsoleState::ShellIdle,
        &**console,
        log,
        options,
    )
    .await
    .expect("ran");
    (report, asked.load(Ordering::SeqCst))
}

fn written_text(console: &FakeConsole) -> String {
    String::from_utf8_lossy(&console.written()).into_owned()
}

#[tokio::test]
async fn serial_sudo_fills_the_password_at_its_own_prompt_and_reports_the_exit_code() {
    let console = FakeConsole::new()
        .with_sudo(PASSWORD)
        .with_command("dmesg", "[    0.1] boot\r\n");
    let log = FakeLog::new(None);

    let (report, asked) = run_sudo(&console, &log, "sudo dmesg", Some(PASSWORD)).await;

    assert_eq!(report.status, ActionStatus::Succeeded, "{report:?}");
    assert_eq!(report.exit_code, Some(0));
    assert!(report.output.contains("boot"), "{}", report.output);
    assert_eq!(asked, 1, "asked once, at the one prompt");
    assert_eq!(
        written_text(&console).matches(PASSWORD).count(),
        1,
        "the password is written once"
    );
}

#[tokio::test]
async fn serial_sudo_records_the_fill_before_the_password_goes_out_and_never_records_the_password()
{
    let console = FakeConsole::new()
        .with_sudo(PASSWORD)
        .with_command("id", "uid=0(root)\r\n");
    let log = FakeLog::new(None);

    let _ = run_sudo(&console, &log, "sudo id", Some(PASSWORD)).await;

    let types = log.types();
    let filled = types
        .iter()
        .position(|t| *t == EventType::CredentialFilled)
        .expect("credential.filled");
    let started = types
        .iter()
        .position(|t| *t == EventType::ActionStarted)
        .expect("action.started");
    assert!(started < filled, "filled after the command went out");
    let events = log.events.lock().unwrap();
    let all = format!("{:?}", *events);
    assert!(
        !all.contains(PASSWORD),
        "RL-03: the audit holds no password"
    );
    let fill = &events[filled];
    assert_eq!(fill.payload["purpose"], "serial_sudo");
    assert_eq!(fill.payload["credential_ref"], "cred://thor/login");
}

#[tokio::test]
async fn serial_sudo_does_not_take_the_echo_of_its_own_line_for_the_prompt() {
    // A console that echoes the typed line shows `%s` where the nonce goes. If the whole
    // marker were in the line, the echo would be taken for the prompt and the password
    // written before sudo asked for it.
    let console = FakeConsole::new()
        .with_sudo(PASSWORD)
        .with_command("id", "uid=0(root)\r\n")
        .with_echo_wrap(40);
    let log = FakeLog::new(None);

    let (report, asked) = run_sudo(&console, &log, "sudo id", Some(PASSWORD)).await;

    assert_eq!(asked, 1);
    assert_eq!(report.status, ActionStatus::Succeeded, "{report:?}");
}

#[tokio::test]
async fn serial_sudo_with_a_wrong_password_stops_at_the_second_prompt_and_does_not_retry() {
    let console = FakeConsole::new()
        .with_sudo(PASSWORD)
        .with_command("id", "uid=0(root)\r\n");
    let log = FakeLog::new(None);

    let (report, asked) = run_sudo(&console, &log, "sudo id", Some("wrong")).await;

    assert_eq!(report.status, ActionStatus::Failed);
    assert_eq!(report.reason.as_deref(), Some("auth_failed"));
    assert_eq!(report.exit_code, None);
    assert_eq!(asked, 1, "the source is not asked again (F-CRED-03)");
    assert_eq!(written_text(&console).matches("wrong").count(), 1);
    assert!(
        console.written().contains(&0x03),
        "sudo is ended with Ctrl+C so the console is not left at its prompt"
    );
    assert!(report.release_write_lease);
}

#[tokio::test]
async fn serial_sudo_without_a_password_ends_the_run_and_sends_nothing_secret() {
    let console = FakeConsole::new()
        .with_sudo(PASSWORD)
        .with_command("id", "uid=0(root)\r\n");
    let log = FakeLog::new(None);

    let (report, asked) = run_sudo(&console, &log, "sudo id", None).await;

    assert_eq!(report.status, ActionStatus::Failed);
    assert_eq!(report.reason.as_deref(), Some("user_cancelled"));
    assert_eq!(asked, 1);
    assert!(console.written().contains(&0x03));
    assert!(!log.types().contains(&EventType::CredentialFilled));
}

#[tokio::test]
async fn serial_sudo_never_sends_the_password_to_a_terminal_that_echoes_it() {
    let console = FakeConsole::new()
        .with_echoing_sudo(PASSWORD)
        .with_command("id", "uid=0(root)\r\n");
    let log = FakeLog::new(None);

    let (report, _) = run_sudo(&console, &log, "sudo id", Some(PASSWORD)).await;

    assert_eq!(report.status, ActionStatus::Failed);
    assert_eq!(report.reason.as_deref(), Some("echo_on"));
    assert_eq!(
        written_text(&console).matches(PASSWORD).count(),
        0,
        "RL-03: the password is not typed into an echoing terminal"
    );
    assert!(console.written().contains(&0x03));
    assert!(report.release_write_lease);
}

#[tokio::test]
async fn serial_sudo_that_asks_for_nothing_runs_without_the_password_source() {
    let console = FakeConsole::new()
        .with_free_sudo()
        .with_command("id", "uid=0(root)\r\n");
    let log = FakeLog::new(None);

    let (report, asked) = run_sudo(&console, &log, "sudo id", Some(PASSWORD)).await;

    assert_eq!(report.status, ActionStatus::Succeeded, "{report:?}");
    assert_eq!(asked, 0, "NOPASSWD: the device never asked");
    assert!(!written_text(&console).contains(PASSWORD));
}

#[tokio::test]
async fn serial_a_command_that_does_not_start_with_sudo_is_left_as_it_is() {
    let console = FakeConsole::new()
        .with_sudo(PASSWORD)
        .with_command("uname -a", "Linux thor\r\n");
    let log = FakeLog::new(None);

    let (report, asked) = run_sudo(&console, &log, "uname -a", Some(PASSWORD)).await;

    assert_eq!(report.status, ActionStatus::Succeeded);
    assert_eq!(asked, 0);
    let sent = written_text(&console);
    assert!(!sent.contains("SRX_SUDO"), "{sent}");
}

#[tokio::test]
async fn serial_sudo_waiting_for_the_person_does_not_use_up_the_command_timeout() {
    // The password comes from a secure input box the person may take a while over.
    let console = FakeConsole::new()
        .with_sudo(PASSWORD)
        .with_command("id", "uid=0(root)\r\n");
    let log = FakeLog::new(None);
    let mut source = || -> SecretFuture {
        Box::pin(async {
            tokio::time::sleep(Duration::from_millis(900)).await;
            Some(password_line(PASSWORD.as_bytes()))
        })
    };
    let options = crate::SerialRun {
        timeout: Duration::from_millis(600),
        sudo: Some(SerialSudo {
            nonce: "sd9f3a",
            credential_ref: "cred://thor/login",
            password: &mut source,
        }),
        ..run_options()
    };

    let report = run_serial(
        approved("act-1", "sudo id"),
        "sudo id",
        crate::ConsoleState::ShellIdle,
        &*console,
        &log,
        options,
    )
    .await
    .expect("ran");

    assert_eq!(report.status, ActionStatus::Succeeded, "{report:?}");
}

#[tokio::test]
async fn serial_sudo_the_prompt_marker_never_reaches_the_report_output() {
    let console = FakeConsole::new().with_sudo(PASSWORD).with_command(
        "id",
        "uid=0(root)
",
    );
    let log = FakeLog::new(None);

    let (report, _) = run_sudo(&console, &log, "sudo id", Some(PASSWORD)).await;

    assert_eq!(report.status, ActionStatus::Succeeded, "{report:?}");
    assert!(report.output.contains("uid=0(root)"), "{:?}", report.output);
    assert!(!report.output.contains("SRX_SUDO"), "{:?}", report.output);
}

#[tokio::test]
async fn serial_sudo_a_wrong_password_keeps_the_marker_out_of_the_report_output() {
    let console = FakeConsole::new().with_sudo(PASSWORD).with_command(
        "id",
        "uid=0(root)
",
    );
    let log = FakeLog::new(None);

    let (report, _) = run_sudo(&console, &log, "sudo id", Some("wrong-pw")).await;

    assert_eq!(report.status, ActionStatus::Failed, "{report:?}");
    assert_eq!(report.reason.as_deref(), Some("auth_failed"));
    assert!(!report.output.contains("SRX_SUDO"), "{:?}", report.output);
}
