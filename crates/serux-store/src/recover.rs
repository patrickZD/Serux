//! Crash recovery for session directories (AC-52, DESIGN.md 6).
//!
//! A session that was open when the app died has no `session.ended` event. On
//! the next start each such session is closed by appending one
//! `session.ended` event with `reason = "interrupted"`. Nothing already written
//! is changed, so the hash chain stays valid and the history stays honest: the
//! log says the session was cut short, not that it ended normally.

use std::path::Path;

use serux_types::event::{Actor, AuditEvent, EventType};
use time::OffsetDateTime;

use crate::events::{EventDraft, EventWriter};
use crate::session_dir::{self, SessionDir};
use crate::StoreError;

/// File name of the audit log inside a session directory.
pub const EVENTS_FILE: &str = "events.jsonl";

/// How a session ended, as far as the log can tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionStatus {
    /// `session.started` is there and so is `session.ended` with a normal reason.
    Ended,
    /// `session.ended` is there with `reason = "interrupted"`.
    Interrupted,
    /// No `session.ended` yet: the session is open, or the app died.
    Open,
    /// The log is empty or unreadable, so nothing can be said.
    Unknown,
}

/// What `recover_all` did, for the startup notice (the user-facing prompt).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Recovery {
    /// Sessions closed as interrupted on this run, oldest first.
    pub newly_interrupted: Vec<SessionDir>,
    /// Sessions whose log could not be repaired, with the reason.
    pub failed: Vec<(SessionDir, String)>,
}

