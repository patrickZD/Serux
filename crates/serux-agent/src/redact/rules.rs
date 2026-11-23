//! Structural matchers. Each finder returns spans on the original text; the
//! caller merges overlaps and substitutes placeholders in one pass.
//!
//! Every matcher looks at key names, header names, PEM boundaries, URL syntax or
//! fixed prefixes. None of them looks at how random a string appears (ADR-0014).

use zeroize::Zeroizing;

use super::Category;

/// What the web tier replaces (DESIGN.md 4.11). Never produced for a model request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WebKind {
    PrivateIp,
    Mac,
    DeviceId,
}

impl WebKind {
    pub(super) fn placeholder(self) -> &'static str {
        match self {
            WebKind::PrivateIp => "<PRIVATE_IP>",
            WebKind::Mac => "<MAC>",
            WebKind::DeviceId => "<DEVICE_ID>",
        }
    }
}

/// What produced a span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Builtin(Category),
    Web(WebKind),
    /// Index into the redactor's normalized custom word list.
    Custom(usize),
}

impl Kind {
    /// Lower value wins when spans overlap: the ordinary categories first, then
    /// the web tier, custom words last.
    pub(super) fn priority(self) -> usize {
        match self {
            Kind::Builtin(category) => category as usize,
            Kind::Web(kind) => Category::ALL.len() + kind as usize,
            Kind::Custom(_) => usize::MAX,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Span {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

fn span(start: usize, end: usize, category: Category) -> Span {
    Span {
        start,
        end,
        kind: Kind::Builtin(category),
    }
}

/// Values shorter than this get no exact match: it would replace ordinary
/// words in logs (DESIGN.md section 4.11).
const MIN_EXACT_LEN: usize = 4;

pub(super) fn find_exact(text: &str, secrets: &[Zeroizing<String>]) -> Vec<Span> {
    let mut spans = Vec::new();
    for secret in secrets.iter().filter(|s| s.len() >= MIN_EXACT_LEN) {
        for (start, found) in text.match_indices(secret.as_str()) {
            spans.push(span(start, start + found.len(), Category::Credential));
        }
    }
    spans
}

pub(super) fn find_custom(text: &str, words: &[String]) -> Vec<Span> {
    let hay = text.as_bytes();
    let mut spans = Vec::new();
    for (index, word) in words.iter().enumerate() {
        let needle = word.as_bytes();
        if needle.is_empty() || needle.len() > hay.len() {
            continue;
        }
        // ASCII case folding only: a match of valid UTF-8 starts on a char boundary.
        for start in 0..=hay.len() - needle.len() {
            if hay[start..start + needle.len()].eq_ignore_ascii_case(needle) {
                spans.push(Span {
                    start,
                    end: start + needle.len(),
                    kind: Kind::Custom(index),
                });
            }
        }
    }
    spans
}

const PEM_BEGIN: &str = "-----BEGIN ";
const PEM_END: &str = "-----END ";
const PEM_DASHES: &str = "-----";

/// `-----BEGIN ... PRIVATE KEY-----` up to the matching END line. A block with
/// no END line (truncated output) runs to the end of the text.
pub(super) fn find_private_keys(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(rel) = text[from..].find(PEM_BEGIN) {
        let start = from + rel;
        let label_start = start + PEM_BEGIN.len();
        let Some(header_end) = private_key_header_end(text, label_start) else {
            from = label_start;
            continue;
        };
        let end = private_key_end(text, header_end);
        spans.push(span(start, end, Category::PrivateKey));
        from = end.max(header_end);
    }
    spans
}

fn is_private_key_label(label: &str) -> bool {
    let label = label.strip_suffix(" BLOCK").unwrap_or(label);
    label.ends_with("PRIVATE KEY") && label.bytes().all(|b| b.is_ascii_uppercase() || b == b' ')
}

/// Returns the offset just after the closing dashes of a private-key header.
fn private_key_header_end(text: &str, label_start: usize) -> Option<usize> {
    let line = text[label_start..].lines().next()?;
    let close = line.find(PEM_DASHES)?;
    is_private_key_label(&line[..close]).then_some(label_start + close + PEM_DASHES.len())
}

fn private_key_end(text: &str, from: usize) -> usize {
    let mut at = from;
    while let Some(rel) = text[at..].find(PEM_END) {
        let label_start = at + rel + PEM_END.len();
        let line = text[label_start..].lines().next().unwrap_or("");
        if let Some(close) = line.find(PEM_DASHES) {
            if line[..close].contains("PRIVATE KEY") {
                return label_start + close + PEM_DASHES.len();
            }
        }
        at = label_start;
    }
    text.len()
}

const AUTH_HEADERS: [&str; 4] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
];

/// Values of `Authorization`, `Proxy-Authorization`, `Cookie`, `Set-Cookie`.
/// The header name must start a line or follow whitespace or a quote, so
/// `cookies: 3` and `X-Cookie: a` are left alone.
pub(super) fn find_auth_headers(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut base = 0;
    for line in text.split_inclusive('\n') {
        scan_header_line(line, base, &mut spans);
        base += line.len();
    }
    spans
}

fn scan_header_line(line: &str, base: usize, spans: &mut Vec<Span>) {
    let bytes = line.as_bytes();
    let content_end = line.trim_end_matches(['\r', '\n']).len();
    let mut i = 0;
    while i < content_end {
        let prev = if i == 0 { None } else { Some(bytes[i - 1]) };
        let starts = prev.is_none_or(|p| matches!(p, b' ' | b'\t' | b'\'' | b'"'));
        if starts {
            if let Some((start, end)) = header_value(bytes, i, content_end, prev) {
                spans.push(span(base + start, base + end, Category::AuthHeader));
                i = end;
                continue;
            }
        }
        i += 1;
    }
}

/// Value range if a header name starts at `at`. A header inside quotes ends at
/// the closing quote, otherwise at the end of the line.
fn header_value(
    bytes: &[u8],
    at: usize,
    line_end: usize,
    prev: Option<u8>,
) -> Option<(usize, usize)> {
    let name_len = AUTH_HEADERS.iter().find_map(|name| {
        let n = name.len();
        (at + n <= line_end && bytes[at..at + n].eq_ignore_ascii_case(name.as_bytes())).then_some(n)
    })?;
    let mut j = at + name_len;
    j = skip_blanks(bytes, j, line_end);
    if bytes.get(j) != Some(&b':') || j >= line_end {
        return None;
    }
    let start = skip_blanks(bytes, j + 1, line_end);
    let end = match prev {
        Some(q @ (b'\'' | b'"')) => bytes[start..line_end]
            .iter()
            .position(|b| *b == q)
            .map_or(line_end, |p| start + p),
        _ => line_end,
    };
    (end > start).then_some((start, end))
}

fn skip_blanks(bytes: &[u8], mut at: usize, end: usize) -> usize {
    while at < end && matches!(bytes[at], b' ' | b'\t') {
        at += 1;
    }
    at
}

/// `scheme://user:password@host`: only the password part.
pub(super) fn find_url_passwords(text: &str) -> Vec<Span> {
    text.match_indices("://")
        .filter_map(|(at, _)| url_password_span(text, at))
        .collect()
}

fn url_password_span(text: &str, at: usize) -> Option<Span> {
    let before = text[..at].bytes().next_back()?;
    if !before.is_ascii_alphabetic() {
        return None;
    }
    let auth_start = at + 3;
    let rest = &text[auth_start..];
    let auth_len = rest
        .find(|c: char| matches!(c, '/' | '?' | '#' | '"' | '\'' | '<' | '>') || c.is_whitespace())
        .unwrap_or(rest.len());
    let auth = &rest[..auth_len];
    let userinfo = &auth[..auth.rfind('@')?];
    let colon = userinfo.find(':')?;
    let start = auth_start + colon + 1;
    let end = auth_start + userinfo.len();
    (end > start).then(|| span(start, end, Category::UrlPassword))
}

const SENSITIVE_TERMS: [&str; 10] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "api_key",
    "apikey",
    "psk",
    "private_key",
    "access_key",
];

fn is_key_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

fn has_sensitive_term(key: &str) -> bool {
    let folded: String = key
        .chars()
        .map(|c| {
            if matches!(c, '-' | '.') {
                '_'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect();
    SENSITIVE_TERMS.iter().any(|term| folded.contains(term))
}

/// Values of keys such as `DB_PASSWORD=...` or `"token": "..."`. The key is kept.
pub(super) fn find_sensitive_values(text: &str) -> Vec<Span> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if !is_key_byte(bytes[i]) {
            i += 1;
            continue;
        }
        let end = bytes[i..]
            .iter()
            .position(|b| !is_key_byte(*b))
            .map_or(bytes.len(), |p| i + p);
        if has_sensitive_term(&text[i..end]) {
            if let Some((start, stop)) = key_value_range(text, i, end) {
                spans.push(span(start, stop, Category::SensitiveKey));
            }
        }
        i = end;
    }
    spans
}

/// True when only whitespace, an opening quote, or `export `/`set `/`- ` precede
/// the key on its line. Such a value may contain spaces, so it runs to line end.
fn starts_line(text: &str, key_start: usize) -> bool {
    let line_start = text[..key_start].rfind('\n').map_or(0, |p| p + 1);
    let mut prefix = text[line_start..key_start].trim_start();
    prefix = prefix.strip_suffix(['"', '\'']).unwrap_or(prefix);
    for lead in ["export ", "set ", "- "] {
        prefix = prefix.strip_prefix(lead).unwrap_or(prefix).trim_start();
    }
    prefix.is_empty()
}

fn key_value_range(text: &str, key_start: usize, key_end: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut j = key_end;
    if matches!(bytes.get(j), Some(b'"' | b'\'')) {
        j += 1;
    }
    j = skip_blanks(bytes, j, bytes.len());
    let sep = *bytes.get(j)?;
    let next = bytes.get(j + 1).copied();
    let bad_next = match sep {
        b':' => matches!(next, Some(b':' | b'/')),
        b'=' => next == Some(b'='),
        _ => return None,
    };
    if bad_next {
        return None;
    }
    let start = skip_blanks(bytes, j + 1, bytes.len());
    value_end(text, start, starts_line(text, key_start))
}

fn value_end(text: &str, start: usize, to_line_end: bool) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let first = *bytes.get(start)?;
    if matches!(first, b'\r' | b'\n') {
        return None;
    }
    let line_end = bytes[start..]
        .iter()
        .position(|b| matches!(b, b'\r' | b'\n'))
        .map_or(bytes.len(), |p| start + p);
    let (from, to) = if matches!(first, b'"' | b'\'') {
        let close = bytes[start + 1..line_end].iter().position(|b| *b == first);
        (start + 1, close.map_or(line_end, |p| start + 1 + p))
    } else if to_line_end {
        (start, start + text[start..line_end].trim_end().len())
    } else {
        let stop = bytes[start..line_end]
            .iter()
            .position(|b| matches!(b, b' ' | b'\t' | b'&' | b'"' | b'\''));
        (start, stop.map_or(line_end, |p| start + p))
    };
    (to > from).then_some((from, to))
}

struct TokenRule {
    prefix: &'static str,
    body: fn(u8) -> bool,
    min_body: usize,
}

fn alnum(b: u8) -> bool {
    b.is_ascii_alphanumeric()
}
fn alnum_dash(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
}
fn upper_digit(b: u8) -> bool {
    b.is_ascii_uppercase() || b.is_ascii_digit()
}
fn alnum_hyphen(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-'
}

/// Known token formats. Extend this table when a new vendor prefix is needed.
const TOKEN_RULES: [TokenRule; 17] = [
    TokenRule {
        prefix: "AKIA",
        body: upper_digit,
        min_body: 16,
    },
    TokenRule {
        prefix: "ASIA",
        body: upper_digit,
        min_body: 16,
    },
    TokenRule {
        prefix: "ghp_",
        body: alnum,
        min_body: 30,
    },
    TokenRule {
        prefix: "gho_",
        body: alnum,
        min_body: 30,
    },
    TokenRule {
        prefix: "ghu_",
        body: alnum,
        min_body: 30,
    },
    TokenRule {
        prefix: "ghs_",
        body: alnum,
        min_body: 30,
    },
    TokenRule {
        prefix: "ghr_",
        body: alnum,
        min_body: 30,
    },
    TokenRule {
        prefix: "github_pat_",
        body: alnum_dash,
        min_body: 22,
    },
    TokenRule {
        prefix: "sk-",
        body: alnum_dash,
        min_body: 20,
    },
    TokenRule {
        prefix: "xoxb-",
        body: alnum_hyphen,
        min_body: 10,
    },
    TokenRule {
        prefix: "xoxp-",
        body: alnum_hyphen,
        min_body: 10,
    },
    TokenRule {
        prefix: "xoxa-",
        body: alnum_hyphen,
        min_body: 10,
    },
    TokenRule {
        prefix: "xoxs-",
        body: alnum_hyphen,
        min_body: 10,
    },
    TokenRule {
        prefix: "AIza",
        body: alnum_dash,
        min_body: 35,
    },
    TokenRule {
        prefix: "glpat-",
        body: alnum_dash,
        min_body: 20,
    },
    TokenRule {
        prefix: "npm_",
        body: alnum,
        min_body: 36,
    },
    TokenRule {
        prefix: "sk_live_",
        body: alnum,
        min_body: 16,
    },
];

pub(super) fn find_known_tokens(text: &str) -> Vec<Span> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    for rule in &TOKEN_RULES {
        for (at, _) in text.match_indices(rule.prefix) {
            if at > 0 && bytes[at - 1].is_ascii_alphanumeric() {
                continue;
            }
            let body_start = at + rule.prefix.len();
            let len = bytes[body_start..]
                .iter()
                .take_while(|b| (rule.body)(**b))
                .count();
            if len >= rule.min_body {
                spans.push(span(at, body_start + len, Category::KnownToken));
            }
        }
    }
    spans.extend(find_jwts(text));
    spans
}

fn b64url(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
}

/// `eyJ...` header, payload and signature separated by dots.
fn find_jwts(text: &str) -> Vec<Span> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    for (at, _) in text.match_indices("eyJ") {
        if at > 0 && bytes[at - 1].is_ascii_alphanumeric() {
            continue;
        }
        let mut pos = at;
        let mut lens = [0usize; 3];
        for (n, slot) in lens.iter_mut().enumerate() {
            *slot = bytes[pos..].iter().take_while(|b| b64url(**b)).count();
            pos += *slot;
            if n < 2 {
                if bytes.get(pos) != Some(&b'.') {
                    break;
                }
                pos += 1;
            }
        }
        if lens[0] >= 10 && lens[1] >= 10 && lens[2] >= 1 {
            spans.push(span(at, pos, Category::KnownToken));
        }
    }
    spans
}
