//! Escaping, cutting and wrapping of tool results (DESIGN.md 4.9.11).
//!
//! Order matters: the caller redacts first, so a redaction placeholder is never
//! split; this module then escapes, cuts to the budget and wraps.

const OPEN_TAG: &str = "device_output";
const CLOSE_TAG: &str = "/device_output";
/// Beijing time, the zone of the exported text logs.
const BEIJING_OFFSET_MS: i64 = 8 * 3600 * 1000;
const DAY_MS: i64 = 86_400_000;

/// Turns `<` into `&lt;` where it would open or close a `<device_output>` tag,
/// in any letter case, so device text cannot end the wrapper early.
pub fn escape_delims(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for (i, c) in raw.char_indices() {
        if c == '<' && starts_a_delimiter(&raw.as_bytes()[i + 1..]) {
            out.push_str("&lt;");
        } else {
            out.push(c);
        }
    }
    out
}

fn starts_a_delimiter(after_lt: &[u8]) -> bool {
    [OPEN_TAG, CLOSE_TAG].iter().any(|tag| {
        after_lt
            .get(..tag.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(tag.as_bytes()))
    })
}

/// A value placed inside a double-quoted attribute.
pub(super) fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `hh:mm:ss.mmm` in Beijing time (UTC+8).
pub fn clock(unix_ms: i64) -> String {
    let t = unix_ms.saturating_add(BEIJING_OFFSET_MS).rem_euclid(DAY_MS);
    let (h, m, s, ms) = (t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t % 1000);
    format!("{h:02}:{m:02}:{s:02}.{ms:03}")
}

fn gap_marker(omitted: usize) -> String {
    format!("\n[…省略 {omitted} 字节…]\n")
}

/// Keeps the head and the tail of `text` so the result is at most `max` bytes
/// (when `max` is not smaller than the marker itself). Returns the text and how
/// many bytes were left out. Never cuts inside a character.
pub fn truncate_middle(text: &str, max: usize) -> (String, usize) {
    if text.len() <= max {
        return (text.to_owned(), 0);
    }
    let keep = max.saturating_sub(gap_marker(text.len()).len());
    let head_end = floor_boundary(text, keep / 2);
    let tail_start = ceil_boundary(text, text.len() - (keep - keep / 2));
    let omitted = tail_start - head_end;
    let out = format!(
        "{}{}{}",
        &text[..head_end],
        gap_marker(omitted),
        &text[tail_start..]
    );
    (out, omitted)
}

fn floor_boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn ceil_boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// The final text of a device-output result: notes (ours), then the redacted
/// body with delimiters escaped, cut so that the whole string, wrapper
/// included, stays within `max` bytes. Also returns the bytes left out.
pub fn seal(connection: &str, source: &str, notes: &str, body: &str, max: u64) -> (String, usize) {
    let header = format!(
        "<device_output connection=\"{}\" source=\"{source}\" untrusted=\"true\">\n",
        escape_attr(connection)
    );
    let footer = "\n</device_output>";
    let inner = format!("{notes}{}", escape_delims(body));
    let room = usize::try_from(max)
        .unwrap_or(usize::MAX)
        .saturating_sub(header.len() + footer.len());
    let (cut, omitted) = truncate_middle(&inner, room);
    (format!("{header}{cut}{footer}"), omitted)
}

/// A result that is not device output (the connection list): escaped and cut,
/// without a wrapper.
pub fn plain(text: &str, max: u64) -> (String, usize) {
    let max = usize::try_from(max).unwrap_or(usize::MAX);
    truncate_middle(&escape_delims(text), max)
}
