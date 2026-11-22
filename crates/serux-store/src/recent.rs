//! Recently used devices, found from the session records (DESIGN.md 4.14.4).
//!
//! Only `meta.json` of the newest session directories is read: never the byte
//! logs, the event log or anything else in them. A directory that cannot be used
//! (its name does not follow the rule, `meta.json` is missing, broken or newer
//! than this Serux) is skipped without an error, since records belong to the past
//! and one bad folder must not hide the others.

use std::path::Path;

use time::OffsetDateTime;

use crate::meta::{read_meta, ConnectionConfig};
use crate::session_dir::list;
use crate::StoreError;

/// How many of the newest session directories are looked at.
pub const SCAN_LIMIT: usize = 50;
/// How many entries are returned.
pub const MAX_RECENT: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecentKind {
    Serial,
    Ssh,
}

/// One recently used device and kind of connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recent {
    /// The session directory name, which is unique and so serves as an id.
    pub session_name: String,
    pub device_id: String,
    /// The device's name when the session started.
    pub device_name: String,
    pub kind: RecentKind,
    pub started_at: OffsetDateTime,
}

/// The newest `MAX_RECENT` of (device, kind), newest first, one per pair.
pub fn recent(home: &Path) -> Result<Vec<Recent>, StoreError> {
    let mut dirs = list(home)?;
    // `list` is oldest first; look at the newest ones, newest first.
    dirs.reverse();
    dirs.truncate(SCAN_LIMIT);

    let mut out: Vec<Recent> = Vec::new();
    for dir in dirs {
        let Ok(meta) = read_meta(&dir.path) else {
            continue;
        };
        for connection in &meta.connections {
            let kind = match connection.config {
                ConnectionConfig::Serial { .. } => RecentKind::Serial,
                ConnectionConfig::Ssh { .. } => RecentKind::Ssh,
            };
            let seen = out
                .iter()
                .any(|r| r.device_id == meta.device.id.as_str() && r.kind == kind);
            if !seen {
                out.push(Recent {
                    session_name: dir.name.to_string(),
                    device_id: meta.device.id.as_str().to_owned(),
                    device_name: meta.device.name.clone(),
                    kind,
                    started_at: meta.started_at,
                });
            }
        }
    }
    // Directory order is by name, which starts with the time the session began,
    // but a directory can be named by a different clock than `started_at`; the
    // recorded start is what the person means by "last used".
    out.sort_by_key(|r| std::cmp::Reverse(r.started_at));
    out.truncate(MAX_RECENT);
    Ok(out)
}

/// The line settings a serial connection was last opened with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastSerial {
    pub port: String,
    pub baud: u32,
    pub data_bits: u8,
    pub parity: String,
    pub stop_bits: String,
    pub flow: String,
}

