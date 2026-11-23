//! What each element does to the output when it opens and closes.

use super::{is_hidden, Converter, Frame, DROPPED, MAX_DEPTH, VOID};
use crate::html::{decode_entities, is_hidden_char};

/// A link longer than this is not worth the model's attention.
const MAX_HREF: usize = 500;

pub(super) fn heading_level(name: &str) -> Option<usize> {
    let rest = name.strip_prefix('h')?;
    let n: usize = rest.parse().ok()?;
    ((1..=6).contains(&n) && rest.len() == 1).then_some(n)
}

/// A link target worth showing: `http`, `https` or relative. Scripts, data URLs
/// and bare fragments are dropped.
pub(super) fn clean_href(raw: &str) -> Option<String> {
    let decoded = decode_entities(raw);
    let href: String = decoded
        .chars()
        .filter(|&c| !is_hidden_char(c) && !c.is_whitespace())
        .collect();
    if href.is_empty() || href.starts_with('#') || href.len() > MAX_HREF {
        return None;
    }
    let colon = href.find(':');
    let first_path = href.find(['/', '?', '#']);
    match (colon, first_path) {
        (Some(c), p) if p.is_none_or(|p| c < p) => {
            let scheme = href[..c].to_ascii_lowercase();
            matches!(scheme.as_str(), "http" | "https").then_some(href)
        }
        _ => Some(href),
    }
}

impl Converter {
    /// `<div/>` is an open tag in HTML: only the void elements end themselves, so
    /// the tokenizer's self-closing flag is not used here.
    pub(super) fn open(&mut self, name: String, attrs: &[(String, String)]) {
        let void = VOID.contains(&name.as_str());
        if self.skipping() {
            if !void {
                self.push(name, false, None);
            }
            return;
        }
        if DROPPED.contains(&name.as_str()) || is_hidden(attrs) {
            if !void {
                self.push(name, false, None);
                self.skip_at = Some(self.stack.len() - 1);
            }
            return;
        }
        self.close_implied(&name);
        let structural = self.stack.len() < MAX_DEPTH;
        let link = if structural {
            self.render_open(&name, attrs)
        } else {
            None
        };
        if !void {
            self.push(name, structural, link);
        }
    }

    fn push(&mut self, name: String, structural: bool, link: Option<(String, usize)>) {
        self.stack.push(Frame {
            name,
            structural,
            link,
        });
    }

    pub(super) fn close(&mut self, name: &str) {
        let Some(at) = self.stack.iter().rposition(|f| f.name == name) else {
            return;
        };
        self.pop_to(at);
        if self.skip_at.is_some_and(|s| at <= s) {
            self.skip_at = None;
        }
    }

    /// Closes everything above and including `at`, innermost first. What was
    /// open while skipping was never drawn (`structural` is false), so it is not
    /// undone either.
    fn pop_to(&mut self, at: usize) {
        while self.stack.len() > at {
            let Some(frame) = self.stack.pop() else { break };
            if frame.structural {
                self.render_close(&frame);
            }
        }
    }

    /// HTML ends some elements by itself: a new `li` ends the open one.
    fn close_implied(&mut self, name: &str) {
        let (target, stop): (&str, &[&str]) = match name {
            "li" => ("li", &["ul", "ol"]),
            "p" => ("p", &["div", "td", "th", "li", "body"]),
            "tr" => ("tr", &["table"]),
            "td" | "th" => ("td", &["tr", "table"]),
            _ => return,
        };
        for (idx, f) in self.stack.iter().enumerate().rev() {
            if f.name == target || (target == "td" && f.name == "th") {
                self.pop_to(idx);
                return;
            }
            if stop.contains(&f.name.as_str()) {
                return;
            }
        }
    }
}
