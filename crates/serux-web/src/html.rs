//! A forgiving HTML tokenizer and entity decoder (DESIGN.md 4.9.14, T86).
//!
//! One pass over the text, no recursion, no allocation per nesting level: the
//! page cannot make this run deeper than it is long. A tag that is cut off by
//! the end of the page is dropped, never guessed at.

/// What the page is made of, in order.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Token<'a> {
    Text(&'a str),
    Open {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    Close {
        name: String,
    },
    /// The body of `script`, `style`, `textarea` or `title`, up to its end tag.
    /// Tags inside it are not tags.
    Raw {
        name: String,
        text: &'a str,
    },
}

const RAW_TEXT: [&str; 4] = ["script", "style", "textarea", "title"];

pub(crate) struct Tokenizer<'a> {
    src: &'a str,
    pos: usize,
    /// The element whose raw body comes next.
    raw_for: Option<String>,
}

impl<'a> Tokenizer<'a> {
    pub(crate) fn new(src: &'a str) -> Self {
        Self {
            src,
            pos: 0,
            raw_for: None,
        }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    /// The raw body of `name`, up to (not including) its end tag.
    fn raw_body(&mut self, name: String) -> Option<Token<'a>> {
        let rest = self.rest();
        let end = find_end_tag(rest, &name).unwrap_or(rest.len());
        self.pos += end;
        (end > 0).then(|| Token::Raw {
            name,
            text: &rest[..end],
        })
    }

    /// A tag or a comment starting at `<`. `None` means "keep going": a
    /// comment or a declaration was skipped.
    fn markup(&mut self) -> Option<Token<'a>> {
        let rest = self.rest();
        let after = rest.as_bytes().get(1).copied();
        match after {
            Some(b'!') if rest.starts_with("<!--") => {
                self.pos += rest[4..].find("-->").map_or(rest.len(), |i| 4 + i + 3);
                None
            }
            Some(b'!' | b'?') => {
                self.pos += rest.find('>').map_or(rest.len(), |i| i + 1);
                None
            }
            Some(b'/') if rest.as_bytes().get(2).is_some_and(u8::is_ascii_alphabetic) => {
                let (name, _, _, end) = parse_tag(&rest[2..]);
                self.pos += 2 + end;
                Some(Token::Close { name })
            }
            Some(c) if c.is_ascii_alphabetic() => {
                let (name, attrs, self_closing, end) = parse_tag(&rest[1..]);
                self.pos += 1 + end;
                if !self_closing && RAW_TEXT.contains(&name.as_str()) {
                    self.raw_for = Some(name.clone());
                }
                Some(Token::Open {
                    name,
                    attrs,
                    self_closing,
                })
            }
            // A `<` that starts nothing, as in "a < b".
            _ => {
                self.pos += 1;
                Some(Token::Text("<"))
            }
        }
    }
}

impl<'a> Iterator for Tokenizer<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            if let Some(name) = self.raw_for.take() {
                if let Some(raw) = self.raw_body(name) {
                    return Some(raw);
                }
            }
            if self.pos >= self.src.len() {
                return None;
            }
            if !self.rest().starts_with('<') {
                let rest = self.rest();
                let end = rest.find('<').unwrap_or(rest.len());
                self.pos += end;
                return Some(Token::Text(&rest[..end]));
            }
            if let Some(token) = self.markup() {
                return Some(token);
            }
        }
    }
}

/// Where `</name` begins, ignoring letter case.
fn find_end_tag(text: &str, name: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(i) = text[from..].find("</") {
        let at = from + i;
        let head = bytes.get(at + 2..at + 2 + name.len())?;
        if head.eq_ignore_ascii_case(name.as_bytes()) {
            return Some(at);
        }
        from = at + 2;
    }
    None
}

type Tag = (String, Vec<(String, String)>, bool, usize);

