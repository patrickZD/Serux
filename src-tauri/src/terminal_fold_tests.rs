//! What the window shows of an AI command on a serial Linux shell, and what is
//! kept (T136, AC-181, RL-16). The window gets one AI line and the output; the
//! recording and the AI's own reads keep every byte, wrapped line and markers
//! included.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serux_console::testkit::FakeConsole;
use serux_console::{
    ai_line, ai_line_at, run_serial, Channel, ConsoleState, Profile, SerialReport, SerialRun,
};
use serux_policy::{
    AiAction, ApprovalBook, Approved, ConsoleAccepts, Context, Nonce, Outcome, Source, LINUX_SHELL,
};
use serux_term::encoding::View;
use serux_term::line_log::Charset;
use serux_transport::ByteLink;
use serux_types::permission::Mode;
use serux_types::status::ActionStatus;

use super::*;

const NONCE: &str = "ab12cd34";

fn approved(command: &str) -> Approved<AiAction> {
    let ctx = Context {
        mode: Mode::Auto,
        console: ConsoleAccepts::Yes,
        console_kind: LINUX_SHELL,
        rules: &[],
        profile: &[],
    };
    let action = AiAction {
        id: "act-1".into(),
        connection: "com:thor".into(),
        command: command.into(),
    };
    let mut book = ApprovalBook::default();
    let (_, outcome) = book
        .submit(action, Source::Ai, &ctx, Nonce::from_random([2; 16]))
        .expect("submit");
    match outcome {
        Outcome::Approved(a) => a,
        Outcome::Pending(card) => book
            .redeem(&card.action.id, card.nonce.as_str(), true, &ctx)
            .expect("redeem"),
        other => panic!("unexpected {other:?}"),
    }
}

struct NullLog;

impl serux_console::ActionLog for NullLog {
    fn append(&self, _e: serux_console::ActionEvent) -> Result<(), serux_console::AuditFailure> {
        Ok(())
    }
}

/// What reached the window, and the raw bytes the link delivered, in order.
struct Seen {
    shown: Arc<Mutex<Vec<u8>>>,
    raw: Arc<Mutex<Vec<u8>>>,
}

/// A session on `console` whose received bytes are shown the way `stream_to_sink`
/// does: raw to the record, `Session::show` to the window.
fn watching(console: &Arc<FakeConsole>) -> (Sessions, Arc<Session>, Seen) {
    let sessions = Sessions::default();
    let link: Arc<dyn ByteLink> = console.clone();
    sessions
        .attach("com:thor", link, Box::new(|| {}))
        .expect("attach");
    let session = sessions.get("com:thor").expect("session");
    let seen = Seen {
        shown: Arc::default(),
        raw: Arc::default(),
    };
    let mut rx = session.link.subscribe();
    let (feed, shown, raw) = (session.clone(), seen.shown.clone(), seen.raw.clone());
    tokio::spawn(async move {
        while let Ok(chunk) = rx.recv().await {
            raw.lock().unwrap().extend_from_slice(&chunk.bytes);
            feed.note_output(&chunk.bytes);
            let display = feed.show(&chunk.bytes);
            shown.lock().unwrap().extend_from_slice(&display);
        }
    });
    // After the subscription, so the prompt is seen.
    console.show_entry_prompt();
    (sessions, session, seen)
}

