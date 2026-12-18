//! `sudo` on an SSH exec channel (DESIGN.md 4.8.5, F-CRED-03, T129, AC-163).
//!
//! A command that starts with `sudo` is rewritten to read the password from stdin
//! and to print a prompt that only this action knows: `sudo -S -p '<SRX_SUDO_n>' --
//! cmd`. When that prompt shows up on stderr the password is written to stdin; when
//! it shows up a second time the password was wrong, and the run is stopped
//! without a retry. The nonce stops a program on the device from faking the prompt
//! to get a password written to it.

use serux_transport::ssh::SecretFuture;
use serux_types::secret::WriteBytes;

/// The longest nonce accepted. Letters and digits only, so the marker can sit in
/// single quotes without escaping.
const MAX_NONCE: usize = 64;

/// The text of the prompt for `nonce`, or `None` when the nonce is not safe to
/// put in a shell word.
pub fn marker(nonce: &str) -> Option<String> {
    let safe = !nonce.is_empty()
        && nonce.len() <= MAX_NONCE
        && nonce.bytes().all(|b| b.is_ascii_alphanumeric());
    safe.then(|| format!("<SRX_SUDO_{nonce}>"))
}

/// `command` with its leading `sudo` made to ask for the password on stdin, or
/// `None` when the command does not start with `sudo` (or is only `sudo`).
///
/// Only the first word is rewritten. If the person's own options follow (`sudo -u
/// root id`), they stay where they are and no `--` is added, so they still act as
/// options of sudo.
pub fn rewrite(command: &str, marker: &str) -> Option<String> {
    let rest = command.trim_start().strip_prefix("sudo")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    if rest.is_empty() {
        return None;
    }
    let dashes = if rest.starts_with('-') { "" } else { "-- " };
    Some(format!("sudo -S -p '{marker}' {dashes}{rest}"))
}

/// `rewrite` for a console that echoes the line it is typed on (serial, SSH terminal).
///
/// The prompt is built by the shell, `"$(printf '<SRX_SUDO_%s>' n)"`, so the echo of the
/// line shows `%s` and never the whole marker. Without that the echo itself would
/// look like the prompt, and the password would go out before sudo asked for it.
pub fn rewrite_for_echo(command: &str, nonce: &str) -> Option<String> {
    marker(nonce)?;
    let rest = command.trim_start().strip_prefix("sudo")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    if rest.is_empty() {
        return None;
    }
    let dashes = if rest.starts_with('-') { "" } else { "-- " };
    Some(format!(
        "sudo -S -p \"$(printf '<SRX_SUDO_%s>' {nonce})\" {dashes}{rest}"
    ))
}

/// The line to write to the command's stdin for `password`. The bytes are a
/// secret: the link never logs or echoes them (RL-03).
pub fn password_line(password: &[u8]) -> WriteBytes {
    let mut line = password.to_vec();
    line.push(b'\n');
    WriteBytes::secret(line)
}

/// Counts how often the prompt appears in what a command wrote to stderr. A
/// prompt split between two chunks is still found, and none is counted twice.
pub struct PromptWatcher {
    marker: Vec<u8>,
    /// The last bytes of what came before, in case the next chunk completes a marker.
    carry: Vec<u8>,
}

impl PromptWatcher {
    pub fn new(marker: &str) -> Self {
        Self {
            marker: marker.as_bytes().to_vec(),
            carry: Vec::new(),
        }
    }

    /// How many prompts `chunk` completed.
    pub fn feed(&mut self, chunk: &[u8]) -> u32 {
        let mut window = std::mem::take(&mut self.carry);
        window.extend_from_slice(chunk);
        let mut found = 0;
        let mut at = 0;
        while let Some(pos) = find(&window[at..], &self.marker) {
            found += 1;
            at += pos + self.marker.len();
        }
        // Keep what could be the start of a marker, but nothing already counted.
        let keep = self.marker.len().saturating_sub(1).min(window.len() - at);
        self.carry = window[window.len() - keep..].to_vec();
        found
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Head of the prompt marker this action's rewritten command makes sudo print.
const MARKER_HEAD: &[u8] = b"<SRX_SUDO_";
/// Longest marker: the head, a nonce of up to 64 bytes and `>`. Same bound the
/// terminal display uses.
const MARKER_LONGEST: usize = 64;

/// `bytes` without the sudo prompt markers (`<SRX_SUDO_nonce>`). Only this action's
/// rewritten command prints one, so it is stripped by shape, as the terminal display
/// and the mirror strip do. A trailing piece cut off before its `>` (the interrupt
/// landed inside the prompt) goes too.
pub fn strip_markers(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at..].starts_with(MARKER_HEAD) {
            let rest = &bytes[at + MARKER_HEAD.len()..];
            let limit = rest.len().min(MARKER_LONGEST);
            if let Some(end) = rest[..limit].iter().position(|&b| b == b'>') {
                at += MARKER_HEAD.len() + end + 1;
                continue;
            }
            // A marker cut off before its `>`: no line break can be inside one.
            if rest.len() < MARKER_LONGEST && !rest.contains(&b'\n') {
                break;
            }
        }
        out.push(bytes[at]);
        at += 1;
    }
    out
}

