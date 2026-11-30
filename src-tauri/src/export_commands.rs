//! Export commands (T41, DESIGN.md 4.14.5). Wiring only: reading the records and
//! writing the files lives in `serux_store::export_files` and `export_log`.
//!
//! The window never sends a path. It names a session and a connection; the save
//! dialog is opened from this side, so the place a file goes is chosen by the
//! person in a system dialog and never by the page. Only the file name comes back.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serux_store::export_files::{self, Exportable, Kind};
use serux_store::export_log::BEIJING;
use tauri_plugin_dialog::DialogExt;
use time::format_description::well_known::Rfc3339;

use crate::device_session::DeviceSessions;

/// Error sent to the UI. Fixed sentences: no paths, no internals.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct ExportError {
    pub message: String,
    /// Stable code the window shows as its own localized sentence, when there is
    /// one (DESIGN.md 4.14.7). `None` for the generic failures.
    pub code: Option<&'static str>,
}

impl ExportError {
    fn new(message: &str) -> Self {
        Self {
            message: message.to_owned(),
            code: None,
        }
    }
}

impl From<serux_store::StoreError> for ExportError {
    fn from(e: serux_store::StoreError) -> Self {
        use serux_store::StoreError::{InvalidInput, InvalidPattern, NotFound, SessionNotFound};
        if let InvalidPattern(problem) = &e {
            return Self {
                message: "that search pattern cannot be used".to_owned(),
                code: Some(problem.code()),
            };
        }
        // The text of an I/O error carries file paths, so none of it is sent.
        Self::new(match e {
            SessionNotFound(_) | NotFound(_) => "that session or connection is no longer there",
            InvalidInput(_) => "that place cannot be used for the export",
            _ => "could not export the record",
        })
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionView {
    pub id: String,
    pub kind: &'static str,
    pub display_name: String,
    /// The name the save dialog starts with.
    pub default_file_name: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExportableView {
    pub session_name: String,
    pub device_id: String,
    pub device_name: String,
    pub started_at: String,
    /// The session is still being recorded, so an export is of what is there now.
    pub in_use: bool,
    pub connections: Vec<ConnectionView>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogExported {
    pub file_name: String,
    pub lines: u64,
    pub dropped_partial_tail: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DirExported {
    pub folder_name: String,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecordLine {
    /// The line's number in the record, from 0.
    pub line: u64,
    /// RFC 3339 in Beijing time, to the millisecond.
    pub time: String,
    /// `rx` or `tx`.
    pub dir: &'static str,
    /// The escaped text, as the text log writes it; a screen row's drawn text.
    pub text: String,
    /// Only for screen rows (DESIGN.md 4.14.7): the record lines the row covers,
    /// from `line` on. Absent on record lines, so their shape is unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecordHits {
    pub hits: Vec<RecordLine>,
    /// More lines matched than are listed.
    pub truncated: bool,
}

fn record_line(line: u64, l: serux_store::export_log::TextLine) -> RecordLine {
    RecordLine {
        line,
        time: serux_store::export_log::format_time(l.at, BEIJING),
        dir: match l.dir {
            serux_types::frame::Direction::Rx => "rx",
            serux_types::frame::Direction::Tx => "tx",
        },
        text: l.text,
        span: None,
    }
}

fn screen_line(row: serux_store::screen_log::ScreenLine) -> RecordLine {
    RecordLine {
        span: Some(row.count),
        ..record_line(row.first, row.line)
    }
}

pub fn search_in(
    home: &Path,
    session: &str,
    connection: &str,
    query: &str,
) -> Result<RecordHits, ExportError> {
    search_in_with(
        home,
        session,
        connection,
        query,
        RecordSearchOptions::default(),
    )
}

/// How the window wants the query read (DESIGN.md 4.14.7). Missing fields are off.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct RecordSearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// Search screen rows instead of record lines (selection locating only).
    pub screen: bool,
}

/// How the window wants a window read (DESIGN.md 4.14.7). Missing fields are off.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct RecordWindowOptions {
    /// Screen rows from the given line instead of record lines.
    pub screen: bool,
}

pub fn search_in_with(
    home: &Path,
    session: &str,
    connection: &str,
    query: &str,
    options: RecordSearchOptions,
) -> Result<RecordHits, ExportError> {
    let found = export_files::search_record_with(
        home,
        session,
        connection,
        query,
        serux_store::search_log::MAX_HITS,
        serux_store::search_log::Options {
            case_sensitive: options.case_sensitive,
            whole_word: options.whole_word,
            regex: options.regex,
            screen: options.screen,
        },
    )?;
    Ok(RecordHits {
        hits: found
            .hits
            .into_iter()
            .map(|h| RecordLine {
                span: options.screen.then_some(h.count),
                ..record_line(h.line, h.text)
            })
            .collect(),
        truncated: found.truncated,
    })
}

pub fn window_in(
    home: &Path,
    session: &str,
    connection: &str,
    from: u64,
    count: usize,
) -> Result<Vec<RecordLine>, ExportError> {
    let lines = export_files::record_window(home, session, connection, from, count)?;
    Ok(lines
        .into_iter()
        .zip(from..)
        .map(|(l, n)| record_line(n, l))
        .collect())
}

/// At most `count` screen rows (no more than a window holds) from record line `from`.
pub fn screen_window_in(
    home: &Path,
    session: &str,
    connection: &str,
    from: u64,
    count: usize,
) -> Result<Vec<RecordLine>, ExportError> {
    let max = count.min(serux_store::search_log::MAX_WINDOW);
    let rows = export_files::record_screen_window(home, session, connection, from, u64::MAX, max)?;
    Ok(rows.into_iter().map(screen_line).collect())
}

/// A run of record lines, numbered as `record_window` numbers them.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecordSpan {
    pub from: u64,
    pub count: u64,
}

impl From<serux_store::search_log::Span> for RecordSpan {
    fn from(s: serux_store::search_log::Span) -> Self {
        Self {
            from: s.from,
            count: s.count,
        }
    }
}

pub fn tail_in(
    home: &Path,
    session: &str,
    connection: &str,
    n: u64,
) -> Result<RecordSpan, ExportError> {
    Ok(export_files::record_tail(home, session, connection, n)?.into())
}

pub fn range_in(
    home: &Path,
    session: &str,
    connection: &str,
    from_ms: i64,
    to_ms: i64,
) -> Result<RecordSpan, ExportError> {
    Ok(export_files::record_range(home, session, connection, from_ms, to_ms)?.into())
}

fn view(e: Exportable, in_use: bool) -> ExportableView {
    let session = e.session_name.clone();
    ExportableView {
        in_use,
        started_at: e.started_at.format(&Rfc3339).unwrap_or_default(),
        connections: e
            .connections
            .into_iter()
            .map(|c| ConnectionView {
                default_file_name: export_files::default_log_name(&session, &c.id)
                    .unwrap_or_default(),
                kind: match c.kind {
                    Kind::Serial => "serial",
                    Kind::Ssh => "ssh",
                },
                id: c.id,
                display_name: c.display_name,
            })
            .collect(),
        session_name: e.session_name,
        device_id: e.device_id,
        device_name: e.device_name,
    }
}

pub fn list_in(home: &Path, in_use: &[PathBuf]) -> Result<Vec<ExportableView>, ExportError> {
    Ok(export_files::exportable(home)?
        .into_iter()
        .map(|e| {
            let open = in_use
                .iter()
                .any(|p| p.file_name().is_some_and(|n| n == e.session_name.as_str()));
            view(e, open)
        })
        .collect())
}

pub fn write_log_in(
    home: &Path,
    session: &str,
    connection: &str,
    dest: &Path,
) -> Result<LogExported, ExportError> {
    let summary = export_files::export_text(home, session, connection, dest, BEIJING)?;
    Ok(LogExported {
        file_name: file_name_of(dest),
        lines: summary.lines,
        dropped_partial_tail: summary.dropped_partial_tail,
    })
}

pub fn copy_dir_in(home: &Path, session: &str, dest: &Path) -> Result<DirExported, ExportError> {
    let summary = export_files::export_dir(home, session, dest)?;
    Ok(DirExported {
        folder_name: file_name_of(dest),
        files: summary.files,
        bytes: summary.bytes,
    })
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn home() -> Result<PathBuf, ExportError> {
    serux_store::home::serux_home().map_err(Into::into)
}

#[tauri::command]
pub fn export_list(
    sessions: tauri::State<'_, Arc<DeviceSessions>>,
) -> Result<Vec<ExportableView>, ExportError> {
    list_in(&home()?, &sessions.dirs_in_use())
}

/// Search a connection's record on disk. Runs off the window's thread: a long
/// record takes a while to read.
#[tauri::command]
pub async fn record_search(
    session: String,
    connection: String,
    query: String,
    options: Option<RecordSearchOptions>,
) -> Result<RecordHits, ExportError> {
    let home = home()?;
    let options = options.unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        search_in_with(&home, &session, &connection, &query, options)
    })
    .await
    .map_err(|_| ExportError::new("could not export the record"))?
}

/// A few lines of a record, to show a hit with what is around it, or screen
/// rows when `options.screen` is on (locating a selection).
#[tauri::command]
pub async fn record_window(
    session: String,
    connection: String,
    from: u64,
    count: usize,
    options: Option<RecordWindowOptions>,
) -> Result<Vec<RecordLine>, ExportError> {
    let home = home()?;
    let screen = options.unwrap_or_default().screen;
    tauri::async_runtime::spawn_blocking(move || {
        if screen {
            screen_window_in(&home, &session, &connection, from, count)
        } else {
            window_in(&home, &session, &connection, from, count)
        }
    })
    .await
    .map_err(|_| ExportError::new("could not export the record"))?
}

/// Where the last `n` lines of a record start (T61, the `@` menu). Read only.
#[tauri::command]
pub async fn record_tail(
    session: String,
    connection: String,
    n: u64,
) -> Result<RecordSpan, ExportError> {
    let home = home()?;
    tauri::async_runtime::spawn_blocking(move || tail_in(&home, &session, &connection, n))
        .await
        .map_err(|_| ExportError::new("could not export the record"))?
}

/// The lines of a record between two instants, in milliseconds since the Unix
/// epoch (T61, the `@` menu). Read only.
#[tauri::command]
pub async fn record_range(
    session: String,
    connection: String,
    from_ms: i64,
    to_ms: i64,
) -> Result<RecordSpan, ExportError> {
    let home = home()?;
    tauri::async_runtime::spawn_blocking(move || {
        range_in(&home, &session, &connection, from_ms, to_ms)
    })
    .await
    .map_err(|_| ExportError::new("could not export the record"))?
}

/// Ask where to save the text log, then write it. `None` means the person
/// closed the dialog. Async so the dialog does not block the window's thread.
#[tauri::command]
pub async fn export_text_log(
    app: tauri::AppHandle,
    session: String,
    connection: String,
    file_name: String,
) -> Result<Option<LogExported>, ExportError> {
    let home = home()?;
    // Checked before the dialog, so a session that is gone is said so at once.
    export_files::default_log_name(&session, &connection)?;
    let picked = app
        .dialog()
        .file()
        .set_file_name(safe_name(&file_name))
        .add_filter("Log", &["log", "txt"])
        .blocking_save_file();
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(None);
    };
    write_log_in(&home, &session, &connection, &path).map(Some)
}

/// Ask for a folder, then copy the session into a new folder in it, named like
/// the session. `None` means the dialog was closed.
#[tauri::command]
pub async fn export_session_dir(
    app: tauri::AppHandle,
    session: String,
) -> Result<Option<DirExported>, ExportError> {
    let home = home()?;
    serux_store::session_dir::open(&home, &session)?;
    let picked = app.dialog().file().blocking_pick_folder();
    let Some(folder) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(None);
    };
    copy_dir_in(&home, &session, &folder.join(&session)).map(Some)
}

