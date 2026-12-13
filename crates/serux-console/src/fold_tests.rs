//! Tests of the sentinel fold (T136, AC-181, plan 5.3): what the window shows of an
//! AI command on a Linux shell. The echo of the wrapped line and the two marker lines
//! are folded into one line with an AI mark; the output between them is untouched;
//! a marker with the wrong nonce is only text.

use crate::fold::{ai_line, ai_line_at, SentinelFold};
use crate::sentinel::wrap;
use crate::Profile;

const NONCE: &str = "a1b2c3d4";

fn profile() -> Profile {
    Profile::linux_posix().expect("profile")
}

fn fold(command: &str) -> SentinelFold {
    SentinelFold::new(&profile(), command, NONCE).expect("fold")
}

/// What the console prints for `command` with `output`: the echo, the Enter, the
/// begin marker, the output, the end marker with `status`, then the prompt.
fn stream(command: &str, output: &str, status: i32) -> String {
    let echo = wrap(&profile(), command, NONCE).expect("wrap");
    format!(
        "{echo}\r\n\r\n__SRX_B_{NONCE}__\r\n{output}\r\n__SRX_E_{NONCE}_{status}__\r\nroot@thor:~# "
    )
}

/// The bytes the window gets, with `chunks` fed one after the other.
fn shown(mut f: SentinelFold, chunks: &[&[u8]]) -> String {
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend(f.apply(chunk));
    }
    out.extend(f.finish());
    String::from_utf8_lossy(&out).into_owned()
}

fn whole(command: &str, text: &str) -> String {
    shown(fold(command), &[text.as_bytes()])
}

fn want(command: &str, rest: &str) -> String {
    format!("{}{rest}", String::from_utf8(ai_line(command)).unwrap())
}

#[test]
fn fold_the_echo_and_both_markers_become_one_ai_line_and_the_output() {
    let got = whole("uname -a", &stream("uname -a", "Linux thor\r\n", 0));
    assert_eq!(got, want("uname -a", "Linux thor\r\nroot@thor:~# "));
}

#[test]
fn fold_nothing_of_the_wrapping_is_left_to_see() {
    let got = whole("uname -a", &stream("uname -a", "Linux thor\r\n", 0));
    for hidden in ["printf", "__SRX_", NONCE, "%s"] {
        assert!(!got.contains(hidden), "{hidden:?} in {got:?}");
    }
}

// 2026-12-05: a `sudo` command is typed rewritten (the prompt is built by the shell), so
// the console echoes the rewritten line. The window still shows the command as the model
// wrote it, on one line, and the prompt sudo prints stays visible.
#[test]
fn fold_the_echo_of_a_rewritten_sudo_line_is_one_line_with_the_command_as_written() {
    let typed = crate::sudo::rewrite_for_echo("sudo dmesg", "sd9f3a").expect("rewritten");
    let echo = wrap(&profile(), &typed, NONCE).expect("wrap");
    let text = format!(
        "{echo}\r\n\r\n__SRX_B_{NONCE}__\r\n<SRX_SUDO_sd9f3a>\r\nboot\r\n__SRX_E_{NONCE}_0__\r\nroot@thor:~# "
    );

    let f = SentinelFold::with_echo(&profile(), "sudo dmesg", &typed, NONCE).expect("fold");
    let got = shown(f, &[text.as_bytes()]);

    assert_eq!(
        got,
        format!(
            "{}<SRX_SUDO_sd9f3a>\r\nboot\r\nroot@thor:~# ",
            String::from_utf8_lossy(&ai_line("sudo dmesg"))
        )
    );
}

#[test]
fn fold_the_result_is_the_same_however_the_bytes_are_cut() {
    let text = stream("uname -a", "Linux thor\r\nsecond line\r\n", 0);
    let expect = whole("uname -a", &text);
    let bytes = text.as_bytes();
    for cut in 1..bytes.len() {
        let got = shown(fold("uname -a"), &[&bytes[..cut], &bytes[cut..]]);
        assert_eq!(got, expect, "cut at {cut}");
    }
    let singles: Vec<&[u8]> = bytes.chunks(1).collect();
    assert_eq!(
        shown(fold("uname -a"), &singles),
        expect,
        "one byte at a time"
    );
}

