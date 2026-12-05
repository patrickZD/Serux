//! Parse suggested follow-up questions from an assistant answer (T187, DESIGN.md §4.9.18).
//!
//! The model is instructed to append a `<suggested_followups>["...","..."]</suggested_followups>`
//! block at the end of its final answer. This module extracts those questions and
//! returns the cleaned text (without the tag). Parsing failure is not an error:
//! the original text is returned unchanged and no suggestions are produced.

#[cfg(test)]
#[path = "followups_tests.rs"]
mod tests;

/// Maximum number of suggestions kept (extras are dropped silently).
const MAX_SUGGESTIONS: usize = 3;

/// Maximum byte length of a single suggestion; longer ones are truncated.
const MAX_SUGGESTION_BYTES: usize = 180; // ~60 CJK chars at 3 bytes each

const OPEN_TAG: &str = "<suggested_followups>";
const CLOSE_TAG: &str = "</suggested_followups>";

/// Result of extracting suggestions from assistant text.
pub struct Extracted {
    /// The display text with the tag block removed (trailing whitespace trimmed).
    pub text: String,
    /// The parsed suggestions, 0 to [`MAX_SUGGESTIONS`].
    pub suggestions: Vec<String>,
}

/// Extract suggested follow-ups from `text` and return the cleaned text.
///
/// When the tag is absent or the JSON inside is not a string array, the
/// original text is returned with an empty suggestions list — no error.
pub fn extract(text: &str) -> Extracted {
    let Some(open) = text.rfind(OPEN_TAG) else {
        return unchanged(text);
    };
    let after_open = open + OPEN_TAG.len();
    let Some(rel_close) = text[after_open..].find(CLOSE_TAG) else {
        return unchanged(text);
    };
    let close = after_open + rel_close;
    let json_str = text[after_open..close].trim();

    // Parse as a JSON array of strings.
    let Ok(arr) = serde_json::from_str::<Vec<String>>(json_str) else {
        return unchanged(text);
    };

    let suggestions: Vec<String> = arr
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .take(MAX_SUGGESTIONS)
        .map(|s| truncate(&s, MAX_SUGGESTION_BYTES))
        .collect();

    // PLACEHOLDER_REST
    // Remove the tag block and trailing whitespace.
    let before = text[..open].trim_end();
    let after = text[close + CLOSE_TAG.len()..].trim_start();
    let cleaned = if after.is_empty() {
        before.to_owned()
    } else {
        format!("{before}\n{after}")
    };

    Extracted {
        text: cleaned,
        suggestions,
    }
}

fn unchanged(text: &str) -> Extracted {
    Extracted {
        text: text.to_owned(),
        suggestions: Vec::new(),
    }
}

/// Truncate `s` to at most `max` bytes on a char boundary.
fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}
