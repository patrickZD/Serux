//! The three read tools: `list_connections`, `read_terminal`, `search_terminal`
//! (DESIGN.md 4.9.2, 4.9.3, AC-69, AC-70).
//!
//! They read; they never send a byte to a device (RL-01). Device text is
//! untrusted data (RL-04): it is redacted first (RL-03, RL-08), then escaped,
//! cut to the byte budget and wrapped in `<device_output ...>`. A redactor
//! failure returns a fixed error and no content.
//!
//! The app implements [`TerminalReader`]; this crate does no I/O of its own.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use serde_json::Value;
use serux_llm::Redactor;

mod args;
mod ask_args;
#[cfg(test)]
mod ask_tests;
mod attach_run;
#[cfg(test)]
mod attach_tests;
mod console_args;
mod exec_args;
mod exec_result;
mod pdf_run;
#[cfg(test)]
mod pdf_tests;
mod run;
mod schema;
mod skill_args;
#[cfg(test)]
mod skill_tests;
#[cfg(test)]
mod tests;
mod todo_args;
#[cfg(test)]
mod todo_tests;
mod wrap;

pub(crate) use args::without_blank;
pub use args::ArgError;
pub use ask_args::{
    parse_ask_user, AskUser, Question, QuestionKind, MAX_OPTIONS, MAX_QUESTIONS, OPTION_MAX,
    QUESTION_MAX,
};
pub use exec_args::{
    parse as parse_exec, ExecTool, KeysArg, Login, ReadActionOutput, RequestUserAction, RunChannel,
    RunCommand, SendKeys, WaitArg, WaitFor, DIRTY_WAIT_S, EXEC_TIMEOUT_MAX_S, EXEC_TIMEOUT_S,
    KEY_NAMES, MAX_CARD_TEXT_CHARS, MAX_KEYS_TEXT, MAX_KEY_SEQUENCE, MAX_QUIET_MS,
    MAX_WAIT_PATTERN_CHARS,
};
pub use exec_result::{
    action_output_window, exec_output, exec_output_noted, wait_output, ExecOutcome, OutputWindow,
    StreamEnds, WaitOutcome,
};
pub use schema::{anthropic_tools, openai_tools, tool_defs};
pub use skill_args::{parse_load_skill, LoadSkill};
pub use todo_args::{
    parse_update_todos, TodoItem, TodoStatus, UpdateTodos, TODO_ID_MAX_CHARS, TODO_MAX_ITEMS,
    TODO_TEXT_MAX_CHARS,
};

/// Longest `connection` value accepted, in characters.
pub const MAX_CONNECTION_CHARS: usize = 128;
/// Longest `pattern`, in characters (DESIGN.md 4.9.11).
pub const MAX_PATTERN_CHARS: usize = 200;
/// `last_n`: allowed range and default.
pub const MAX_LAST_N: usize = 2000;
pub const DEFAULT_LAST_N: usize = 200;
/// `max_hits`: allowed range and default.
pub const MAX_MAX_HITS: usize = 50;
pub const DEFAULT_MAX_HITS: usize = 20;

/// Fixed results. None of them contains device or model text.
/// A connection outside the conversation's scope (another device's, or another
/// connection than the bound one) and one that does not exist share this
/// answer (ADR-0062 B2, B14).
pub const NOT_THIS_CONVERSATION: &str = "该连接不属于本对话。";
pub const REDACTION_FAILED: &str = "脱敏失败，内容未返回。";
pub const READ_FAILED: &str = "读取失败，没有可返回的内容。";
pub const READ_CANCELLED: &str = "读取已取消。";
/// The one answer for an attachment that cannot be read: unknown id, an id of
/// another conversation, a file that changed or is gone (DESIGN.md 4.17.5).
pub const ATTACH_GONE: &str = "文件已变化或不可读，请重新附上";
/// `read_attachment`: `line_count` range and default.
pub const MAX_ATTACH_LINES: usize = 2000;
pub const DEFAULT_ATTACH_LINES: usize = 200;
/// Longest attachment `id` accepted, in characters.
pub const MAX_ATTACH_ID_CHARS: usize = 128;