#[test]
fn fold_an_echo_that_the_console_wraps_is_still_folded() {
    let echo = wrap(&profile(), "uname -a", NONCE).unwrap();
    let wrapped: String = echo
        .as_bytes()
        .chunks(20)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join("\r\n");
    let text = format!(
        "{wrapped}\r\n\r\n__SRX_B_{NONCE}__\r\nLinux\r\n\r\n__SRX_E_{NONCE}_0__\r\nroot@thor:~# "
    );
    assert_eq!(
        whole("uname -a", &text),
        want("uname -a", "Linux\r\nroot@thor:~# ")
    );
}

#[test]
fn fold_escape_sequences_in_the_echo_and_after_it_do_not_break_it() {
    let echo = wrap(&profile(), "uname -a", NONCE).unwrap();
    // A readline that redraws, and bracketed paste turned off after Enter.
    let text = format!(
        "{}\x1b[K{}\r\n\x1b[?2004l\r\r\n__SRX_B_{NONCE}__\r\nLinux\r\n\r\n__SRX_E_{NONCE}_0__\r\nroot@thor:~# ",
        &echo[..30],
        &echo[30..]
    );
    assert_eq!(
        whole("uname -a", &text),
        want("uname -a", "Linux\r\nroot@thor:~# ")
    );
}

#[test]
fn fold_output_without_a_final_newline_still_ends_its_line_before_the_prompt() {
    let got = whole("echo -n hi", &stream("echo -n hi", "hi", 0));
    assert_eq!(got, want("echo -n hi", "hi\r\nroot@thor:~# "));
}

#[test]
fn fold_a_command_with_no_output_shows_the_line_and_the_prompt() {
    let got = whole("true", &stream("true", "", 0));
    assert_eq!(got, want("true", "root@thor:~# "));
}

#[test]
fn fold_blank_lines_inside_the_output_are_kept() {
    let got = whole("x", &stream("x", "a\r\n\r\nb\r\n", 0));
    assert_eq!(got, want("x", "a\r\n\r\nb\r\nroot@thor:~# "));
}

#[test]
fn fold_a_marker_with_another_nonce_is_shown_as_the_text_it_is() {
    let evil = "__SRX_E_deadbeef_0__\r\n__SRX_B_deadbeef__\r\n";
    let got = whole("cat evil", &stream("cat evil", evil, 1));
    assert_eq!(got, want("cat evil", &format!("{evil}root@thor:~# ")));
}

#[test]
fn fold_a_marker_that_comes_before_the_command_was_echoed_is_not_folded() {
    // A device that prints a marker-shaped line of its own, before any echo.
    let text = format!("__SRX_E_{NONCE}_0__\r\nroot@thor:~# ");
    assert_eq!(whole("uname -a", &text), text);
}

#[test]
fn fold_something_else_in_the_middle_of_the_echo_suppresses_the_garbled_echo_part() {
    let echo = wrap(&profile(), "uname -a", NONCE).unwrap();
    let text = format!("{}[ 12.3] kernel noise{}", &echo[..25], &echo[25..]);
    let got = whole("uname -a", &text);
    // The first 25 bytes of the echo contain the nonce and printf, so they
    // are suppressed as a garbled echo fragment. The kernel noise and the
    // rest of the echo go through Fallback as plain device output.
    assert!(
        !got.contains(&format!("__SRX_B_{NONCE}__")),
        "begin leaked: {got:?}"
    );
    assert!(
        !got.contains(&format!("__SRX_E_{NONCE}_")),
        "end leaked: {got:?}"
    );
}

#[test]
fn fold_a_begin_marker_that_never_comes_gives_up_and_shows_what_it_held() {
    let echo = wrap(&profile(), "ls", NONCE).unwrap();
    let text = format!("{echo}\r\nbash: syntax error\r\nroot@thor:~# ");
    // The echo was folded into the AI line before the surprise; the rest is shown.
    let got = whole("ls", &text);
    assert!(
        got.ends_with("bash: syntax error\r\nroot@thor:~# "),
        "{got:?}"
    );
    assert!(got.starts_with(&String::from_utf8(ai_line("ls")).unwrap()));
}