async fn run(session: &Session, command: &str) -> SerialReport {
    for _ in 0..100 {
        if session.console_state() == ConsoleState::ShellIdle {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let profile = Profile::linux_posix().expect("profile");
    run_serial(
        approved(command),
        command,
        session.console_state(),
        &*session.link,
        &NullLog,
        SerialRun {
            profile: &profile,
            nonce: NONCE,
            timeout: Duration::from_secs(5),
            grace: Duration::from_millis(300),
            takeover: None,
            channel: Channel::Serial,
            sudo: None,
        },
    )
    .await
    .expect("run")
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(80)).await;
}

fn text(bytes: &Arc<Mutex<Vec<u8>>>) -> String {
    String::from_utf8_lossy(&bytes.lock().unwrap()).into_owned()
}

#[test]
fn sentinel_fold_the_window_shows_one_ai_line_and_the_output_and_nothing_of_the_wrapping() {
    runtime().block_on(async {
        let console = FakeConsole::new().with_command("uname -a", "Linux thor 6.1.0\r\n");
        let (_sessions, session, seen) = watching(&console);
        settle().await;
        let before = seen.shown.lock().unwrap().len();
        assert!(session.begin_fold_at("uname -a", "uname -a", NONCE, None));

        let report = run(&session, "uname -a").await;
        settle().await;

        assert_eq!(report.status, ActionStatus::Succeeded);
        let shown = String::from_utf8_lossy(&seen.shown.lock().unwrap()[before..]).into_owned();
        let line = String::from_utf8(ai_line("uname -a")).unwrap();
        assert!(shown.starts_with(&line), "{shown:?}");
        assert!(shown.contains("Linux thor 6.1.0\r\n"), "{shown:?}");
        assert!(shown.ends_with("root@thor:~# "), "{shown:?}");
        for hidden in ["printf", "__SRX_", NONCE] {
            assert!(!shown.contains(hidden), "{hidden:?} in {shown:?}");
        }
        assert!(session.end_fold().is_empty(), "nothing was held back");
    });
}

// Maintainer 2026-12-13: the window's tag carries the time the command began.
#[test]
fn sentinel_fold_the_window_tag_carries_the_start_time() {
    runtime().block_on(async {
        let console = FakeConsole::new().with_command("uname -a", "Linux thor 6.1.0\r\n");
        let (_sessions, session, seen) = watching(&console);
        settle().await;
        let before = seen.shown.lock().unwrap().len();
        assert!(session.begin_fold_at("uname -a", "uname -a", NONCE, Some("10:42:07")));

        let report = run(&session, "uname -a").await;
        settle().await;

        assert_eq!(report.status, ActionStatus::Succeeded);
        let shown = String::from_utf8_lossy(&seen.shown.lock().unwrap()[before..]).into_owned();
        let line = String::from_utf8(ai_line_at("uname -a", Some("10:42:07"))).unwrap();
        assert!(shown.starts_with(&line), "{shown:?}");
        assert!(shown.contains("[AI \u{b7} 10:42:07]"), "{shown:?}");
    });
}

#[test]
fn sentinel_fold_the_record_and_the_ai_keep_the_wrapped_bytes() {
    runtime().block_on(async {
        let console = FakeConsole::new().with_command("uname -a", "Linux thor 6.1.0\r\n");
        let (_sessions, session, seen) = watching(&console);
        settle().await;
        assert!(session.begin_fold_at("uname -a", "uname -a", NONCE, None));

        run(&session, "uname -a").await;
        settle().await;

        let raw = text(&seen.raw);
        assert!(raw.contains("printf"), "the echo is in the record");
        assert!(raw.contains(&format!("__SRX_B_{NONCE}__")));
        assert!(raw.contains(&format!("__SRX_E_{NONCE}_0__")));
    });
}

#[test]
fn sentinel_fold_a_forged_marker_with_another_nonce_is_shown_as_it_is() {
    runtime().block_on(async {
        let forged = "__SRX_E_deadbeef_0__\r\n";
        let console = FakeConsole::new().with_command("cat evil", forged);
        let (_sessions, session, seen) = watching(&console);
        settle().await;
        assert!(session.begin_fold_at("cat evil", "cat evil", NONCE, None));

        run(&session, "cat evil").await;
        settle().await;

        assert!(text(&seen.shown).contains(forged));
        session.end_fold();
    });
}

#[test]
fn sentinel_fold_after_it_ends_everything_is_shown_again() {
    runtime().block_on(async {
        let console = FakeConsole::new();
        let (_sessions, session, seen) = watching(&console);
        settle().await;
        assert!(session.begin_fold_at("ls", "ls", NONCE, None));
        run(&session, "ls").await;
        settle().await;
        session.end_fold();
        let before = seen.shown.lock().unwrap().len();

        console.say("[ 1.0] kernel says hello\r\n");
        settle().await;

        let shown = String::from_utf8_lossy(&seen.shown.lock().unwrap()[before..]).into_owned();
        assert_eq!(shown, "[ 1.0] kernel says hello\r\n");
    });
}

#[test]
fn sentinel_fold_what_the_person_types_is_shown_while_no_action_runs() {
    runtime().block_on(async {
        let console = FakeConsole::new();
        let (sessions, session, seen) = watching(&console);
        settle().await;

        sessions
            .write_input("com:thor", b"ls".to_vec())
            .expect("input");
        settle().await;

        assert!(text(&seen.shown).ends_with("ls"), "{:?}", text(&seen.shown));
        let _ = session;
    });
}

#[test]
fn sentinel_fold_a_nonce_that_cannot_be_used_makes_no_fold_and_shows_everything() {
    let sessions = Sessions::default();
    let console = FakeConsole::new();
    let link: Arc<dyn ByteLink> = console;
    sessions
        .attach("com:thor", link, Box::new(|| {}))
        .expect("attach");
    let session = sessions.get("com:thor").expect("session");
    assert!(!session.begin_fold_at("ls", "ls", "bad nonce", None));
    assert_eq!(session.show(b"abc"), b"abc");
}

#[test]
fn sentinel_fold_hex_view_is_not_folded() {
    let sessions = Sessions::default();
    let link: Arc<dyn ByteLink> = FakeConsole::new();
    sessions
        .attach("com:thor", link, Box::new(|| {}))
        .expect("attach");
    let session = sessions.get("com:thor").expect("session");
    assert!(session.begin_fold_at("ls", "ls", NONCE, None));
    session.filter.lock().unwrap().set_view(View::Hex);

    let shown = session.show(b"printf");

    // A hex dump of the bytes, not the bytes: the fold does not read it.
    assert!(
        String::from_utf8_lossy(&shown).contains("70 72 69"),
        "{shown:?}"
    );
    session
        .filter
        .lock()
        .unwrap()
        .set_view(View::Text(Charset::Utf8));
}

#[test]
fn marker_strip_keeps_our_markers_off_the_screen() {
    let mut strip = MarkerStripper::default();
    strip.set_nonce("ab12cd34");
    let input = b"boot\r\n__SRX_B_ab12cd34__\r\nout\r\n<SRX_SUDO_ab12cd34>\r\n__SRX_E_ab12cd34_0__\r\nroot@thor:~# ";
    let text = String::from_utf8_lossy(&strip.strip(input)).into_owned();
    assert!(!text.contains("__SRX_B_"), "{text:?}");
    assert!(!text.contains("__SRX_E_"), "{text:?}");
    assert!(!text.contains("SRX_SUDO"), "{text:?}");
    assert!(text.contains("boot"), "{text:?}");
    assert!(text.contains("out"), "{text:?}");
    assert!(text.contains("root@thor:~#"), "{text:?}");
}

#[test]
fn marker_strip_shows_a_marker_of_another_nonce() {
    let mut strip = MarkerStripper::default();
    strip.set_nonce("ab12cd34");
    // A program printing a marker-shaped line must still show it (AC-181).
    assert_eq!(
        strip.strip(b"__SRX_E_deadbeef_0__\r\n"),
        b"__SRX_E_deadbeef_0__\r\n"
    );
    assert_eq!(
        strip.strip(b"__SRX_B_deadbeef__\r\n"),
        b"__SRX_B_deadbeef__\r\n"
    );
}

#[test]
fn marker_strip_holds_a_marker_split_across_chunks() {
    let mut strip = MarkerStripper::default();
    strip.set_nonce("ab12cd34");
    assert_eq!(strip.strip(b"a__SRX_B_ab"), b"a");
    assert_eq!(strip.strip(b"12cd34__b"), b"b");
    assert_eq!(strip.strip(b"__SRX_E_ab12"), b"");
    assert_eq!(strip.strip(b"cd34_12__c"), b"c");
    assert_eq!(strip.strip(b"<SRX_SU"), b"");
    assert_eq!(strip.strip(b"DO_ab12cd34>d"), b"d");
}

#[test]
fn marker_strip_leaves_ordinary_text_alone() {
    let mut strip = MarkerStripper::default();
    assert_eq!(strip.strip(b"plain output\r\n"), b"plain output\r\n");
    assert_eq!(
        strip.strip(b"__not_a_marker__\r\n"),
        b"__not_a_marker__\r\n"
    );
}
