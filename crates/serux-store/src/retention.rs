//! Keeping and cleaning session records (DESIGN.md 4.13.2, F-AUD-04, T42).
//!
//! A session is old when the time in its folder name is before now minus the
//! retention. Nothing inside a folder is read to decide that: not the files, not
//! their dates. Folders whose names are not session names are not sessions and
//! are never touched. Deleting is per folder and one that cannot be deleted does
//! not stop the rest.

use std::path::{Path, PathBuf};

use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time};

use crate::session_dir::{list, SessionDir};
use crate::StoreError;

/// What the sessions folder holds now, and what the retention would remove.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    pub sessions: usize,
    pub bytes: u64,
    pub expired_sessions: usize,
    pub expired_bytes: u64,
}

/// What a clean-up did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cleaned {
    pub removed: usize,
    pub freed_bytes: u64,
    /// Folder names that could not be removed. Names only, never paths.
    pub failed: Vec<String>,
}

/// The moment a session folder name says the session began, in UTC.
pub fn started_at(dir: &SessionDir) -> Option<OffsetDateTime> {
    let (year, month, day, hour, minute, second) = dir.name.parts();
    let date = Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()?;
    let time = Time::from_hms(hour, minute, second).ok()?;
    Some(PrimitiveDateTime::new(date, time).assume_utc())
}

/// Whether a session that began at `started` is past `days` at `now`.
fn is_expired(started: OffsetDateTime, now: OffsetDateTime, days: i64) -> bool {
    started < now - time::Duration::days(days)
}

/// The sum of the file sizes under `path`. Only lengths are read, never content,
/// and symbolic links are not followed.
pub fn size_of(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries.flatten().map(|e| size_of(&e.path())).sum()
}

/// How much is stored, and how much of it is past `days` (`None` keeps everything).
pub fn usage(home: &Path, days: Option<i64>, now: OffsetDateTime) -> Result<Usage, StoreError> {
    let mut out = Usage::default();
    for dir in list(home)? {
        let bytes = size_of(&dir.path);
        out.sessions += 1;
        out.bytes += bytes;
        let expired = match (days, started_at(&dir)) {
            (Some(d), Some(at)) => is_expired(at, now, d),
            _ => false,
        };
        if expired {
            out.expired_sessions += 1;
            out.expired_bytes += bytes;
        }
    }
    Ok(out)
}

/// Remove every session past `days` at `now`, except the folders in `keep` (the
/// ones in use). `days` of `None` removes nothing. A folder that cannot be removed
/// is listed in the result and the rest carry on.
pub fn clean(
    home: &Path,
    days: Option<i64>,
    now: OffsetDateTime,
    keep: &[PathBuf],
) -> Result<Cleaned, StoreError> {
    let mut out = Cleaned::default();
    let Some(days) = days else {
        return Ok(out);
    };
    for dir in list(home)? {
        let Some(at) = started_at(&dir) else {
            continue;
        };
        if !is_expired(at, now, days) || keep.iter().any(|k| same_folder(k, &dir.path)) {
            continue;
        }
        let bytes = size_of(&dir.path);
        // `list` only returns real folders: a link, even with a session name, is
        // skipped there, so nothing here follows one out of the sessions folder.
        match std::fs::remove_dir_all(&dir.path) {
            Ok(()) => {
                out.removed += 1;
                out.freed_bytes += bytes;
            }
            Err(_) => out.failed.push(dir.name.to_string()),
        }
    }
    Ok(out)
}

fn same_folder(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// The folder `clean` and `usage` work in, for callers that need to name it.
pub fn sessions_folder(home: &Path) -> PathBuf {
    crate::session_dir::sessions_root(home)
}

// ---- conversation history (T77, DESIGN.md 4.9.13) -------------------------

/// What `conversations/` holds now, and what the conversation retention would remove.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConversationUsage {
    pub conversations: usize,
    pub bytes: u64,
    pub expired_conversations: usize,
    pub expired_bytes: u64,
}

/// Deletes one conversation directory through `remove`, unless the conversation
/// is the open one: then it does not call `remove` and gives `None`. The app
/// holds its files lock around `remove`, so a resume cannot open the directory
/// while it goes.
pub type ConversationGuard<'a> =
    &'a dyn Fn(&str, &mut dyn FnMut() -> std::io::Result<()>) -> Option<std::io::Result<()>>;