#[test]
fn fold_ending_without_the_end_marker_hands_back_what_was_held_back() {
    let mut f = fold("sleep 9");
    let mut out = f.apply(
        stream("sleep 9", "", 0)
            .split("\r\n__SRX_E")
            .next()
            .unwrap()
            .as_bytes(),
    );
    out.extend(f.apply(b"partial\r\n"));
    out.extend(f.finish());
    let text = String::from_utf8_lossy(&out).into_owned();
    assert!(text.ends_with("partial\r\n"), "{text:?}");
    assert!(
        f.apply(b"after").eq(b"after"),
        "once finished, bytes pass through"
    );
}

#[test]
fn fold_after_the_end_marker_everything_passes_through_untouched() {
    let mut f = fold("true");
    f.apply(stream("true", "", 0).as_bytes());
    assert!(f.is_done());
    assert_eq!(
        f.apply(b"\x1b[31mred\x1b[0m\r\n"),
        b"\x1b[31mred\x1b[0m\r\n"
    );
}

#[test]
fn fold_colored_output_goes_through_with_its_colors() {
    let got = whole("ls", &stream("ls", "\x1b[34mdir\x1b[0m  file\r\n", 0));
    assert_eq!(got, want("ls", "\x1b[34mdir\x1b[0m  file\r\nroot@thor:~# "));
}

#[test]
fn fold_the_command_shown_is_the_original_with_no_control_characters() {
    let line = String::from_utf8(ai_line("echo\x1b[31m hi\x07")).unwrap();
    assert!(!line.contains("\x1b[31m"), "{line:?}");
    assert!(line.contains("echo"));
    // The escapes left are ours: the two wash marks and the tag's color on and off.
    assert_eq!(line.matches('\x1b').count(), 4, "{line:?}");
}

// Maintainer 2026-12-03 (mockup compare, option G): the mark is the plain text `[AI]` after the
// command, in the terminal's own green. Nothing is written before the command, so the line
// the person copies or searches starts with the command as the model wrote it.
#[test]
fn fold_the_ai_line_is_the_command_then_a_green_tag_and_nothing_before() {
    assert_eq!(
        ai_line("uname -a"),
        b"\x1b]7701;ai-begin\x07uname -a  \x1b[32m[AI]\x1b[0m\x1b]7701;ai-end\x07\r\n".to_vec()
    );
}

// Maintainer 2026-12-13: the tag carries the time the command began, `[AI · 10:42:07]`, still plain
// text inside the green so it is copied and searched with the line. The clock is the caller's:
// this crate has no clock, so the same input gives the same bytes.
#[test]
fn fold_the_tag_carries_the_start_time_when_given() {
    let want = "\x1b]7701;ai-begin\x07uname -a  \x1b[32m[AI \u{b7} 10:42:07]\x1b[0m\x1b]7701;ai-end\x07\r\n";
    assert_eq!(
        ai_line_at("uname -a", Some("10:42:07")),
        want.as_bytes().to_vec()
    );
}

#[test]
fn fold_the_tag_has_no_time_when_none_is_given() {
    assert_eq!(ai_line_at("uname -a", None), ai_line("uname -a"));
}

// The time is shown text, so it is cleaned like the command: nothing a caller passes becomes an escape.
#[test]
fn fold_a_time_with_control_characters_is_cleaned() {
    let line = String::from_utf8(ai_line_at("ls", Some("10:4\x1b[31m2"))).unwrap();
    assert_eq!(line.matches('\x1b').count(), 4, "{{line:?}}");
}

// Option F: the window washes the rows from `ai-begin` to `ai-end`, wrapped rows included. The
// two marks carry no text and sit around the command, so what is copied is the command and the tag.
#[test]
fn fold_the_wash_marks_are_two_private_osc_around_the_command_and_its_tag() {
    let line = String::from_utf8(ai_line("ls")).unwrap();
    assert_eq!(line.matches("\x1b]7701;").count(), 2, "{line:?}");
    let begin = line.find("ai-begin").unwrap();
    let end = line.find("ai-end").unwrap();
    assert!(begin < line.find("ls").unwrap(), "{line:?}");
    assert!(line.find("[AI]").unwrap() < end, "{line:?}");
}

