//! The app side of the read tools (T63, DESIGN.md 4.9.2, 4.9.3, 4.9.11):
//! `TerminalReader` over the live models of T62 and the session record on disk,
//! and the builder of the tools' redactor.
//!
//! Reads are by device, and a conversation bound to a tab reads that one
//! connection only (ADR-0062 B2): a connection out of scope and one that does
//! not exist give the same answer (AC-70, AC-185). Nothing here sends a byte
//! to a device (RL-01). What is read is raw device text; the tools redact it
//! before it reaches the model (RL-03, RL-08).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serux_agent::redact::{build_redactor, CustomMap, RedactorConfig, RedactorSource};
use serux_agent::tools::{
    ConnectionRow, LinesText, LinesWanted, ReadFail, ScreenText, SearchHit, SearchSpec, SearchText,
    TermLine, TerminalReader, ToolEnv, WriteOwner,
};
use serux_agent::Zeroizing;
use serux_llm::RedactError;
use serux_store::export_files::search_record_cancelable;
use serux_store::search_log::MAX_HITS;
use serux_store::StoreError;
use time::OffsetDateTime;

use crate::ai_commands::Env;
use crate::term_model::{LineRead, ModelLine, ReadError, TermModels};

/// What the console registry knows about one connection, for
/// `list_connections` (DESIGN.md 4.9.2). `None` and an empty list mean the
/// connection has no state machine, no lease or no way to run a command.
#[derive(Debug, Clone, Default)]
pub struct ConsoleInfo {
    pub id: String,
    /// A state name of DESIGN.md 4.6.3.
    pub state: Option<String>,
    pub profile: Option<String>,
    pub write_owner: Option<WriteOwner>,
    pub channels: Vec<String>,
}

/// Where the reader finds the live models and the session record.
pub trait ReaderSource: Send + Sync + 'static {
    fn models(&self) -> &TermModels;
    fn home(&self) -> &Path;
    /// Directory name of the open session of `device`.
    fn session_of(&self, device: &str) -> Option<String>;
    /// The console state, write owner and channels of the connections of
    /// `device`. A source without console sessions says nothing.
    fn console_info(&self, _device: &str) -> Vec<ConsoleInfo> {
        Vec::new()
    }
    /// The connection the conversation is bound to (ADR-0062 B2); `None` for
    /// the general conversation, which reads every connection of its device.
    fn bound_connection(&self) -> Option<String> {
        None
    }
    /// The connections the person linked to this conversation with `@`
    /// (ADR-0069), on top of the bound one. Empty for the general conversation.
    fn linked_connections(&self) -> Vec<String> {
        Vec::new()
    }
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

    fn console_info(&self, device: &str) -> Vec<ConsoleInfo> {
        let Some(terminals) = self.0.terminals() else {
            return Vec::new();
        };
        let ssh = self.0.ssh();
        self.0
            .sessions()
            .models()
            .list(device)
            .iter()
            .map(|c| {
                let is_ssh = ssh.is_some_and(|s| s.is_ssh(&c.id));
                console_info_of(&c.id, is_ssh, terminals)
            })
            .collect()
    }

    fn bound_connection(&self) -> Option<String> {
        self.0.bound_connection()
    }

    fn linked_connections(&self) -> Vec<String> {
        self.0.linked_connections()
    }
}

/// One connection's console information. A serial line is always a terminal
/// session; an SSH connection has the exec channel and, when its shell is open,
/// the terminal one (the names `run_command` takes, ai_exec.rs).
fn console_info_of(id: &str, is_ssh: bool, terminals: &crate::terminal::Sessions) -> ConsoleInfo {
    let session = terminals.get(id);
    let mut channels = Vec::new();
    if is_ssh {
        channels.push("exec".to_owned());
    }
    let Some(session) = session else {
        return ConsoleInfo {
            id: id.to_owned(),
            channels,
            ..ConsoleInfo::default()
        };
    };
    channels.push(if is_ssh { "terminal" } else { "serial" }.to_owned());
    ConsoleInfo {
        id: id.to_owned(),
        state: Some(session.console_state().as_str().to_owned()),
        profile: Some(session.profile_id().to_owned()),
        write_owner: terminals.lease_view(id).map(|v| owner_of(&v)),
        channels,
    }
}

fn owner_of(view: &crate::terminal::LeaseView) -> WriteOwner {
    let text = |t: &Option<String>| t.clone().unwrap_or_default();
    match view.holder {
        "ai_action" => WriteOwner::AiAction(text(&view.action_id)),
        "system" => WriteOwner::System(text(&view.reason)),
        _ => WriteOwner::User,
    }
}

pub struct AiReader<S: ReaderSource> {
    source: S,
}