/// A tag after its `<` (and `/`): name, attributes, whether it ends in `/>`, and
/// the offset just past the closing `>`. A tag that never closes uses the rest
/// of the text and gives no attributes.
fn parse_tag(s: &str) -> Tag {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'/' && b[i] != b'>' {
        i += 1;
    }
    let name = s[..i].to_ascii_lowercase();
    let mut attrs = Vec::new();
    let mut self_closing = false;
    loop {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            self_closing = b[i] == b'/';
            i += 1;
        }
        match b.get(i) {
            None => return (name, Vec::new(), false, b.len()),
            Some(b'>') => return (name, attrs, self_closing, i + 1),
            Some(_) => {
                self_closing = false;
                let (attr, next) = parse_attr(s, i);
                attrs.push(attr);
                i = next;
            }
        }
    }
}

/// One attribute starting at `from`: its lower-cased name and raw value, and where
/// the next one starts.
fn parse_attr(s: &str, from: usize) -> ((String, String), usize) {
    let b = s.as_bytes();
    let mut i = from;
    while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'=' | b'>' | b'/') {
        i += 1;
    }
    let name = s[from..i].to_ascii_lowercase();
    let mut j = i;
    while j < b.len() && b[j].is_ascii_whitespace() {
        j += 1;
    }
    if b.get(j) != Some(&b'=') {
        // No value: `hidden`. The whitespace is left for the caller.
        return ((name, String::new()), i.max(from + 1).min(b.len()));
    }
    j += 1;
    while j < b.len() && b[j].is_ascii_whitespace() {
        j += 1;
    }
    let (value, end) = match b.get(j) {
        Some(&q) if q == b'"' || q == b'\'' => {
            let close = s[j + 1..].find(q as char).map(|k| j + 1 + k);
            (
                &s[j + 1..close.unwrap_or(b.len())],
                close.map_or(b.len(), |c| c + 1),
            )
        }
        _ => {
            let mut k = j;
            while k < b.len() && !b[k].is_ascii_whitespace() && b[k] != b'>' {
                k += 1;
            }
            (&s[j..k], k)
        }
    };
    ((name, value.to_owned()), end)
}

/// Decodes the entities of a text or an attribute value. An entity that is not
/// known, or a number that is not a character, stays as written.
pub(crate) fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        match entity_at(rest) {
            Some((decoded, used)) => {
                out.push_str(&decoded);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The entity at the start of `s` (which begins with `&`): its text and how many
/// bytes it took.
fn entity_at(s: &str) -> Option<(String, usize)> {
    // Looked for in bytes: `;` is ASCII, so the position is always a character
    // boundary, which cutting the str at byte 12 is not.
    let window = &s.as_bytes()[..s.len().min(12)];
    let semi = window.iter().position(|&b| b == b';')?;
    let body = &s[1..semi];
    let decoded = if let Some(num) = body.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse::<u32>().ok()?,
        };
        char::from_u32(code).filter(|c| *c != '\0')?.to_string()
    } else {
        named(body)?.to_owned()
    };
    Some((decoded, semi + 1))
}

fn named(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        "copy" => "\u{a9}",
        "reg" => "\u{ae}",
        "trade" => "\u{2122}",
        "hellip" => "\u{2026}",
        "mdash" => "\u{2014}",
        "ndash" => "\u{2013}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "ldquo" => "\u{201c}",
        "rdquo" => "\u{201d}",
        "laquo" => "\u{ab}",
        "raquo" => "\u{bb}",
        "bull" => "\u{2022}",
        "middot" => "\u{b7}",
        "times" => "\u{d7}",
        "deg" => "\u{b0}",
        "plusmn" => "\u{b1}",
        "rarr" => "\u{2192}",
        "larr" => "\u{2190}",
        _ => return None,
    })
}

/// A character the page may not show the model: invisible, or one that changes
/// the order text is read in. Both are ways to hide or disguise text.
pub(crate) fn is_hidden_char(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{61c}' | '\u{180e}'
        | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2064}'
        | '\u{2066}'..='\u{206f}'
        | '\u{feff}')
        || (c.is_control() && !matches!(c, '\n' | '\t'))
}