#[test]
fn fold_a_nonce_that_is_not_safe_makes_no_fold() {
    assert!(SentinelFold::new(&profile(), "ls", "bad nonce").is_err());
}

/// When back-to-back commands run, the display task may still be behind when the
/// execution task replaces the fold. The end marker of the previous command
/// arrives as the first bytes the new fold sees; it must not leak to the window.
#[test]
fn fold_stale_end_marker_from_a_previous_command_is_hidden() {
    let prev_nonce = "deadbeef";
    let cur_nonce = NONCE;
    // The new fold knows the previous nonce so it can suppress stale markers.
    let mut f =
        SentinelFold::new_with_stale(&profile(), "uname -a", cur_nonce, &[prev_nonce.to_owned()])
            .expect("fold");

    // What the display task sees: the stale end marker, then a prompt, then the
    // echo of the new command with its own markers.
    let stale_end = format!("__SRX_E_{prev_nonce}_0__\r\nroot@thor:~# ");
    let new_stream = stream("uname -a", "Linux\r\n", 0);
    let mut all = stale_end.clone();
    all.push_str(&new_stream);

    let mut out = Vec::new();
    out.extend(f.apply(all.as_bytes()));
    out.extend(f.finish());
    let got = String::from_utf8_lossy(&out).into_owned();

    // The stale marker must not appear; the prompt and the new output must.
    assert!(
        !got.contains(&format!("__SRX_E_{prev_nonce}")),
        "stale end marker leaked: {got:?}"
    );
    assert!(
        !got.contains(&format!("__SRX_B_{prev_nonce}")),
        "stale begin marker leaked: {got:?}"
    );
    assert!(got.contains("root@thor:~#"), "prompt missing: {got:?}");
    assert!(got.contains("Linux"), "output missing: {got:?}");
}

/// Same as above but the stale begin marker is also pending.
#[test]
fn fold_stale_begin_and_end_markers_from_a_previous_command_are_hidden() {
    let prev_nonce = "deadbeef";
    let cur_nonce = NONCE;
    let mut f = SentinelFold::new_with_stale(&profile(), "ls", cur_nonce, &[prev_nonce.to_owned()])
        .expect("fold");

    // The display is behind: it still has the begin marker, output, and end marker
    // of the previous command, then the new command's stream.
    let stale = format!(
        "\r\n__SRX_B_{prev_nonce}__\r\nold output\r\n__SRX_E_{prev_nonce}_0__\r\nroot@thor:~# "
    );
    let new_stream = stream("ls", "bin\r\n", 0);
    let mut all = stale;
    all.push_str(&new_stream);

    let mut out = Vec::new();
    out.extend(f.apply(all.as_bytes()));
    out.extend(f.finish());
    let got = String::from_utf8_lossy(&out).into_owned();

    assert!(
        !got.contains("__SRX_B_deadbeef"),
        "stale begin marker leaked: {got:?}"
    );
    assert!(
        !got.contains("__SRX_E_deadbeef"),
        "stale end marker leaked: {got:?}"
    );
    // The stale output is device output that the person should see (it was the
    // previous command's real output). The prompt and new output must be there.
    assert!(got.contains("old output"), "stale output missing: {got:?}");
    assert!(got.contains("root@thor:~#"), "prompt missing: {got:?}");
    assert!(got.contains("bin"), "new output missing: {got:?}");
}

