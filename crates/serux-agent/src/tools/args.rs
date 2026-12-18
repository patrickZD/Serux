//! Hand-written input checks (DESIGN.md 4.9.11). Nothing is trusted: a field
//! the schema does not name is refused as well as a wrong one.

use serde_json::{Map, Value};

use super::{
    LinesWanted, ReadAttachment, ReadPdf, ReadTerminal, ReadTool, SearchAttachment, SearchTerminal,
    View, DEFAULT_ATTACH_LINES, DEFAULT_LAST_N, DEFAULT_MAX_HITS, MAX_ATTACH_ID_CHARS,
    MAX_ATTACH_LINES, MAX_CONNECTION_CHARS, MAX_LAST_N, MAX_MAX_HITS, MAX_PATTERN_CHARS,
};

/// Why an input was refused. The text is fixed wording plus a field name;
/// values the model sent are not echoed back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgError(pub String);

pub(super) fn refuse(field: &str, why: &str) -> ArgError {
    ArgError(format!("参数无效：{field}：{why}"))
}

pub fn parse(name: &str, input: &Value) -> Result<ReadTool, ArgError> {
    let fields = input
        .as_object()
        .ok_or_else(|| ArgError("参数无效：入参必须是 JSON 对象".to_owned()))?;
    match name {
        "list_connections" => {
            only(fields, &[])?;
            Ok(ReadTool::ListConnections)
        }
        "read_terminal" => {
            parse_read(&without_blank(fields, &["last_n", "since"])).map(ReadTool::ReadTerminal)
        }
        "search_terminal" => parse_search(&without_blank(fields, &["since", "until", "max_hits"]))
            .map(ReadTool::SearchTerminal),
        "read_attachment" => {
            parse_read_attachment(&without_blank(fields, &["from_line", "line_count"]))
                .map(ReadTool::ReadAttachment)
        }
        "search_attachment" => parse_search_attachment(&without_blank(fields, &["max_hits"]))
            .map(ReadTool::SearchAttachment),
        "read_pdf" => {
            parse_read_pdf(&without_blank(fields, &["pages", "render"])).map(ReadTool::ReadPdf)
        }
        _ => Err(ArgError("参数无效：没有这个工具".to_owned())),
    }
}

/// The `id` of an attachment, as the app gave it.
fn attachment_id(fields: &Map<String, Value>) -> Result<String, ArgError> {
    let text = fields
        .get("id")
        .and_then(Value::as_str)
        .filter(|t| {
            !t.is_empty()
                && t.chars().count() <= MAX_ATTACH_ID_CHARS
                && !t.chars().any(char::is_control)
        })
        .ok_or_else(|| refuse("id", "必填，附件的 id"))?;
    Ok(text.to_owned())
}

fn parse_read_attachment(fields: &Map<String, Value>) -> Result<ReadAttachment, ArgError> {
    only(fields, &["id", "from_line", "line_count"])?;
    let from_line = match fields.get("from_line") {
        None => 1,
        Some(v) => v
            .as_u64()
            .filter(|n| *n >= 1)
            .ok_or_else(|| refuse("from_line", "必须是从 1 起的整数"))?,
    };
    Ok(ReadAttachment {
        id: attachment_id(fields)?,
        from_line,
        line_count: ranged(fields, "line_count", MAX_ATTACH_LINES, DEFAULT_ATTACH_LINES)?,
    })
}

fn parse_search_attachment(fields: &Map<String, Value>) -> Result<SearchAttachment, ArgError> {
    only(fields, &["id", "pattern", "max_hits"])?;
    let pattern = fields
        .get("pattern")
        .and_then(Value::as_str)
        .filter(|p| !p.trim().is_empty() && p.chars().count() <= MAX_PATTERN_CHARS)
        .ok_or_else(|| refuse("pattern", "必填，字面文字，1 到 200 个字符，不是正则"))?;
    Ok(SearchAttachment {
        id: attachment_id(fields)?,
        pattern: pattern.to_owned(),
        max_hits: ranged(fields, "max_hits", MAX_MAX_HITS, DEFAULT_MAX_HITS)?,
    })
}

/// The longest `pages` value accepted (e.g. "1-99999"), in characters.
const MAX_PAGES_CHARS: usize = 32;