impl<S: ReaderSource> AiReader<S> {
    pub fn new(source: S) -> Self {
        Self { source }
    }

    /// A bound conversation reads its own connection and no other, not even
    /// another connection of the same device (ADR-0062 B2). The answer is the
    /// one an unknown connection gets. The device check still follows.
    fn in_scope(&self, connection: &str) -> Result<(), ReadFail> {
        match self.source.bound_connection() {
            Some(bound) if bound != connection => {
                if self.is_linked(connection) {
                    Ok(())
                } else {
                    Err(ReadFail::NotThisConversation)
                }
            }
            _ => Ok(()),
        }
    }

    fn is_linked(&self, connection: &str) -> bool {
        self.source
            .linked_connections()
            .iter()
            .any(|l| l == connection)
    }

    /// The device a read of `connection` goes to. A linked connection may belong to
    /// another device than the conversation's (ADR-0069 L5): its device comes from
    /// the connection, never from the model. Anything else keeps `device`.
    fn device_for(&self, device: &str, connection: &str) -> String {
        if self.is_linked(connection) {
            if let Some(own) = self.source.models().device_of(connection) {
                return own;
            }
        }
        device.to_owned()
    }
}

fn denied(error: ReadError) -> ReadFail {
    match error {
        ReadError::NotThisDevice => ReadFail::NotThisConversation,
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
        let mut devices = vec![device.to_owned()];
        for id in self.source.linked_connections() {
            if let Some(d) = self.source.models().device_of(&id) {
                if !devices.contains(&d) {
                    devices.push(d);
                }
            }
        }
        let mut out = Vec::new();
        for d in &devices {
            let info = self.source.console_info(d);
            for c in self.source.models().list(d) {
                if self.in_scope(&c.id).is_err() {
                    continue;
                }
                let mut row = ConnectionRow::new(&c.id, c.rows, c.cols);
                if let Some(i) = info.iter().find(|i| i.id == c.id) {
                    row.console_state.clone_from(&i.state);
                    row.profile.clone_from(&i.profile);
                    row.write_owner.clone_from(&i.write_owner);
                    row.channels.clone_from(&i.channels);
                }
                out.push(row);
            }
        }
        out
    }

    fn is_bound(&self) -> bool {
        self.source.bound_connection().is_some()
    }

    fn screen(&self, device: &str, connection: &str) -> Result<ScreenText, ReadFail> {
        self.in_scope(connection)?;
        let device = self.device_for(device, connection);
        let read = self
            .source
            .models()
            .screen(&device, connection)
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
        self.in_scope(connection)?;
        let device = self.device_for(device, connection);
        let device = device.as_str();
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
        // Same door as every other read: the connection must be in the
        // conversation's scope and one of this device's open connections
        // before its record is touched.
        self.in_scope(connection)?;
        let device = self.device_for(device, connection);
        let device = device.as_str();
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
        // The app attaches the PDF reader where the turn is set up.
        pdf_reader: None,
    })
}

/// The attached files as the attachment tools read them: one tab's registry
/// entries (ADR-0064, DESIGN.md 3.6). A token of another tab is the same `Gone`
/// as a token that does not exist, so the model cannot tell whether another
/// tab has that file. Every failure is `Gone`.
pub struct AttachTools {
    registry: Arc<serux_store::attach::AttachRegistry>,
    owner: String,
}

impl AttachTools {
    pub fn new(registry: Arc<serux_store::attach::AttachRegistry>, owner: &str) -> Self {
        Self {
            registry,
            owner: owner.to_owned(),
        }
    }
}