#[test]
fn fold_a_garbled_echo_still_hides_the_sentinel_markers() {
    // The terminal truncated or rewrote the echo of a long command. The fold
    // cannot match the echo, but the sentinel markers must never leak.
    let f = fold("ip addr show eth0");
    let garbled_echo = b"?temd-networkd systemd-resolved; printf '\\n__GARBAGE__\\n'\r\n";
    let begin = format!("\r\n__SRX_B_{NONCE}__\r\n");
    let output = "inet 10.0.12.84/24\r\n";
    let end = format!("__SRX_E_{NONCE}_0__\r\n");
    let prompt = "root@thor:~# ";

    let mut all = Vec::new();
    all.extend_from_slice(garbled_echo);
    all.extend_from_slice(begin.as_bytes());
    all.extend_from_slice(output.as_bytes());
    all.extend_from_slice(end.as_bytes());
    all.extend_from_slice(prompt.as_bytes());

    let got = shown(f, &[&all]);
    // The sentinel markers must not appear.
    assert!(!got.contains("__SRX_B_"), "begin marker leaked: {got:?}");
    assert!(!got.contains("__SRX_E_"), "end marker leaked: {got:?}");
    // The ai_line and the command output must appear.
    assert!(got.contains("[AI]"), "ai_line missing: {got:?}");
    assert!(
        got.contains("inet 10.0.12.84/24"),
        "output missing: {got:?}"
    );
    assert!(got.contains("root@thor:~# "), "prompt missing: {got:?}");
}

#[test]
fn fold_fallback_works_with_chunked_delivery() {
    // Bytes arrive in small chunks, like a real serial port.
    let f = fold("uname -a");
    let garbled = b"GARBLED_ECHO\r\n";
    let begin = format!("\r\n__SRX_B_{NONCE}__\r\n");
    let output = "Linux thor 5.15\r\n";
    let end = format!("__SRX_E_{NONCE}_0__\r\n");
    let prompt = "root@thor:~# ";

    let chunks: Vec<&[u8]> = vec![
        garbled,
        begin.as_bytes(),
        output.as_bytes(),
        end.as_bytes(),
        prompt.as_bytes(),
    ];
    let got = shown(f, &chunks);
    assert!(!got.contains("__SRX_"), "markers leaked: {got:?}");
    assert!(got.contains("[AI]"), "ai_line missing: {got:?}");
    assert!(got.contains("Linux thor 5.15"), "output missing: {got:?}");
}

#[test]
fn probe_user_paste_garbled_echo_then_sudo_prompt() {
    // The echo is redrawn by the line editor, so it never matches the wrapped line.
    let f = fold("printf 'admin\n' | sudo -S reboot");
    let text = format!(
        "ntf 'admin\n' |\r\n\r\n__SRX_B_{NONCE}__\r\n[sudo] password for user: \r\n__SRX_E_{NONCE}_0__\r\nuser@ms-1826:~$ "
    );
    let got = shown(f, &[text.as_bytes()]);
    println!("PROBE: {got:?}");
    assert!(!got.contains("__SRX_"), "leak: {got:?}");
}

#[test]
fn probe_user_paste_garbled_echo_split_in_small_chunks() {
    let f = fold("id; sudo -n true");
    let text = format!(
        "garbled\r\n\r\n__SRX_B_{NONCE}__\r\nuid=1000(user)\r\n---\r\nsudo_exit:1\r\n\r\n__SRX_E_{NONCE}_0__\r\nuser@ms-1826:~$ "
    );
    let chunks: Vec<&[u8]> = text.as_bytes().chunks(7).collect();
    let got = shown(f, &chunks);
    println!("PROBE2: {got:?}");
    assert!(!got.contains("__SRX_"), "leak: {got:?}");
}