/// What `read_terminal` reads with `view = lines`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinesWanted {
    /// The newest `n` lines.
    Last(usize),
    /// Lines at or after this time, Unix milliseconds.
    Since(i64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    Screen,
    Lines(LinesWanted),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadTerminal {
    pub connection: String,
    pub view: View,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchTerminal {
    pub connection: String,
    /// Literal text, not a pattern.
    pub pattern: String,
    pub since_ms: Option<i64>,
    pub until_ms: Option<i64>,
    pub max_hits: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadAttachment {
    pub id: String,
    /// First line to return, from 1.
    pub from_line: u64,
    pub line_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchAttachment {
    pub id: String,
    /// Literal text, not a pattern.
    pub pattern: String,
    pub max_hits: usize,
}

/// A validated `read_pdf` call (DESIGN.md 4.17.6, ADR-0070).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadPdf {
    /// Attachment token from the `<attached_pdf>` block.
    pub token: String,
    /// Page range string (e.g. "1-10", "5", "3-"), or `None` for the default.
    pub pages: Option<String>,
    /// Also draw these pages as images for a vision model (DESIGN.md 4.17.6). The
    /// person confirms them before any is sent.
    pub render: bool,
}

/// A validated call. Built only by [`ReadTool::parse`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadTool {
    ListConnections,
    ReadTerminal(ReadTerminal),
    SearchTerminal(SearchTerminal),
    ReadAttachment(ReadAttachment),
    SearchAttachment(SearchAttachment),
    ReadPdf(ReadPdf),
}

/// Why an attachment read gives nothing. Fixed: no path, no file text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachFail {
    /// Unknown id, another conversation's, changed or gone.
    Gone,
    Cancelled,
}

/// Lines of an attached file, numbered from `first` (1-based).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachSlice {
    pub name: String,
    pub first: u64,
    pub lines: Vec<String>,
    pub total: u64,
}

/// The lines of an attached file that hold a text: `(line, text)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachFound {
    pub name: String,
    pub hits: Vec<(u64, String)>,
    /// More lines matched than `hits` holds.
    pub more: bool,
}

/// What the attachment tools need from the app: the files the FAE attached.
/// The app checks that the file is unchanged before every read, reads only a
/// part of it, and never gives out a path (ADR-0064).
pub trait AttachmentReader: Send + Sync + 'static {
    fn read(&self, id: &str, from_line: u64, count: usize) -> Result<AttachSlice, AttachFail>;
    /// Asks `stop` now and then and ends with `Cancelled` when it answers true.
    fn search(
        &self,
        id: &str,
        pattern: &str,
        max_hits: usize,
        stop: &mut dyn FnMut() -> bool,
    ) -> Result<AttachFound, AttachFail>;
}

/// The result of one `read_pdf` call that the app gives back.
#[derive(Debug, Clone)]
pub struct PdfReadResult {
    /// Per-page text.
    pub pages: Vec<PdfPageResult>,
    /// Next page to read, or `None` when every page was returned.
    pub next: Option<u32>,
    /// Total bytes of text across all pages (before credential stripping).
    pub text_bytes: usize,
}

/// One page of a `read_pdf` result.
#[derive(Debug, Clone)]
pub struct PdfPageResult {
    pub page: u32,
    pub text: String,
    pub has_figure: bool,
    pub no_text_layer: bool,
    /// `ok`, `no_text_layer`, or `extract_failed`.
    pub status: &'static str,
}

/// One page drawn as an image, held in memory only (DESIGN.md 4.17.6). It is
/// not redacted because an image cannot be; it goes out only after the person
/// confirms it, and it never reaches a record or a log. `ImageBlock`'s `Debug`
/// leaves the bytes out, so this one does too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfPageImage {
    pub page: u32,
    pub image: serux_llm::ImageBlock,
}

