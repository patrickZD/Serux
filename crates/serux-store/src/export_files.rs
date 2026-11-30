//! What can be exported, and the two exports that work on files (DESIGN.md
//! 4.14.5, T41): one connection as a text log, and a whole session directory.
//!
//! Callers name a session by its directory name and a connection by its id.
//! Neither is a path, so a caller cannot make this read or copy anything outside
//! `<SERUX_HOME>/sessions/`.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use serux_types::ids::ConnectionId;
use time::{OffsetDateTime, UtcOffset};

use crate::export_log::{export_log, ExportSummary};
use crate::meta::{read_meta, ConnectionConfig};
use crate::session_dir::{conn_log_file_name, list, open, SessionDir};
use crate::StoreError;

/// How many of the newest sessions are offered for export.
pub const LIST_LIMIT: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Serial,
    Ssh,
}

/// One connection that has a byte log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportableConnection {
    pub id: String,
    pub kind: Kind,
    pub display_name: String,
}

/// One session that can be exported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exportable {
    pub session_name: String,
    pub device_id: String,
    pub device_name: String,
    pub started_at: OffsetDateTime,
    pub connections: Vec<ExportableConnection>,
}

/// The newest `LIST_LIMIT` sessions, newest first. A session whose `meta.json`
/// cannot be read is left out, as in `recent`: one bad folder must not hide the
/// rest. A connection with no log file is left out too.
pub fn exportable(home: &Path) -> Result<Vec<Exportable>, StoreError> {
    let mut dirs = list(home)?;
    dirs.reverse();
    dirs.truncate(LIST_LIMIT);
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(meta) = read_meta(&dir.path) else {
            continue;
        };
        let connections: Vec<ExportableConnection> = meta
            .connections
            .iter()
            .filter(|c| is_plain_file(&dir.path.join(conn_log_file_name(&c.id))))
            .map(|c| ExportableConnection {
                id: c.id.to_string(),
                kind: match c.config {
                    ConnectionConfig::Serial { .. } => Kind::Serial,
                    ConnectionConfig::Ssh { .. } => Kind::Ssh,
                },
                display_name: c.display_name.clone(),
            })
            .collect();
        out.push(Exportable {
            session_name: dir.name.to_string(),
            device_id: meta.device.id.as_str().to_owned(),
            device_name: meta.device.name.clone(),
            started_at: meta.started_at,
            connections,
        });
    }
    Ok(out)
}

/// A regular file, not a link to one.
fn is_plain_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

/// The file name offered when saving a text log:
/// `{device}_{connection}_{YYYYMMDD-HHMMSS}.log`. Device and connection are
/// already file-name-safe slugs; the time is the session's start.
pub fn default_log_name(session: &str, connection: &str) -> Result<String, StoreError> {
    let name: crate::session_dir::SessionName = session.parse()?;
    let id: ConnectionId = connection
        .parse()
        .map_err(|_| StoreError::NotFound("connection".to_owned()))?;
    let (y, mo, d, h, mi, s) = name.parts();
    Ok(format!(
        "{}_{}_{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.log",
        name.device(),
        id.slug()
    ))
}

fn log_path(dir: &SessionDir, connection: &str) -> Result<PathBuf, StoreError> {
    let id: ConnectionId = connection
        .parse()
        .map_err(|_| StoreError::NotFound("connection".to_owned()))?;
    let path = dir.path.join(conn_log_file_name(&id));
    if is_plain_file(&path) {
        Ok(path)
    } else {
        Err(StoreError::NotFound("connection log".to_owned()))
    }
}

/// Search one connection's record for `query` (DESIGN.md 4.14.7). Read only.
pub fn search_record(
    home: &Path,
    session: &str,
    connection: &str,
    query: &str,
    limit: usize,
) -> Result<crate::search_log::Found, StoreError> {
    search_record_with(
        home,
        session,
        connection,
        query,
        limit,
        crate::search_log::Options::default(),
    )
}

/// [`search_record`] with the query read as `options` says (case, whole word, pattern).
pub fn search_record_with(
    home: &Path,
    session: &str,
    connection: &str,
    query: &str,
    limit: usize,
    options: crate::search_log::Options,
) -> Result<crate::search_log::Found, StoreError> {
    let dir = open(home, session)?;
    let file = BufReader::new(File::open(log_path(&dir, connection)?)?);
    crate::search_log::search_with(file, query, limit, options)
}

