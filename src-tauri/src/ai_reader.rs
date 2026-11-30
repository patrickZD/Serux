//! The app side of the read tools (T63, DESIGN.md 4.9.2, 4.9.3, 4.9.11):
//! `TerminalReader` over the live models of T62 and the session record on disk,
//! and the builder of the tools' redactor.
//!
//! Reads are by device: a connection of another device and one that does not
//! exist give the same answer (AC-70). Nothing here sends a byte to a device
//! (RL-01). What is read is raw device text; the tools redact it before it
//! reaches the model (RL-03, RL-08).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serux_agent::redact::{build_redactor, CustomMap, RedactorConfig, RedactorSource};
use serux_agent::tools::{
    ConnectionRow, LinesText, LinesWanted, ReadFail, ScreenText, SearchHit, SearchSpec, SearchText,
    TermLine, TerminalReader, ToolEnv,
};
use serux_agent::Zeroizing;
use serux_llm::RedactError;
use serux_store::export_files::search_record_cancelable;
use serux_store::search_log::MAX_HITS;
use serux_store::StoreError;
use time::OffsetDateTime;

use crate::ai_commands::Env;
use crate::term_model::{LineRead, ModelLine, ReadError, TermModels};

/// Where the reader finds the live models and the session record.
pub trait ReaderSource: Send + Sync + 'static {
    fn models(&self) -> &TermModels;
    fn home(&self) -> &Path;
    /// Directory name of the open session of `device`.
    fn session_of(&self, device: &str) -> Option<String>;
}

/// The running app's sessions, reached through `Env`.
pub struct EnvSource(pub Arc<dyn Env>);

impl ReaderSource for EnvSource {
    fn models(&self) -> &TermModels {
        self.0.sessions().models()
    }

    fn home(&self) -> &Path {
        self.0.home()
    }

    fn session_of(&self, device: &str) -> Option<String> {
        let dir = self.0.sessions().dir_of(device)?;
        Some(dir.file_name()?.to_str()?.to_owned())
    }
}

pub struct AiReader<S: ReaderSource> {
    source: S,
}

impl<S: ReaderSource> AiReader<S> {
    pub fn new(source: S) -> Self {
        Self { source }
    }
}

fn denied(error: ReadError) -> ReadFail {
    match error {
        ReadError::NotThisDevice => ReadFail::NotThisDevice,
    }
}

fn unix_ms(ts: OffsetDateTime) -> i64 {
    i64::try_from(ts.unix_timestamp_nanos() / 1_000_000).unwrap_or(0)
}

fn term_line(line: ModelLine) -> TermLine {
    TermLine {
        seq: line.seq,
        text: line.text,
        at_ms: unix_ms(line.ts),
        complete: line.complete,
    }
}

fn lines_text(read: LineRead) -> LinesText {
    LinesText {
        lines: read.lines.into_iter().map(term_line).collect(),
        out_of_range: read.out_of_range,
        lagged_chunks: read.lagged_chunks,
    }
}

impl<S: ReaderSource> TerminalReader for AiReader<S> {
    fn list(&self, device: &str) -> Vec<ConnectionRow> {
        let rows = self.source.models().list(device);
        rows.into_iter()
            .map(|c| ConnectionRow::new(&c.id, c.rows, c.cols))
            .collect()
    }

    fn screen(&self, device: &str, connection: &str) -> Result<ScreenText, ReadFail> {
        let read = self
            .source
            .models()
            .screen(device, connection)
            .map_err(denied)?;
        Ok(ScreenText {
            text: read.snapshot.text(),
            alt_screen: read.snapshot.alt_screen,
            lagged_chunks: read.lagged_chunks,
        })
    }

    fn lines(
        &self,
        device: &str,
        connection: &str,
        wanted: LinesWanted,
    ) -> Result<LinesText, ReadFail> {
        let models = self.source.models();
        let read = match wanted {
            LinesWanted::Last(n) => models.recent_lines(device, connection, n),
            LinesWanted::Since(ms) => {
                let nanos = i128::from(ms) * 1_000_000;
                let since = OffsetDateTime::from_unix_timestamp_nanos(nanos)
                    .map_err(|_| ReadFail::Unavailable)?;
                models.lines_since(device, connection, since)
            }
        };
        read.map(lines_text).map_err(denied)
    }