/// The serial settings of the newest session record of `device_id` that has a
/// serial connection (DESIGN.md F-SER-11). Derived from `meta.json` only, so
/// there is no format of its own; a record that cannot be read is skipped.
pub fn last_serial(home: &Path, device_id: &str) -> Result<Option<LastSerial>, StoreError> {
    let mut dirs = list(home)?;
    dirs.reverse();
    dirs.truncate(SCAN_LIMIT);
    for dir in dirs {
        let Ok(meta) = read_meta(&dir.path) else {
            continue;
        };
        if meta.device.id.as_str() != device_id {
            continue;
        }
        let found = meta.connections.iter().rev().find_map(|c| match &c.config {
            ConnectionConfig::Serial {
                port,
                baud,
                data_bits,
                parity,
                stop_bits,
                flow,
            } => Some(LastSerial {
                port: port.clone(),
                baud: *baud,
                data_bits: *data_bits,
                parity: parity.clone(),
                stop_bits: stop_bits.clone(),
                flow: flow.clone(),
            }),
            ConnectionConfig::Ssh { .. } => None,
        });
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::{
        write_meta, ConnectionSnapshot, DeviceSnapshot, SessionMeta, SCHEMA_VERSION,
    };
    use crate::session_dir::create;
    use crate::testutil::TempDir;
    use serux_types::ids::{DeviceId, SessionId};
    use time::macros::datetime;

    fn serial(name: &str) -> ConnectionSnapshot {
        ConnectionSnapshot {
            id: format!("com:{name}").parse().expect("id"),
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

    fn ssh(name: &str) -> ConnectionSnapshot {
        ConnectionSnapshot {
            id: format!("ssh:{name}").parse().expect("id"),
            display_name: "10.0.0.5".into(),
            config: ConnectionConfig::Ssh {
                host: "10.0.0.5".into(),
                port: 22,
                user: "root".into(),
                auth: "password".into(),
            },
            credential_ref: None,
        }
    }

    /// Makes a session directory for `device` that started at `at`, holding the
    /// given connections.
    fn session(
        home: &Path,
        device: &str,
        name: &str,
        at: OffsetDateTime,
        connections: Vec<ConnectionSnapshot>,
    ) -> String {
        let id = DeviceId::new(device).expect("device id");
        let dir = create(home, &id, at).expect("create");
        let meta = SessionMeta {
            schema_version: SCHEMA_VERSION,
            serux_version: "0.1.0".into(),
            session_id: SessionId::new(&dir.name.id().to_string()).expect("session id"),
            started_at: at,
            device: DeviceSnapshot {
                id,
                name: name.into(),
                model_no: None,
                software_version: None,
                tags: vec![],
            },
            connections,
        };
        write_meta(&dir.path, &meta).expect("meta");
        dir.name.to_string()
    }

    fn serial_with(port: &str, baud: u32, parity: &str) -> ConnectionSnapshot {
        let mut c = serial("x");
        c.config = ConnectionConfig::Serial {
            port: port.into(),
            baud,
            data_bits: 7,
            parity: parity.into(),
            stop_bits: "2".into(),
            flow: "rtscts".into(),
        };
        c
    }

    #[test]
    fn the_last_serial_settings_are_those_of_the_newest_session_of_the_device() {
        let home = TempDir::new();
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![serial_with("COM3", 9600, "none")],
        );
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-02 08:00:00 UTC),
            vec![serial_with("COM9", 57_600, "even")],
        );
        session(
            home.path(),
            "other",
            "Other",
            datetime!(2026-11-03 08:00:00 UTC),
            vec![serial_with("COM1", 1200, "odd")],
        );

        let last = last_serial(home.path(), "n60")
            .expect("last")
            .expect("some");

        assert_eq!(
            last,
            LastSerial {
                port: "COM9".into(),
                baud: 57_600,
                data_bits: 7,
                parity: "even".into(),
                stop_bits: "2".into(),
                flow: "rtscts".into(),
            }
        );
    }

    #[test]
    fn a_newer_ssh_session_does_not_hide_an_older_serial_one() {
        let home = TempDir::new();
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![serial_with("COM3", 9600, "none")],
        );
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-02 08:00:00 UTC),
            vec![ssh("s")],
        );

        let last = last_serial(home.path(), "n60")
            .expect("last")
            .expect("some");

        assert_eq!(last.port, "COM3");
    }

    #[test]
    fn the_last_connection_of_a_session_with_several_serial_ones_wins() {
        let home = TempDir::new();
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![
                serial_with("COM3", 9600, "none"),
                serial_with("COM4", 19_200, "none"),
            ],
        );

        assert_eq!(
            last_serial(home.path(), "n60")
                .expect("last")
                .expect("some")
                .port,
            "COM4"
        );
    }

    #[test]
    fn a_device_never_connected_by_serial_has_no_last_settings() {
        let home = TempDir::new();
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![ssh("s")],
        );

        assert_eq!(last_serial(home.path(), "n60").expect("last"), None);
        assert_eq!(last_serial(home.path(), "unknown").expect("last"), None);
    }

    #[test]
    fn with_no_sessions_folder_there_are_no_last_settings() {
        let home = TempDir::new();

        assert_eq!(last_serial(home.path(), "n60").expect("last"), None);
    }

    #[test]
    fn a_broken_newest_record_is_skipped_for_the_one_before() {
        let home = TempDir::new();
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![serial_with("COM3", 9600, "none")],
        );
        let broken = session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-02 08:00:00 UTC),
            vec![serial_with("COM9", 1, "none")],
        );
        std::fs::write(
            crate::session_dir::sessions_root(home.path())
                .join(broken)
                .join("meta.json"),
            "{",
        )
        .expect("break");

        assert_eq!(
            last_serial(home.path(), "n60")
                .expect("last")
                .expect("some")
                .port,
            "COM3"
        );
    }

    #[test]
    fn with_no_sessions_folder_there_is_nothing() {
        let home = TempDir::new();

        assert_eq!(recent(home.path()).expect("recent"), vec![]);
    }

    #[test]
    fn lists_the_newest_first_with_the_name_the_device_had() {
        let home = TempDir::new();
        session(
            home.path(),
            "old",
            "Old board",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![serial("a")],
        );
        session(
            home.path(),
            "new",
            "New board",
            datetime!(2026-11-02 08:00:00 UTC),
            vec![ssh("b")],
        );

        let list = recent(home.path()).expect("recent");

        assert_eq!(
            list.iter()
                .map(|r| r.device_name.as_str())
                .collect::<Vec<_>>(),
            ["New board", "Old board"]
        );
        assert_eq!(list[0].kind, RecentKind::Ssh);
        assert_eq!(list[1].kind, RecentKind::Serial);
        assert_eq!(list[0].device_id, "new");
    }

    #[test]
    fn gives_one_entry_for_a_device_and_kind_used_many_times_the_latest() {
        let home = TempDir::new();
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![serial("a")],
        );
        let newest = session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-03 08:00:00 UTC),
            vec![serial("b")],
        );
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-02 08:00:00 UTC),
            vec![serial("c")],
        );

        let list = recent(home.path()).expect("recent");

        assert_eq!(list.len(), 1);
        assert_eq!(list[0].session_name, newest);
    }

    #[test]
    fn keeps_serial_and_ssh_of_one_device_apart() {
        let home = TempDir::new();
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![serial("a"), ssh("b")],
        );

        let list = recent(home.path()).expect("recent");

        assert_eq!(list.len(), 2);
        assert!(list.iter().any(|r| r.kind == RecentKind::Serial));
        assert!(list.iter().any(|r| r.kind == RecentKind::Ssh));
    }

    #[test]
    fn a_session_with_no_connection_gives_nothing() {
        let home = TempDir::new();
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![],
        );

        assert_eq!(recent(home.path()).expect("recent"), vec![]);
    }

    #[test]
    fn returns_at_most_five() {
        let home = TempDir::new();
        for i in 0..8 {
            let at = datetime!(2026-11-01 08:00:00 UTC) + time::Duration::hours(i);
            session(
                home.path(),
                &format!("dev{i}"),
                "Board",
                at,
                vec![serial("x")],
            );
        }

        let list = recent(home.path()).expect("recent");

        assert_eq!(list.len(), 5);
        assert_eq!(MAX_RECENT, 5);
        assert_eq!(list[0].device_id, "dev7");
        assert_eq!(list[4].device_id, "dev3");
    }

    #[test]
    fn skips_a_folder_that_cannot_be_used_and_still_lists_the_others() {
        let home = TempDir::new();
        let good = session(
            home.path(),
            "good",
            "Good",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![serial("a")],
        );
        // No meta.json at all.
        create(
            home.path(),
            &DeviceId::new("nometa").expect("id"),
            datetime!(2026-11-03 08:00:00 UTC),
        )
        .expect("dir");
        // A meta.json that is not JSON.
        let broken = create(
            home.path(),
            &DeviceId::new("broken").expect("id"),
            datetime!(2026-11-04 08:00:00 UTC),
        )
        .expect("dir");
        std::fs::write(broken.path.join("meta.json"), "{ not json").expect("write");
        // A meta.json from a newer Serux.
        let newer = create(
            home.path(),
            &DeviceId::new("newer").expect("id"),
            datetime!(2026-11-05 08:00:00 UTC),
        )
        .expect("dir");
        std::fs::write(newer.path.join("meta.json"), "{\"schema_version\": 99}").expect("write");
        // A folder whose name does not follow the rule.
        std::fs::create_dir_all(home.path().join("sessions").join("not-a-session")).expect("dir");

        let list = recent(home.path()).expect("recent");

        assert_eq!(list.len(), 1);
        assert_eq!(list[0].session_name, good);
    }

    #[test]
    fn only_looks_at_the_newest_fifty_folders() {
        let home = TempDir::new();
        // The oldest folder holds the only SSH use; fifty newer ones hold serial.
        session(
            home.path(),
            "ancient",
            "Ancient",
            datetime!(2026-01-01 08:00:00 UTC),
            vec![ssh("a")],
        );
        assert_eq!(SCAN_LIMIT, 50);
        for i in 0..50 {
            let at = datetime!(2026-06-01 08:00:00 UTC) + time::Duration::hours(i);
            session(home.path(), "busy", "Busy", at, vec![serial("x")]);
        }

        let list = recent(home.path()).expect("recent");

        assert!(list.iter().all(|r| r.device_id != "ancient"));
    }

    #[test]
    fn looks_at_exactly_fifty_folders_and_not_a_fifty_first() {
        let home = TempDir::new();
        // The 51st newest folder holds the only SSH use.
        session(
            home.path(),
            "edge",
            "Edge",
            datetime!(2026-01-01 08:00:00 UTC),
            vec![ssh("a")],
        );
        for i in 0..50 {
            let at = datetime!(2026-06-01 08:00:00 UTC) + time::Duration::hours(i);
            session(home.path(), "busy", "Busy", at, vec![serial("x")]);
        }

        let list = recent(home.path()).expect("recent");

        assert!(list.iter().all(|r| r.device_id != "edge"));
    }

    #[test]
    fn orders_by_the_recorded_start_even_when_the_folder_names_say_otherwise() {
        let home = TempDir::new();
        // The folder name is made from the time given to `create`; the recorded
        // start is what the person means by last used. Here they disagree.
        let id_a = DeviceId::new("alpha").expect("id");
        let dir_a = create(home.path(), &id_a, datetime!(2026-11-01 08:00:00 UTC)).expect("dir");
        let id_b = DeviceId::new("bravo").expect("id");
        let dir_b = create(home.path(), &id_b, datetime!(2026-11-02 08:00:00 UTC)).expect("dir");
        let meta_for = |id: DeviceId,
                        dir: &crate::session_dir::SessionDir,
                        started: OffsetDateTime| SessionMeta {
            schema_version: SCHEMA_VERSION,
            serux_version: "0.1.0".into(),
            session_id: SessionId::new(&dir.name.id().to_string()).expect("session id"),
            started_at: started,
            device: DeviceSnapshot {
                id,
                name: "Board".into(),
                model_no: None,
                software_version: None,
                tags: vec![],
            },
            connections: vec![serial("x")],
        };
        // Folder a is older by name but was started later.
        write_meta(
            &dir_a.path,
            &meta_for(id_a.clone(), &dir_a, datetime!(2026-11-09 08:00:00 UTC)),
        )
        .expect("meta");
        write_meta(
            &dir_b.path,
            &meta_for(id_b.clone(), &dir_b, datetime!(2026-11-03 08:00:00 UTC)),
        )
        .expect("meta");

        let list = recent(home.path()).expect("recent");

        assert_eq!(
            list.iter()
                .map(|r| r.device_id.as_str())
                .collect::<Vec<_>>(),
            ["alpha", "bravo"]
        );
    }

    #[test]
    fn never_reads_the_byte_log_or_the_events() {
        let home = TempDir::new();
        let name = session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![serial("a")],
        );
        let dir = home.path().join("sessions").join(&name);
        // Made unreadable as files: if they were opened as files, this would fail.
        std::fs::create_dir(dir.join("conn-com-a.jsonl")).expect("dir");
        std::fs::create_dir(dir.join("events.jsonl")).expect("dir");

        assert_eq!(recent(home.path()).expect("recent").len(), 1);
    }

    #[test]
    fn does_not_carry_a_credential_port_or_host() {
        let home = TempDir::new();
        let mut with_ref = ssh("b");
        with_ref.credential_ref =
            Some(crate::meta::CredentialRef::parse("cred://n60/ssh-login").expect("ref"));
        session(
            home.path(),
            "n60",
            "N60",
            datetime!(2026-11-01 08:00:00 UTC),
            vec![serial("a"), with_ref],
        );

        let list = recent(home.path()).expect("recent");
        let text = format!("{list:?}");

        for secret in ["COM5", "10.0.0.5", "cred://", "ssh-login", "root"] {
            assert!(!text.contains(secret), "{secret} leaked into {text}");
        }
    }
}
