//! `meta.json` of a session directory (DESIGN.md 4.13, T14).
//!
//! It is a snapshot taken when the session starts: later edits to the device
//! profile or the tag library do not change what an old session says. It never
//! holds a credential, only a `credential_ref` that names one (ADR-0010).

use std::path::Path;

use serde::{Deserialize, Serialize};
use serux_types::ids::{
    validate_slug, ConnectionId, DeviceId, EndpointId, SearchId, SessionId, TagId,
};
use time::OffsetDateTime;

use crate::StoreError;

/// File name inside the session directory.
pub const META_FILE: &str = "meta.json";
/// Format version written today. Frozen at checkpoint C3.
pub const SCHEMA_VERSION: u32 = 1;

/// `cred://<device_id>/<name>` for a device credential,
/// `cred://endpoint/<endpoint_id>` for a model endpoint key, or
/// `cred://search/<search_id>` for a search service key (DESIGN.md 4.12).
/// Names a stored credential without holding it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialRef {
    scope: Scope,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Scope {
    Device {
        device: DeviceId,
        name: String,
    },
    /// The reserved `endpoint` namespace. `DeviceId` refuses that word, so a
    /// device can never land here.
    Endpoint(EndpointId),
    /// The reserved `search` namespace, closed to devices the same way.
    Search(SearchId),
}

/// The namespace word of a model endpoint key.
const ENDPOINT_SCOPE: &str = "endpoint";
/// The namespace word of a search service key.
const SEARCH_SCOPE: &str = "search";

impl CredentialRef {
    pub fn parse(text: &str) -> Result<Self, StoreError> {
        let invalid = || StoreError::InvalidCredentialRef(text.to_owned());
        let rest = text.strip_prefix("cred://").ok_or_else(invalid)?;
        let (scope, name) = rest.split_once('/').ok_or_else(invalid)?;
        // The name follows the same character rule as every other ID, which
        // also rules out a second `/`.
        validate_slug(name).map_err(|_| invalid())?;
        if scope == ENDPOINT_SCOPE {
            let id = EndpointId::new(name).map_err(|_| invalid())?;
            return Ok(Self::endpoint(&id));
        }
        if scope == SEARCH_SCOPE {
            let id = SearchId::new(name).map_err(|_| invalid())?;
            return Ok(Self::search(&id));
        }
        Ok(Self {
            scope: Scope::Device {
                device: DeviceId::new(scope).map_err(|_| invalid())?,
                name: name.to_owned(),
            },
        })
    }

    /// The reference to a model endpoint's key.
    pub fn endpoint(id: &EndpointId) -> Self {
        Self {
            scope: Scope::Endpoint(id.clone()),
        }
    }

    /// The reference to a search service's key.
    pub fn search(id: &SearchId) -> Self {
        Self {
            scope: Scope::Search(id.clone()),
        }
    }

    /// The endpoint this reference belongs to, `None` for any other kind.
    pub fn endpoint_id(&self) -> Option<&EndpointId> {
        match &self.scope {
            Scope::Endpoint(id) => Some(id),
            _ => None,
        }
    }

    /// The search service this reference belongs to, `None` for any other kind.
    pub fn search_id(&self) -> Option<&SearchId> {
        match &self.scope {
            Scope::Search(id) => Some(id),
            _ => None,
        }
    }
}