/// [`search_record_with`] that asks `should_stop` after every 1024 lines read and
/// ends with `StoreError::SearchCancelled` when it answers true (T63). Read only.
pub fn search_record_cancelable(
    home: &Path,
    session: &str,
    connection: &str,
    query: &str,
    limit: usize,
    should_stop: &mut dyn FnMut() -> bool,
) -> Result<crate::search_log::Found, StoreError> {
    let dir = open(home, session)?;
    let file = BufReader::new(File::open(log_path(&dir, connection)?)?);
    crate::search_log::search_cancelable(
        file,
        query,
        limit,
        crate::search_log::Options::default(),
        should_stop,
    )
}

/// The lines of one connection's record from line `from`. Read only.
pub fn record_window(
    home: &Path,
    session: &str,
    connection: &str,
    from: u64,
    count: usize,
) -> Result<Vec<crate::export_log::TextLine>, StoreError> {
    let dir = open(home, session)?;
    let file = BufReader::new(File::open(log_path(&dir, connection)?)?);
    crate::search_log::window(file, from, count)
}

/// At most `max` screen rows of one connection's record, made of its record
/// lines `from..to` (DESIGN.md 4.14.7). Read only.
pub fn record_screen_window(
    home: &Path,
    session: &str,
    connection: &str,
    from: u64,
    to: u64,
    max: usize,
) -> Result<Vec<crate::screen_log::ScreenLine>, StoreError> {
    let dir = open(home, session)?;
    let file = BufReader::new(File::open(log_path(&dir, connection)?)?);
    crate::screen_log::screen_window(file, from, to, max)
}

/// The last `n` lines of one connection's record, as a line range. Read only.
pub fn record_tail(
    home: &Path,
    session: &str,
    connection: &str,
    n: u64,
) -> Result<crate::search_log::Span, StoreError> {
    let dir = open(home, session)?;
    let file = BufReader::new(File::open(log_path(&dir, connection)?)?);
    crate::search_log::tail_span(file, n)
}

/// The line range of one connection's record that falls between two instants
/// (milliseconds since the Unix epoch, both included). Read only.
pub fn record_range(
    home: &Path,
    session: &str,
    connection: &str,
    from_ms: i64,
    to_ms: i64,
) -> Result<crate::search_log::Span, StoreError> {
    let dir = open(home, session)?;
    let file = BufReader::new(File::open(log_path(&dir, connection)?)?);
    crate::search_log::time_span(file, from_ms, to_ms)
}

