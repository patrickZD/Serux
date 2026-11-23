//! HTML to plain text for the model (DESIGN.md 4.9.14, T86).
//!
//! Headings, paragraphs, lists, links, code and tables keep their shape; scripts,
//! forms, frames and everything hidden are dropped, as are zero-width and
//! direction-control characters. Text hidden by a style sheet cannot be known: a
//! stated gap in the design. The result is untrusted reference text, whatever it
//! says.

use crate::html::{decode_entities, is_hidden_char, Token, Tokenizer};

/// Nesting beyond this is read as text without further structure.
pub const MAX_DEPTH: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageText {
    pub title: String,
    pub text: String,
}

/// Elements dropped with everything inside them.
const DROPPED: [&str; 12] = [
    "script", "style", "noscript", "template", "form", "input", "button", "select", "textarea",
    "iframe", "object", "svg",
];
const VOID: [&str; 16] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr", "frame", "keygen",
];
const BLOCKS: [&str; 22] = [
    "p",
    "div",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "nav",
    "aside",
    "blockquote",
    "dl",
    "figure",
    "figcaption",
    "address",
    "details",
    "summary",
    "fieldset",
    "body",
    "html",
    "center",
    "caption",
    "menu",
];

pub fn html_to_text(html: &str) -> PageText {
    let mut c = Converter::default();
    for token in Tokenizer::new(html) {
        c.feed(token);
    }
    c.finish()
}

/// A character worth keeping: line breaks and tabs, and nothing invisible.
fn shown(c: char) -> bool {
    !is_hidden_char(c) || c == '\n' || c == '\t'
}

/// Where text goes, and how it is kept tidy as it arrives.
struct Out {
    buf: String,
    /// The last thing written was a newline or nothing.
    line_start: bool,
    last_space: bool,
}

impl Default for Out {
    fn default() -> Self {
        Self::new()
    }
}

impl Out {
    fn new() -> Self {
        Self {
            buf: String::new(),
            line_start: true,
            last_space: false,
        }
    }

    /// Text that runs together: white space collapses to one space.
    fn text(&mut self, raw: &str) {
        for c in raw.chars().filter(|&c| shown(c)) {
            if c.is_whitespace() {
                if !self.line_start && !self.last_space {
                    self.buf.push(' ');
                    self.last_space = true;
                }
            } else {
                self.buf.push(c);
                self.line_start = false;
                self.last_space = false;
            }
        }
    }

    /// Text kept as written, line breaks included (inside `pre`).
    fn raw(&mut self, raw: &str) {
        for c in raw.chars().filter(|&c| shown(c)) {
            self.buf.push(if c == '\r' { '\n' } else { c });
            self.line_start = c == '\n';
            self.last_space = false;
        }
    }

    /// Markers and fences, written as they are.
    fn literal(&mut self, s: &str) {
        self.buf.push_str(s);
        self.line_start = false;
        self.last_space = s.ends_with(' ');
    }

    /// A separator that brings its own spaces: none doubled in front of it.
    fn separator(&mut self, s: &str) {
        let kept = self.buf.trim_end_matches(' ').len();
        self.buf.truncate(kept);
        self.literal(s);
    }

    fn line_break(&mut self) {
        if self.line_start {
            return;
        }
        let kept = self.buf.trim_end_matches(' ').len();
        self.buf.truncate(kept);
        self.buf.push('\n');
        self.line_start = true;
        self.last_space = false;
    }

    fn block_break(&mut self) {
        self.line_break();
        if !self.buf.is_empty() && !self.buf.ends_with("\n\n") {
            self.buf.push('\n');
        }
    }
}

struct Frame {
    name: String,
    /// The element shaped the output when it opened, so it undoes that when it
    /// closes. False from `MAX_DEPTH` levels down, and for dropped elements.
    structural: bool,
    /// For a link: its target and where its text begins in the output.
    link: Option<(String, usize)>,
}

#[derive(Default)]
struct Converter {
    out: Out,
    stack: Vec<Frame>,
    /// Index in `stack` of the dropped element whose contents are being skipped.
    skip_at: Option<usize>,
    /// Open `ul` and `ol`: the next number for an ordered one.
    lists: Vec<Option<u32>>,
    /// Cells seen so far in the current row, per open table.
    cells: Vec<usize>,
    pre: usize,
    /// The newline right after `<pre>` is not part of the text.
    pre_fresh: bool,
    title: Option<String>,
}

impl Converter {
    fn feed(&mut self, token: Token<'_>) {
        match token {
            Token::Text(t) => self.text(t),
            Token::Raw { name, text } => self.raw(&name, text),
            Token::Open { name, attrs, .. } => self.open(name, &attrs),
            Token::Close { name } => self.close(&name),
        }
    }

    fn finish(mut self) -> PageText {
        self.out.line_break();
        PageText {
            title: self.title.unwrap_or_default(),
            text: tidy(&self.out.buf),
        }
    }

    fn skipping(&self) -> bool {
        self.skip_at.is_some()
    }

    fn text(&mut self, t: &str) {
        if self.skipping() {
            return;
        }
        let decoded = decode_entities(t);
        if self.pre > 0 {
            let body = if self.pre_fresh {
                decoded.strip_prefix('\n').unwrap_or(&decoded)
            } else {
                &decoded
            };
            self.pre_fresh = false;
            self.out.raw(body);
        } else {
            self.out.text(&decoded);
        }
    }

    fn raw(&mut self, name: &str, text: &str) {
        if name == "title" && self.title.is_none() && !self.skipping() {
            let mut t = Out::new();
            t.text(&decode_entities(text));
            self.title = Some(t.buf.trim().to_owned());
        }
    }

    fn block(&mut self) {
        if self.cells.is_empty() {
            self.out.block_break();
        } else {
            self.out.text(" ");
        }
    }
}

/// Trailing spaces off every line, no more than one blank line in a row.
fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            if blank > 1 || out.is_empty() {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().to_owned()
}

fn attr<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
}

/// `hidden`, `aria-hidden="true"` and an inline `display:none`.
fn is_hidden(attrs: &[(String, String)]) -> bool {
    if attr(attrs, "hidden").is_some() {
        return true;
    }
    if attr(attrs, "aria-hidden").is_some_and(|v| v.trim().eq_ignore_ascii_case("true")) {
        return true;
    }
    attr(attrs, "style").is_some_and(|style| {
        let squeezed: String = style
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        squeezed.contains("display:none")
    })
}

mod render;
mod tags;
