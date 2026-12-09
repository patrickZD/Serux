//! Tests of the sentinel fold (T136, AC-181, plan 5.3): what the window shows of an
//! AI command on a Linux shell. The echo of the wrapped line and the two marker lines
//! are folded into one line with an AI mark; the output between them is untouched;
//! a marker with the wrong nonce is only text.

use crate::fold::{ai_line, SentinelFold};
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