fn parse_read_pdf(fields: &Map<String, Value>) -> Result<ReadPdf, ArgError> {
    only(fields, &["token", "pages", "render"])?;
    let token = fields
        .get("token")
        .and_then(Value::as_str)
        .filter(|t| {
            !t.is_empty()
                && t.chars().count() <= MAX_ATTACH_ID_CHARS
                && !t.chars().any(char::is_control)
        })
        .ok_or_else(|| refuse("token", "必填，附件的 token"))?;
    let pages = fields
        .get("pages")
        .and_then(Value::as_str)
        .filter(|p| !p.trim().is_empty() && p.chars().count() <= MAX_PAGES_CHARS)
        .map(|p| p.to_owned());
    let render = match fields.get("render") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(on)) => *on,
        Some(_) => return Err(refuse("render", "true 或 false")),
    };
    Ok(ReadPdf {
        token: token.to_owned(),
        pages,
        render,
    })
}

/// The input without the `optional` fields the model left blank: `null`, text
/// that is empty or only white space, or an empty list.
///
/// A model that fills every field of the schema sends such a value for an
/// optional field it does not need, and `"since": ""` next to `last_n` was read
/// as two ranges and refused eight times in a row on a real board. A required
/// field is not touched (a blank one is still refused by its own check), nor is
/// a field the schema does not name (`only` refuses it), nor a number such as 0.
pub(crate) fn without_blank(fields: &Map<String, Value>, optional: &[&str]) -> Map<String, Value> {
    let blank = |value: &Value| match value {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        _ => false,
    };
    fields
        .iter()
        .filter(|(name, value)| !(optional.contains(&name.as_str()) && blank(value)))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// Refuses any field outside `allowed`.
pub(super) fn only(fields: &Map<String, Value>, allowed: &[&str]) -> Result<(), ArgError> {
    match fields.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(extra) => Err(refuse(&clip(extra), "这个字段不存在")),
        None => Ok(()),
    }
}

/// A field name sent by the model, shortened so it cannot flood the result.
pub(super) fn clip(name: &str) -> String {
    name.chars().take(32).filter(|c| !c.is_control()).collect()
}

pub(super) fn connection(fields: &Map<String, Value>) -> Result<String, ArgError> {
    let text = fields
        .get("connection")
        .and_then(Value::as_str)
        .ok_or_else(|| refuse("connection", "必填，字符串"))?;
    let bad = text.is_empty()
        || text.chars().count() > MAX_CONNECTION_CHARS
        || text.chars().any(char::is_control);
    if bad {
        return Err(refuse(
            "connection",
            "不能为空，不超过 128 个字符，不含控制字符",
        ));
    }
    Ok(text.to_owned())
}

/// An integer field in `1..=max`, or `default` when absent.
fn ranged(
    fields: &Map<String, Value>,
    field: &str,
    max: usize,
    default: usize,
) -> Result<usize, ArgError> {
    let Some(value) = fields.get(field) else {
        return Ok(default);
    };
    let n = value
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| (1..=max).contains(n));
    n.ok_or_else(|| refuse(field, &format!("必须是 1 到 {max} 的整数")))
}

fn instant(fields: &Map<String, Value>, field: &str) -> Result<Option<i64>, ArgError> {
    let Some(value) = fields.get(field) else {
        return Ok(None);
    };
    value
        .as_str()
        .and_then(parse_rfc3339)
        .map(Some)
        .ok_or_else(|| {
            refuse(
                field,
                "必须是 RFC 3339 时间，例如 2026-11-23T12:00:00+08:00",
            )
        })
}

fn parse_read(fields: &Map<String, Value>) -> Result<ReadTerminal, ArgError> {
    only(fields, &["connection", "view", "last_n", "since"])?;
    let connection = connection(fields)?;
    let view = match fields.get("view").and_then(Value::as_str) {
        // A screen has no line count or start time. A model that fills every field of the
        // schema sends them anyway; they are ignored, as blank ones are (`without_blank`).
        Some("screen") => View::Screen,
        Some("lines") => View::Lines(lines_wanted(fields)?),
        _ => return Err(refuse("view", "必填，screen 或 lines")),
    };
    Ok(ReadTerminal { connection, view })
}