/// When a conversation was last used: `updated_at` of its `meta.json`, or the
/// time in its name when that file cannot be read. `None` when neither says.
fn last_used(home: &Path, id: &str) -> Option<OffsetDateTime> {
    let dir = crate::conversation::conversations_root(home).join(id);
    let small = std::fs::metadata(dir.join(crate::conversation::META_FILE))
        .is_ok_and(|m| m.len() <= crate::conversation_list::MAX_META_BYTES);
    let meta = small
        .then(|| crate::conversation::read_meta(&dir).ok())
        .flatten();
    meta.map(|m| m.updated_at)
        .or_else(|| crate::conversation::id_time(id))
}

fn conversation_expired(home: &Path, id: &str, days: Option<i64>, now: OffsetDateTime) -> bool {
    match (days, last_used(home, id)) {
        (Some(d), Some(at)) => is_expired(at, now, d),
        _ => false,
    }
}

/// How much conversation history is stored, and how much of it is past `days`
/// (`None` keeps everything). Only lengths are read, except `meta.json`.
pub fn conversation_usage(
    home: &Path,
    days: Option<i64>,
    now: OffsetDateTime,
) -> Result<ConversationUsage, StoreError> {
    let mut out = ConversationUsage::default();
    for id in crate::conversation::all_ids(home)? {
        let bytes = size_of(&crate::conversation::conversations_root(home).join(&id));
        out.conversations += 1;
        out.bytes += bytes;
        if conversation_expired(home, &id, days, now) {
            out.expired_conversations += 1;
            out.expired_bytes += bytes;
        }
    }
    Ok(out)
}