impl std::fmt::Display for CredentialRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.scope {
            Scope::Device { device, name } => write!(f, "cred://{device}/{name}"),
            Scope::Endpoint(id) => write!(f, "cred://{ENDPOINT_SCOPE}/{id}"),
            Scope::Search(id) => write!(f, "cred://{SEARCH_SCOPE}/{id}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagSnapshot {
    pub id: TagId,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSnapshot {
    pub id: DeviceId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_no: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub software_version: Option<String>,
    #[serde(default)]
    pub tags: Vec<TagSnapshot>,
}

/// How a connection was set up. Only fields the requirements name today
/// (F-SER-02, F-SSH-01); later tasks add optional fields without a new version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectionConfig {
    Serial {
        port: String,
        baud: u32,
        data_bits: u8,
        parity: String,
        stop_bits: String,
        flow: String,
    },
    Ssh {
        host: String,
        port: u16,
        user: String,
        auth: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionSnapshot {
    pub id: ConnectionId,
    /// Name shown to the user at the time, such as `COM5` (ADR-0038).
    pub display_name: String,
    pub config: ConnectionConfig,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "credential_ref_text"
    )]
    pub credential_ref: Option<CredentialRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionMeta {
    pub schema_version: u32,
    pub serux_version: String,
    pub session_id: SessionId,
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    pub device: DeviceSnapshot,
    #[serde(default)]
    pub connections: Vec<ConnectionSnapshot>,
}

mod credential_ref_text {
    use super::CredentialRef;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &Option<CredentialRef>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(r) => s.serialize_some(&r.to_string()),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<CredentialRef>, D::Error> {
        Option::<String>::deserialize(d)?
            .map(|text| CredentialRef::parse(&text).map_err(serde::de::Error::custom))
            .transpose()
    }
}

/// Write `meta.json` into `session_dir`. Written to a temporary file and then
/// renamed, so a crash never leaves a half-written `meta.json`.
pub fn write_meta(session_dir: &Path, meta: &SessionMeta) -> Result<(), StoreError> {
    let text =
        serde_json::to_string_pretty(meta).map_err(|e| StoreError::InvalidMeta(e.to_string()))?;
    let tmp = session_dir.join(format!("{META_FILE}.tmp"));
    let target = session_dir.join(META_FILE);
    std::fs::write(&tmp, text)?;
    if let Err(e) = std::fs::rename(&tmp, &target) {
        // Do not leave the temporary file behind when the rename fails.
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Read `meta.json`. Unknown fields are ignored, so a file written by a newer
/// Serux with extra fields still loads. A newer `schema_version` is refused.
pub fn read_meta(session_dir: &Path) -> Result<SessionMeta, StoreError> {
    let text = std::fs::read_to_string(session_dir.join(META_FILE))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| StoreError::InvalidMeta(e.to_string()))?;
    // Check the version before the full parse: a newer file may have a shape
    // this code cannot read, and the useful error is "too new", not a field name.
    let found = value
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| StoreError::InvalidMeta("schema_version is missing".into()))?;
    if found > u64::from(SCHEMA_VERSION) {
        return Err(StoreError::UnsupportedSchema {
            file: META_FILE.to_owned(),
            found: u32::try_from(found).unwrap_or(u32::MAX),
            supported: SCHEMA_VERSION,
        });
    }
    serde_json::from_value(value).map_err(|e| StoreError::InvalidMeta(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use time::macros::datetime;

    fn meta() -> SessionMeta {
        SessionMeta {
            schema_version: SCHEMA_VERSION,
            serux_version: "0.1.0".into(),
            session_id: SessionId::new("a1b2c3").unwrap(),
            started_at: datetime!(2026-11-17 13:04:05 UTC),
            device: DeviceSnapshot {
                id: DeviceId::new("thor-a").unwrap(),
                name: "Thor A".into(),
                model_no: Some("N60".into()),
                software_version: Some("JetPack 7.1".into()),
                tags: vec![TagSnapshot {
                    id: TagId::new("acme").unwrap(),
                    name: "ACME".into(),
                }],
            },
            connections: vec![
                ConnectionSnapshot {
                    id: "com:thor-a-debug".parse().unwrap(),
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
                },
                ConnectionSnapshot {
                    id: "ssh:thor-a".parse().unwrap(),
                    display_name: "10.0.0.5".into(),
                    config: ConnectionConfig::Ssh {
                        host: "10.0.0.5".into(),
                        port: 22,
                        user: "nvidia".into(),
                        auth: "password".into(),
                    },
                    credential_ref: Some(CredentialRef::parse("cred://thor-a/ssh-login").unwrap()),
                },
            ],
        }
    }

    #[test]
    fn credential_ref_parses_and_rejects_bad_text() {
        let r = CredentialRef::parse("cred://thor-a/ssh-login").unwrap();

        assert_eq!(r.to_string(), "cred://thor-a/ssh-login");
        for bad in [
            "",
            "cred://",
            "cred://thor-a",
            "cred://thor-a/",
            "cred:///x",
            "http://thor-a/x",
            "cred://Thor/x",
            "cred://thor-a/a b",
            "cred://thor-a/x/y",
        ] {
            assert!(
                matches!(
                    CredentialRef::parse(bad),
                    Err(StoreError::InvalidCredentialRef(_))
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn written_meta_reads_back_identically() {
        let dir = TempDir::new();
        write_meta(dir.path(), &meta()).unwrap();

        assert_eq!(read_meta(dir.path()).unwrap(), meta());
    }

    #[test]
    fn the_file_holds_the_documented_top_level_fields() {
        let dir = TempDir::new();
        write_meta(dir.path(), &meta()).unwrap();
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path().join(META_FILE)).unwrap())
                .unwrap();

        assert_eq!(json["schema_version"], 1);
        assert_eq!(json["serux_version"], "0.1.0");
        assert_eq!(json["device"]["id"], "thor-a");
        assert_eq!(json["device"]["model_no"], "N60");
        assert_eq!(json["device"]["software_version"], "JetPack 7.1");
        assert_eq!(json["device"]["tags"][0]["id"], "acme");
        assert_eq!(json["device"]["tags"][0]["name"], "ACME");
        assert_eq!(
            json["connections"][1]["credential_ref"],
            "cred://thor-a/ssh-login"
        );
    }

    #[test]
    fn no_credential_value_can_appear_in_the_file() {
        // Only the reference is stored. Nothing named like a secret is written.
        let dir = TempDir::new();
        write_meta(dir.path(), &meta()).unwrap();
        let text = std::fs::read_to_string(dir.path().join(META_FILE))
            .unwrap()
            .to_lowercase();

        for word in [
            "password\":",
            "passphrase",
            "secret",
            "private_key",
            "token",
        ] {
            assert!(!text.contains(word), "{word} must not be in meta.json");
        }
        assert!(text.contains("cred://thor-a/ssh-login"));
    }

    #[test]
    fn unknown_fields_are_ignored_on_read() {
        let dir = TempDir::new();
        let mut json = serde_json::to_value(meta()).unwrap();
        json["added_in_a_later_version"] = serde_json::json!({"x": 1});
        json["device"]["platform"] = serde_json::json!("jetson-thor");
        json["connections"][0]["extra"] = serde_json::json!(true);
        std::fs::write(dir.path().join(META_FILE), json.to_string()).unwrap();

        assert_eq!(read_meta(dir.path()).unwrap(), meta());
    }

    #[test]
    fn optional_device_fields_may_be_missing() {
        let dir = TempDir::new();
        let mut m = meta();
        m.device.model_no = None;
        m.device.software_version = None;
        m.device.tags.clear();
        m.connections.clear();
        write_meta(dir.path(), &m).unwrap();

        let text = std::fs::read_to_string(dir.path().join(META_FILE)).unwrap();
        assert!(!text.contains("model_no"));
        assert_eq!(read_meta(dir.path()).unwrap(), m);
    }

    #[test]
    fn a_newer_schema_version_is_refused_not_guessed() {
        let dir = TempDir::new();
        let mut json = serde_json::to_value(meta()).unwrap();
        json["schema_version"] = serde_json::json!(2);
        std::fs::write(dir.path().join(META_FILE), json.to_string()).unwrap();

        assert!(matches!(
            read_meta(dir.path()),
            Err(StoreError::UnsupportedSchema {
                found: 2,
                supported: 1,
                ..
            })
        ));
    }

    #[test]
    fn broken_or_incomplete_files_are_errors_not_panics() {
        let dir = TempDir::new();
        let cases = ["", "not json", "{}", "{\"schema_version\":1}", "[1,2,3]"];
        for text in cases {
            std::fs::write(dir.path().join(META_FILE), text).unwrap();

            assert!(
                matches!(read_meta(dir.path()), Err(StoreError::InvalidMeta(_))),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_missing_file_is_an_io_error() {
        let dir = TempDir::new();

        assert!(matches!(read_meta(dir.path()), Err(StoreError::Io(_))));
    }

    #[test]
    fn rewriting_replaces_the_file_and_leaves_no_temporary_file_behind() {
        let dir = TempDir::new();
        write_meta(dir.path(), &meta()).unwrap();
        let mut changed = meta();
        changed.device.name = "Renamed".into();
        write_meta(dir.path(), &changed).unwrap();

        assert_eq!(read_meta(dir.path()).unwrap().device.name, "Renamed");
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, [META_FILE]);
    }

    #[test]
    fn writing_into_a_missing_folder_is_an_io_error() {
        let dir = TempDir::new();

        assert!(matches!(
            write_meta(&dir.path().join("nope"), &meta()),
            Err(StoreError::Io(_))
        ));
    }
}