    fn search(
        &self,
        device: &str,
        connection: &str,
        spec: &SearchSpec,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> Result<SearchText, ReadFail> {
        // Same door as every other read: the connection must be one of this
        // device's open connections before its record is touched.
        self.source
            .models()
            .get(device, connection)
            .map_err(denied)?;
        let session = self
            .source
            .session_of(device)
            .ok_or(ReadFail::Unavailable)?;
        search_record(self.source.home(), &session, connection, spec, should_stop)
    }
}

/// Searches the record. With a time range the search asks for the most hits the
/// store gives and filters afterwards, so `more` can be too generous when the
/// record holds over 200 matches outside the range.
fn search_record(
    home: &Path,
    session: &str,
    connection: &str,
    spec: &SearchSpec,
    should_stop: &mut dyn FnMut() -> bool,
) -> Result<SearchText, ReadFail> {
    let ranged = spec.since_ms.is_some() || spec.until_ms.is_some();
    let limit = if ranged { MAX_HITS } else { spec.max_hits };
    let found =
        search_record_cancelable(home, session, connection, &spec.pattern, limit, should_stop)
            .map_err(|e| match e {
                StoreError::SearchCancelled => ReadFail::Cancelled,
                _ => ReadFail::Unavailable,
            })?;
    let mut hits: Vec<SearchHit> = found
        .hits
        .into_iter()
        .map(|h| SearchHit {
            line: h.line,
            at_ms: unix_ms(h.text.at),
            text: h.text.text,
        })
        .filter(|h| spec.since_ms.is_none_or(|s| h.at_ms >= s))
        .filter(|h| spec.until_ms.is_none_or(|u| h.at_ms <= u))
        .collect();
    let more = found.truncated || hits.len() > spec.max_hits;
    hits.truncate(spec.max_hits);
    Ok(SearchText { hits, more })
}

// ---- the tools' redactor ---------------------------------------------------

/// Credential values handed over by the caller.
struct Known(Vec<Zeroizing<String>>);

impl RedactorSource for Known {
    fn load_secrets(&self) -> Result<Vec<Zeroizing<String>>, String> {
        Ok(self.0.clone())
    }
}

/// The environment of one device's read tools. `secrets` are the values this
/// conversation must never show: the device's connection credentials and every
/// endpoint key, loaded the way a turn loads them (`ai_commands::load_secrets`,
/// ADR-0043 D-P). A redactor that cannot be built is an error and no tool runs
/// (RL-08).
pub fn tool_env(
    device: &str,
    reader: Arc<dyn TerminalReader>,
    secrets: Vec<Zeroizing<String>>,
    config: RedactorConfig,
    map: Arc<CustomMap>,
    cancel: Arc<AtomicBool>,
) -> Result<ToolEnv, RedactError> {
    let redactor = build_redactor(&Known(secrets), config, map)?;
    Ok(ToolEnv {
        device: device.to_owned(),
        reader,
        redactor: Arc::new(redactor),
        cancel,
        // The app attaches its runner where the turn is set up (T137).
        actions: None,
        // The app attaches the registry where the turn is set up.
        attachments: None,
    })
}

/// The attached files as the attachment tools read them: the one conversation's
/// registry entries (ADR-0064). Every failure is the same `Gone`.
pub struct AttachTools(pub Arc<serux_store::attach::AttachRegistry>);

impl serux_agent::tools::AttachmentReader for AttachTools {
    fn read(
        &self,
        id: &str,
        from_line: u64,
        count: usize,
    ) -> Result<serux_agent::tools::AttachSlice, serux_agent::tools::AttachFail> {
        use serux_agent::tools::AttachFail;
        let key = serux_store::attach::ONE_CONVERSATION;
        let name = self.0.info(id, key).map_err(|_| AttachFail::Gone)?.name;
        let slice = self
            .0
            .read(id, key, from_line, count)
            .map_err(|_| AttachFail::Gone)?;
        Ok(serux_agent::tools::AttachSlice {
            name,
            first: slice.first,
            lines: slice.lines,
            total: slice.total,
        })
    }

    fn search(
        &self,
        id: &str,
        pattern: &str,
        max_hits: usize,
        stop: &mut dyn FnMut() -> bool,
    ) -> Result<serux_agent::tools::AttachFound, serux_agent::tools::AttachFail> {
        use serux_agent::tools::AttachFail;
        use serux_store::attach::ReadError;
        let key = serux_store::attach::ONE_CONVERSATION;
        let name = self.0.info(id, key).map_err(|_| AttachFail::Gone)?.name;
        let found = self
            .0
            .search(id, key, pattern, max_hits, stop)
            .map_err(|e| match e {
                ReadError::Cancelled => AttachFail::Cancelled,
                ReadError::Gone => AttachFail::Gone,
            })?;
        Ok(serux_agent::tools::AttachFound {
            name,
            hits: found.hits.into_iter().map(|h| (h.line, h.text)).collect(),
            more: found.more,
        })
    }
}

#[cfg(test)]
#[path = "ai_reader_tests.rs"]
mod tests;
