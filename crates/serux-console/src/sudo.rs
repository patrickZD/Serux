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

/// A password source that has nothing: the run is stopped at the first prompt.
pub fn no_password() -> SecretFuture {
    Box::pin(async { None })
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = "<SRX_SUDO_ab12>";

    #[test]
    fn sudo_marker_accepts_letters_and_digits_only() {
        assert_eq!(marker("ab12").as_deref(), Some(M));
        for bad in ["", "a b", "a'b", "a;b", "a\nb", &"x".repeat(65)] {
            assert_eq!(marker(bad), None, "{bad:?}");
        }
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
