//! Storage commands (T42, DESIGN.md 4.13.2). Wiring only: what is old, and how it
//! is removed, lives in `serux_store::retention`.
//!
//! The clean-up works out for itself what to remove: it does not take a list from
//! the window, since the window's list may be out of date by the time it is used.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use serux_store::config;
use serux_store::retention::{self, Cleaned, Usage};
use time::OffsetDateTime;

use crate::device_session::DeviceSessions;

/// Error sent to the UI. Only a message: no paths, no internals.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct StorageError {
    pub message: String,
}

impl From<serux_store::StoreError> for StorageError {
    fn from(_: serux_store::StoreError) -> Self {
        // The text of an I/O error carries file paths, so none of it is sent.
        Self {
            message: "could not read or clean the stored sessions".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UsageView {
    pub sessions: usize,
    pub bytes: u64,
    pub expired_sessions: usize,
    pub expired_bytes: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CleanedView {
    pub removed: usize,
    pub freed_bytes: u64,
    /// Session folder names that could not be removed.
    pub failed: Vec<String>,
}

impl From<Usage> for UsageView {
    fn from(u: Usage) -> Self {
        Self {
            sessions: u.sessions,
            bytes: u.bytes,
            expired_sessions: u.expired_sessions,
            expired_bytes: u.expired_bytes,
        }
    }
}

impl From<Cleaned> for CleanedView {
    fn from(c: Cleaned) -> Self {
        Self {
            removed: c.removed,
            freed_bytes: c.freed_bytes,
            failed: c.failed,
        }
    }
}

/// The retention in force: the setting in the file, or the default when the file
/// cannot be used. A file that cannot be used never makes anything more eager.
fn days_in(home: &Path) -> Result<Option<i64>, StorageError> {
    Ok(config::load(home)?.config.storage.retention.days())
}

pub fn usage_in(home: &Path, now: OffsetDateTime) -> Result<UsageView, StorageError> {
    Ok(retention::usage(home, days_in(home)?, now)?.into())
}

pub fn clean_in(
    home: &Path,
    now: OffsetDateTime,
    in_use: &[PathBuf],
) -> Result<CleanedView, StorageError> {
    Ok(retention::clean(home, days_in(home)?, now, in_use)?.into())
}

/// The clean-up at start, before any connection is open. Failing to do it is not
/// a reason to stop the app: the records stay, and the next start tries again.
pub fn clean_at_start(home: &Path, now: OffsetDateTime) {
    let _ = clean_in(home, now, &[]);
}

fn home() -> Result<PathBuf, StorageError> {
    Ok(serux_store::home::serux_home()?)
}

#[tauri::command]
pub fn storage_usage() -> Result<UsageView, StorageError> {
    usage_in(&home()?, OffsetDateTime::now_utc())
}

#[tauri::command]
pub fn storage_clean(
    sessions: tauri::State<'_, Arc<DeviceSessions>>,
) -> Result<CleanedView, StorageError> {
    clean_in(&home()?, OffsetDateTime::now_utc(), &sessions.dirs_in_use())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_store::config::{Config, Retention};
    use serux_store::session_dir::create;
    use serux_types::ids::DeviceId;
    use time::macros::datetime;

    const NOW: OffsetDateTime = datetime!(2026-11-20 12:00:00 UTC);

    struct Dir(PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            let p =
                std::env::temp_dir().join(format!("serux-storage-{}-{tag}", std::process::id()));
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

    fn session(home: &Path, device: &str, at: OffsetDateTime) -> PathBuf {
        let dir = create(home, &DeviceId::new(device).expect("id"), at).expect("create");
        std::fs::write(dir.path.join("conn-x.jsonl"), [0u8; 10]).expect("write");
        dir.path
    }

    fn set_retention(home: &Path, retention: Retention) {
        let mut c = Config::default();
        c.storage.retention = retention;
        config::save(home, &c).expect("save");
    }

    #[test]
    fn with_no_settings_file_the_default_thirty_days_applies() {
        let d = Dir::new("default");
        session(&d.0, "old", datetime!(2026-09-01 08:00:00 UTC));
        session(&d.0, "new", datetime!(2026-11-19 08:00:00 UTC));

        let u = usage_in(&d.0, NOW).expect("usage");

        assert_eq!((u.sessions, u.expired_sessions), (2, 1));
    }

    #[test]
    fn the_setting_in_the_file_decides_what_is_old() {
        let d = Dir::new("setting");
        session(&d.0, "a", datetime!(2026-11-05 08:00:00 UTC));
        set_retention(&d.0, Retention::Days7);
        assert_eq!(usage_in(&d.0, NOW).expect("usage").expired_sessions, 1);

        set_retention(&d.0, Retention::Days90);
        assert_eq!(usage_in(&d.0, NOW).expect("usage").expired_sessions, 0);
    }

    #[test]
    fn keeping_for_good_removes_nothing_and_reports_nothing_expired() {
        let d = Dir::new("never");
        session(&d.0, "ancient", datetime!(2020-01-01 08:00:00 UTC));
        set_retention(&d.0, Retention::Never);

        assert_eq!(usage_in(&d.0, NOW).expect("usage").expired_sessions, 0);
        let out = clean_in(&d.0, NOW, &[]).expect("clean");

        assert_eq!(out.removed, 0);
        assert_eq!(usage_in(&d.0, NOW).expect("usage").sessions, 1);
    }

    #[test]
    fn a_broken_settings_file_gives_the_default_retention_not_a_more_eager_one() {
        let d = Dir::new("broken");
        session(&d.0, "mid", datetime!(2026-10-25 08:00:00 UTC));
        std::fs::write(d.0.join("config.toml"), "[[[").expect("write");

        // Twenty-six days old: kept by the default thirty, which is what applies.
        assert_eq!(clean_in(&d.0, NOW, &[]).expect("clean").removed, 0);
    }

    #[test]
    fn the_clean_up_removes_what_the_usage_said_it_would() {
        let d = Dir::new("agree");
        session(&d.0, "old1", datetime!(2026-01-01 08:00:00 UTC));
        session(&d.0, "old2", datetime!(2026-02-01 08:00:00 UTC));
        session(&d.0, "new", datetime!(2026-11-19 08:00:00 UTC));
        let before = usage_in(&d.0, NOW).expect("usage");

        let out = clean_in(&d.0, NOW, &[]).expect("clean");

        assert_eq!(out.removed, before.expired_sessions);
        assert_eq!(out.freed_bytes, before.expired_bytes);
        let after = usage_in(&d.0, NOW).expect("usage");
        assert_eq!((after.sessions, after.expired_sessions), (1, 0));
    }

    #[test]
    fn a_session_in_use_is_left_alone() {
        let d = Dir::new("in-use");
        let busy = session(&d.0, "busy", datetime!(2026-01-01 08:00:00 UTC));
        session(&d.0, "idle", datetime!(2026-01-02 08:00:00 UTC));

        let out = clean_in(&d.0, NOW, std::slice::from_ref(&busy)).expect("clean");

        assert_eq!(out.removed, 1);
        assert!(busy.exists());
    }

    #[test]
    fn the_start_up_clean_up_removes_old_sessions_and_does_not_fail_without_a_folder() {
        let d = Dir::new("start");
        session(&d.0, "old", datetime!(2026-01-01 08:00:00 UTC));

        clean_at_start(&d.0, NOW);
        clean_at_start(&d.0.join("missing"), NOW);

        assert_eq!(usage_in(&d.0, NOW).expect("usage").sessions, 0);
    }

    /// A file held open with no sharing blocks removing its folder on Windows.
    #[cfg(windows)]
    #[test]
    fn a_folder_that_cannot_be_removed_comes_back_by_name_and_is_not_counted_as_freed() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = Dir::new("blocked");
        let blocked = session(&d.0, "blocked", datetime!(2026-01-02 08:00:00 UTC));
        session(&d.0, "other", datetime!(2026-01-03 08:00:00 UTC));
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(blocked.join("conn-x.jsonl"))
            .expect("hold");

        let out = clean_in(&d.0, NOW, &[]).expect("clean");
        drop(held);

        assert_eq!(out.removed, 1);
        assert_eq!(out.freed_bytes, 10);
        assert_eq!(out.failed.len(), 1);
        assert!(out.failed[0].contains("-blocked-"), "{:?}", out.failed);
    }

    #[test]
    fn the_wire_form_is_camel_case() {
        let json = serde_json::to_value(UsageView {
            sessions: 2,
            bytes: 5,
            expired_sessions: 1,
            expired_bytes: 3,
        })
        .expect("json");
        assert_eq!(json["expiredSessions"], 1);
        assert_eq!(json["expiredBytes"], 3);

        let json = serde_json::to_value(CleanedView {
            removed: 1,
            freed_bytes: 9,
            failed: vec!["x".into()],
        })
        .expect("json");
        assert_eq!(json["freedBytes"], 9);
        assert_eq!(json["failed"][0], "x");
    }

    #[test]
    fn an_error_does_not_carry_a_path() {
        let e = StorageError::from(serux_store::StoreError::Io(std::io::Error::other(
            "C:/Users/someone/.serux/sessions: denied",
        )));

        assert!(!e.message.contains("someone"));
        assert!(!e.message.contains(".serux"));
        assert!(!e.message.contains(':'));
    }
}