/// Why a `read_pdf` call gives nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfFail {
    /// Unknown token, another conversation, or the file is gone.
    Gone,
    /// Not a PDF or is corrupted.
    Corrupted(String),
    /// Encrypted and no (correct) password was given.
    Encrypted,
    /// The pdfium library is not available.
    Unavailable(String),
    /// The page range could not be parsed.
    BadRange(String),
    /// The call timed out.
    TimedOut,
    /// The `pdf.read` audit could not be written (RL-10).
    Audit,
}

/// What `pdf.read` records before the text goes back (DESIGN.md 4.17.6).
/// Holds no path and no text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfAuditFacts {
    pub sha256: String,
    /// The range as asked, e.g. "1-10".
    pub pages: String,
    /// How many pages were returned.
    pub returned: usize,
    pub bytes: usize,
    pub ok: u32,
    pub no_text_layer: u32,
    pub extract_failed: u32,
    /// The read asked for the pages as images. Whether any was sent is in
    /// `attachment.sent`; this event is written before that is decided.
    pub rendered: bool,
}

/// What `read_pdf` needs from the app: opening and reading the PDF bytes
/// through pdfium (DESIGN.md 4.17.6). The app holds the file; the reader
/// never gives out a path.
pub trait PdfReader: Send + Sync + 'static {
    fn read_pdf(&self, token: &str, pages: Option<&str>) -> Result<PdfReadResult, PdfFail>;
    /// SHA-256 of the original file, for the audit event.
    fn file_hash(&self, token: &str) -> Option<String>;
    /// The file is encrypted and no password has been accepted for it yet.
    fn needs_password(&self, _token: &str) -> bool {
        false
    }
    /// Try a password. `true` means the file now opens; the reader keeps it for
    /// the rest of the turn only, never on disk (RL-03).
    fn unlock(&self, _token: &str, _password: &crate::web::ask::PdfPassword) -> bool {
        false
    }
    /// Writes `pdf.read` before the text goes back (RL-10). `false` means the
    /// read is refused and no text reaches the model.
    fn audit(&self, _facts: &PdfAuditFacts) -> bool {
        true
    }
    /// Draws the pages as PNGs for `read_pdf` with `render` (at most five). The
    /// images stay in memory; the caller asks the person before any is sent.
    /// A reader that cannot draw says so.
    fn render_pages(
        &self,
        _token: &str,
        _pages: Option<&str>,
    ) -> Result<Vec<PdfPageImage>, PdfFail> {
        Err(PdfFail::Unavailable("render is not supported".to_owned()))
    }
    /// Let go of the drawn pages of `token` once the person has answered the
    /// card, whether they agreed or not. They are held in memory for it only.
    fn release_pages(&self, _token: &str) {}
}

/// What a tool hands back. `text` is what the model sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub is_error: bool,
    /// One line for the action card ("128 lines", "3 hits", "truncated").
    pub summary: String,
    /// Bytes left out by the budget; 0 when nothing was cut.
    pub truncated_bytes: u64,
}

