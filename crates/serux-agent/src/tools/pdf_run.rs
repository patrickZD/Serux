//! Executes `read_pdf`: read pages through the PdfReader, strip credentials,
//! wrap and return (DESIGN.md 4.17.6, ADR-0070).
//!
//! Credential stripping uses the same redactor as other tools, but only the
//! credential categories (RL-03). IP, hostname, serial number and customer name
//! are NOT redacted for PDF text (RL-08 exception). If the credential redactor
//! fails, the entire call fails and returns no text (RL-08).

use super::{wrap, PdfAuditFacts, PdfFail, ReadPdf, ToolEnv, ToolOutput, ATTACH_GONE};
use crate::prompt;

/// Fixed results.
const PDF_UNAVAILABLE: &str = "pdfium 不可用，无法读取 PDF。";
const PDF_ENCRYPTED: &str = "该 PDF 已加密，需要密码。";
const PDF_CORRUPTED: &str = "文件损坏或不是有效的 PDF。";
const PDF_BAD_RANGE: &str = "页码范围无效。";
const PDF_TIMED_OUT: &str = "读取超时。";
const PDF_AUDIT_FAIL: &str = "审计写入失败，内容未返回。";
const PDF_CREDENTIAL_FAIL: &str = "凭据脱敏失败，内容未返回。";

/// Tags whose end must not appear in the output.
const GUARDED: [&str; 3] = ["</pdf_text", "</attached_pdf", "</device_output"];

/// Maximum result size in bytes (DESIGN.md 4.17.6: 64 KiB).
const MAX_RESULT_BYTES: u64 = 64 * 1024;

pub(super) fn read(call: &ReadPdf, env: &ToolEnv, budget: u64) -> ToolOutput {
    let Some(reader) = &env.pdf_reader else {
        return ToolOutput::error(ATTACH_GONE);
    };
    let result = reader.read_pdf(&call.token, call.pages.as_deref());
    let result = match result {
        Ok(r) => r,
        Err(e) => return fail(e),
    };

    // Build the body: per-page text with status annotations.
    let mut body = String::new();
    let mut ok_count = 0u32;
    let mut no_text_count = 0u32;
    let mut fail_count = 0u32;
    let first_page = result.pages.first().map_or(0, |p| p.page);
    let last_page = result.pages.last().map_or(0, |p| p.page);

    for p in &result.pages {
        match p.status {
            "ok" => ok_count += 1,
            "no_text_layer" => no_text_count += 1,
            _ => fail_count += 1,
        }
        body.push_str(&format!("--- page {} ---\n", p.page));
        if p.no_text_layer {
            body.push_str("[no text layer]");
        } else if p.status == "extract_failed" {
            body.push_str("[extract failed]");
        } else {
            body.push_str(&p.text);
        }
        if p.has_figure {
            body.push_str("\n[has_figure]");
        }
        body.push('\n');
    }

    // Write `pdf.read` before any text goes back (RL-10). A failure refuses the
    // read, so the model gets nothing.
    let facts = PdfAuditFacts {
        sha256: reader.file_hash(&call.token).unwrap_or_default(),
        pages: call.pages.clone().unwrap_or_else(|| "1-20".to_owned()),
        returned: result.pages.len(),
        bytes: result.text_bytes,
        ok: ok_count,
        no_text_layer: no_text_count,
        extract_failed: fail_count,
        rendered: call.render,
    };
    if !reader.audit(&facts) {
        return ToolOutput::error(PDF_AUDIT_FAIL);
    }

    // Credential-only stripping (RL-03, RL-08 exception for PDF).
    let stripped = match env.redactor.redact_credentials_only(&body) {
        Ok(s) => s,
        Err(_) => return ToolOutput::error(PDF_CREDENTIAL_FAIL),
    };

    // Notes for the model.
    let pages_str = if result.pages.is_empty() {
        String::new()
    } else if first_page == last_page {
        format!("{first_page}")
    } else {
        format!("{first_page}-{last_page}")
    };
    let mut notes = format!("{} 页：{ok_count} ok", result.pages.len());
    if no_text_count > 0 {
        notes.push_str(&format!("，{no_text_count} no_text_layer"));
    }
    if fail_count > 0 {
        notes.push_str(&format!("，{fail_count} extract_failed"));
    }
    if let Some(next) = result.next {
        notes.push_str(&format!("。下一次从第 {next} 页开始。"));
    }
    notes.push('\n');

    // Wrap in <pdf_text> and truncate.
    let header = format!(
        "<pdf_text token=\"{}\" pages=\"{pages_str}\" untrusted=\"true\">\n",
        wrap::escape_attr(&call.token),
    );
    let footer = "\n</pdf_text>";
    let inner = format!(
        "{notes}{}",
        prompt::escape_ends(stripped.trim_end_matches('\n'), &GUARDED)
    );
    let max = budget.min(MAX_RESULT_BYTES);
    let room = usize::try_from(max)
        .unwrap_or(usize::MAX)
        .saturating_sub(header.len() + footer.len());
    let (cut, omitted) = wrap::truncate_middle(&inner, room);
    let mut summary = format!("{} 页", result.pages.len());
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

fn fail(e: PdfFail) -> ToolOutput {
    ToolOutput::error(match e {
        PdfFail::Gone => ATTACH_GONE,
        PdfFail::Unavailable(_) => PDF_UNAVAILABLE,
        PdfFail::Encrypted => PDF_ENCRYPTED,
        PdfFail::Corrupted(_) => PDF_CORRUPTED,
        PdfFail::BadRange(_) => PDF_BAD_RANGE,
        PdfFail::TimedOut => PDF_TIMED_OUT,
        PdfFail::Audit => PDF_AUDIT_FAIL,
    })
}