/// Session 20261207-032330: the terminal truncated a long wrapped command's echo.
/// The fold must hide both sentinel markers even when the echo is fully garbled.
/// The user reported seeing `__SRX_B_` and partial `__SRX_E_` in the terminal.
#[test]
fn fold_long_garbled_echo_hides_markers_and_shows_output() {
    let cmd = "for i in /sys/class/net/*; do echo $(basename $i) $(cat $i/operstate) $(cat $i/carrier 2>&1); done";
    let f = fold(cmd);

    // The terminal only shows the tail of the wrapped line (garbled echo).
    // The `\n` in the printf argument is a literal backslash-n on screen.
    let garbled = format!("$i/carrier 2>&1); done; printf '\\n__SRX_E_%s_%d__\\n' {NONCE} $?\r\n");
    let begin = format!("\r\n__SRX_B_{NONCE}__\r\n");
    let output = "eth0 down carrier=0\r\neth1 down carrier=0\r\n";
    let end = format!("__SRX_E_{NONCE}_0__\r\n");
    let prompt = "user@ms-1826:~$ ";

    let mut all = Vec::new();
    all.extend_from_slice(garbled.as_bytes());
    all.extend_from_slice(begin.as_bytes());
    all.extend_from_slice(output.as_bytes());
    all.extend_from_slice(end.as_bytes());
    all.extend_from_slice(prompt.as_bytes());

    let got = shown(f, &[&all]);

    assert!(!got.contains("__SRX_B_"), "begin marker leaked: {got:?}");
    assert!(!got.contains("__SRX_E_"), "end marker leaked: {got:?}");
    assert!(got.contains("[AI]"), "ai_line missing: {got:?}");
    assert!(
        got.contains("eth0 down carrier=0"),
        "output missing: {got:?}"
    );
    assert!(got.contains("user@ms-1826:~$ "), "prompt missing: {got:?}");
}

/// Same scenario but bytes arrive in small serial-port-sized chunks. The actual
/// sentinel markers (with the nonce) must never appear; some garbled echo text
/// from the printf arguments may leak because the nonce has not arrived yet when
/// the echo-failure fires.
#[test]
fn fold_long_garbled_echo_chunked_hides_markers() {
    let cmd = "for i in /sys/class/net/*; do echo $(basename $i) $(cat $i/operstate) $(cat $i/carrier 2>&1); done";
    let f = fold(cmd);

    let garbled = format!("$i/carrier 2>&1); done; printf '\\n__SRX_E_%s_%d__\\n' {NONCE} $?\r\n");
    let begin = format!("\r\n__SRX_B_{NONCE}__\r\n");
    let output = "eth0 down carrier=0\r\n";
    let end = format!("__SRX_E_{NONCE}_0__\r\n");
    let prompt = "user@ms-1826:~$ ";

    let mut all = Vec::new();
    all.extend_from_slice(garbled.as_bytes());
    all.extend_from_slice(begin.as_bytes());
    all.extend_from_slice(output.as_bytes());
    all.extend_from_slice(end.as_bytes());
    all.extend_from_slice(prompt.as_bytes());

    let chunks: Vec<&[u8]> = all.chunks(11).collect();
    let got = shown(f, &chunks);

    // The actual sentinel markers (with their nonce) must not appear.
    let begin_marker = format!("__SRX_B_{NONCE}__");
    let end_marker = format!("__SRX_E_{NONCE}_");
    assert!(!got.contains(&begin_marker), "begin marker leaked: {got:?}");
    assert!(!got.contains(&end_marker), "end marker leaked: {got:?}");
    assert!(got.contains("[AI]"), "ai_line missing: {got:?}");
}

// 2026-12-10 captures (Ubuntu on Thor, kernel log noise on the same console): the
// begin marker line leaked after a truncated or redrawn echo. The generator below
// builds the streams a real console delivers and cuts them into serial-sized chunks.
mod noise {
    use super::*;

    const KERNEL: &str = "[   93.141975] [schedu]...wlan: link quality low\r\n";
    const OUT: &str = "line one\r\nline two\r\n";
    const PROMPT: &str = "root@thor:~# ";
    const BEGIN_NONCE: &str = "cfdaf434069c39cd";

    /// One way the console can show the echoed wrapped line.
    #[derive(Clone, Copy, Debug)]
    enum Echo {
        Full,
        /// Only the tail from this fraction (in tenths) of the line.
        Tail(usize),
        /// The first part, `\r`, then the tail (readline redraw of a long line).
        Redraw(usize),
        /// Redraw with backspaces and erase-to-end instead of `\r`.
        RedrawBs(usize),
        /// A kernel line printed in the middle of the echo, at this tenth.
        Noise(usize),
    }

