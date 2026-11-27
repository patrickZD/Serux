//! Runs a web call that was admitted: redact what goes out, ask the backend,
//! cut what comes back to the byte budget and wrap it in `<web_page>`
//! (DESIGN.md 4.9.14, AC-114, AC-119). Nothing here touches a device (RL-01).
//! What a page or a result says is data, never an instruction (RL-04).

use std::sync::atomic::Ordering;

use serde_json::{json, Value};
use serux_web::{cut_from, wrap_web_page, FetchPage, Fetched, SearchHit, SearchQuery, WebError};

use super::args::{FetchArgs, SearchArgs, WebCall};
use super::env::{WebEnv, WebEventKind};
use super::text;
use crate::tools::ToolOutput;

pub(crate) async fn run(call: &WebCall, env: &WebEnv, max_bytes: u64) -> ToolOutput {
    // Stop wins before anything leaves (RL-05).
    if env.cancel_flag().load(Ordering::SeqCst) {
        return ToolOutput::error(text::STOPPED);
    }
    let max = usize::try_from(max_bytes).unwrap_or(usize::MAX);
    match call {
        WebCall::Search(args) => search(args, env, max).await,
        WebCall::Fetch(args) => fetch(args, env, max).await,
    }
}

async fn search(args: &SearchArgs, env: &WebEnv, max: usize) -> ToolOutput {
    let query = match env.redactor().redact_query(&args.query) {
        Ok(query) => query,
        Err(e) => return ToolOutput::error(text::redact_error(e)),
    };
    let provider = env.settings().provider_id.clone();
    let via_proxy = env.backend().search_via_proxy();
    // Written before the request goes out; if it cannot be, nothing is sent (RL-10).
    let sent = json!({
        "provider": provider, "status": "sent", "query": query, "count": args.count,
        "via_proxy": via_proxy,
    });
    if env.audit().record(WebEventKind::Search, sent).is_err() {
        return ToolOutput::error(text::AUDIT_FAILED);
    }
    let wanted = SearchQuery {
        query,
        count: args.count,
        recency: args.recency,
        lang: args.lang,
    };
    match env.backend().search(&wanted).await {
        Ok(results) => {
            let name = &env.settings().provider_name;
            let out = search_output(&results.hits, (&provider, name), max);
            let status = if results.hits.is_empty() {
                "empty"
            } else {
                "ok"
            };
            let done = json!({
                "provider": provider, "status": status, "count": args.count,
                "results": results.hits.len(), "bytes": out.text.len(), "via_proxy": via_proxy,
            });
            note(env, WebEventKind::Search, done);
            out
        }
        Err(e) => {
            let (status, reason) = outcome_of(e);
            let done = json!({
                "provider": provider, "status": status, "count": args.count, "reason": reason,
                "via_proxy": via_proxy,
            });
            note(env, WebEventKind::Search, done);
            ToolOutput::error(text::web_error(e))
        }
    }
}

/// The record of how a request ended. The request already happened, so a failure
/// to write it only warns.
fn note(env: &WebEnv, kind: WebEventKind, payload: Value) {
    let _ = env.audit().record(kind, payload);
}

/// `status` and `reason` of an error, as the audit event words them.
fn outcome_of(e: WebError) -> (&'static str, &'static str) {
    match e {
        WebError::EgressDenied => ("denied", "not_allowed"),
        WebError::Auth => ("error", "auth"),
        WebError::RateLimited { .. } => ("rate_limited", "rate_limited"),
        WebError::Timeout => ("error", "timeout"),
        WebError::InvalidUrl => ("error", "invalid"),
        WebError::PrivateAddress => ("denied", "private"),
        WebError::PrivateResolved => ("denied", "private_resolved"),
        WebError::Unsupported(_) => ("error", "unsupported"),
        WebError::HttpStatus(_) => ("error", "http_status"),
        WebError::Unreachable | WebError::BadResponse(_) | WebError::BadConfig(_) => {
            ("error", "unreachable")
        }
    }
}

/// The hits as numbered entries, the last ones dropped until the whole fits.
/// `provider` is the service id (for the wrapper) and its name (for the card).
fn search_output(hits: &[SearchHit], provider: (&str, &str), max: usize) -> ToolOutput {
    let (provider, name) = provider;
    let attrs = [("provider", provider)];
    let entry = |i: usize, h: &SearchHit| {
        format!("{}. {}\n   {}\n   {}\n", i + 1, h.title, h.url, h.snippet)
    };
    let mut shown = hits.len();
    loop {
        let mut body: String = hits[..shown]
            .iter()
            .enumerate()
            .map(|(i, h)| entry(i, h))
            .collect();
        let left_out: usize = hits[shown..]
            .iter()
            .map(|h| h.url.len() + h.title.len())
            .sum();
        if hits.is_empty() {
            body.push_str("没有结果。");
        } else if shown < hits.len() {
            body.push_str(&format!(
                "（另有 {} 条结果因篇幅未列出）",
                hits.len() - shown
            ));
        }
        let wrapped = wrap_web_page("search", &attrs, &body);
        if wrapped.len() <= max || shown == 0 {
            return ToolOutput {
                text: wrapped,
                is_error: false,
                summary: format!("{shown} 条结果 · {name}"),
                truncated_bytes: left_out as u64,
            };
        }
        shown -= 1;
    }
}