fn lines_wanted(fields: &Map<String, Value>) -> Result<LinesWanted, ArgError> {
    if fields.contains_key("since") && fields.contains_key("last_n") {
        return Err(refuse("since", "不能和 last_n 同时给出"));
    }
    if let Some(since) = instant(fields, "since")? {
        return Ok(LinesWanted::Since(since));
    }
    ranged(fields, "last_n", MAX_LAST_N, DEFAULT_LAST_N).map(LinesWanted::Last)
}

fn parse_search(fields: &Map<String, Value>) -> Result<SearchTerminal, ArgError> {
    only(
        fields,
        &["connection", "pattern", "since", "until", "max_hits"],
    )?;
    let connection = connection(fields)?;
    let pattern = fields
        .get("pattern")
        .and_then(Value::as_str)
        .filter(|p| !p.trim().is_empty() && p.chars().count() <= MAX_PATTERN_CHARS)
        .ok_or_else(|| refuse("pattern", "必填，字面文字，1 到 200 个字符，不是正则"))?;
    let since_ms = instant(fields, "since")?;
    let until_ms = instant(fields, "until")?;
    if matches!((since_ms, until_ms), (Some(s), Some(u)) if s > u) {
        return Err(refuse("until", "不能早于 since"));
    }
    Ok(SearchTerminal {
        connection,
        pattern: pattern.to_owned(),
        since_ms,
        until_ms,
        max_hits: ranged(fields, "max_hits", MAX_MAX_HITS, DEFAULT_MAX_HITS)?,
    })
}

// ---- RFC 3339 --------------------------------------------------------------

/// Unix milliseconds of an RFC 3339 time, or `None` when it is not one.
/// Fractions beyond milliseconds are dropped.
pub fn parse_rfc3339(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() < 20 || !text.is_ascii() {
        return None;
    }
    let shape = b[4] == b'-'
        && b[7] == b'-'
        && matches!(b[10], b'T' | b't')
        && b[13] == b':'
        && b[16] == b':';
    if !shape {
        return None;
    }
    let (hour, minute, second) = (num(b, 11, 2)?, num(b, 14, 2)?, num(b, 17, 2)?);
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let (millis, rest) = fraction(&b[19..])?;
    let days = days_from_civil(num(b, 0, 4)?, num(b, 5, 2)?, num(b, 8, 2)?)?;
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second - offset_seconds(rest)?;
    Some(secs * 1000 + millis)
}

/// `len` ASCII digits starting at `at`, as a number.
fn num(b: &[u8], at: usize, len: usize) -> Option<i64> {
    let digits = b.get(at..at + len)?;
    if !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(digits.iter().fold(0, |n, d| n * 10 + i64::from(d - b'0')))
}

/// An optional `.fff`; returns its milliseconds and what follows it.
fn fraction(rest: &[u8]) -> Option<(i64, &[u8])> {
    if rest.first() != Some(&b'.') {
        return Some((0, rest));
    }
    let digits = rest[1..].iter().take_while(|d| d.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let mut millis = 0;
    for i in 0..3 {
        let d = rest[1..1 + digits]
            .get(i)
            .map_or(0, |d| i64::from(d - b'0'));
        millis = millis * 10 + d;
    }
    Some((millis, &rest[1 + digits..]))
}

/// Seconds east of UTC for `Z` or `+HH:MM` / `-HH:MM`.
fn offset_seconds(rest: &[u8]) -> Option<i64> {
    if matches!(rest, b"Z" | b"z") {
        return Some(0);
    }
    if rest.len() != 6 || rest[3] != b':' {
        return None;
    }
    let sign = match rest[0] {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let (h, m) = (num(rest, 1, 2)?, num(rest, 4, 2)?);
    (h <= 23 && m <= 59).then_some(sign * (h * 3600 + m * 60))
}

/// Days since 1970-01-01 of a calendar date, or `None` when it does not exist.
fn days_from_civil(year: i64, month: i64, day: i64) -> Option<i64> {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if !(1..=in_month).contains(&day) {
        return None;
    }
    // Howard Hinnant's days_from_civil, with March as the first month.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}