    #[derive(Clone, Copy, Debug)]
    struct Case {
        echo: Echo,
        /// Kernel line before the echo.
        before: bool,
        /// Kernel line between the echo and the begin marker line.
        between: bool,
        /// Text on the begin marker line before the marker.
        prefix: &'static str,
        /// Text on the end marker line before the marker.
        end_prefix: &'static str,
        sudo: bool,
    }

    fn cut(wire: &str, tenth: usize) -> usize {
        wire.len() * tenth / 10
    }

    fn echo_bytes(wire: &str, echo: Echo) -> String {
        match echo {
            Echo::Full => wire.to_owned(),
            Echo::Tail(t) => wire[cut(wire, t)..].to_owned(),
            Echo::Redraw(t) => format!("{}\r{}", &wire[..cut(wire, t)], &wire[cut(wire, t)..]),
            Echo::RedrawBs(t) => {
                let k = cut(wire, t);
                format!("{}\x08\x08\x08\x1b[K{}", &wire[..k], &wire[k - 3..])
            }
            Echo::Noise(t) => {
                let k = cut(wire, t);
                format!("{}{KERNEL}{}", &wire[..k], &wire[k..])
            }
        }
    }

    fn build(c: &Case, nonce: &str) -> (Vec<u8>, SentinelFold) {
        let command =
            "dpkg -S /etc/update-motd.d/90-updates-available; dpkg -l update-notifier-common";
        let typed = if c.sudo {
            crate::sudo::rewrite_for_echo(
                "sudo chmod -x /etc/update-motd.d/90-updates-available",
                "f2f58aad73500dfe",
            )
            .expect("rewritten")
        } else {
            command.to_owned()
        };
        let shown_cmd = if c.sudo {
            "sudo chmod -x /etc/update-motd.d/90-updates-available"
        } else {
            command
        };
        let wire = wrap(&profile(), &typed, nonce).expect("wrap");
        let mut s = String::new();
        if c.before {
            s += KERNEL;
        }
        s += &echo_bytes(&wire, c.echo);
        s += "\r\n";
        if c.between {
            s += KERNEL;
        }
        s += &format!("\r\n{}__SRX_B_{nonce}__\r\n", c.prefix);
        if c.sudo {
            s += "<SRX_SUDO_f2f58aad73500dfe>\r\n";
        }
        s += OUT;
        s += &format!("\r\n{}__SRX_E_{nonce}_0__\r\n{PROMPT}", c.end_prefix);
        let f = SentinelFold::with_echo(&profile(), shown_cmd, &typed, nonce).expect("fold");
        (s.into_bytes(), f)
    }

    fn cases() -> Vec<Case> {
        let echoes = [
            Echo::Full,
            Echo::Tail(3),
            Echo::Tail(5),
            Echo::Tail(8),
            Echo::Redraw(5),
            Echo::Redraw(8),
            Echo::RedrawBs(6),
            Echo::Noise(2),
            Echo::Noise(5),
            Echo::Noise(9),
        ];
        let prefixes = ["", "\x1b[0m", "> ", "[   93.2] wlan: x "];
        let mut v = Vec::new();
        for &echo in &echoes {
            for (before, between) in [(false, false), (true, false), (false, true), (true, true)] {
                for prefix in prefixes {
                    for end_prefix in ["", "\x1b[0m"] {
                        for sudo in [false, true] {
                            v.push(Case {
                                echo,
                                before,
                                between,
                                prefix,
                                end_prefix,
                                sudo,
                            });
                        }
                    }
                }
            }
        }
        v
    }

    fn run(bytes: &[u8], f: SentinelFold, size: usize) -> String {
        let chunks: Vec<&[u8]> = if size == 0 {
            vec![bytes]
        } else {
            bytes.chunks(size).collect()
        };
        shown(f, &chunks)
    }

