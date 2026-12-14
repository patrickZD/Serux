//! Executes a validated tool: read, redact, escape, cut, wrap (DESIGN.md 4.9.11).
//!
//! The whole pipeline runs in `spawn_blocking`: the reader may read files and
//! the redactor scans every byte. Nothing here writes to a device (RL-01).

use std::sync::atomic::Ordering;

use super::{
    wrap, ConnectionRow, LinesText, LinesWanted, ReadFail, ReadTerminal, ReadTool, ScreenText,
    SearchHit, SearchSpec, SearchTerminal, SearchText, TermLine, ToolEnv, ToolOutput, View,
    WriteOwner, NOT_THIS_CONVERSATION, READ_CANCELLED, READ_FAILED, REDACTION_FAILED,
};

pub async fn run(tool: &ReadTool, env: &ToolEnv, max_bytes: u64) -> ToolOutput {
    let (tool, env) = (tool.clone(), env.clone());
    let task = tokio::task::spawn_blocking(move || run_blocking(&tool, &env, max_bytes));
    task.await
        .unwrap_or_else(|_| ToolOutput::error(READ_FAILED))
}

fn run_blocking(tool: &ReadTool, env: &ToolEnv, max: u64) -> ToolOutput {
    match tool {
        ReadTool::ListConnections => list(env, max),
        ReadTool::ReadTerminal(read) => read_terminal(read, env, max),
        ReadTool::SearchTerminal(search) => search_terminal(search, env, max),
        ReadTool::ReadAttachment(call) => super::attach_run::read(call, env, max),
        ReadTool::SearchAttachment(call) => super::attach_run::search(call, env, max),
        ReadTool::ReadPdf(call) => super::pdf_run::read(call, env, max),
    }
}

/// What a read produced, before redaction.
struct Gathered {
    source: &'static str,
    /// Our own remarks (alternate screen, nothing found). Not redacted.
    notes: String,
    /// Device text.
    body: String,
    /// Lines or hits, for the card.
    count: usize,
    unit: &'static str,
}

fn failure(why: ReadFail) -> ToolOutput {
    ToolOutput::error(match why {
        ReadFail::NotThisConversation => NOT_THIS_CONVERSATION,
        ReadFail::Cancelled => READ_CANCELLED,
        ReadFail::Unavailable => READ_FAILED,
    })
}

/// Redacts the body, then escapes, cuts and wraps. A redactor error returns no
/// content at all (RL-08).
fn finish(env: &ToolEnv, connection: &str, g: Gathered, max: u64) -> ToolOutput {
    let Ok(body) = env.redactor.redact(&g.body) else {
        return ToolOutput::error(REDACTION_FAILED);
    };
    let (text, omitted) = wrap::seal(connection, g.source, &g.notes, &body, max);
    output(text, g.count, g.unit, omitted)
}

fn output(text: String, count: usize, unit: &str, omitted: usize) -> ToolOutput {
    let mut summary = format!("{count} {unit}");
    if omitted > 0 {
        summary.push_str(&format!("，已截断，省略 {omitted} 字节"));
    }
    ToolOutput {
        text,
        is_error: false,
        summary,
        truncated_bytes: omitted as u64,
    }
}

/// One line of `list_connections`. The values are Serux's own words, except
/// ids, names and profile ids, which the whole text passes through the
/// redactor with.
fn row_line(row: &ConnectionRow) -> String {
    let owner = match &row.write_owner {
        None => "不适用".to_owned(),
        Some(WriteOwner::User) => "user".to_owned(),
        Some(WriteOwner::AiAction(id)) => format!("ai_action（{id}）"),
        Some(WriteOwner::System(why)) => format!("system（{why}）"),
    };
    let channels = if row.channels.is_empty() {
        "无".to_owned()
    } else {
        row.channels.join("、")
    };
    // Only a known profile is named. The FAE cannot choose one in this version,
    // so an unknown one is left out instead of being called "not chosen".
    let profile = row
        .profile
        .as_deref()
        .map_or(String::new(), |p| format!("，配置文件：内置 {p}"));
    format!(
        "\n- {}（{} 行 x {} 列），控制台状态：{}{}，写入权：{}，通道：{}",
        row.id,
        row.rows,
        row.cols,
        row.console_state.as_deref().unwrap_or("不适用"),
        profile,
        owner,
        channels
    )
}