/// Remove every conversation past `days` at `now` that `guard` lets go. A
/// directory that cannot be removed is named in the result and the rest carry
/// on. `days` of `None` removes nothing.
pub fn clean_conversations(
    home: &Path,
    days: Option<i64>,
    now: OffsetDateTime,
    guard: ConversationGuard<'_>,
) -> Result<Cleaned, StoreError> {
    let mut out = Cleaned::default();
    if days.is_none() {
        return Ok(out);
    }
    for id in crate::conversation::all_ids(home)? {
        if !conversation_expired(home, &id, days, now) {
            continue;
        }
        let path = crate::conversation::conversations_root(home).join(&id);
        let bytes = size_of(&path);
        // `all_ids` only returns real directories, and `remove_dir_all` does not
        // follow links inside them.
        match guard(&id, &mut || std::fs::remove_dir_all(&path)) {
            None => {}
            Some(Ok(())) => {
                out.removed += 1;
                out.freed_bytes += bytes;
            }
            Some(Err(_)) => out.failed.push(id),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_dir::create;
    use crate::testutil::TempDir;
    use serux_types::ids::DeviceId;
    use time::macros::datetime;

    const NOW: OffsetDateTime = datetime!(2026-11-20 12:00:00 UTC);

    fn make(home: &Path, device: &str, at: OffsetDateTime, content: &[u8]) -> PathBuf {
        let dir = create(home, &DeviceId::new(device).expect("id"), at).expect("create");
        std::fs::write(dir.path.join("conn-x.jsonl"), content).expect("write");
        dir.path
    }

    fn names(home: &Path) -> Vec<String> {
        list(home)
            .expect("list")
            .iter()
            .map(|d| d.name.to_string())
            .collect()
    }

    #[test]
    fn a_session_name_says_when_it_began_in_utc() {
        let home = TempDir::new();
        make(home.path(), "n60", datetime!(2026-11-03 04:05:06 UTC), b"");

        let dir = &list(home.path()).expect("list")[0];

        assert_eq!(started_at(dir), Some(datetime!(2026-11-03 04:05:06 UTC)));
    }

    #[test]
    fn keeps_a_session_inside_the_retention_and_removes_one_outside_it() {
        let home = TempDir::new();
        make(
            home.path(),
            "old",
            datetime!(2026-09-01 08:00:00 UTC),
            b"old",
        );
        make(
            home.path(),
            "mid",
            datetime!(2026-10-25 08:00:00 UTC),
            b"mid",
        );
        make(
            home.path(),
            "new",
            datetime!(2026-11-19 08:00:00 UTC),
            b"new",
        );

        let out = clean(home.path(), Some(30), NOW, &[]).expect("clean");

        assert_eq!(out.removed, 1);
        assert_eq!(names(home.path()).len(), 2);
        assert!(names(home.path()).iter().all(|n| !n.contains("-old-")));
    }

    #[test]
    fn three_sessions_on_three_dates_with_thirty_days_removes_only_the_oldest() {
        let home = TempDir::new();
        make(home.path(), "a", datetime!(2026-08-01 08:00:00 UTC), b"1");
        make(home.path(), "b", datetime!(2026-10-30 08:00:00 UTC), b"2");
        make(home.path(), "c", datetime!(2026-11-20 08:00:00 UTC), b"3");

        clean(home.path(), Some(30), NOW, &[]).expect("clean");

        let left = names(home.path());
        assert_eq!(left.len(), 2);
        assert!(left.iter().any(|n| n.contains("-b-")) && left.iter().any(|n| n.contains("-c-")));
    }

    #[test]
    fn the_edge_of_the_retention_is_exact() {
        let home = TempDir::new();
        // Exactly thirty days before NOW: not past it. One second earlier: past it.
        make(home.path(), "edge", datetime!(2026-10-21 12:00:00 UTC), b"");
        make(home.path(), "past", datetime!(2026-10-21 11:59:59 UTC), b"");

        clean(home.path(), Some(30), NOW, &[]).expect("clean");

        let left = names(home.path());
        assert_eq!(left.len(), 1);
        assert!(left[0].contains("-edge-"));
    }

    #[test]
    fn each_retention_in_days_keeps_what_is_inside_it() {
        for (days, kept) in [(7, 1usize), (30, 2), (90, 3)] {
            let home = TempDir::new();
            make(home.path(), "d3", datetime!(2026-11-17 12:00:00 UTC), b"");
            make(home.path(), "d20", datetime!(2026-10-31 12:00:00 UTC), b"");
            make(home.path(), "d60", datetime!(2026-09-21 12:00:00 UTC), b"");

            clean(home.path(), Some(days), NOW, &[]).expect("clean");

            assert_eq!(names(home.path()).len(), kept, "{days} days");
        }
    }

    #[test]
    fn keeping_for_good_removes_nothing() {
        let home = TempDir::new();
        make(
            home.path(),
            "ancient",
            datetime!(2020-01-01 08:00:00 UTC),
            b"x",
        );

        let out = clean(home.path(), None, NOW, &[]).expect("clean");

        assert_eq!(out, Cleaned::default());
        assert_eq!(names(home.path()).len(), 1);
    }

    #[test]
    fn never_removes_a_session_that_is_in_use_however_old() {
        let home = TempDir::new();
        let in_use = make(
            home.path(),
            "busy",
            datetime!(2026-01-01 08:00:00 UTC),
            b"live",
        );
        make(
            home.path(),
            "idle",
            datetime!(2026-01-02 08:00:00 UTC),
            b"old",
        );

        let out = clean(home.path(), Some(30), NOW, std::slice::from_ref(&in_use)).expect("clean");

        assert_eq!(out.removed, 1);
        assert!(in_use.exists());
        assert!(names(home.path()).iter().all(|n| !n.contains("-idle-")));
    }

    #[test]
    fn a_folder_in_use_is_recognised_by_where_it_is_not_how_it_is_spelled() {
        let home = TempDir::new();
        let in_use = make(
            home.path(),
            "busy",
            datetime!(2026-01-01 08:00:00 UTC),
            b"live",
        );
        let roundabout = in_use.join("..").join(in_use.file_name().expect("name"));

        clean(home.path(), Some(30), NOW, &[roundabout]).expect("clean");

        assert!(in_use.exists());
    }

    #[test]
    fn does_not_touch_a_folder_that_is_not_a_session() {
        let home = TempDir::new();
        let sessions = home.path().join("sessions");
        std::fs::create_dir_all(sessions.join("my-notes")).expect("dir");
        std::fs::write(sessions.join("my-notes").join("a.txt"), "keep me").expect("write");
        std::fs::write(sessions.join("stray-file"), "keep me too").expect("write");
        make(home.path(), "old", datetime!(2026-01-01 08:00:00 UTC), b"");

        clean(home.path(), Some(30), NOW, &[]).expect("clean");

        assert!(sessions.join("my-notes").join("a.txt").exists());
        assert!(sessions.join("stray-file").exists());
    }

    #[test]
    fn decides_by_the_name_not_by_what_is_inside_or_when_files_were_changed() {
        let home = TempDir::new();
        let old = make(
            home.path(),
            "old",
            datetime!(2026-01-01 08:00:00 UTC),
            b"fresh content",
        );
        // The file was written just now, but the session began long ago.
        assert!(old.join("conn-x.jsonl").exists());
        // A folder with no files at all, named for last week.
        let dir = create(
            home.path(),
            &DeviceId::new("empty").expect("id"),
            datetime!(2026-11-15 08:00:00 UTC),
        )
        .expect("dir");

        clean(home.path(), Some(30), NOW, &[]).expect("clean");

        assert!(!old.exists());
        assert!(dir.path.exists());
    }

    #[test]
    fn with_no_sessions_folder_there_is_nothing_to_do() {
        let home = TempDir::new();

        assert_eq!(
            clean(home.path(), Some(30), NOW, &[]).expect("clean"),
            Cleaned::default()
        );
        assert_eq!(
            usage(home.path(), Some(30), NOW).expect("usage"),
            Usage::default()
        );
    }

    #[test]
    fn reports_how_many_and_how_much_were_removed() {
        let home = TempDir::new();
        make(
            home.path(),
            "a",
            datetime!(2026-01-01 08:00:00 UTC),
            &[0u8; 100],
        );
        make(
            home.path(),
            "b",
            datetime!(2026-01-02 08:00:00 UTC),
            &[0u8; 250],
        );
        make(
            home.path(),
            "c",
            datetime!(2026-11-19 08:00:00 UTC),
            &[0u8; 999],
        );

        let out = clean(home.path(), Some(30), NOW, &[]).expect("clean");

        assert_eq!(out.removed, 2);
        assert_eq!(out.freed_bytes, 350);
        assert!(out.failed.is_empty());
    }

    #[test]
    fn removes_everything_inside_a_session_including_nested_folders() {
        let home = TempDir::new();
        let old = make(home.path(), "old", datetime!(2026-01-01 08:00:00 UTC), b"x");
        std::fs::create_dir_all(old.join("nested").join("deeper")).expect("dir");
        std::fs::write(old.join("nested").join("deeper").join("f"), "y").expect("write");

        clean(home.path(), Some(30), NOW, &[]).expect("clean");

        assert!(!old.exists());
    }

    #[test]
    fn usage_counts_every_session_and_the_part_that_is_past_the_retention() {
        let home = TempDir::new();
        make(
            home.path(),
            "a",
            datetime!(2026-01-01 08:00:00 UTC),
            &[0u8; 100],
        );
        make(
            home.path(),
            "b",
            datetime!(2026-11-19 08:00:00 UTC),
            &[0u8; 40],
        );

        let u = usage(home.path(), Some(30), NOW).expect("usage");

        assert_eq!(
            u,
            Usage {
                sessions: 2,
                bytes: 140,
                expired_sessions: 1,
                expired_bytes: 100
            }
        );
    }

    #[test]
    fn usage_with_keeping_for_good_says_nothing_is_past_it() {
        let home = TempDir::new();
        make(
            home.path(),
            "a",
            datetime!(2020-01-01 08:00:00 UTC),
            &[0u8; 100],
        );

        let u = usage(home.path(), None, NOW).expect("usage");

        assert_eq!(u.sessions, 1);
        assert_eq!(u.expired_sessions, 0);
        assert_eq!(u.expired_bytes, 0);
    }

    #[test]
    fn usage_counts_the_size_of_nested_files() {
        let home = TempDir::new();
        let a = make(
            home.path(),
            "a",
            datetime!(2026-11-19 08:00:00 UTC),
            &[0u8; 10],
        );
        std::fs::create_dir_all(a.join("sub")).expect("dir");
        std::fs::write(a.join("sub").join("f"), [0u8; 5]).expect("write");

        assert_eq!(usage(home.path(), Some(30), NOW).expect("usage").bytes, 15);
    }

    #[test]
    fn usage_never_reads_file_content() {
        let home = TempDir::new();
        let a = make(home.path(), "a", datetime!(2026-11-19 08:00:00 UTC), b"");
        // A file that cannot be opened for reading still has a length.
        std::fs::write(a.join("events.jsonl"), [0u8; 7]).expect("write");
        let mut perms = std::fs::metadata(a.join("events.jsonl"))
            .expect("meta")
            .permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(a.join("events.jsonl"), perms).expect("perm");

        assert_eq!(usage(home.path(), Some(30), NOW).expect("usage").bytes, 7);
    }

    /// A file held open with no sharing blocks removing its folder on Windows,
    /// which is what a program reading a log looks like. Other systems let a
    /// held file go, so there this has nothing to test.
    #[cfg(windows)]
    #[test]
    fn a_folder_that_cannot_be_removed_is_listed_by_name_and_the_others_still_go() {
        use std::os::windows::fs::OpenOptionsExt;
        let home = TempDir::new();
        let before = make(
            home.path(),
            "before",
            datetime!(2026-01-01 08:00:00 UTC),
            b"x",
        );
        let blocked = make(
            home.path(),
            "blocked",
            datetime!(2026-01-02 08:00:00 UTC),
            b"x",
        );
        let after = make(
            home.path(),
            "after",
            datetime!(2026-01-03 08:00:00 UTC),
            b"x",
        );
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(blocked.join("conn-x.jsonl"))
            .expect("hold");

        let out = clean(home.path(), Some(30), NOW, &[]).expect("clean");
        drop(held);

        assert!(!before.exists());
        assert!(!after.exists());
        assert!(blocked.exists());
        assert_eq!(out.removed, 2);
        assert_eq!(out.failed.len(), 1);
        assert!(out.failed[0].contains("-blocked-"), "{:?}", out.failed);
        assert!(
            !out.failed[0].contains(std::path::MAIN_SEPARATOR),
            "{:?}",
            out.failed
        );
        // What could not be removed is not counted as freed.
        assert_eq!(out.freed_bytes, 2);
    }

    #[test]
    fn a_folder_with_a_session_shaped_name_but_an_impossible_date_is_not_a_session() {
        let home = TempDir::new();
        let sessions = home.path().join("sessions");
        std::fs::create_dir_all(&sessions).expect("dir");
        // Month 13 does not parse as a session name, so it is not listed at all.
        let odd = sessions.join("20261301-080000-thor-abcdef");
        std::fs::create_dir_all(&odd).expect("dir");
        std::fs::write(odd.join("f"), "keep").expect("write");

        let out = clean(home.path(), Some(1), NOW, &[]).expect("clean");

        assert_eq!(out, Cleaned::default());
        assert!(odd.join("f").exists());
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_a_link_out_of_the_sessions_folder_when_sizing_or_cleaning() {
        let home = TempDir::new();
        let outside = TempDir::new();
        std::fs::write(outside.path().join("precious"), [0u8; 500]).expect("write");
        let old = make(home.path(), "old", datetime!(2026-01-01 08:00:00 UTC), b"x");
        std::os::unix::fs::symlink(outside.path(), old.join("link")).expect("link");

        let u = usage(home.path(), Some(30), NOW).expect("usage");
        clean(home.path(), Some(30), NOW, &[]).expect("clean");

        assert_eq!(u.bytes, 1);
        assert!(outside.path().join("precious").exists());
    }

    #[cfg(windows)]
    #[test]
    fn a_session_named_junction_is_not_a_session_so_it_and_its_target_are_left_alone() {
        let home = TempDir::new();
        let outside = TempDir::new();
        std::fs::write(outside.path().join("precious"), [0u8; 500]).expect("write");
        // The session folder is a junction to a folder elsewhere. A link is not a
        // folder of this store, so it is not listed and cleaning does not reach
        // through it, whatever its name.
        let sessions = home.path().join("sessions");
        std::fs::create_dir_all(&sessions).expect("dir");
        let name = create(
            home.path(),
            &DeviceId::new("lnk").expect("id"),
            datetime!(2026-01-01 08:00:00 UTC),
        )
        .expect("dir");
        std::fs::remove_dir_all(&name.path).expect("clear");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&name.path)
            .arg(outside.path())
            .output()
            .expect("run mklink");
        assert!(made.status.success(), "could not make a junction: {made:?}");

        let out = clean(home.path(), Some(30), NOW, &[]).expect("clean");

        assert_eq!(out, Cleaned::default());
        assert!(outside.path().join("precious").exists());
        assert!(name.path.exists(), "the link itself is left as it was");
    }

    #[cfg(windows)]
    #[test]
    fn does_not_follow_a_junction_out_of_the_sessions_folder_when_sizing_or_cleaning() {
        let home = TempDir::new();
        let outside = TempDir::new();
        std::fs::write(outside.path().join("precious"), [0u8; 500]).expect("write");
        let old = make(home.path(), "old", datetime!(2026-01-01 08:00:00 UTC), b"x");
        // A junction needs no privilege, unlike a directory symlink, so this runs
        // on an ordinary account. `mklink /J` is the system's own way to make one.
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(old.join("link"))
            .arg(outside.path())
            .output()
            .expect("run mklink");
        assert!(made.status.success(), "could not make a junction: {made:?}");

        let u = usage(home.path(), Some(30), NOW).expect("usage");
        clean(home.path(), Some(30), NOW, &[]).expect("clean");

        assert_eq!(u.bytes, 1);
        assert!(outside.path().join("precious").exists());
    }

    // ---- conversations (T77, DESIGN.md 4.9.13) -----------------------------

    use crate::conversation::{all_ids, conversations_root, create_with, read_meta, write_meta};

    const LONG_AGO: OffsetDateTime = datetime!(2026-01-01 08:00:00 UTC);

    /// A conversation created at `created`, last used at `used`, with `bytes` of chat.
    fn conversation(
        home: &Path,
        n: u16,
        created: OffsetDateTime,
        used: OffsetDateTime,
        bytes: usize,
    ) -> String {
        let dir = create_with(home, created, &mut || n).expect("create");
        let mut meta = read_meta(&dir.path).expect("meta");
        meta.updated_at = used;
        meta.turns = 1;
        write_meta(&dir.path, &meta).expect("write");
        std::fs::write(dir.path.join("chat.jsonl"), vec![b'x'; bytes]).expect("chat");
        dir.id
    }

    fn present(home: &Path) -> Vec<String> {
        let mut ids = all_ids(home).expect("ids");
        ids.sort();
        ids
    }

    fn path_of(home: &Path, id: &str) -> PathBuf {
        conversations_root(home).join(id)
    }

    fn anyone(
        _: &str,
        remove: &mut dyn FnMut() -> std::io::Result<()>,
    ) -> Option<std::io::Result<()>> {
        Some(remove())
    }

    #[test]
    fn retention_conversations_judge_by_the_last_use_not_by_creation() {
        let home = TempDir::new();
        let kept = conversation(
            home.path(),
            1,
            LONG_AGO,
            datetime!(2026-11-10 08:00:00 UTC),
            5,
        );
        let gone = conversation(
            home.path(),
            2,
            LONG_AGO,
            datetime!(2026-09-01 08:00:00 UTC),
            7,
        );
        let size = size_of(&path_of(home.path(), &gone));

        let out = clean_conversations(home.path(), Some(30), NOW, &anyone).expect("clean");

        assert_eq!((out.removed, out.freed_bytes), (1, size));
        assert!(size > 7, "the meta file counts too");
        assert_eq!(present(home.path()), vec![kept]);
    }

    #[test]
    fn retention_conversations_the_edge_is_exact() {
        let home = TempDir::new();
        let edge = conversation(
            home.path(),
            1,
            LONG_AGO,
            datetime!(2026-10-21 12:00:00 UTC),
            1,
        );
        conversation(
            home.path(),
            2,
            LONG_AGO,
            datetime!(2026-10-21 11:59:59 UTC),
            1,
        );

        clean_conversations(home.path(), Some(30), NOW, &anyone).expect("clean");

        assert_eq!(present(home.path()), vec![edge]);
    }

    #[test]
    fn retention_conversations_each_period_keeps_what_is_inside_it() {
        for (days, kept) in [(7, 1usize), (30, 2), (90, 3)] {
            let home = TempDir::new();
            conversation(
                home.path(),
                1,
                LONG_AGO,
                datetime!(2026-11-17 12:00:00 UTC),
                1,
            );
            conversation(
                home.path(),
                2,
                LONG_AGO,
                datetime!(2026-10-31 12:00:00 UTC),
                1,
            );
            conversation(
                home.path(),
                3,
                LONG_AGO,
                datetime!(2026-09-21 12:00:00 UTC),
                1,
            );

            clean_conversations(home.path(), Some(days), NOW, &anyone).expect("clean");

            assert_eq!(present(home.path()).len(), kept, "{days} days");
        }
    }

    #[test]
    fn retention_conversations_never_removes_nothing() {
        let home = TempDir::new();
        conversation(home.path(), 1, LONG_AGO, LONG_AGO, 1);

        let out = clean_conversations(home.path(), None, NOW, &anyone).expect("clean");

        assert_eq!(out, Cleaned::default());
        assert_eq!(present(home.path()).len(), 1);
    }

    #[test]
    fn retention_conversations_the_open_one_stays_however_old() {
        let home = TempDir::new();
        let open = conversation(home.path(), 1, LONG_AGO, LONG_AGO, 1);
        conversation(home.path(), 2, LONG_AGO, LONG_AGO, 1);
        let guard = |id: &str, remove: &mut dyn FnMut() -> std::io::Result<()>| {
            if id == open {
                None
            } else {
                Some(remove())
            }
        };

        let out = clean_conversations(home.path(), Some(7), NOW, &guard).expect("clean");

        assert_eq!(out.removed, 1);
        assert_eq!(present(home.path()), vec![open.clone()]);
    }
    #[test]
    fn retention_conversations_an_unreadable_meta_falls_back_to_the_time_in_the_name() {
        let home = TempDir::new();
        let old = conversation(home.path(), 1, datetime!(2026-08-01 08:00:00 UTC), NOW, 1);
        let recent = conversation(home.path(), 2, datetime!(2026-11-18 08:00:00 UTC), NOW, 1);
        for id in [&old, &recent] {
            std::fs::write(path_of(home.path(), id).join("meta.json"), "{ nope").expect("break");
        }

        clean_conversations(home.path(), Some(30), NOW, &anyone).expect("clean");

        assert_eq!(present(home.path()), vec![recent]);
    }

    /// Keeps `dir` from being deleted until the value is dropped.
    fn pin(dir: &Path) -> Box<dyn std::any::Any> {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Share mode 1 allows reading only: deleting the file is refused.
            let held = std::fs::OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .share_mode(1)
                .open(dir.join("pinned.bin"))
                .expect("pin");
            Box::new(held)
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(dir.join("pinned.bin"), "x").expect("pin");
            let before = std::fs::metadata(dir).expect("meta").permissions();
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555)).expect("lock");
            struct Restore(PathBuf, std::fs::Permissions);
            impl Drop for Restore {
                fn drop(&mut self) {
                    let _ = std::fs::set_permissions(&self.0, self.1.clone());
                }
            }
            Box::new(Restore(dir.to_path_buf(), before))
        }
    }

    #[test]
    fn retention_conversations_one_that_cannot_go_is_named_by_directory_and_the_rest_carry_on() {
        let home = TempDir::new();
        let stuck = conversation(home.path(), 1, LONG_AGO, LONG_AGO, 1);
        let fine = conversation(home.path(), 2, LONG_AGO, LONG_AGO, 1);
        let _held = pin(&path_of(home.path(), &stuck));

        let out = clean_conversations(home.path(), Some(30), NOW, &anyone).expect("clean");

        assert_eq!(out.failed, vec![stuck]);
        assert_eq!(out.removed, 1);
        assert!(!path_of(home.path(), &fine).exists());
    }

    #[test]
    fn retention_conversations_usage_counts_them_and_what_is_past_the_period() {
        let home = TempDir::new();
        let old = conversation(home.path(), 1, LONG_AGO, LONG_AGO, 100);
        let new = conversation(
            home.path(),
            2,
            LONG_AGO,
            datetime!(2026-11-19 08:00:00 UTC),
            50,
        );
        let (old_size, new_size) = (
            size_of(&path_of(home.path(), &old)),
            size_of(&path_of(home.path(), &new)),
        );

        let usage = conversation_usage(home.path(), Some(30), NOW).expect("usage");

        assert_eq!(
            usage,
            ConversationUsage {
                conversations: 2,
                bytes: old_size + new_size,
                expired_conversations: 1,
                expired_bytes: old_size,
            }
        );
        let kept = conversation_usage(home.path(), None, NOW).expect("usage");
        assert_eq!((kept.conversations, kept.expired_conversations), (2, 0));
    }

    #[test]
    fn retention_conversations_leave_alone_what_is_not_a_conversation() {
        let home = TempDir::new();
        conversation(home.path(), 1, LONG_AGO, LONG_AGO, 1);
        let root = conversations_root(home.path());
        std::fs::create_dir_all(root.join("my-notes")).expect("dir");
        std::fs::write(root.join("my-notes").join("a.txt"), "keep").expect("file");
        std::fs::write(root.join("20260101-080000-ffff"), "a file named like an id").expect("file");

        let out = clean_conversations(home.path(), Some(7), NOW, &anyone).expect("clean");

        assert_eq!(out.removed, 1);
        assert!(root.join("my-notes").join("a.txt").is_file());
        assert!(root.join("20260101-080000-ffff").is_file());
    }
}