/// What the tools need from the app. Methods are synchronous and may read
/// files; the tools call them inside `spawn_blocking`. A connection outside the
/// conversation's scope and one that does not exist both answer
/// `NotThisConversation`. The scope is the app's to know: a bound conversation
/// sees one connection, an unbound one (the inline chat's) every connection
/// of `device`. The general conversation has no device and no reader.
pub trait TerminalReader: Send + Sync + 'static {
    fn list(&self, device: &str) -> Vec<ConnectionRow>;
    /// The conversation is bound to one terminal tab (ADR-0062 B2), so the
    /// list is of this conversation's connection, not of the device's.
    fn is_bound(&self) -> bool {
        false
    }
    fn screen(&self, device: &str, connection: &str) -> Result<ScreenText, ReadFail>;
    fn lines(
        &self,
        device: &str,
        connection: &str,
        wanted: LinesWanted,
    ) -> Result<LinesText, ReadFail>;
    /// Looks in the session record. Asks `should_stop` now and then and ends
    /// with `ReadFail::Cancelled` when it answers true.
    fn search(
        &self,
        device: &str,
        connection: &str,
        spec: &SearchSpec,
        should_stop: &mut dyn FnMut() -> bool,
    ) -> Result<SearchText, ReadFail>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFail {
    NotThisConversation,
    Cancelled,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionRow {
    pub id: String,
    pub rows: u16,
    pub cols: u16,
    /// A name of DESIGN.md 4.6.3; `None` where there is no state machine (an
    /// SSH connection that only runs exec channels).
    pub console_state: Option<String>,
    /// Id of the console profile; `None` until one is chosen.
    pub profile: Option<String>,
    /// `None` where there is no write lease.
    pub write_owner: Option<WriteOwner>,
    /// The execution channels this connection offers: `exec`, `terminal`,
    /// `serial`.
    pub channels: Vec<String>,
}

impl ConnectionRow {
    /// A row without console information.
    pub fn new(id: &str, rows: u16, cols: u16) -> Self {
        Self {
            id: id.to_owned(),
            rows,
            cols,
            console_state: None,
            profile: None,
            write_owner: None,
            channels: Vec::new(),
        }
    }
}

/// Who may write to a connection now (DESIGN.md 4.7.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOwner {
    User,
    /// The id of the action that holds it.
    AiAction(String),
    /// Why Serux holds it, for example `login`.
    System(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenText {
    pub text: String,
    /// A full-screen program owns the screen.
    pub alt_screen: bool,
    /// Received chunks the model of the screen never saw.
    pub lagged_chunks: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermLine {
    pub seq: u64,
    pub text: String,
    /// Unix milliseconds.
    pub at_ms: i64,
    /// False for the unfinished last line (a prompt).
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinesText {
    pub lines: Vec<TermLine>,
    /// The request reaches back past what memory holds.
    pub out_of_range: bool,
    pub lagged_chunks: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchSpec {
    pub pattern: String,
    pub since_ms: Option<i64>,
    pub until_ms: Option<i64>,
    pub max_hits: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// Line number in the session record, from 0.
    pub line: u64,
    pub at_ms: i64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchText {
    pub hits: Vec<SearchHit>,
    /// More lines matched than `hits` holds.
    pub more: bool,
}

/// Everything one run needs. Cheap to clone.
#[derive(Clone)]
pub struct ToolEnv {
    /// The device the conversation is about. A tool reads nothing else.
    pub device: String,
    pub reader: Arc<dyn TerminalReader>,
    /// Built with this device's credential values and every endpoint key.
    pub redactor: Arc<dyn Redactor + Send + Sync>,
    /// Set by stop; a running search ends soon after.
    pub cancel: Arc<AtomicBool>,
    /// The execution tools. `None` when the app offers none for this turn: a
    /// `run_command` call then gets a fixed refusal and nothing runs.
    pub actions: Option<Arc<dyn crate::actions::ActionRunner>>,
    /// The attached files of this conversation. `None` when the app holds none:
    /// the attachment tools then answer `ATTACH_GONE`.
    pub attachments: Option<Arc<dyn AttachmentReader>>,
    /// The PDF reader. `None` when pdfium is not loaded or no PDF was attached.
    pub pdf_reader: Option<Arc<dyn PdfReader>>,
}

impl ReadTool {
    /// Checks the model's input by hand. `Err` carries the reason for an
    /// `is_error` result; nothing runs.
    pub fn parse(name: &str, input: &Value) -> Result<ReadTool, ArgError> {
        args::parse(name, input)
    }

    /// Runs the tool and returns at most `max_bytes` bytes of text.
    pub async fn run(&self, env: &ToolEnv, max_bytes: u64) -> ToolOutput {
        run::run(self, env, max_bytes).await
    }
}

impl ToolOutput {
    pub fn error(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            is_error: true,
            summary: text.to_owned(),
            truncated_bytes: 0,
        }
    }
}