fn list(env: &ToolEnv, max: u64) -> ToolOutput {
    let rows = env.reader.list(&env.device);
    // A bound conversation lists its one connection (ADR-0062 B2).
    let mut text = if rows.is_empty() {
        "本设备当前没有打开的连接。".to_owned()
    } else if env.reader.is_bound() {
        "本对话的连接：".to_owned()
    } else {
        "本设备的连接：".to_owned()
    };
    for row in &rows {
        text.push_str(&row_line(row));
    }
    let Ok(redacted) = env.redactor.redact(&text) else {
        return ToolOutput::error(REDACTION_FAILED);
    };
    let (text, omitted) = wrap::plain(&redacted, max);
    output(text, rows.len(), "个连接", omitted)
}

fn read_terminal(read: &ReadTerminal, env: &ToolEnv, max: u64) -> ToolOutput {
    let gathered = match &read.view {
        View::Screen => env
            .reader
            .screen(&env.device, &read.connection)
            .map(screen_text),
        View::Lines(wanted) => env
            .reader
            .lines(&env.device, &read.connection, *wanted)
            .map(|lines| lines_text(lines, *wanted)),
    };
    match gathered {
        Ok(g) => finish(env, &read.connection, g, max),
        Err(why) => failure(why),
    }
}

fn screen_text(screen: ScreenText) -> Gathered {
    let mut notes = String::new();
    if screen.alt_screen {
        notes.push_str("[当前是备用屏幕：全屏程序占用了屏幕，下面是它的内容。]\n");
    }
    if screen.lagged_chunks > 0 {
        notes.push_str(&format!(
            "[有 {} 个数据块没有进入屏幕模型，屏幕可能不完整。]\n",
            screen.lagged_chunks
        ));
    }
    let count = screen.text.lines().count();
    if screen.text.is_empty() {
        notes.push_str("[屏幕当前没有内容。]\n");
    }
    Gathered {
        source: "screen",
        notes,
        body: screen.text,
        count,
        unit: "行",
    }
}

fn lines_text(read: LinesText, wanted: LinesWanted) -> Gathered {
    let mut notes = String::new();
    if read.out_of_range {
        notes.push_str(
            "[请求的范围早于内存里保留的内容。更早的内容用 search_terminal 在会话记录里查。]\n",
        );
    }
    if read.lagged_chunks > 0 {
        notes.push_str(&format!(
            "[有 {} 个数据块没有进入行日志，可能缺行。]\n",
            read.lagged_chunks
        ));
    }
    if read.lines.is_empty() {
        let what = match wanted {
            LinesWanted::Last(_) => "没有任何行",
            LinesWanted::Since(_) => "这个时间之后没有行",
        };
        notes.push_str(&format!("[{what}。]\n"));
    }
    let body: Vec<String> = read.lines.iter().map(format_line).collect();
    Gathered {
        source: "lines",
        notes,
        body: body.join("\n"),
        count: read.lines.len(),
        unit: "行",
    }
}

fn format_line(line: &TermLine) -> String {
    let open = if line.complete {
        ""
    } else {
        "  [未结束的一行]"
    };
    format!(
        "[{}] {}: {}{open}",
        wrap::clock(line.at_ms),
        line.seq,
        line.text
    )
}

fn search_terminal(search: &SearchTerminal, env: &ToolEnv, max: u64) -> ToolOutput {
    let spec = SearchSpec {
        pattern: search.pattern.clone(),
        since_ms: search.since_ms,
        until_ms: search.until_ms,
        max_hits: search.max_hits,
    };
    let mut should_stop = || env.cancel.load(Ordering::Relaxed);
    match env
        .reader
        .search(&env.device, &search.connection, &spec, &mut should_stop)
    {
        Ok(found) => finish(env, &search.connection, hits_text(found), max),
        Err(why) => failure(why),
    }
}

fn hits_text(found: SearchText) -> Gathered {
    let mut notes = String::new();
    if found.hits.is_empty() {
        notes.push_str("[没有命中。]\n");
    }
    if found.more {
        notes.push_str("[还有更多命中。缩小时间范围或换更具体的文字再查。]\n");
    }
    let body: Vec<String> = found.hits.iter().map(format_hit).collect();
    Gathered {
        source: "search",
        notes,
        body: body.join("\n"),
        count: found.hits.len(),
        unit: "条命中",
    }
}

fn format_hit(hit: &SearchHit) -> String {
    format!("[{}] {}: {}", wrap::clock(hit.at_ms), hit.line, hit.text)
}
