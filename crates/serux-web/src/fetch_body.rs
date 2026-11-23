//! What a fetched body is allowed to be, and how it becomes text for the model
//! (DESIGN.md 4.9.14): a few content types, UTF-8 only, never guessed.

use crate::html::is_hidden_char;
use crate::html_text::html_to_text;
use crate::WebError;

/// What a page turned into.
pub(crate) struct Body {
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Html,
    Plain,
}

/// The media type without parameters, lower case: `text/html; charset=x` is
/// `text/html`.
pub(crate) fn essence(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

/// `text/html` is drawn as a page; the other accepted types are text as it is.
/// Anything else, a missing type included, is not read (PDFs and images too).
pub(crate) fn kind_of(essence: &str) -> Result<Kind, WebError> {
    match essence {
        "text/html" => Ok(Kind::Html),
        "text/plain" | "text/markdown" | "application/json" | "application/xml" | "text/xml" => {
            Ok(Kind::Plain)
        }
        _ => Err(WebError::Unsupported("content type")),
    }
}

/// The `charset` parameter of a content type, unquoted and lower case.
fn declared_charset(content_type: &str) -> Option<String> {
    content_type.split(';').skip(1).find_map(|param| {
        let (name, value) = param.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| value.trim().trim_matches(['"', '\'']).to_ascii_lowercase())
    })
}

fn is_utf8_name(name: &str) -> bool {
    matches!(name.trim(), "utf-8" | "utf8" | "us-ascii" | "ascii")
}

/// A `<meta charset=...>` or `<meta http-equiv content="...charset=...">` in the
/// first bytes of a page: the encoding it declares, lower case.
fn meta_charset(head: &[u8]) -> Option<String> {
    let lower = String::from_utf8_lossy(head).to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("<meta") {
        let tag_start = from + at;
        let tag_end = lower[tag_start..]
            .find('>')
            .map_or(lower.len(), |i| tag_start + i);
        let tag = &lower[tag_start..tag_end];
        if let Some(i) = tag.find("charset=") {
            let rest = tag[i + "charset=".len()..].trim_start_matches(['"', '\'', ' ']);
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
                .collect();
            return Some(name);
        }
        from = tag_end.max(tag_start + 1);
    }
    None
}

/// Turns the bytes into text, or says why they cannot be read. `cut` says the
/// download stopped before the end, so a character cut in half at the end is not
/// an encoding error.
pub(crate) fn to_text(content_type: &str, bytes: &[u8], cut: bool) -> Result<Body, WebError> {
    let kind = kind_of(&essence(content_type))?;
    if declared_charset(content_type).is_some_and(|c| !is_utf8_name(&c)) {
        return Err(WebError::Unsupported("encoding"));
    }
    if kind == Kind::Html {
        let head = &bytes[..bytes.len().min(2048)];
        if meta_charset(head).is_some_and(|c| !is_utf8_name(&c)) {
            return Err(WebError::Unsupported("encoding"));
        }
    }
    let text = utf8(bytes, cut)?;
    Ok(match kind {
        Kind::Html => {
            let page = html_to_text(text);
            Body {
                title: page.title,
                text: page.text,
            }
        }
        Kind::Plain => Body {
            title: String::new(),
            text: plain(text),
        },
    })
}

fn utf8(bytes: &[u8], cut: bool) -> Result<&str, WebError> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(text),
        // Only the very end is incomplete, and only because the download was cut.
        Err(e) if cut && e.error_len().is_none() => std::str::from_utf8(&bytes[..e.valid_up_to()])
            .map_err(|_| WebError::Unsupported("encoding")),
        Err(_) => Err(WebError::Unsupported("encoding")),
    }
}

/// Text that is not a page: kept as it is, without the invisible and
/// direction-control characters, and with plain line ends.
pub(crate) fn plain(text: &str) -> String {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n");
    unified
        .chars()
        .filter(|&c| !is_hidden_char(c) || c == '\n' || c == '\t')
        .collect()
}