/// A suggested name made safe: no folders, no characters Windows refuses.
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "session.log".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_store::frame_codec::data_frame;
    use serux_store::meta::{
        write_meta, ConnectionConfig, ConnectionSnapshot, DeviceSnapshot, SessionMeta,
        SCHEMA_VERSION,
    };
    use serux_store::session_dir::{conn_log_file_name, create, SessionDir};
    use serux_types::frame::Direction;
    use serux_types::ids::{DeviceId, SessionId};
    use time::macros::datetime;

    struct Dir(PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("serux-export-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).expect("dir");
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn make(home: &Path) -> SessionDir {
        let id = DeviceId::new("thor").expect("id");
        let at = datetime!(2026-11-20 08:30:00 UTC);
        let dir = create(home, &id, at).expect("create");
        let conn = ConnectionSnapshot {
            id: "ssh:x".parse().expect("cid"),
            display_name: "10.0.0.5".into(),
            config: ConnectionConfig::Ssh {
                host: "10.0.0.5".into(),
                port: 22,
                user: "root".into(),
                auth: "password".into(),
            },
            credential_ref: None,
        };
        let meta = SessionMeta {
            schema_version: SCHEMA_VERSION,
            serux_version: "0.1.0".into(),
            session_id: SessionId::new(dir.name.id().as_str()).expect("sid"),
            started_at: at,
            device: DeviceSnapshot {
                id,
                name: "Board".into(),
                model_no: None,
                software_version: None,
                tags: vec![],
            },
            connections: vec![conn.clone()],
        };
        write_meta(&dir.path, &meta).expect("meta");
        let frame = data_frame(Direction::Rx, at, b"hello\n");
        let mut line = serde_json::to_vec(&frame).expect("json");
        line.push(b'\n');
        std::fs::write(dir.path.join(conn_log_file_name(&conn.id)), line).expect("log");
        dir
    }

    #[test]
    fn the_list_has_the_fields_the_window_reads_in_camel_case() {
        let d = Dir::new("shape");
        let s = make(&d.0);

        let list = list_in(&d.0, &[]).expect("list");
        let json = serde_json::to_value(&list[0]).expect("json");

        assert_eq!(json["sessionName"], s.name.to_string());
        assert_eq!(json["deviceName"], "Board");
        assert_eq!(json["startedAt"], "2026-11-20T08:30:00Z");
        assert_eq!(json["inUse"], false);
        assert_eq!(json["connections"][0]["id"], "ssh:x");
        assert_eq!(json["connections"][0]["kind"], "ssh");
        assert_eq!(
            json["connections"][0]["defaultFileName"],
            "thor_x_20261120-083000.log"
        );
    }

    #[test]
    fn a_session_that_is_open_is_marked_in_use() {
        let d = Dir::new("inuse");
        let s = make(&d.0);

        let list = list_in(&d.0, std::slice::from_ref(&s.path)).expect("list");

        assert!(list[0].in_use);
    }

    #[test]
    fn the_list_carries_no_host_user_or_port() {
        let d = Dir::new("private");
        make(&d.0);

        let text = serde_json::to_string(&list_in(&d.0, &[]).expect("list")).expect("json");

        // The connection's display name is shown to the person, but the account
        // and the credential reference never are.
        for secret in ["root", "cred://", "password"] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }

    #[test]
    fn writing_the_log_reports_the_file_name_and_not_the_path() {
        let d = Dir::new("write");
        let s = make(&d.0);
        let dest = d.0.join("out.log");

        let done = write_log_in(&d.0, &s.name.to_string(), "ssh:x", &dest).expect("write");
        let json = serde_json::to_value(&done).expect("json");

        assert_eq!(json["fileName"], "out.log");
        assert_eq!(json["lines"], 1);
        assert_eq!(json["droppedPartialTail"], false);
        assert!(!json.to_string().contains(&*d.0.to_string_lossy()));
        assert!(std::fs::read_to_string(&dest)
            .expect("read")
            .contains("+08:00 < hello"));
    }

    #[test]
    fn copying_the_directory_reports_the_folder_name_and_counts() {
        let d = Dir::new("copy");
        let s = make(&d.0);
        let dest = d.0.join("copy");

        let done = copy_dir_in(&d.0, &s.name.to_string(), &dest).expect("copy");

        assert_eq!(done.folder_name, "copy");
        assert_eq!(done.files, 2);
        assert!(done.bytes > 0);
    }

    #[test]
    fn a_hit_has_the_fields_the_window_reads_in_camel_case() {
        let d = Dir::new("hit");
        let s = make(&d.0);

        let out = search_in(&d.0, &s.name.to_string(), "ssh:x", "hello").expect("search");
        let json = serde_json::to_value(&out).expect("json");

        assert_eq!(json["truncated"], false);
        assert_eq!(json["hits"][0]["line"], 0);
        assert_eq!(json["hits"][0]["dir"], "rx");
        assert_eq!(json["hits"][0]["text"], "hello");
        assert_eq!(json["hits"][0]["time"], "2026-11-20T16:30:00.000+08:00");
    }

    #[test]
    fn the_options_arrive_in_camel_case_and_default_to_off() {
        let all: RecordSearchOptions = serde_json::from_str(
            r#"{"caseSensitive":true,"wholeWord":true,"regex":true,"screen":true}"#,
        )
        .expect("options");
        let none: RecordSearchOptions = serde_json::from_str("{}").expect("empty");
        let window: RecordWindowOptions =
            serde_json::from_str(r#"{"screen":true}"#).expect("window options");

        assert!(all.case_sensitive && all.whole_word && all.regex && all.screen);
        assert_eq!(none, RecordSearchOptions::default());
        assert!(window.screen);
        assert_eq!(
            serde_json::from_str::<RecordWindowOptions>("{}").expect("empty"),
            RecordWindowOptions::default()
        );
    }

    /// The record of `ssh:x` in `s` replaced by `$ ls` typed key by key, then one output line.
    fn typed(s: &SessionDir) {
        let at = datetime!(2026-11-20 08:30:00 UTC);
        let frames: [(Direction, &[u8]); 8] = [
            (Direction::Rx, b"$ "),
            (Direction::Tx, b"l"),
            (Direction::Rx, b"l"),
            (Direction::Tx, b"s"),
            (Direction::Rx, b"s"),
            (Direction::Tx, b"\r"),
            (Direction::Rx, b"\r\n"),
            (Direction::Rx, b"file\r\r\n"),
        ];
        let mut log = Vec::new();
        for (dir, bytes) in frames {
            log.extend(serde_json::to_vec(&data_frame(dir, at, bytes)).expect("json"));
            log.push(b'\n');
        }
        let name = conn_log_file_name(&"ssh:x".parse().expect("cid"));
        std::fs::write(s.path.join(name), log).expect("log");
    }

    #[test]
    fn screen_lines_carry_the_record_lines_they_cover_and_plain_lines_do_not() {
        let d = Dir::new("screen");
        let s = make(&d.0);
        typed(&s);
        let name = s.name.to_string();
        let screen = RecordSearchOptions {
            screen: true,
            ..RecordSearchOptions::default()
        };

        let found = search_in_with(&d.0, &name, "ssh:x", "$ ls", screen).expect("screen");
        let plain = search_in_with(&d.0, &name, "ssh:x", "file", RecordSearchOptions::default())
            .expect("plain");
        let rows = screen_window_in(&d.0, &name, "ssh:x", 0, 10).expect("window");

        let hit = serde_json::to_value(&found.hits[0]).expect("json");
        assert_eq!(
            (hit["line"].clone(), hit["span"].clone()),
            (0.into(), 7.into())
        );
        assert_eq!(hit["text"], "$ ls");
        let plain_hit = serde_json::to_value(&plain.hits[0]).expect("json");
        assert!(plain_hit.get("span").is_none(), "{plain_hit}");
        let texts: Vec<(u64, Option<u64>, &str)> = rows
            .iter()
            .map(|l| (l.line, l.span, l.text.as_str()))
            .collect();
        assert_eq!(texts, [(0, Some(7), "$ ls"), (7, Some(1), "file")]);
    }

    #[test]
    fn a_search_reads_the_options_it_is_given() {
        let d = Dir::new("opts");
        let s = make(&d.0);
        let name = s.name.to_string();
        let exact = RecordSearchOptions {
            case_sensitive: true,
            ..RecordSearchOptions::default()
        };

        let upper = search_in_with(&d.0, &name, "ssh:x", "HELLO", exact).expect("exact");
        let any = search_in_with(
            &d.0,
            &name,
            "ssh:x",
            "HELLO",
            RecordSearchOptions::default(),
        )
        .expect("any");

        assert!(upper.hits.is_empty());
        assert_eq!(any.hits.len(), 1);
    }

    #[test]
    fn a_pattern_search_finds_by_pattern_and_a_bad_one_gives_a_code_not_engine_text() {
        let d = Dir::new("regex");
        let s = make(&d.0);
        let name = s.name.to_string();
        let on = RecordSearchOptions {
            regex: true,
            ..RecordSearchOptions::default()
        };

        let found = search_in_with(&d.0, &name, "ssh:x", "h.l+o", on).expect("pattern");
        let err = search_in_with(&d.0, &name, "ssh:x", "(oops", on).expect_err("bad");
        let json = serde_json::to_value(&err).expect("json");

        assert_eq!(found.hits.len(), 1);
        assert_eq!(json["code"], "pattern_invalid");
        assert!(!json["message"]
            .as_str()
            .unwrap_or_default()
            .contains("oops"));
    }

    #[test]
    fn a_window_numbers_its_lines_from_where_it_starts() {
        let d = Dir::new("window");
        let s = make(&d.0);

        let out = window_in(&d.0, &s.name.to_string(), "ssh:x", 0, 5).expect("window");

        assert_eq!(out.len(), 1);
        assert_eq!(out[0].line, 0);
        assert!(window_in(&d.0, &s.name.to_string(), "ssh:x", 7, 5)
            .expect("w")
            .is_empty());
    }

    #[test]
    fn a_tail_and_a_time_range_are_line_ranges_of_the_record() {
        let d = Dir::new("span");
        let s = make(&d.0);
        let name = s.name.to_string();

        let tail = tail_in(&d.0, &name, "ssh:x", 5).expect("tail");
        let all = range_in(&d.0, &name, "ssh:x", 0, i64::MAX / 2).expect("range");
        let none = range_in(&d.0, &name, "ssh:x", 0, 1).expect("range");

        assert_eq!(tail.count, 1);
        assert_eq!(tail.from, 0);
        assert_eq!((all.from, all.count), (0, 1));
        assert_eq!(none.count, 0);
        assert!(tail_in(&d.0, &name, "ssh:nope", 5).is_err());
    }

    #[test]
    fn a_search_that_cannot_be_made_says_so_without_a_path() {
        let d = Dir::new("bad-search");
        let s = make(&d.0);

        let blank = search_in(&d.0, &s.name.to_string(), "ssh:x", "  ").expect_err("blank");
        let gone = search_in(&d.0, "20260101-000000-x-abcdef", "ssh:x", "a").expect_err("gone");

        assert_eq!(blank.message, "that place cannot be used for the export");
        assert_eq!(
            gone.message,
            "that session or connection is no longer there"
        );
    }

    #[test]
    fn an_error_never_carries_a_path_or_the_system_text() {
        let io = ExportError::from(serux_store::StoreError::Io(std::io::Error::other(
            "C:/Users/someone/.serux/sessions: denied",
        )));
        let gone = ExportError::from(serux_store::StoreError::SessionNotFound(
            "20260101-000000-x-abcdef".into(),
        ));
        let bad = ExportError::from(serux_store::StoreError::InvalidInput("x".into()));

        for e in [&io, &gone, &bad] {
            for leak in ["someone", ".serux", "denied", ":", "20260101"] {
                assert!(!e.message.contains(leak), "{leak} in {}", e.message);
            }
        }
        assert_ne!(io.message, gone.message);
        assert_ne!(io.message, bad.message);
    }

    #[test]
    fn a_suggested_name_cannot_name_a_folder_or_use_forbidden_characters() {
        assert_eq!(
            safe_name("a/b\\c:d*e?f\"g<h>i|j.log"),
            "a_b_c_d_e_f_g_h_i_j.log"
        );
        // Leading dots are trimmed, so a name cannot start as "..".
        assert_eq!(safe_name(r"..\..\x.log"), "_.._x.log");
        assert_eq!(safe_name("  "), "session.log");
        assert_eq!(safe_name("..."), "session.log");
        assert_eq!(safe_name("a\u{0}b"), "a_b");
    }
}