/// A password source that has nothing: the run is stopped at the first prompt.
pub fn no_password() -> SecretFuture {
    Box::pin(async { None })
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = "<SRX_SUDO_ab12>";

    #[test]
    fn strip_markers_removes_whole_markers_and_keeps_the_text_around_them() {
        let got = strip_markers(b"before <SRX_SUDO_ab12> after");
        assert_eq!(String::from_utf8_lossy(&got), "before  after");
    }

    #[test]
    fn strip_markers_removes_a_trailing_marker_cut_off_before_its_end() {
        // The interrupt landed inside the second prompt: nothing after it is output.
        let got = strip_markers(b"<SRX_SUDO_ab12>\nSorry, try again.\n<SRX_SUDO_ab0");
        assert_eq!(String::from_utf8_lossy(&got), "\nSorry, try again.\n");
    }

    #[test]
    fn strip_markers_leaves_text_that_only_starts_like_a_marker() {
        let got = strip_markers(b"<SRX_SUDO_not a marker\nnext line");
        assert_eq!(
            String::from_utf8_lossy(&got),
            "<SRX_SUDO_not a marker\nnext line"
        );
    }

    #[test]
    fn sudo_marker_accepts_letters_and_digits_only() {
        assert_eq!(marker("ab12").as_deref(), Some(M));
        for bad in ["", "a b", "a'b", "a;b", "a\nb", &"x".repeat(65)] {
            assert_eq!(marker(bad), None, "{bad:?}");
        }
    }

    // 2026-12-05: a console echoes the line, so a prompt written out in the line would be
    // seen in the echo and taken for sudo's own.
    #[test]
    fn sudo_rewrite_for_echo_never_shows_the_whole_marker_in_the_line() {
        let line = rewrite_for_echo("sudo dmesg", "ab12").expect("rewritten");
        assert!(!line.contains(M), "{line}");
        assert!(line.contains("<SRX_SUDO_%s>"), "{line}");
        assert_eq!(
            line,
            "sudo -S -p \"$(printf '<SRX_SUDO_%s>' ab12)\" -- dmesg"
        );
    }

    #[test]
    fn sudo_rewrite_for_echo_keeps_options_and_leaves_other_commands_alone() {
        assert_eq!(
            rewrite_for_echo("sudo -u deploy id", "ab12").as_deref(),
            Some("sudo -S -p \"$(printf '<SRX_SUDO_%s>' ab12)\" -u deploy id")
        );
        for other in ["ls", "sudoedit /etc/hosts", "sudo", "echo sudo ls"] {
            assert_eq!(rewrite_for_echo(other, "ab12"), None, "{other:?}");
        }
        assert_eq!(rewrite_for_echo("sudo ls", "a b"), None);
    }

    #[test]
    fn sudo_rewrite_reads_the_password_from_stdin_with_our_prompt() {
        assert_eq!(
            rewrite("sudo systemctl restart ssh", M).as_deref(),
            Some("sudo -S -p '<SRX_SUDO_ab12>' -- systemctl restart ssh")
        );
        assert_eq!(
            rewrite("  sudo   ls -l /root", M).as_deref(),
            Some("sudo -S -p '<SRX_SUDO_ab12>' -- ls -l /root")
        );
    }

    #[test]
    fn sudo_rewrite_keeps_the_options_the_person_gave() {
        assert_eq!(
            rewrite("sudo -u deploy id", M).as_deref(),
            Some("sudo -S -p '<SRX_SUDO_ab12>' -u deploy id")
        );
    }

    #[test]
    fn sudo_rewrite_leaves_everything_else_alone() {
        for other in [
            "ls",
            "sudoedit /etc/hosts",
            "sudo",
            "sudo   ",
            "echo sudo ls",
            "",
        ] {
            assert_eq!(rewrite(other, M), None, "{other:?}");
        }
    }

    #[test]
    fn sudo_password_line_is_a_secret_with_a_newline() {
        let line = password_line(b"pw");
        assert!(line.is_secret());
        assert_eq!(line.as_slice(), b"pw\n");
    }

    #[test]
    fn sudo_watcher_counts_each_prompt_once() {
        let mut w = PromptWatcher::new(M);
        assert_eq!(w.feed(b"nothing here"), 0);
        assert_eq!(w.feed(b"<SRX_SUDO_ab12>"), 1);
        assert_eq!(w.feed(b"<SRX_SUDO_ab12>x<SRX_SUDO_ab12>"), 2);
    }

    #[test]
    fn sudo_watcher_finds_a_prompt_split_across_chunks_and_not_twice() {
        let mut w = PromptWatcher::new(M);
        assert_eq!(w.feed(b"<SRX_SU"), 0);
        assert_eq!(w.feed(b"DO_ab12>"), 1);
        // The tail of the counted prompt must not combine with later bytes.
        assert_eq!(w.feed(b"ab12>"), 0);
    }

    #[test]
    fn sudo_watcher_ignores_a_prompt_with_another_nonce() {
        let mut w = PromptWatcher::new(M);
        assert_eq!(w.feed(b"<SRX_SUDO_zzzz>"), 0);
    }
}