    /// What must hold for every delivery of one case; the first broken rule, if any.
    /// Markers, one AI line, the output and the prompt are hard rules: a break
    /// here is a leak or a lost line. The nonce and the kernel line are the known
    /// gap, see `known_gap`.
    fn broken(_c: &Case, got: &str, nonce: &str) -> Option<String> {
        let ai = got.matches("]7701;ai-begin").count();
        let rules: [(bool, &str); 5] = [
            (
                got.contains(&format!("__SRX_B_{nonce}")),
                "begin marker shown",
            ),
            (
                got.contains(&format!("__SRX_E_{nonce}")),
                "end marker shown",
            ),
            (ai != 1, "AI line not exactly once"),
            (!got.contains(OUT), "output changed or missing"),
            (!got.ends_with(PROMPT), "prompt changed or missing"),
        ];
        rules
            .iter()
            .find(|(bad, _)| *bad)
            .map(|(_, why)| (*why).to_owned())
    }

    /// The known gap (2026-12-11): when console noise splits the echo of the wrapper,
    /// the fold cannot tell the echo from the noise, so a piece of the echo can show,
    /// the nonce in it too. The window's display layer removes the markers of our
    /// nonces after the fold (`MarkerStripper`, `terminal.rs`), and the echo is not a
    /// marker, so this stays visible. It is counted and printed, never asserted, so
    /// the number cannot grow unnoticed while the rule stays honest.
    fn known_gap(got: &str, nonce: &str) -> bool {
        got.contains(nonce)
    }

    #[test]
    fn fold_noisy_console_never_shows_markers_and_keeps_the_rest() {
        let mut fails: std::collections::BTreeMap<String, (usize, String)> = Default::default();
        let mut gap = 0usize;
        let mut total = 0usize;
        for c in cases() {
            for size in [0usize, 1, 2, 3, 5, 7, 11, 16] {
                let (bytes, f) = build(&c, BEGIN_NONCE);
                let got = run(&bytes, f, size);
                total += 1;
                if known_gap(&got, BEGIN_NONCE) {
                    gap += 1;
                }
                if let Some(why) = broken(&c, &got, BEGIN_NONCE) {
                    let key = format!("{why} | {:?} sudo={} prefix={:?}", c.echo, c.sudo, c.prefix);
                    let e = fails
                        .entry(key)
                        .or_insert((0, format!("{c:?} size={size} {got:?}")));
                    e.0 += 1;
                }
            }
        }
        for (k, (n, ex)) in &fails {
            println!(
                "FAIL x{n}: {k}
    e.g. {ex}"
            );
        }
        println!("known gap: the echo shows its nonce in {gap} of {total} deliveries");
        assert!(fails.is_empty(), "{} failing variant groups", fails.len());
    }
}

// 2026-12-10 capture 3 (nonce 5068456b87552420): the echo fragment is the tail of a
// ~300 char wrapped line and holds the nonce split across a line wrap, so the whole
// nonce is not in it. A clean begin marker line after it must still be hidden.
#[test]
fn fold_capture3_split_nonce_fragment_then_clean_begin_marker() {
    let nonce = "5068456b87552420";
    let cmd = "for f in /sys/class/net/*/operstate; do echo $f $(cat $f); done";
    let f = SentinelFold::new(&profile(), cmd, nonce).expect("fold");
    let text = format!(
        "56b87552420 $?us; do echo $f $(cat $f); done; printf '\n__SRX_E_%s_%d__\n' 50684\r\n\r\n__SRX_B_{nonce}__\r\nLinux ms-1826 GNU/Linux\r\n\r\n__SRX_E_{nonce}_0__\r\nroot@thor:~# "
    );
    for size in [0usize, 1, 3, 7, 16] {
        let f2 = SentinelFold::new(&profile(), cmd, nonce).expect("fold");
        let chunks: Vec<&[u8]> = if size == 0 {
            vec![text.as_bytes()]
        } else {
            text.as_bytes().chunks(size).collect()
        };
        let got = shown(f2, &chunks);
        assert!(
            !got.contains("__SRX_B_"),
            "size {size}: begin leaked: {got:?}"
        );
        assert!(
            !got.contains(&format!("__SRX_E_{nonce}")),
            "size {size}: end leaked: {got:?}"
        );
        assert!(
            got.contains("Linux ms-1826 GNU/Linux\r\n"),
            "size {size}: {got:?}"
        );
        assert!(got.ends_with("root@thor:~# "), "size {size}: {got:?}");
    }
    drop(f);
}