/// Read a session's status without changing anything.
pub fn status(session: &SessionDir) -> Result<SessionStatus, StoreError> {
    let text = match std::fs::read_to_string(session.path.join(EVENTS_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(SessionStatus::Unknown),
        Err(e) => return Err(e.into()),
    };
    // Only the final line may be unreadable: a crash can cut it. A bad line
    // anywhere else means the file was damaged, and that is reported, not
    // skipped, so recovery never quietly passes over a broken session.
    // Whether the hash chain is sound is `EventWriter::open`'s job.
    let mut started = false;
    let mut ended: Option<AuditEvent> = None;
    let lines: Vec<&str> = text.lines().collect();
    let last = lines.len().saturating_sub(1);
    for (index, line) in lines.iter().enumerate() {
        let event = match serde_json::from_str::<AuditEvent>(line) {
            Ok(event) => event,
            Err(_) if index == last && !text.ends_with('\n') => continue,
            Err(e) => {
                return Err(StoreError::BrokenChain {
                    line: index + 1,
                    reason: e.to_string(),
                })
            }
        };
        match event.event_type {
            EventType::SessionStarted => started = true,
            EventType::SessionEnded => ended = Some(event),
            _ => {}
        }
    }
    Ok(match ended {
        Some(e) if e.payload["reason"] == "interrupted" => SessionStatus::Interrupted,
        Some(_) => SessionStatus::Ended,
        // A log with events but no `session.started` is damaged (the first
        // line is missing). Treat it as open so recovery runs the hash chain
        // check and reports the failure.
        None if started || !lines.is_empty() => SessionStatus::Open,
        None => SessionStatus::Unknown,
    })
}

/// Close every open session in `home` as interrupted. `now` stamps the events.
/// Run once at startup, before any new session is created, so a session that
/// is really running is never mistaken for a crashed one.
pub fn recover_all(home: &Path, now: OffsetDateTime) -> Result<Recovery, StoreError> {
    let mut report = Recovery::default();
    // `list` is oldest first, so the report is too.
    for session in session_dir::list(home)? {
        match close_if_open(&session, now) {
            Ok(true) => report.newly_interrupted.push(session),
            Ok(false) => {}
            // One damaged session must not stop the others from being recovered.
            Err(e) => report.failed.push((session, e.to_string())),
        }
    }
    Ok(report)
}

/// Append the interrupted end to one session. Returns whether it did.
fn close_if_open(session: &SessionDir, now: OffsetDateTime) -> Result<bool, StoreError> {
    if status(session)? != SessionStatus::Open {
        return Ok(false);
    }
    // `open` verifies the chain first and refuses a damaged log, so a broken
    // file is reported and left exactly as found. It also drops a tail that a
    // crash cut off, and continues `seq` and `prev_hash` from the last good event.
    let mut writer = EventWriter::open(&session.path.join(EVENTS_FILE), session.name.id().clone())?;
    writer.append(EventDraft {
        ts: now,
        event_type: EventType::SessionEnded,
        actor: Actor::System,
        connection_id: None,
        action_id: None,
        payload: serde_json::json!({ "reason": "interrupted" }),
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash_chain::verify;
    use crate::testutil::TempDir;
    use serux_types::ids::DeviceId;
    use time::macros::datetime;

    fn t0() -> OffsetDateTime {
        datetime!(2026-11-17 13:04:05 UTC)
    }

    fn t1() -> OffsetDateTime {
        datetime!(2026-11-18 09:00:00 UTC)
    }

    fn draft(event_type: EventType, payload: serde_json::Value) -> EventDraft {
        EventDraft {
            ts: t0(),
            event_type,
            actor: Actor::System,
            connection_id: None,
            action_id: None,
            payload,
        }
    }

    /// A session directory with a started event, and optionally an end.
    fn make_session(home: &Path, at: OffsetDateTime, ended: Option<&str>) -> SessionDir {
        let device = DeviceId::new("thor-a").unwrap();
        let dir = session_dir::create(home, &device, at).unwrap();
        let mut w = EventWriter::open(&dir.path.join(EVENTS_FILE), dir.name.id().clone()).unwrap();
        w.append(draft(EventType::SessionStarted, serde_json::json!({})))
            .unwrap();
        w.append(draft(
            EventType::ConnectionState,
            serde_json::json!({"state": "open"}),
        ))
        .unwrap();
        if let Some(reason) = ended {
            w.append(draft(
                EventType::SessionEnded,
                serde_json::json!({"reason": reason}),
            ))
            .unwrap();
        }
        dir
    }

    fn events(dir: &SessionDir) -> Vec<AuditEvent> {
        std::fs::read_to_string(dir.path.join(EVENTS_FILE))
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn a_session_without_an_end_event_is_open() {
        let home = TempDir::new();
        let s = make_session(home.path(), t0(), None);

        assert_eq!(status(&s).unwrap(), SessionStatus::Open);
    }

    #[test]
    fn a_normally_ended_session_is_ended() {
        let home = TempDir::new();
        let s = make_session(home.path(), t0(), Some("user_closed"));

        assert_eq!(status(&s).unwrap(), SessionStatus::Ended);
    }

    #[test]
    fn a_session_with_no_events_file_is_unknown_not_an_error() {
        let home = TempDir::new();
        let device = DeviceId::new("thor-a").unwrap();
        let dir = session_dir::create(home.path(), &device, t0()).unwrap();

        assert_eq!(status(&dir).unwrap(), SessionStatus::Unknown);
    }

    #[test]
    fn recovery_closes_an_open_session_as_interrupted() {
        let home = TempDir::new();
        let s = make_session(home.path(), t0(), None);

        let report = recover_all(home.path(), t1()).unwrap();

        assert_eq!(report.newly_interrupted.len(), 1);
        assert_eq!(report.newly_interrupted[0].name, s.name);
        assert!(report.failed.is_empty());
        assert_eq!(status(&s).unwrap(), SessionStatus::Interrupted);
    }

    #[test]
    fn the_added_event_is_a_system_session_ended_with_reason_interrupted() {
        let home = TempDir::new();
        let s = make_session(home.path(), t0(), None);
        recover_all(home.path(), t1()).unwrap();

        let last = events(&s).pop().unwrap();

        assert_eq!(last.event_type, EventType::SessionEnded);
        assert_eq!(last.actor, Actor::System);
        assert_eq!(last.payload["reason"], "interrupted");
        assert_eq!(last.ts, t1());
        assert_eq!(last.seq, 2);
    }

    #[test]
    fn recovery_only_appends_and_the_hash_chain_stays_valid() {
        let home = TempDir::new();
        let s = make_session(home.path(), t0(), None);
        let before = std::fs::read_to_string(s.path.join(EVENTS_FILE)).unwrap();

        recover_all(home.path(), t1()).unwrap();

        let after = std::fs::read_to_string(s.path.join(EVENTS_FILE)).unwrap();
        assert!(
            after.starts_with(&before),
            "existing events must not change"
        );
        assert_eq!(verify(&after), Ok(()));
    }

    #[test]
    fn recovery_is_idempotent() {
        let home = TempDir::new();
        let s = make_session(home.path(), t0(), None);
        recover_all(home.path(), t1()).unwrap();
        let once = std::fs::read_to_string(s.path.join(EVENTS_FILE)).unwrap();

        let second = recover_all(home.path(), t1()).unwrap();

        assert!(second.newly_interrupted.is_empty());
        assert_eq!(
            std::fs::read_to_string(s.path.join(EVENTS_FILE)).unwrap(),
            once
        );
    }

    #[test]
    fn ended_sessions_are_left_alone() {
        let home = TempDir::new();
        let s = make_session(home.path(), t0(), Some("user_closed"));
        let before = std::fs::read(s.path.join(EVENTS_FILE)).unwrap();

        let report = recover_all(home.path(), t1()).unwrap();

        assert!(report.newly_interrupted.is_empty());
        assert_eq!(std::fs::read(s.path.join(EVENTS_FILE)).unwrap(), before);
    }

    #[test]
    fn only_the_open_sessions_among_several_are_closed() {
        let home = TempDir::new();
        let open_a = make_session(home.path(), datetime!(2026-11-15 08:00:00 UTC), None);
        let ended = make_session(
            home.path(),
            datetime!(2026-11-16 08:00:00 UTC),
            Some("user_closed"),
        );
        let open_b = make_session(home.path(), datetime!(2026-11-17 08:00:00 UTC), None);

        let report = recover_all(home.path(), t1()).unwrap();

        let names: Vec<_> = report
            .newly_interrupted
            .iter()
            .map(|d| d.name.clone())
            .collect();
        assert_eq!(
            names,
            vec![open_a.name.clone(), open_b.name.clone()],
            "oldest first"
        );
        assert_eq!(status(&ended).unwrap(), SessionStatus::Ended);
    }

    /// The "kill the process" case: the app died in the middle of writing an
    /// event, so the last line is cut. The cut line is dropped, the session is
    /// still found open, and it is closed as interrupted.
    #[test]
    fn a_crash_that_cut_the_last_event_in_half_is_recovered() {
        let home = TempDir::new();
        let s = make_session(home.path(), t0(), None);
        let path = s.path.join(EVENTS_FILE);
        let whole = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, &whole[..whole.len() - 25]).unwrap();

        let report = recover_all(home.path(), t1()).unwrap();

        assert_eq!(report.newly_interrupted.len(), 1);
        assert_eq!(status(&s).unwrap(), SessionStatus::Interrupted);
        assert_eq!(verify(&std::fs::read_to_string(&path).unwrap()), Ok(()));
    }

    #[test]
    fn a_session_whose_log_chain_is_broken_is_reported_and_left_untouched() {
        let home = TempDir::new();
        let s = make_session(home.path(), t0(), None);
        let path = s.path.join(EVENTS_FILE);
        let text = std::fs::read_to_string(&path).unwrap();
        let mut lines: Vec<&str> = text.lines().collect();
        lines.remove(0);
        let damaged = lines.join("\n") + "\n";
        std::fs::write(&path, &damaged).unwrap();

        let report = recover_all(home.path(), t1()).unwrap();

        assert!(report.newly_interrupted.is_empty());
        assert_eq!(report.failed.len(), 1);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            damaged,
            "damaged log is kept as found"
        );
    }

    #[test]
    fn one_bad_session_does_not_stop_recovery_of_the_others() {
        let home = TempDir::new();
        let bad = make_session(home.path(), datetime!(2026-11-15 08:00:00 UTC), None);
        let good = make_session(home.path(), datetime!(2026-11-16 08:00:00 UTC), None);
        std::fs::write(bad.path.join(EVENTS_FILE), "garbage\n").unwrap();

        let report = recover_all(home.path(), t1()).unwrap();

        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.newly_interrupted.len(), 1);
        assert_eq!(status(&good).unwrap(), SessionStatus::Interrupted);
    }

    #[test]
    fn a_home_without_sessions_recovers_nothing() {
        let home = TempDir::new();

        assert_eq!(recover_all(home.path(), t1()).unwrap(), Recovery::default());
    }
}
