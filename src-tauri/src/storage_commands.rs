//! Storage commands (T42, DESIGN.md 4.13.2). Wiring only: what is old, and how it
//! is removed, lives in `serux_store::retention`.
//!
//! The clean-up works out for itself what to remove: it does not take a list from
//! the window, since the window's list may be out of date by the time it is used.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use serux_store::config;
use serux_store::retention::{self, Cleaned, ConversationGuard, ConversationUsage, Usage};
use time::OffsetDateTime;

use crate::conversation_sink::ConversationFiles;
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
    /// Conversation history, counted apart from the session records
    /// (DESIGN.md 4.9.13): the numbers above never include it.
    pub conversations: usize,
    pub conversation_bytes: u64,
    pub expired_conversations: usize,
    pub expired_conversation_bytes: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CleanedView {
    pub removed: usize,
    pub freed_bytes: u64,
    /// Session folder names, then conversation folder names, that could not be removed.
    pub failed: Vec<String>,
    /// Conversations removed, apart from `removed` (sessions).
    pub removed_conversations: usize,
    pub freed_conversation_bytes: u64,
}

impl From<Usage> for UsageView {
    fn from(u: Usage) -> Self {
        Self {
            sessions: u.sessions,
            bytes: u.bytes,
            expired_sessions: u.expired_sessions,
            expired_bytes: u.expired_bytes,
            conversations: 0,
            conversation_bytes: 0,
            expired_conversations: 0,
            expired_conversation_bytes: 0,
        }
    }
}

impl UsageView {
    fn with_conversations(mut self, c: ConversationUsage) -> Self {
        self.conversations = c.conversations;
        self.conversation_bytes = c.bytes;
        self.expired_conversations = c.expired_conversations;
        self.expired_conversation_bytes = c.expired_bytes;
        self
    }
}

impl From<Cleaned> for CleanedView {
    fn from(c: Cleaned) -> Self {
        Self {
            removed: c.removed,
            freed_bytes: c.freed_bytes,
            failed: c.failed,
            removed_conversations: 0,
            freed_conversation_bytes: 0,
        }
    }
}

impl CleanedView {
    fn with_conversations(mut self, c: Cleaned) -> Self {
        self.removed_conversations = c.removed;
        self.freed_conversation_bytes = c.freed_bytes;
        self.failed.extend(c.failed);
        self
    }
}

/// The retention in force: the setting in the file, or the default when the file
/// cannot be used. A file that cannot be used never makes anything more eager.
fn days_in(home: &Path) -> Result<Option<i64>, StorageError> {
    Ok(config::load(home)?.config.storage.retention.days())
}

/// The conversation retention in force, with the same fallback as `days_in`.
fn conversation_days_in(home: &Path) -> Result<Option<i64>, StorageError> {
    Ok(config::load(home)?
        .config
        .storage
        .conversation_retention
        .days())
}

pub fn usage_in(home: &Path, now: OffsetDateTime) -> Result<UsageView, StorageError> {
    let sessions: UsageView = retention::usage(home, days_in(home)?, now)?.into();
    let conversations = retention::conversation_usage(home, conversation_days_in(home)?, now)?;
    Ok(sessions.with_conversations(conversations))
}

/// Session records only. The conversation figures of the result are 0.
pub fn clean_in(
    home: &Path,
    now: OffsetDateTime,
    in_use: &[PathBuf],
) -> Result<CleanedView, StorageError> {
    Ok(retention::clean(home, days_in(home)?, now, in_use)?.into())
}

/// Session records, then conversation history, each by its own retention
/// (DESIGN.md 4.13.2, 4.9.13). `guard` keeps the open conversation.
pub fn clean_all_in(
    home: &Path,
    now: OffsetDateTime,
    in_use: &[PathBuf],
    guard: ConversationGuard<'_>,
) -> Result<CleanedView, StorageError> {
    let sessions = clean_in(home, now, in_use)?;
    let days = conversation_days_in(home)?;
    let conversations = retention::clean_conversations(home, days, now, guard)?;
    Ok(sessions.with_conversations(conversations))
}