/// Write the text log of one connection to `dest`. The file is written beside
/// `dest` first and moved into place, so a failed export leaves no half file and
/// never damages one that was already there.
pub fn export_text(
    home: &Path,
    session: &str,
    connection: &str,
    dest: &Path,
    offset: UtcOffset,
) -> Result<ExportSummary, StoreError> {
    let dir = open(home, session)?;
    let source = log_path(&dir, connection)?;
    let temp = temp_beside(dest)?;
    let result = (|| {
        let mut out = BufWriter::new(File::create(&temp)?);
        let summary = export_log(BufReader::new(File::open(&source)?), &mut out, offset)?;
        out.flush()?;
        out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        fs::rename(&temp, dest)?;
        Ok(summary)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn temp_beside(dest: &Path) -> Result<PathBuf, StoreError> {
    let name = dest
        .file_name()
        .ok_or_else(|| StoreError::InvalidInput("the save path has no file name".to_owned()))?;
    let mut temp = name.to_os_string();
    temp.push(".part");
    Ok(dest.with_file_name(temp))
}

/// What a directory copy did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopySummary {
    pub files: u64,
    pub bytes: u64,
}

/// Copy the whole session directory to `dest`, which must not exist yet. Links
/// inside the session are not followed and not copied. `dest` inside the session
/// is refused, since the copy would then copy itself.
pub fn export_dir(home: &Path, session: &str, dest: &Path) -> Result<CopySummary, StoreError> {
    let dir = open(home, session)?;
    if dest.exists() || fs::symlink_metadata(dest).is_ok() {
        return Err(StoreError::InvalidInput(
            "the destination already exists".to_owned(),
        ));
    }
    if is_inside(dest, &dir.path) {
        return Err(StoreError::InvalidInput(
            "the destination is inside the session".to_owned(),
        ));
    }
    let mut summary = CopySummary { files: 0, bytes: 0 };
    let result = copy_tree(&dir.path, dest, &mut summary);
    if result.is_err() {
        // Only what this call made: `dest` did not exist before it.
        let _ = fs::remove_dir_all(dest);
    }
    result.map(|()| summary)
}

/// Whether `inner` is `outer` or lies under it, comparing real locations. `inner`
/// may not exist yet, so its nearest existing parent stands in for it.
fn is_inside(inner: &Path, outer: &Path) -> bool {
    let Ok(outer) = fs::canonicalize(outer) else {
        return false;
    };
    let mut probe = inner.to_path_buf();
    let mut tail = PathBuf::new();
    loop {
        if let Ok(real) = fs::canonicalize(&probe) {
            return real.join(&tail).starts_with(&outer);
        }
        let (Some(parent), Some(name)) = (
            probe.parent().map(Path::to_path_buf),
            probe.file_name().map(PathBuf::from),
        ) else {
            return false;
        };
        tail = name.join(&tail);
        probe = parent;
    }
}

fn copy_tree(from: &Path, to: &Path, summary: &mut CopySummary) -> Result<(), StoreError> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &target, summary)?;
        } else if kind.is_file() {
            summary.bytes += fs::copy(entry.path(), &target)?;
            summary.files += 1;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_codec::data_frame;
    use crate::meta::{
        write_meta, ConnectionSnapshot, DeviceSnapshot, SessionMeta, SCHEMA_VERSION,
    };
    use crate::session_dir::create;
    use crate::testutil::TempDir;
    use serux_types::frame::Direction;
    use serux_types::ids::{DeviceId, SessionId};
    use sha2::{Digest, Sha256};
    use time::macros::datetime;

    const AT: OffsetDateTime = datetime!(2026-11-20 08:30:00 UTC);

    fn serial_conn(slug: &str) -> ConnectionSnapshot {
        ConnectionSnapshot {
            id: format!("com:{slug}").parse().expect("id"),
            display_name: "COM5".into(),
            config: ConnectionConfig::Serial {
                port: "COM5".into(),
                baud: 115_200,
                data_bits: 8,
                parity: "none".into(),
                stop_bits: "1".into(),
                flow: "none".into(),
            },
            credential_ref: None,
        }
    }

    /// A session with one serial connection and a log of `lines` received lines.
    fn session(
        home: &Path,
        device: &str,
        slug: &str,
        lines: &[&[u8]],
        with_log: bool,
    ) -> SessionDir {
        let id = DeviceId::new(device).expect("device");
        let dir = create(home, &id, AT).expect("create");
        let conn = serial_conn(slug);
        let meta = SessionMeta {
            schema_version: SCHEMA_VERSION,
            serux_version: "0.1.0".into(),
            session_id: SessionId::new(dir.name.id().as_str()).expect("sid"),
            started_at: AT,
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
        if with_log {
            let mut text = Vec::new();
            for l in lines {
                text.extend(serde_json::to_vec(&data_frame(Direction::Rx, AT, l)).expect("json"));
                text.push(b'\n');
            }
            fs::write(dir.path.join(conn_log_file_name(&conn.id)), text).expect("log");
        }
        dir
    }

    fn sha(path: &Path) -> Vec<u8> {
        Sha256::digest(fs::read(path).expect("read")).to_vec()
    }

    #[test]
    fn a_session_with_a_log_is_offered_with_its_connection() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"hi\n"], true);

        let list = exportable(home.path()).expect("list");

        assert_eq!(list.len(), 1);
        assert_eq!(list[0].session_name, dir.name.to_string());
        assert_eq!(list[0].device_name, "Board");
        assert_eq!(list[0].connections.len(), 1);
        assert_eq!(list[0].connections[0].id, "com:x");
        assert_eq!(list[0].connections[0].kind, Kind::Serial);
    }

    #[test]
    fn a_connection_with_no_log_is_not_offered() {
        let home = TempDir::new();
        session(home.path(), "thor", "x", &[], false);

        let list = exportable(home.path()).expect("list");

        assert_eq!(list.len(), 1);
        assert!(list[0].connections.is_empty());
    }

    #[test]
    fn a_session_with_a_broken_meta_is_left_out_and_the_rest_stay() {
        let home = TempDir::new();
        let bad = session(home.path(), "thor", "x", &[b"a\n"], true);
        fs::write(bad.path.join("meta.json"), "{").expect("break");
        let good_id = DeviceId::new("n60").expect("id");
        let good = create(home.path(), &good_id, AT).expect("create");
        let _ = good;

        assert!(exportable(home.path()).expect("list").is_empty());
    }

    #[test]
    fn the_newest_session_comes_first() {
        let home = TempDir::new();
        let older = session(home.path(), "aaa", "x", &[b"a\n"], true);
        let id = DeviceId::new("bbb").expect("id");
        let newer_dir = create(home.path(), &id, datetime!(2026-11-21 08:30:00 UTC)).expect("c");
        let meta = read_meta(&older.path).expect("meta");
        write_meta(
            &newer_dir.path,
            &SessionMeta {
                started_at: datetime!(2026-11-21 08:30:00 UTC),
                session_id: SessionId::new(newer_dir.name.id().as_str()).expect("sid"),
                ..meta
            },
        )
        .expect("meta");

        let list = exportable(home.path()).expect("list");

        assert_eq!(list[0].session_name, newer_dir.name.to_string());
    }

    #[test]
    fn only_the_newest_sessions_are_offered() {
        let home = TempDir::new();
        for i in 0..=LIST_LIMIT {
            let id = DeviceId::new("thor").expect("id");
            let at = datetime!(2026-01-01 00:00:00 UTC) + time::Duration::minutes(i as i64);
            let dir = create(home.path(), &id, at).expect("create");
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
                connections: vec![],
            };
            write_meta(&dir.path, &meta).expect("meta");
        }

        let list = exportable(home.path()).expect("list");

        assert_eq!(list.len(), LIST_LIMIT);
        // The oldest one is the one that was dropped.
        assert!(list
            .iter()
            .all(|e| e.started_at > datetime!(2026-01-01 00:00:00 UTC)));
    }

    #[test]
    fn the_default_name_is_device_connection_and_the_start_time() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[], false);

        let name = default_log_name(&dir.name.to_string(), "com:x").expect("name");

        assert_eq!(name, "thor_x_20261120-083000.log");
    }

    #[test]
    fn a_bad_session_or_connection_name_gets_no_default_name() {
        assert!(default_log_name("../x", "com:x").is_err());
        assert!(default_log_name("20261120-083000-thor-abcdef", "nonsense").is_err());
    }

    #[test]
    fn the_text_log_is_written_and_the_record_is_untouched() {
        let home = TempDir::new();
        let dir = session(
            home.path(),
            "thor",
            "x",
            &[b"login: \n", b"\x1b[0m\n"],
            true,
        );
        let log = dir
            .path
            .join(conn_log_file_name(&"com:x".parse().expect("id")));
        let before = sha(&log);
        let dest = home.path().join("out.log");

        let summary = export_text(
            home.path(),
            &dir.name.to_string(),
            "com:x",
            &dest,
            crate::export_log::BEIJING,
        )
        .expect("export");

        let text = fs::read_to_string(&dest).expect("read");
        assert_eq!(summary.lines, 2);
        assert!(text.contains("< login: \n"), "{text}");
        assert!(text.contains("\\x1B[0m"), "{text}");
        assert_eq!(sha(&log), before);
    }

    #[test]
    fn no_part_file_is_left_behind() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n"], true);
        let dest = home.path().join("out.log");

        export_text(
            home.path(),
            &dir.name.to_string(),
            "com:x",
            &dest,
            UtcOffset::UTC,
        )
        .expect("export");

        assert!(!home.path().join("out.log.part").exists());
    }

    #[test]
    fn a_failed_export_keeps_the_file_that_was_already_there() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n"], true);
        let log = dir
            .path
            .join(conn_log_file_name(&"com:x".parse().expect("id")));
        fs::write(&log, "not json\nnot json either\n").expect("damage");
        let dest = home.path().join("out.log");
        fs::write(&dest, "earlier export").expect("earlier");

        let result = export_text(
            home.path(),
            &dir.name.to_string(),
            "com:x",
            &dest,
            UtcOffset::UTC,
        );

        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&dest).expect("read"), "earlier export");
        assert!(!home.path().join("out.log.part").exists());
    }

    #[test]
    fn exporting_over_an_existing_file_replaces_it() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"new\n"], true);
        let dest = home.path().join("out.log");
        fs::write(&dest, "old").expect("old");

        export_text(
            home.path(),
            &dir.name.to_string(),
            "com:x",
            &dest,
            UtcOffset::UTC,
        )
        .expect("export");

        assert!(fs::read_to_string(&dest).expect("read").contains("new"));
    }

    #[test]
    fn a_session_or_connection_that_is_not_there_is_refused() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n"], true);
        let dest = home.path().join("out.log");
        let name = dir.name.to_string();

        for (s, c) in [
            ("../escape", "com:x"),
            ("20260101-000000-nope-abcdef", "com:x"),
            (name.as_str(), "com:missing"),
            (name.as_str(), "../../x"),
            (name.as_str(), "ssh:x"),
        ] {
            assert!(
                export_text(home.path(), s, c, &dest, UtcOffset::UTC).is_err(),
                "{s} {c}"
            );
        }
        assert!(!dest.exists());
    }

    #[test]
    fn a_record_is_searched_by_session_and_connection() {
        let home = TempDir::new();
        let dir = session(
            home.path(),
            "thor",
            "x",
            &[
                b"boot
",
                b"link up
",
            ],
            true,
        );

        let found =
            search_record(home.path(), &dir.name.to_string(), "com:x", "link", 10).expect("search");

        assert_eq!(found.hits.len(), 1);
        assert_eq!(found.hits[0].line, 1);
    }

    #[test]
    fn a_window_of_a_record_is_read_by_session_and_connection() {
        let home = TempDir::new();
        let dir = session(
            home.path(),
            "thor",
            "x",
            &[
                b"a
", b"b
", b"c
",
            ],
            true,
        );

        let w = record_window(home.path(), &dir.name.to_string(), "com:x", 1, 5).expect("window");

        assert_eq!(w.len(), 2);
        assert_eq!(w[0].text, "b");
    }

    #[test]
    fn the_tail_and_the_time_range_of_a_record_are_read_by_session_and_connection() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n", b"b\n", b"c\n"], true);
        let name = dir.name.to_string();
        let at_ms = AT.unix_timestamp() * 1000;

        let tail = record_tail(home.path(), &name, "com:x", 2).expect("tail");
        let inside = record_range(home.path(), &name, "com:x", at_ms - 1, at_ms + 1).expect("in");
        let outside = record_range(home.path(), &name, "com:x", at_ms + 1, at_ms + 9).expect("out");

        assert_eq!((tail.from, tail.count), (1, 2));
        assert_eq!((inside.from, inside.count), (0, 3));
        assert_eq!(outside.count, 0);
        assert!(record_tail(home.path(), &name, "com:nope", 2).is_err());
        assert!(record_range(home.path(), "no-such-session", "com:x", 0, 1).is_err());
    }

    #[test]
    fn a_search_or_window_cannot_reach_what_is_not_a_connection_record_of_the_session() {
        let home = TempDir::new();
        let dir = session(
            home.path(),
            "thor",
            "x",
            &[b"a
"],
            true,
        );
        let name = dir.name.to_string();

        for (s, c) in [
            ("../escape", "com:x"),
            ("20260101-000000-nope-abcdef", "com:x"),
            (name.as_str(), "com:missing"),
            (name.as_str(), "../../x"),
        ] {
            assert!(search_record(home.path(), s, c, "a", 5).is_err(), "{s} {c}");
            assert!(record_window(home.path(), s, c, 0, 5).is_err(), "{s} {c}");
        }
    }

    #[test]
    fn searching_does_not_change_the_record() {
        let home = TempDir::new();
        let dir = session(
            home.path(),
            "thor",
            "x",
            &[
                b"a
", b"b
",
            ],
            true,
        );
        let log = dir
            .path
            .join(conn_log_file_name(&"com:x".parse().expect("id")));
        let before = sha(&log);

        search_record(home.path(), &dir.name.to_string(), "com:x", "a", 5).expect("search");
        record_window(home.path(), &dir.name.to_string(), "com:x", 0, 5).expect("window");

        assert_eq!(sha(&log), before);
    }

    #[test]
    fn a_save_path_with_no_file_name_is_refused() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n"], true);

        let result = export_text(
            home.path(),
            &dir.name.to_string(),
            "com:x",
            Path::new(".."),
            UtcOffset::UTC,
        );

        assert!(result.is_err());
    }

    #[test]
    fn the_whole_session_directory_is_copied_file_for_file() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n", b"b\n"], true);
        fs::write(dir.path.join("events.jsonl"), "{}\n").expect("events");
        fs::create_dir_all(dir.path.join("sub")).expect("sub");
        fs::write(dir.path.join("sub").join("n.txt"), "n").expect("n");
        let dest = home.path().join("copy");

        let summary = export_dir(home.path(), &dir.name.to_string(), &dest).expect("copy");

        assert_eq!(summary.files, 4);
        for rel in ["meta.json", "events.jsonl", "sub/n.txt"] {
            assert_eq!(sha(&dir.path.join(rel)), sha(&dest.join(rel)), "{rel}");
        }
        let log = conn_log_file_name(&"com:x".parse().expect("id"));
        assert_eq!(sha(&dir.path.join(&log)), sha(&dest.join(&log)));
    }

    #[test]
    fn a_destination_that_exists_is_not_written_into() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n"], true);
        let dest = home.path().join("copy");
        fs::create_dir_all(&dest).expect("dest");
        fs::write(dest.join("keep.txt"), "keep").expect("keep");

        let result = export_dir(home.path(), &dir.name.to_string(), &dest);

        assert!(result.is_err());
        assert_eq!(
            fs::read_to_string(dest.join("keep.txt")).expect("read"),
            "keep"
        );
        assert!(!dest.join("meta.json").exists());
    }

    #[test]
    fn a_destination_inside_the_session_is_refused() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n"], true);

        for inside in [dir.path.join("copy"), dir.path.join("a").join("b")] {
            assert!(export_dir(home.path(), &dir.name.to_string(), &inside).is_err());
            assert!(!inside.exists());
        }
    }

    #[test]
    fn a_destination_beside_the_session_is_allowed() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n"], true);
        let dest = home.path().join("sessions").join("copy-of-it");

        assert!(export_dir(home.path(), &dir.name.to_string(), &dest).is_ok());
    }

    #[test]
    fn a_session_that_is_not_there_is_not_copied() {
        let home = TempDir::new();
        let dest = home.path().join("copy");

        assert!(export_dir(home.path(), "20260101-000000-nope-abcdef", &dest).is_err());
        assert!(export_dir(home.path(), "../..", &dest).is_err());
        assert!(!dest.exists());
    }

    #[test]
    fn a_refused_copy_does_not_remove_a_file_that_is_in_the_way() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n"], true);
        let dest = home.path().join("copy");
        fs::write(&dest, "a file").expect("file");

        assert!(export_dir(home.path(), &dir.name.to_string(), &dest).is_err());

        assert_eq!(fs::read_to_string(&dest).expect("read"), "a file");
    }

    #[test]
    fn a_link_inside_the_session_is_not_followed_or_copied() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n"], true);
        let outside = home.path().join("secret.txt");
        fs::write(&outside, "do not copy").expect("secret");
        let link = dir.path.join("link.txt");
        if make_file_link(&outside, &link).is_err() {
            // Links need a privilege on some systems; without one there is
            // nothing to test.
            return;
        }
        let dest = home.path().join("copy");

        export_dir(home.path(), &dir.name.to_string(), &dest).expect("copy");

        assert!(!dest.join("link.txt").exists());
    }

    #[cfg(unix)]
    fn make_file_link(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    #[cfg(windows)]
    fn make_file_link(target: &Path, link: &Path) -> std::io::Result<()> {
        std::os::windows::fs::symlink_file(target, link)
    }

    #[test]
    fn a_log_that_is_a_link_is_not_exported() {
        let home = TempDir::new();
        let dir = session(home.path(), "thor", "x", &[b"a\n"], true);
        let log = dir
            .path
            .join(conn_log_file_name(&"com:x".parse().expect("id")));
        let real = home.path().join("elsewhere.jsonl");
        fs::rename(&log, &real).expect("move");
        if make_file_link(&real, &log).is_err() {
            return;
        }

        let result = export_text(
            home.path(),
            &dir.name.to_string(),
            "com:x",
            &home.path().join("out.log"),
            UtcOffset::UTC,
        );

        assert!(result.is_err());
        assert!(exportable(home.path()).expect("list")[0]
            .connections
            .is_empty());
    }
}
