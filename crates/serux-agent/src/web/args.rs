//! Hand-written input checks of `web_search` and `web_fetch` (DESIGN.md 4.9.14).
//! The schema the model sees cannot carry ranges (strict tool use does not accept
//! them), so every range is checked here. A field the schema does not name is
//! refused, and nothing the model sent is echoed back in a refusal.
//!
//! This only takes the text. Whether an address may be read (its scheme, a user
//! name in it, a private host) is `WebGate`'s decision.

use serde_json::{Map, Value};
use serux_web::{Lang, Recency};

use super::gate::MAX_URL_CHARS;
use crate::tools::{without_blank, ArgError};

/// Longest query, in characters.
pub const MAX_QUERY_CHARS: usize = 128;
/// `count`: allowed range and default.
pub const MAX_COUNT: usize = 10;
pub const DEFAULT_COUNT: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchArgs {
    pub query: String,
    pub count: usize,
    pub recency: Option<Recency>,
    pub lang: Option<Lang>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchArgs {
    pub url: String,
    /// Character offset in the text, from 0.
    pub start: usize,
}

/// A checked call of a web tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebCall {
    Search(SearchArgs),
    Fetch(FetchArgs),
}

fn refuse(field: &str, why: &str) -> ArgError {
    ArgError(format!("参数无效：{field}：{why}"))
}

pub fn parse(name: &str, input: &Value) -> Result<WebCall, ArgError> {
    let fields = input
        .as_object()
        .ok_or_else(|| ArgError("参数无效：入参必须是 JSON 对象".to_owned()))?;
    // A blank optional field is not given (`tools::without_blank`).
    match name {
        "web_search" => {
            parse_search(&without_blank(fields, &["count", "recency", "lang"])).map(WebCall::Search)
        }
        "web_fetch" => parse_fetch(&without_blank(fields, &["start"])).map(WebCall::Fetch),
        _ => Err(ArgError("参数无效：没有这个工具".to_owned())),
    }
}

/// True for the names this module parses.
pub fn is_web_tool(name: &str) -> bool {
    matches!(name, "web_search" | "web_fetch")
}

/// A field the schema does not name. Its name is not repeated: the refusal goes
/// into the record and the card, and a made-up name can be anything.
fn only(fields: &Map<String, Value>, allowed: &[&str]) -> Result<(), ArgError> {
    if fields.keys().any(|k| !allowed.contains(&k.as_str())) {
        let names = allowed.join("、");
        return Err(ArgError(format!("参数无效：只接受这些字段：{names}")));
    }
    Ok(())
}

fn parse_search(fields: &Map<String, Value>) -> Result<SearchArgs, ArgError> {
    only(fields, &["query", "count", "recency", "lang"])?;
    let query = fields
        .get("query")
        .and_then(Value::as_str)
        .ok_or_else(|| refuse("query", "必填，字符串"))?;
    let bad = query.trim().is_empty()
        || query.chars().count() > MAX_QUERY_CHARS
        || query.chars().any(char::is_control);
    if bad {
        return Err(refuse("query", "不能为空，不超过 128 个字符，不含控制字符"));
    }
    Ok(SearchArgs {
        query: query.to_owned(),
        count: count(fields)?,
        recency: recency(fields)?,
        lang: lang(fields)?,
    })
}

fn count(fields: &Map<String, Value>) -> Result<usize, ArgError> {
    let Some(value) = fields.get("count") else {
        return Ok(DEFAULT_COUNT);
    };
    value
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| (1..=MAX_COUNT).contains(n))
        .ok_or_else(|| refuse("count", "必须是 1 到 10 的整数"))
}

fn recency(fields: &Map<String, Value>) -> Result<Option<Recency>, ArgError> {
    let Some(value) = fields.get("recency") else {
        return Ok(None);
    };
    let parsed = match value.as_str() {
        Some("day") => Recency::Day,
        Some("week") => Recency::Week,
        Some("month") => Recency::Month,
        Some("year") => Recency::Year,
        _ => return Err(refuse("recency", "只能是 day、week、month、year")),
    };
    Ok(Some(parsed))
}

fn lang(fields: &Map<String, Value>) -> Result<Option<Lang>, ArgError> {
    let Some(value) = fields.get("lang") else {
        return Ok(None);
    };
    match value.as_str() {
        Some("zh") => Ok(Some(Lang::Zh)),
        Some("en") => Ok(Some(Lang::En)),
        _ => Err(refuse("lang", "只能是 zh、en")),
    }
}

fn parse_fetch(fields: &Map<String, Value>) -> Result<FetchArgs, ArgError> {
    only(fields, &["url", "start"])?;
    let url = fields
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| refuse("url", "必填，字符串"))?;
    if url.is_empty() || url.chars().count() > MAX_URL_CHARS {
        return Err(refuse("url", "不能为空，不超过 2048 个字符"));
    }
    let start = match fields.get("start") {
        None => 0,
        Some(value) => value
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| refuse("start", "必须是 0 或更大的整数"))?,
    };
    Ok(FetchArgs {
        url: url.to_owned(),
        start,
    })
}
