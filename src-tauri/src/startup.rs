//! Start-up work that must finish before the window is used (T20, AC-52).
//!
//! Sessions left open by a crash are closed as interrupted, and the result is
//! kept so the UI can tell the user once. The functions here take the data
//! directory as an argument, so tests never touch the real `~/.serux`.

use std::path::Path;
use std::sync::Mutex;

use serde::Serialize;
use serux_store::recover::{recover_all, Recovery};
use time::OffsetDateTime;

/// One session the user should hear about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InterruptedSession {
    /// Directory name, which holds the time, the device and a short id.
    pub name: String,
    pub device: String,
}

/// What the UI shows after a crash.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RecoveryNotice {
    pub interrupted: Vec<InterruptedSession>,
    /// Sessions whose log could not be repaired. Name only: the reason can hold paths.
    pub unrecoverable: Vec<String>,
}

impl RecoveryNotice {
    pub fn is_empty(&self) -> bool {
        self.interrupted.is_empty() && self.unrecoverable.is_empty()
    }
}

/// Run recovery in `home` and turn the report into what the UI needs. A failure
/// to read the data directory is not fatal: the app starts, and the notice says
/// nothing could be checked.
pub fn run_recovery(home: &Path, now: OffsetDateTime) -> RecoveryNotice {
    match recover_all(home, now) {
        Ok(report) => notice_from(report),
        // The data directory could not be listed. Starting without a recovery
        // check beats refusing to start: the terminal still works (RL-06).
        Err(_) => RecoveryNotice::default(),
    }
}

fn notice_from(report: Recovery) -> RecoveryNotice {
    RecoveryNotice {
        interrupted: report
            .newly_interrupted
            .iter()
            .map(|s| InterruptedSession {
                name: s.name.to_string(),
                device: s.name.device().to_string(),
            })
            .collect(),
        // Only the name: the failure reason can hold file paths, which the UI
        // has no need for.
        unrecoverable: report
            .failed
            .iter()
            .map(|(s, _)| s.name.to_string())
            .collect(),
    }
}

/// Recover the data directory the app really uses. A missing home is not
/// fatal: there is simply nothing to recover.
pub fn run_recovery_in_default_home() -> RecoveryNotice {
    match serux_store::home::serux_home() {
        Ok(home) => run_recovery(&home, OffsetDateTime::now_utc()),
        Err(_) => RecoveryNotice::default(),
    }
}

/// Remove session records past the retention, in the data directory the app really
/// uses. After crash recovery and before any connection opens, so nothing is in
/// use yet. A missing home or a failure to clean is not fatal.
pub fn clean_expired_in_default_home() {
    if let Ok(home) = serux_store::home::serux_home() {
        crate::storage_commands::clean_at_start(&home, OffsetDateTime::now_utc());
    }
}

/// The UI asks once, after it has mounted. The answer is cleared as it is read.
#[tauri::command]
pub fn take_recovery_notice(pending: tauri::State<'_, PendingNotice>) -> RecoveryNotice {
    pending.take()
}

/// Holds the notice until the UI has taken it. Taking it clears it, so the
/// prompt appears once and not on every reload of the window.
#[derive(Default)]
pub struct PendingNotice {
    inner: Mutex<Option<RecoveryNotice>>,
}

impl PendingNotice {
    pub fn set(&self, notice: RecoveryNotice) {
        *self.lock() = Some(notice);
    }

    pub fn take(&self) -> RecoveryNotice {
        self.lock().take().unwrap_or_default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<RecoveryNotice>> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_store::events::{EventDraft, EventWriter};
    use serux_store::recover::EVENTS_FILE;
    use serux_store::session_dir;
    use serux_types::event::{Actor, EventType};
    use serux_types::ids::DeviceId;
    use time::macros::datetime;

    /// A throwaway data directory under the OS temp dir, removed on drop.
    struct Home(std::path::PathBuf);

    impl Home {
        fn new(tag: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("serux-app-test-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Home(path)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn now() -> OffsetDateTime {
        datetime!(2026-11-18 09:00:00 UTC)
    }

    fn open_session(home: &Path, device: &str) -> session_dir::SessionDir {
        let dir = session_dir::create(
            home,
            &DeviceId::new(device).unwrap(),
            datetime!(2026-11-17 13:04:05 UTC),
        )
        .unwrap();
        let mut w = EventWriter::open(&dir.path.join(EVENTS_FILE), dir.name.id().clone()).unwrap();
        w.append(EventDraft {
            ts: datetime!(2026-11-17 13:04:05 UTC),
            event_type: EventType::SessionStarted,
            actor: Actor::System,
            connection_id: None,
            action_id: None,
            payload: serde_json::json!({}),
        })
        .unwrap();
        dir
    }

    #[test]
    fn a_clean_start_gives_an_empty_notice() {
        let home = Home::new("clean");

        assert!(run_recovery(&home.0, now()).is_empty());
    }

    #[test]
    fn a_crashed_session_is_closed_and_named_in_the_notice() {
        let home = Home::new("crash");
        let dir = open_session(&home.0, "thor-a");

        let notice = run_recovery(&home.0, now());

        assert_eq!(notice.interrupted.len(), 1);
        assert_eq!(notice.interrupted[0].name, dir.name.to_string());
        assert_eq!(notice.interrupted[0].device, "thor-a");
        assert!(notice.unrecoverable.is_empty());
    }

    #[test]
    fn the_second_start_has_nothing_left_to_report() {
        let home = Home::new("twice");
        open_session(&home.0, "thor-a");
        run_recovery(&home.0, now());

        assert!(run_recovery(&home.0, now()).is_empty());
    }

    #[test]
    fn an_unrepairable_session_is_listed_by_name_only() {
        let home = Home::new("bad");
        let dir = open_session(&home.0, "thor-a");
        std::fs::write(dir.path.join(EVENTS_FILE), "garbage\nmore garbage\n").unwrap();

        let notice = run_recovery(&home.0, now());

        assert_eq!(notice.unrecoverable, vec![dir.name.to_string()]);
        let shown = serde_json::to_string(&notice).unwrap();
        assert!(
            !shown.contains("garbage"),
            "no log content in the notice: {shown}"
        );
        assert!(
            !shown.contains(home.0.to_str().unwrap()),
            "no paths in the notice"
        );
    }

    #[test]
    fn an_unreadable_data_directory_does_not_stop_start_up() {
        let missing = std::env::temp_dir().join("serux-app-test-never-created");

        // A missing sessions folder is simply "nothing to recover".
        assert!(run_recovery(&missing, now()).is_empty());
    }

    #[test]
    fn the_notice_is_handed_out_once() {
        let pending = PendingNotice::default();
        pending.set(RecoveryNotice {
            interrupted: vec![InterruptedSession {
                name: "n".into(),
                device: "d".into(),
            }],
            unrecoverable: vec![],
        });

        assert_eq!(pending.take().interrupted.len(), 1);
        assert!(pending.take().is_empty(), "taking clears it");
    }

    #[test]
    fn taking_before_anything_was_set_gives_an_empty_notice() {
        assert!(PendingNotice::default().take().is_empty());
    }
}
