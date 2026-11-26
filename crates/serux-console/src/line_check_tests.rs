//! Tests of the one-line check (T132, AC-164), table driven: every refusal has a
//! case that is refused and a close one that is not.

use crate::line_check::{check, Reject, MAX_SERIAL_CMD_BYTES};

fn refused(command: &str) -> Option<Reject> {
    check(command, MAX_SERIAL_CMD_BYTES).err()
}

#[test]
fn sentinel_line_plain_commands_pass() {
    for ok in [
        "uname -a",
        "ls -l /dev | grep tty",
        "echo 'a # b'",
        "echo \"a & b\"",
        "echo a\\#b",
        "cat <<< hello",
        "dmesg | tail -n 20 && echo done",
        "printf 'tab\there'",
        "echo a && echo b",
    ] {
        assert_eq!(refused(ok), None, "{ok}");
    }
}

#[test]
fn sentinel_line_each_refusal_has_its_reason() {
    let cases = [
        ("", Reject::Empty),
        ("   ", Reject::Empty),
        ("ls\nls", Reject::Newline),
        ("ls\r", Reject::Newline),
        ("ls\x07", Reject::ControlChar),
        ("ls\x03", Reject::ControlChar),
        ("ls # list", Reject::Comment),
        ("echo a#b", Reject::Comment),
        ("sleep 5 &", Reject::Background),
        ("sleep 5 &  ", Reject::Background),
        ("echo a &&", Reject::Background),
        ("echo a \\", Reject::Continuation),
        ("cat <<EOF", Reject::Heredoc),
        ("cat << EOF", Reject::Heredoc),
        ("echo 'open", Reject::UnterminatedQuote),
        ("echo \"open", Reject::UnterminatedQuote),
    ];
    for (command, why) in cases {
        assert_eq!(refused(command), Some(why), "{command:?}");
    }
}

#[test]
fn sentinel_line_quotes_hide_what_would_otherwise_be_refused() {
    for ok in [
        "echo '#'",
        "echo \"#\"",
        "echo '<<'",
        "echo '\\'",
        "echo \"\\\"#\"",
    ] {
        // The last case escapes a quote inside double quotes: the # is still inside.
        assert_eq!(refused(ok), None, "{ok}");
    }
}

#[test]
fn sentinel_line_an_escaped_backslash_at_the_end_is_not_a_continuation() {
    assert_eq!(refused("echo a\\\\"), None);
    assert_eq!(refused("echo a\\\\\\"), Some(Reject::Continuation));
}

#[test]
fn sentinel_line_the_length_limit_counts_bytes() {
    let at_limit = format!("echo {}", "a".repeat(MAX_SERIAL_CMD_BYTES - 5));
    assert_eq!(at_limit.len(), MAX_SERIAL_CMD_BYTES);
    assert_eq!(refused(&at_limit), None);
    assert_eq!(refused(&format!("{at_limit}a")), Some(Reject::TooLong));
    // Three bytes per character: the limit is on bytes, not characters.
    let wide = format!("echo {}", "中".repeat(400));
    assert_eq!(refused(&wide), Some(Reject::TooLong));
}

#[test]
fn sentinel_line_reasons_are_text_for_the_ai() {
    assert!(Reject::Comment.to_string().contains('#'));
    assert!(Reject::Newline.reason().contains("one line"));
}
