//! `read_attachment` and `search_attachment` (DESIGN.md 4.17.5, ADR-0064).
//!
//! The text is the FAE's own file, which is still untrusted data (RL-04). It is
//! redacted first (RL-03, RL-08), then escaped and wrapped in
//! `<attachment_output>`. Lines are taken whole while they fit the budget, and
//! the result says where to go on, so nothing is cut without being said.

use std::sync::atomic::Ordering;

use super::{
    wrap, AttachFail, AttachFound, AttachSlice, ReadAttachment, SearchAttachment, ToolEnv,
    ToolOutput, ATTACH_GONE, READ_CANCELLED, REDACTION_FAILED,
};

/// Bytes kept back from the budget for the wrapper and the notes.
const FRAME_BYTES: u64 = 400;
/// Tags the file text must not be able to close.
const GUARDED_ENDS: [&str; 2] = ["</attachment_output", "</device_output"];

fn failure(why: AttachFail) -> ToolOutput {
    ToolOutput::error(match why {
        AttachFail::Gone => ATTACH_GONE,
        AttachFail::Cancelled => READ_CANCELLED,
    })
}

pub fn read(call: &ReadAttachment, env: &ToolEnv, max: u64) -> ToolOutput {
    let Some(reader) = env.attachments.as_ref() else {
        return failure(AttachFail::Gone);
    };
    let slice = match reader.read(&call.id, call.from_line, call.line_count) {
        Ok(slice) => slice,
        Err(why) => return failure(why),
    };
    let room = usize::try_from(max.saturating_sub(FRAME_BYTES)).unwrap_or(usize::MAX);
    let numbered: Vec<(u64, &str)> = slice
        .lines
        .iter()
        .enumerate()
        .map(|(i, l)| (slice.first + i as u64, l.as_str()))
        .collect();
    let (body, shown) = take_whole_lines(&numbered, room);
    let notes = read_notes(&slice, shown);
    finish(env, &call.id, &slice.name, &notes, &body, shown, "行", max)
}

pub fn search(call: &SearchAttachment, env: &ToolEnv, max: u64) -> ToolOutput {
    let Some(reader) = env.attachments.as_ref() else {
        return failure(AttachFail::Gone);
    };
    let mut stop = || env.cancel.load(Ordering::SeqCst);
    let found = match reader.search(&call.id, &call.pattern, call.max_hits, &mut stop) {
        Ok(found) => found,
        Err(why) => return failure(why),
    };
    let room = usize::try_from(max.saturating_sub(FRAME_BYTES)).unwrap_or(usize::MAX);
    let numbered: Vec<(u64, &str)> = found.hits.iter().map(|(n, t)| (*n, t.as_str())).collect();
    let (body, shown) = take_whole_lines(&numbered, room);
    let notes = search_notes(&found, shown);
    finish(
        env,
        &call.id,
        &found.name,
        &notes,
        &body,
        shown,
        "处命中",
        max,
    )
}

/// `N: text` lines while they fit `room`; at least one, so a long line is
/// cut by the final seal and not dropped. Returns the text and the count.
fn take_whole_lines(lines: &[(u64, &str)], room: usize) -> (String, usize) {
    let mut body = String::new();
    let mut shown = 0;
    for (number, text) in lines {
        let line = format!("{number}: {text}\n");
        if shown > 0 && body.len() + line.len() > room {
            break;
        }
        body.push_str(&line);
        shown += 1;
    }
    (body, shown)
}

fn read_notes(slice: &AttachSlice, shown: usize) -> String {
    if slice.lines.is_empty() {
        return format!(
            "没有第 {} 行起的内容，文件共 {} 行。\n",
            slice.first, slice.total
        );
    }
    let last = slice.first + shown as u64 - 1;
    let more = last < slice.total;
    let tail = if more {
        format!("还有后续，下一段用 from_line={}。", last + 1)
    } else {
        "已到文件末尾。".to_owned()
    };
    format!(
        "文件共 {} 行，本次是第 {} 到 {last} 行。{tail}\n",
        slice.total, slice.first
    )
}

fn search_notes(found: &AttachFound, shown: usize) -> String {
    if found.hits.is_empty() {
        return "没有命中。\n".to_owned();
    }
    let mut notes = format!("命中 {} 处。", shown);
    if shown < found.hits.len() {
        let next = found.hits[shown].0;
        notes.push_str(&format!(
            "放不下的命中从第 {next} 行起，用 read_attachment 的 from_line={next} 读。"
        ));
    }
    if found.more {
        notes.push_str("还有更多命中，把 pattern 写具体些或用 max_hits。");
    }
    notes.push('\n');
    notes
}

/// Redact the body, escape, cut to `max` and wrap. A redactor error returns no
/// content at all (RL-08).
#[allow(clippy::too_many_arguments)]
fn finish(
    env: &ToolEnv,
    id: &str,
    name: &str,
    notes: &str,
    body: &str,
    count: usize,
    unit: &str,
    max: u64,
) -> ToolOutput {
    let Ok(redacted) = env.redactor.redact(body) else {
        return ToolOutput::error(REDACTION_FAILED);
    };
    let header = format!(
        "<attachment_output id=\"{}\" name=\"{}\" untrusted=\"true\">\n",
        wrap::escape_attr(id),
        wrap::escape_attr(name)
    );
    let footer = "\n</attachment_output>";
    let inner = format!(
        "{notes}{}",
        crate::text_ref::escape_ends(&redacted, &GUARDED_ENDS)
    );
    let room = usize::try_from(max)
        .unwrap_or(usize::MAX)
        .saturating_sub(header.len() + footer.len());
    let (cut, omitted) = wrap::truncate_middle(inner.trim_end_matches('\n'), room);
    let mut summary = format!("{count} {unit}");
    if omitted > 0 {
        summary.push_str(&format!("，已截断，省略 {omitted} 字节"));
    }
    ToolOutput {
        text: format!("{header}{cut}{footer}"),
        is_error: false,
        summary,
        truncated_bytes: omitted as u64,
    }
}