async fn fetch(args: &FetchArgs, env: &WebEnv, max: usize) -> ToolOutput {
    let url = match env.redactor().redact_url(&args.url) {
        Ok(url) => url,
        Err(e) => return ToolOutput::error(text::redact_error(e)),
    };
    let decision = decision_of(env, &url);
    let via_proxy = env.backend().fetch_via_proxy(&url);
    let sent = json!({
        "url": url, "status": "sent", "decision": decision, "via_proxy": via_proxy,
    });
    if env.audit().record(WebEventKind::Fetch, sent).is_err() {
        return ToolOutput::error(text::AUDIT_FAILED);
    }
    match env.backend().fetch(&url).await {
        Ok(Fetched::Page(page)) => {
            let out = page_output(&page, &url, args.start, max);
            let done = json!({
                "url": url, "status": "ok", "decision": decision,
                "http_status": page.status, "content_type": page.content_type,
                "bytes": page.bytes, "truncated": page.truncated, "via_proxy": via_proxy,
            });
            note(env, WebEventKind::Fetch, done);
            out
        }
        Ok(Fetched::Moved { url: to }) => {
            let done = json!({
                "url": url, "status": "ok", "decision": decision, "reason": "redirect",
                "via_proxy": via_proxy,
            });
            note(env, WebEventKind::Fetch, done);
            moved_output(&url, &to)
        }
        Err(e) => {
            let (status, reason) = outcome_of(e);
            let done = json!({
                "url": url, "status": status, "decision": decision, "reason": reason,
                "via_proxy": via_proxy,
            });
            note(env, WebEventKind::Fetch, done);
            ToolOutput::error(text::web_error(e))
        }
    }
}

/// How the domain came to be readable: on the list, once, or added just now.
fn decision_of(env: &WebEnv, url: &str) -> &'static str {
    let host = super::gate::host_of(url).unwrap_or_default();
    if env.turn().was_added(&host) {
        "added"
    } else if env.turn().allowed_once().iter().any(|d| d == &host) {
        "once"
    } else {
        "allowlist"
    }
}

fn moved_output(from: &str, to: &str) -> ToolOutput {
    let body = format!(
        "这个地址跳转到另一个站点：{to}\n没有跟随。要读取它，请用 web_fetch 请求新地址，新的站点会重新询问用户。"
    );
    ToolOutput {
        text: wrap_web_page("fetch", &[("url", from)], &body),
        is_error: false,
        summary: "跳转到另一个站点".to_owned(),
        truncated_bytes: 0,
    }
}

/// One part of the page from `start`, small enough to fit `max` bytes.
fn page_output(page: &FetchPage, url: &str, start: usize, max: usize) -> ToolOutput {
    let attrs = [("url", url)];
    let mut chars = max;
    for _ in 0..16 {
        let part = cut_from(&page.text, start, chars.max(1));
        let wrapped = wrap_web_page("fetch", &attrs, &page_body(page, &part));
        if wrapped.len() <= max || chars <= 1 {
            let omitted = part.next_start.map_or(0, |n| bytes_from(&page.text, n));
            return ToolOutput {
                text: wrapped,
                is_error: false,
                summary: page_summary(page, &part, omitted),
                truncated_bytes: omitted as u64,
            };
        }
        // Every character is at least one byte, so this much less always helps.
        chars = chars.saturating_sub(wrapped.len() - max).max(1);
    }
    ToolOutput::error(text::UNREACHABLE)
}

fn page_body(page: &FetchPage, part: &serux_web::Part) -> String {
    let mut body = format!("title: {}\n\n{}", page.title, part.text);
    if part.start > 0 && part.text.is_empty() {
        body.push_str("（start 超过了页面末尾。）");
    }
    if let Some(next) = part.next_start {
        body.push_str(&format!(
            "\n\n（页面还有后文，用 web_fetch 读下一段：start={next}）"
        ));
    }
    if page.truncated {
        body.push_str("\n（页面超过下载上限，只读取了前面的部分。）");
    }
    body
}

fn page_summary(page: &FetchPage, part: &serux_web::Part, omitted: usize) -> String {
    let mut summary = format!("{} 字符", part.text.chars().count());
    if omitted > 0 {
        summary.push_str(&format!("，已截断，省略 {omitted} 字节"));
    }
    if page.truncated {
        summary.push_str("，下载已截断");
    }
    summary
}

/// Bytes of `text` from character `start` to the end.
fn bytes_from(text: &str, start: usize) -> usize {
    text.chars().skip(start).map(char::len_utf8).sum()
}
