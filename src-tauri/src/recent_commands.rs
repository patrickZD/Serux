//! The recent sessions command (T36, T40, DESIGN.md 4.14.4). Wiring only: what
//! counts as recent lives in `serux_store::recent`.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serux_store::recent::{self, LastSerial, Recent, RecentKind};
use time::format_description::well_known::Rfc3339;

/// Error sent to the UI. Only a message: no paths, no internals.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct RecentError {
    pub message: String,
}

impl From<serux_store::StoreError> for RecentError {
    fn from(_: serux_store::StoreError) -> Self {
        // The text of an I/O error carries file paths, so none of it is sent.
        Self {
            message: "could not read the recent sessions".to_owned(),
        }
    }
}

/// One recent entry as the window reads it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecentView {
    pub session_name: String,
    pub device_id: String,
    pub device_name: String,
    pub kind: &'static str,
    pub started_at: String,
}

fn view(r: Recent) -> RecentView {
    RecentView {
        session_name: r.session_name,
        device_id: r.device_id,
        device_name: r.device_name,
        kind: match r.kind {
            RecentKind::Serial => "serial",
            RecentKind::Ssh => "ssh",
        },
        // RFC 3339 formatting of a valid time cannot fail; an empty string would
        // only mean the window shows no time, not that anything is lost.
        started_at: r.started_at.format(&Rfc3339).unwrap_or_default(),
    }
}

pub fn recent_in(home: &Path) -> Result<Vec<RecentView>, RecentError> {
    Ok(recent::recent(home)?.into_iter().map(view).collect())
}

fn home() -> Result<PathBuf, RecentError> {
    Ok(serux_store::home::serux_home()?)
}

#[tauri::command]
pub fn session_recent() -> Result<Vec<RecentView>, RecentError> {
    recent_in(&home()?)
}

/// The serial settings a device was last opened with, as the dialog's form
/// reads them (`ui/src/serial/api.ts`). Values the record has but the form does
/// not know fall back to the form's defaults, one by one.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LastSerialView {
    pub port: String,
    pub baud_rate: u32,
    pub data_bits: u8,
    pub parity: &'static str,
    pub stop_bits: u8,
    pub flow_control: &'static str,
}

fn last_serial_view(l: LastSerial) -> LastSerialView {
    LastSerialView {
        port: l.port,
        baud_rate: l.baud,
        data_bits: if (5..=8).contains(&l.data_bits) {
            l.data_bits
        } else {
            8
        },
        parity: match l.parity.as_str() {
            "even" => "even",
            "odd" => "odd",
            _ => "none",
        },
        stop_bits: if l.stop_bits == "2" { 2 } else { 1 },
        flow_control: match l.flow.as_str() {
            "rtscts" => "rtsCts",
            "xonxoff" => "xonXoff",
            _ => "none",
        },
    }
}

pub fn last_serial_in(home: &Path, device_id: &str) -> Result<Option<LastSerialView>, RecentError> {
    Ok(recent::last_serial(home, device_id)?.map(last_serial_view))
}