/// The clean-up at start, before any connection or conversation is open: sessions
/// first, then conversations. Failing to do it is not a reason to stop the app:
/// the records stay, and the next start tries again.
pub fn clean_at_start(home: &Path, now: OffsetDateTime) {
    // Nothing is open yet, so nothing needs guarding.
    let _ = clean_all_in(home, now, &[], &|_, remove| Some(remove()));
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
    conversations: tauri::State<'_, Arc<ConversationFiles>>,
) -> Result<CleanedView, StorageError> {
    // The open conversation is kept, and the files lock is held while a
    // directory goes, so a resume cannot open it meanwhile.
    let guard = |id: &str, remove: &mut dyn FnMut() -> std::io::Result<()>| {
        conversations.with_inactive(id, remove).ok()
    };
    clean_all_in(
        &home()?,
        OffsetDateTime::now_utc(),
        &sessions.dirs_in_use(),
        &guard,
    )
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

    // ---- conversation history (T77, DESIGN.md 4.9.13) ---------------------

    use serux_store::conversation::{create_with, read_meta, write_meta};

    fn keep_all(
        _: &str,
        _: &mut dyn FnMut() -> std::io::Result<()>,
    ) -> Option<std::io::Result<()>> {
        None
    }

    fn anyone(
        _: &str,
        remove: &mut dyn FnMut() -> std::io::Result<()>,
    ) -> Option<std::io::Result<()>> {
        Some(remove())
    }

    /// A conversation last used at `used`, with 10 bytes of chat.
    fn conversation(home: &Path, n: u16, used: OffsetDateTime) -> PathBuf {
        let dir = create_with(home, used, &mut || n).expect("create");
        let mut meta = read_meta(&dir.path).expect("meta");
        meta.updated_at = used;
        meta.turns = 1;
        write_meta(&dir.path, &meta).expect("write");
        std::fs::write(dir.path.join("chat.jsonl"), [0u8; 10]).expect("chat");
        dir.path
    }

    fn set_retentions(home: &Path, sessions: Retention, conversations: Retention) {
        let mut c = Config::default();
        c.storage.retention = sessions;
        c.storage.conversation_retention = conversations;
        config::save(home, &c).expect("save");
    }

    #[test]
    fn storage_commands_conversations_are_counted_apart_by_their_own_retention() {
        let d = Dir::new("conv-usage");
        session(&d.0, "s", datetime!(2026-01-01 08:00:00 UTC));
        conversation(&d.0, 1, datetime!(2026-01-01 08:00:00 UTC));
        conversation(&d.0, 2, datetime!(2026-11-19 08:00:00 UTC));
        set_retentions(&d.0, Retention::Never, Retention::Days7);

        let u = usage_in(&d.0, NOW).expect("usage");

        assert_eq!(
            (u.sessions, u.expired_sessions),
            (1, 0),
            "sessions are kept for good"
        );
        assert_eq!((u.conversations, u.expired_conversations), (2, 1));
        assert!(u.conversation_bytes > 20 && u.expired_conversation_bytes >= 10);
        assert_eq!(
            u.bytes, 10,
            "the session figure holds no conversation bytes"
        );
    }

    #[test]
    fn storage_commands_the_clean_up_removes_what_the_usage_said_for_each_kind() {
        let d = Dir::new("conv-clean");
        session(&d.0, "old", datetime!(2026-01-01 08:00:00 UTC));
        conversation(&d.0, 1, datetime!(2026-01-01 08:00:00 UTC));
        conversation(&d.0, 2, datetime!(2026-02-01 08:00:00 UTC));
        conversation(&d.0, 3, datetime!(2026-11-19 08:00:00 UTC));
        let before = usage_in(&d.0, NOW).expect("usage");

        let out = clean_all_in(&d.0, NOW, &[], &anyone).expect("clean");

        assert_eq!(out.removed, before.expired_sessions);
        assert_eq!(out.removed_conversations, before.expired_conversations);
        assert_eq!(
            out.freed_conversation_bytes,
            before.expired_conversation_bytes
        );
        let after = usage_in(&d.0, NOW).expect("usage");
        assert_eq!((after.sessions, after.conversations), (0, 1));
    }

    #[test]
    fn storage_commands_the_two_retentions_are_independent() {
        let d = Dir::new("conv-independent");
        session(&d.0, "old", datetime!(2026-01-01 08:00:00 UTC));
        conversation(&d.0, 1, datetime!(2026-01-01 08:00:00 UTC));
        set_retentions(&d.0, Retention::Days7, Retention::Never);

        let out = clean_all_in(&d.0, NOW, &[], &anyone).expect("clean");

        assert_eq!((out.removed, out.removed_conversations), (1, 0));
        assert_eq!(usage_in(&d.0, NOW).expect("usage").conversations, 1);
    }

    #[test]
    fn storage_commands_the_open_conversation_is_not_removed_and_not_counted_as_removed() {
        let d = Dir::new("conv-open");
        let open = conversation(&d.0, 1, datetime!(2026-01-01 08:00:00 UTC));

        let out = clean_all_in(&d.0, NOW, &[], &keep_all).expect("clean");

        assert_eq!(out.removed_conversations, 0);
        assert!(open.exists());
    }

    #[test]
    fn storage_commands_a_broken_settings_file_gives_the_default_conversation_retention() {
        let d = Dir::new("conv-broken");
        conversation(&d.0, 1, datetime!(2026-10-25 08:00:00 UTC));
        std::fs::write(d.0.join("config.toml"), "[[[").expect("write");

        let out = clean_all_in(&d.0, NOW, &[], &anyone).expect("clean");

        assert_eq!(
            out.removed_conversations, 0,
            "26 days old, kept by the default 30"
        );
    }

    #[test]
    fn storage_commands_start_up_cleans_sessions_and_then_conversations() {
        let d = Dir::new("conv-start");
        session(&d.0, "old", datetime!(2026-01-01 08:00:00 UTC));
        conversation(&d.0, 1, datetime!(2026-01-01 08:00:00 UTC));

        clean_at_start(&d.0, NOW);

        let u = usage_in(&d.0, NOW).expect("usage");
        assert_eq!((u.sessions, u.conversations), (0, 0));
    }

    #[test]
    fn the_wire_form_is_camel_case() {
        let json = serde_json::to_value(UsageView {
            sessions: 2,
            bytes: 5,
            expired_sessions: 1,
            expired_bytes: 3,
            conversations: 4,
            conversation_bytes: 40,
            expired_conversations: 2,
            expired_conversation_bytes: 20,
        })
        .expect("json");
        assert_eq!(json["expiredSessions"], 1);
        assert_eq!(json["expiredBytes"], 3);
        assert_eq!(json["conversations"], 4);
        assert_eq!(json["conversationBytes"], 40);
        assert_eq!(json["expiredConversations"], 2);
        assert_eq!(json["expiredConversationBytes"], 20);

        let json = serde_json::to_value(CleanedView {
            removed: 1,
            freed_bytes: 9,
            failed: vec!["x".into()],
            removed_conversations: 3,
            freed_conversation_bytes: 30,
        })
        .expect("json");
        assert_eq!(json["freedBytes"], 9);
        assert_eq!(json["removedConversations"], 3);
        assert_eq!(json["freedConversationBytes"], 30);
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
