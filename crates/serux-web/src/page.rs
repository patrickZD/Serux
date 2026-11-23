//! Cutting a page into parts and wrapping it for the model (DESIGN.md 4.9.14).

/// How far back from the cut a line end may be and still be used: past this the
/// part would be too short to be worth it.
const LINE_END_WINDOW_PERCENT: usize = 20;

/// One part of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub text: String,
    /// Where this part begins, in characters.
    pub start: usize,
    /// Where the next part begins, or `None` when this one reaches the end.
    pub next_start: Option<usize>,
}

/// At most `max_chars` characters of `text` from character `start` on. When the
/// part is cut, it ends at a line end if one is near; `next_start` is then the
/// `start` for the following part, so reading on loses nothing and repeats
/// nothing. Offsets count characters, never bytes, so no character is split.
pub fn cut_from(text: &str, start: usize, max_chars: usize) -> Part {
    let chars: Vec<char> = text.chars().collect();
    if start >= chars.len() {
        return Part {
            text: String::new(),
            start,
            next_start: None,
        };
    }
    // A limit of zero would never move; one character is the least a part holds.
    let limit = max_chars.max(1);
    let end = start.saturating_add(limit);
    if end >= chars.len() {
        return Part {
            text: chars[start..].iter().collect(),
            start,
            next_start: None,
        };
    }
    let end = line_end_before(&chars, start, end, limit);
    Part {
        text: chars[start..end].iter().collect(),
        start,
        next_start: Some(end),
    }
}

/// The position just after the last line end in the final part of the window, or
/// `end` when there is none.
fn line_end_before(chars: &[char], start: usize, end: usize, limit: usize) -> usize {
    let earliest = end
        .saturating_sub(limit * LINE_END_WINDOW_PERCENT / 100)
        .max(start + 1);
    (earliest..end)
        .rev()
        .find(|&i| chars[i - 1] == '\n')
        .unwrap_or(end)
}

/// `<web_page source="..." k="v" untrusted="true">` around `body` (DESIGN.md
/// 4.9.14). The body may not end the wrapper: a `<` that would open or close a
/// `web_page` tag is written `&lt;`, whatever the letter case. Attribute values
/// are escaped. `untrusted="true"` is always last and always there.
pub fn wrap_web_page(source: &str, attrs: &[(&str, &str)], body: &str) -> String {
    let mut open = format!("<web_page source=\"{}\"", escape_attr(source));
    for (name, value) in attrs {
        open.push_str(&format!(" {name}=\"{}\"", escape_attr(value)));
    }
    open.push_str(" untrusted=\"true\">");
    format!("{open}\n{}\n</web_page>", escape_delims(body))
}

fn escape_delims(raw: &str) -> String {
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
    ["web_page", "/web_page"].iter().any(|tag| {
        after_lt
            .get(..tag.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(tag.as_bytes()))
    })
}

fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