/// The serial settings `device_id` was last connected with, or none (F-SER-11).
#[tauri::command]
pub fn session_last_serial(device_id: String) -> Result<Option<LastSerialView>, RecentError> {
    last_serial_in(&home()?, &device_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_store::meta::{
        write_meta, ConnectionConfig, ConnectionSnapshot, DeviceSnapshot, SessionMeta,
        SCHEMA_VERSION,
    };
    use serux_store::session_dir::create;
    use serux_types::ids::{DeviceId, SessionId};
    use time::macros::datetime;

    struct Dir(PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("serux-recent-{}-{tag}", std::process::id()));
            std::fs::create_dir_all(&p).expect("dir");
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn make(home: &Path, device: &str, ssh: bool) {
        let id = DeviceId::new(device).expect("id");
        let at = datetime!(2026-11-20 08:30:00 UTC);
        let dir = create(home, &id, at).expect("create");
        let config = if ssh {
            ConnectionConfig::Ssh {
                host: "10.0.0.5".into(),
                port: 22,
                user: "root".into(),
                auth: "password".into(),
            }
        } else {
            ConnectionConfig::Serial {
                port: "COM5".into(),
                baud: 115_200,
                data_bits: 8,
                parity: "none".into(),
                stop_bits: "1".into(),
                flow: "none".into(),
            }
        };
        let meta = SessionMeta {
            schema_version: SCHEMA_VERSION,
            serux_version: "0.1.0".into(),
            session_id: SessionId::new(&dir.name.id().to_string()).expect("sid"),
            started_at: at,
            device: DeviceSnapshot {
                id,
                name: "Board".into(),
                model_no: None,
                software_version: None,
                tags: vec![],
            },
            connections: vec![ConnectionSnapshot {
                id: "com:x".parse().expect("cid"),
                display_name: "x".into(),
                config,
                credential_ref: None,
            }],
        };
        write_meta(&dir.path, &meta).expect("meta");
    }

    #[test]
    fn with_no_records_the_window_gets_an_empty_list() {
        let d = Dir::new("none");

        assert_eq!(recent_in(&d.0).expect("recent"), vec![]);
    }

    #[test]
    fn an_entry_has_the_fields_the_window_reads_in_camel_case() {
        let d = Dir::new("shape");
        make(&d.0, "thor", true);

        let list = recent_in(&d.0).expect("recent");
        let json = serde_json::to_value(&list[0]).expect("json");

        assert_eq!(json["deviceId"], "thor");
        assert_eq!(json["deviceName"], "Board");
        assert_eq!(json["kind"], "ssh");
        assert_eq!(json["startedAt"], "2026-11-20T08:30:00Z");
        assert!(json["sessionName"]
            .as_str()
            .is_some_and(|s| s.contains("thor")));
    }

    #[test]
    fn a_serial_entry_says_serial() {
        let d = Dir::new("serial");
        make(&d.0, "n60", false);

        assert_eq!(recent_in(&d.0).expect("recent")[0].kind, "serial");
    }

    #[test]
    fn nothing_that_identifies_a_port_a_host_or_a_login_is_sent() {
        let d = Dir::new("private");
        make(&d.0, "thor", true);
        make(&d.0, "n60", false);

        let text = serde_json::to_string(&recent_in(&d.0).expect("recent")).expect("json");

        for secret in ["COM5", "10.0.0.5", "root", "cred://"] {
            assert!(!text.contains(secret), "{secret} leaked into {text}");
        }
    }

    #[test]
    fn an_error_from_the_disk_does_not_carry_a_path() {
        let e = RecentError::from(serux_store::StoreError::Io(std::io::Error::other(
            "C:/Users/someone/.serux/sessions: denied",
        )));

        assert!(!e.message.contains("someone"));
        assert!(!e.message.contains(".serux"));
        assert!(!e.message.contains("denied"));
        assert!(!e.message.contains(':'));
    }

    #[test]
    fn the_last_serial_settings_are_worded_as_the_dialog_form_reads_them() {
        let d = Dir::new("last");
        make(&d.0, "thor", false);

        let v = last_serial_in(&d.0, "thor").expect("last").expect("some");
        let json = serde_json::to_value(&v).expect("json");

        assert_eq!(json["port"], "COM5");
        assert_eq!(json["baudRate"], 115_200);
        assert_eq!(json["dataBits"], 8);
        assert_eq!(json["parity"], "none");
        assert_eq!(json["stopBits"], 1);
        assert_eq!(json["flowControl"], "none");
        assert_eq!(last_serial_in(&d.0, "nobody").expect("last"), None);
    }

    #[test]
    fn flow_control_words_match_the_form_and_unknown_values_fall_back() {
        let view = |flow: &str, parity: &str, stop: &str, bits: u8| {
            last_serial_view(LastSerial {
                port: "COM5".into(),
                baud: 9600,
                data_bits: bits,
                parity: parity.into(),
                stop_bits: stop.into(),
                flow: flow.into(),
            })
        };

        assert_eq!(view("rtscts", "even", "2", 7).flow_control, "rtsCts");
        assert_eq!(view("xonxoff", "odd", "1", 8).flow_control, "xonXoff");
        let odd = view("weird", "weird", "9", 12);
        assert_eq!(
            (odd.flow_control, odd.parity, odd.stop_bits, odd.data_bits),
            ("none", "none", 1, 8)
        );
    }
}