impl serux_agent::tools::AttachmentReader for AttachTools {
    fn read(
        &self,
        id: &str,
        from_line: u64,
        count: usize,
    ) -> Result<serux_agent::tools::AttachSlice, serux_agent::tools::AttachFail> {
        use serux_agent::tools::AttachFail;
        let key = self.owner.as_str();
        let name = self
            .registry
            .info(id, key)
            .map_err(|_| AttachFail::Gone)?
            .name;
        let slice = self
            .registry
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
        let key = self.owner.as_str();
        let name = self
            .registry
            .info(id, key)
            .map_err(|_| AttachFail::Gone)?
            .name;
        let found = self
            .registry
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

/// Bridges `serux-agent::tools::PdfReader` to the registry and `serux-pdf`.
/// A token of another tab is treated the same as one that does not exist.
/// The `pdf.read` writer the turn hands in (RL-10).
pub type PdfAuditFn = dyn Fn(&serux_agent::tools::PdfAuditFacts) -> bool + Send + Sync;

/// The passwords the person gave in this turn, by file token (ADR-0070). Held
/// in memory only and zeroed when the turn's port is dropped; a password never
/// reaches the disk, an event or a request (RL-03).
#[derive(Default)]
pub struct PdfPasswords(
    std::sync::Mutex<std::collections::HashMap<String, serux_agent::Zeroizing<String>>>,
);

impl PdfPasswords {
    fn lock(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, serux_agent::Zeroizing<String>>>
    {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn keep(&self, token: &str, password: &str) {
        self.lock().insert(
            token.to_owned(),
            serux_agent::Zeroizing::new(password.to_owned()),
        );
    }

    /// The password kept for `token`, as a copy that zeroes itself.
    pub fn get(&self, token: &str) -> Option<serux_agent::Zeroizing<String>> {
        self.lock()
            .get(token)
            .map(|p| serux_agent::Zeroizing::new(p.to_string()))
    }
}

pub struct AppPdfReader {
    registry: Arc<serux_store::attach::AttachRegistry>,
    owner: String,
    audit: Arc<PdfAuditFn>,
    passwords: Arc<PdfPasswords>,
}

impl AppPdfReader {
    pub fn new(
        registry: Arc<serux_store::attach::AttachRegistry>,
        owner: &str,
        audit: Arc<PdfAuditFn>,
        passwords: Arc<PdfPasswords>,
    ) -> Self {
        Self {
            registry,
            owner: owner.to_owned(),
            audit,
            passwords,
        }
    }
}

impl serux_agent::tools::PdfReader for AppPdfReader {
    fn read_pdf(
        &self,
        token: &str,
        pages: Option<&str>,
    ) -> Result<serux_agent::tools::PdfReadResult, serux_agent::tools::PdfFail> {
        use serux_agent::tools::{PdfFail, PdfPageResult, PdfReadResult};
        use serux_pdf::pages::PageRange;

        let key = self.owner.as_str();
        let path = self
            .registry
            .pdf_path(token, key)
            .map_err(|_| PdfFail::Gone)?;

        let range = match pages {
            Some(s) => PageRange::parse(s).map_err(|e| PdfFail::BadRange(e.to_string()))?,
            None => PageRange::first_pages(),
        };

        // Find the DLL next to the binary's resources.
        let dll_path = dll_resource_path();
        let pdfium = serux_pdf::engine::ensure_loaded(&dll_path, PDFIUM_HASH)
            .map_err(|e| PdfFail::Unavailable(e.to_string()))?;

        // Probe first: page count, and whether a password is needed.
        let kept = self.passwords.get(token);
        let password = kept.as_deref().map(String::as_str);
        let facts = serux_pdf::probe_with(pdfium, &path, password).map_err(|e| match e {
            serux_pdf::PdfError::Encrypted => PdfFail::Encrypted,
            serux_pdf::PdfError::Unavailable(msg) => PdfFail::Unavailable(msg),
            other => PdfFail::Corrupted(other.to_string()),
        })?;
        if facts.encrypted {
            return Err(PdfFail::Encrypted);
        }

        let resolved = range
            .resolve(facts.pages)
            .map_err(|e| PdfFail::BadRange(e.to_string()))?;

        let result = serux_pdf::engine::read_pages(pdfium, &path, password, &resolved).map_err(
            |e| match e {
                serux_pdf::engine::PdfError::Encrypted => PdfFail::Encrypted,
                serux_pdf::engine::PdfError::TimedOut => PdfFail::TimedOut,
                serux_pdf::engine::PdfError::Unavailable(msg) => PdfFail::Unavailable(msg),
                other => PdfFail::Corrupted(other.to_string()),
            },
        )?;

        Ok(PdfReadResult {
            pages: result
                .pages
                .into_iter()
                .map(|p| PdfPageResult {
                    page: p.page,
                    text: p.text,
                    has_figure: p.has_figure,
                    no_text_layer: p.no_text_layer,
                    status: p.status,
                })
                .collect(),
            next: result.next,
            text_bytes: result.text_bytes,
        })
    }

    fn render_pages(
        &self,
        token: &str,
        pages: Option<&str>,
    ) -> Result<Vec<serux_agent::tools::PdfPageImage>, serux_agent::tools::PdfFail> {
        use serux_agent::tools::{PdfFail, PdfPageImage};
        use serux_pdf::pages::PageRange;

        let path = self
            .registry
            .pdf_path(token, &self.owner)
            .map_err(|_| PdfFail::Gone)?;
        let range = match pages {
            Some(s) => PageRange::parse(s).map_err(|e| PdfFail::BadRange(e.to_string()))?,
            None => PageRange::first_pages(),
        };
        let pdfium = serux_pdf::engine::ensure_loaded(&dll_resource_path(), PDFIUM_HASH)
            .map_err(|e| PdfFail::Unavailable(e.to_string()))?;
        let kept = self.passwords.get(token);
        let password = kept.as_deref().map(String::as_str);
        let facts = serux_pdf::probe_with(pdfium, &path, password).map_err(|e| match e {
            serux_pdf::PdfError::Encrypted => PdfFail::Encrypted,
            serux_pdf::PdfError::Unavailable(msg) => PdfFail::Unavailable(msg),
            other => PdfFail::Corrupted(other.to_string()),
        })?;
        if facts.encrypted {
            return Err(PdfFail::Encrypted);
        }
        let resolved = range
            .resolve(facts.pages)
            .map_err(|e| PdfFail::BadRange(e.to_string()))?;
        let numbers: Vec<u32> = resolved.iter().collect();
        let drawn = serux_pdf::engine::render_pages(pdfium, &path, password, &numbers)
            .map_err(|e| PdfFail::Corrupted(e.to_string()))?;
        // The pixels stay in memory: they become wire blocks here and go nowhere else.
        Ok(drawn
            .into_iter()
            .filter_map(|p| {
                let png = p.png?;
                let (info, data) = serux_store::attach_image::page_image(token, p.page, &png)?;
                // Held for the card's thumbnail; let go when the card is answered.
                self.registry
                    .hold_page_image(&info, png.clone(), &self.owner);
                Some(PdfPageImage {
                    page: p.page,
                    image: serux_llm::ImageBlock {
                        id: info.token.clone(),
                        name: info.name.clone(),
                        media_type: info.media_type.to_owned(),
                        bytes: info.bytes,
                        sha256: info.sha256.clone(),
                        tokens: info.tokens(),
                        data: Arc::from(data),
                    },
                })
            })
            .collect())
    }

    fn needs_password(&self, token: &str) -> bool {
        let Ok(path) = self.registry.pdf_path(token, &self.owner) else {
            return false;
        };
        let Ok(pdfium) = serux_pdf::engine::ensure_loaded(&dll_resource_path(), PDFIUM_HASH) else {
            return false;
        };
        let kept = self.passwords.get(token);
        let password = kept.as_deref().map(String::as_str);
        serux_pdf::probe_with(pdfium, &path, password).is_ok_and(|f| f.encrypted)
    }

    fn unlock(&self, token: &str, password: &serux_agent::web::ask::PdfPassword) -> bool {
        let Ok(path) = self.registry.pdf_path(token, &self.owner) else {
            return false;
        };
        let Ok(pdfium) = serux_pdf::engine::ensure_loaded(&dll_resource_path(), PDFIUM_HASH) else {
            return false;
        };
        let opened = serux_pdf::probe_with(pdfium, &path, Some(password.expose()))
            .is_ok_and(|f| !f.encrypted);
        if opened {
            self.passwords.keep(token, password.expose());
        }
        opened
    }

    fn release_pages(&self, token: &str) {
        self.registry.forget_page_images(token, &self.owner);
    }

    fn file_hash(&self, token: &str) -> Option<String> {
        let path = self.registry.pdf_path(token, &self.owner).ok()?;
        serux_pdf::engine::file_sha256(&path).ok()
    }

    fn audit(&self, facts: &serux_agent::tools::PdfAuditFacts) -> bool {
        (self.audit)(facts)
    }
}

/// Probe a PDF for its page count and whether it is encrypted, through the
/// bundled pdfium (DESIGN.md 4.17.6). Used when the file is attached, so the
/// `<attached_pdf>` block can name the page count.
pub(crate) fn probe_pdf(
    path: &std::path::Path,
) -> Result<serux_pdf::PdfFacts, serux_pdf::PdfError> {
    let pdfium = serux_pdf::engine::ensure_loaded(&dll_resource_path(), PDFIUM_HASH)?;
    serux_pdf::probe(pdfium, path)
}

const PDFIUM_HASH: &str = "6CF559F7CFC9B780802A2416494B3B3043F67BE8E09B08037A3B35E6A7002F8B";

fn dll_resource_path() -> std::path::PathBuf {
    // In dev: `src-tauri/resources/pdfium/pdfium.dll`.
    // In release: next to the binary in `resources/pdfium/pdfium.dll`.
    let exe = std::env::current_exe().unwrap_or_default();
    let dev = exe
        .parent()
        .unwrap_or(&exe)
        .join("../../src-tauri/resources/pdfium/pdfium.dll");
    if dev.exists() {
        return dev;
    }
    exe.parent()
        .unwrap_or(&exe)
        .join("resources/pdfium/pdfium.dll")
}

#[cfg(test)]
#[path = "ai_reader_tests.rs"]
mod tests;
