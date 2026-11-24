//! Identifier types. Every ID is validated on construction and on
//! deserialization, so an invalid value cannot exist (ADR-0038).

use std::fmt;
use std::str::FromStr;

/// Longest allowed slug, in characters.
pub const SLUG_MAX_LEN: usize = 32;

/// Words `DeviceId`, `EndpointId` and `SearchId` refuse: `cred://endpoint/<id>`
/// and `cred://search/<id>` are the model endpoint and search service key
/// namespaces (DESIGN.md 4.12), so a device must not take either word.
pub const RESERVED_ID_WORDS: &[&str] = &["endpoint", "search"];

/// True for a word that `DeviceId`, `EndpointId` and `SearchId` refuse.
pub fn is_reserved_id_word(word: &str) -> bool {
    RESERVED_ID_WORDS.contains(&word)
}

/// Why an identifier was rejected. Never panics on bad input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdError {
    Empty,
    TooLong {
        len: usize,
    },
    InvalidChar {
        ch: char,
        index: usize,
    },
    UnknownKind(String),
    MissingSeparator,
    /// A word kept for Serux itself, such as `endpoint` (DESIGN.md 4.12).
    Reserved(String),
}

impl fmt::Display for IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IdError::Empty => write!(f, "identifier is empty"),
            IdError::TooLong { len } => {
                write!(
                    f,
                    "identifier is {len} characters, the limit is {SLUG_MAX_LEN}"
                )
            }
            IdError::InvalidChar { ch, index } => {
                write!(f, "character {ch:?} at position {index} is not allowed")
            }
            IdError::UnknownKind(kind) => write!(f, "unknown connection kind {kind:?}"),
            IdError::MissingSeparator => write!(f, "connection id must look like <kind>:<slug>"),
            IdError::Reserved(word) => {
                write!(f, "{word:?} is reserved and cannot be used as an id")
            }
        }
    }
}

impl std::error::Error for IdError {}

/// Check the slug rule: lowercase letters, digits and hyphens, 1 to 32 chars.
pub fn validate_slug(s: &str) -> Result<(), IdError> {
    if s.is_empty() {
        return Err(IdError::Empty);
    }
    let len = s.chars().count();
    if len > SLUG_MAX_LEN {
        return Err(IdError::TooLong { len });
    }
    for (index, ch) in s.chars().enumerate() {
        if !(ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-') {
            return Err(IdError::InvalidChar { ch, index });
        }
    }
    Ok(())
}

macro_rules! slug_id {
    ($(#[$doc:meta])* $name:ident) => {
        slug_id!($(#[$doc])* $name, false);
    };
    ($(#[$doc:meta])* $name:ident, $reserved:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(String);

        impl $name {
            pub fn new(value: &str) -> Result<Self, IdError> {
                validate_slug(value)?;
                // Words kept for Serux itself, checked on every way in.
                if $reserved && is_reserved_id_word(value) {
                    return Err(IdError::Reserved(value.to_owned()));
                }
                Ok(Self(value.to_owned()))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl FromStr for $name {
            type Err = IdError;

            fn from_str(s: &str) -> Result<Self, IdError> {
                Self::new(s)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let raw = String::deserialize(deserializer)?;
                Self::new(&raw).map_err(serde::de::Error::custom)
            }
        }
    };
}

slug_id!(
    /// One recording session. Also the `<short-id>` part of the session directory name.
    SessionId
);
slug_id!(
    /// One device profile. `endpoint` is reserved: `cred://endpoint/<id>` names a
    /// model endpoint key, so a device with that id would share its namespace.
    DeviceId,
    true
);
slug_id!(
    /// One model endpoint in `endpoints.toml`. `endpoint` is reserved for the
    /// same reason as for `DeviceId`.
    EndpointId,
    true
);
slug_id!(
    /// One search service in `search.toml` (DESIGN.md 4.10.4, ADR-0044). `search`
    /// is reserved for the same reason as for `DeviceId`.
    SearchId,
    true
);
slug_id!(
    /// One customer tag in `tags.json` (ADR-0041).
    TagId
);

/// Transport of a connection. A local terminal is not a connection, so `pty` is
/// not a kind: it has its own `LocalShellId` (ADR-0049, DESIGN.md 4.17.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ConnectionKind {
    Com,
    Ssh,
}

impl ConnectionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ConnectionKind::Com => "com",
            ConnectionKind::Ssh => "ssh",
        }
    }
}

/// `<kind>:<slug>`, written into audit events, tool arguments and session logs.
/// The format is fixed once written to disk (ADR-0038).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnectionId {
    kind: ConnectionKind,
    slug: String,
}

impl ConnectionId {
    pub fn new(kind: ConnectionKind, slug: &str) -> Result<Self, IdError> {
        validate_slug(slug)?;
        Ok(Self {
            kind,
            slug: slug.to_owned(),
        })
    }

    pub fn kind(&self) -> ConnectionKind {
        self.kind
    }

    pub fn slug(&self) -> &str {
        &self.slug
    }
}

impl FromStr for ConnectionId {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, IdError> {
        let (kind, slug) = s.split_once(':').ok_or(IdError::MissingSeparator)?;
        let kind = match kind {
            "com" => ConnectionKind::Com,
            "ssh" => ConnectionKind::Ssh,
            other => return Err(IdError::UnknownKind(other.to_owned())),
        };
        Self::new(kind, slug)
    }
}

impl fmt::Display for ConnectionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind.as_str(), self.slug)
    }
}

impl serde::Serialize for ConnectionId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for ConnectionId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(serde::de::Error::custom)
    }
}

/// One local terminal, `pty:<slug>` (ADR-0049 Q3, DESIGN.md 4.17.3).
///
/// A different type from `ConnectionId` on purpose. Every path the AI reads a
/// terminal through takes a `ConnectionId`, which refuses `pty:`, so a local
/// terminal's id cannot be passed to it: the isolation of RL-20 is in the type,
/// not in a check at run time.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LocalShellId {
    slug: String,
}

impl LocalShellId {
    pub fn new(slug: &str) -> Result<Self, IdError> {
        validate_slug(slug)?;
        Ok(Self {
            slug: slug.to_owned(),
        })
    }

    pub fn slug(&self) -> &str {
        &self.slug
    }
}

impl FromStr for LocalShellId {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, IdError> {
        let (kind, slug) = s.split_once(':').ok_or(IdError::MissingSeparator)?;
        if kind != "pty" {
            return Err(IdError::UnknownKind(kind.to_owned()));
        }
        Self::new(slug)
    }
}

impl fmt::Display for LocalShellId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "pty:{}", self.slug)
    }
}

impl serde::Serialize for LocalShellId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for LocalShellId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_accepts_valid_values() {
        for ok in ["a", "thor-a-debug", "0", "a-1-b", &"x".repeat(32)] {
            assert_eq!(validate_slug(ok), Ok(()), "{ok}");
        }
    }

    #[test]
    fn slug_rejects_invalid_values() {
        let long = "x".repeat(33);
        let cases: [(&str, IdError); 7] = [
            ("", IdError::Empty),
            (&long, IdError::TooLong { len: 33 }),
            ("Thor", IdError::InvalidChar { ch: 'T', index: 0 }),
            ("a_b", IdError::InvalidChar { ch: '_', index: 1 }),
            ("a b", IdError::InvalidChar { ch: ' ', index: 1 }),
            ("a:b", IdError::InvalidChar { ch: ':', index: 1 }),
            (
                "设备",
                IdError::InvalidChar {
                    ch: '设', index: 0
                },
            ),
        ];
        for (input, want) in cases {
            assert_eq!(validate_slug(input), Err(want), "{input}");
        }
    }

    #[test]
    fn slug_length_counts_characters_not_bytes() {
        // 33 multibyte chars must report the character count and not panic.
        let s = "设".repeat(33);

        assert!(validate_slug(&s).is_err());
    }

    #[test]
    fn plain_ids_validate_and_round_trip_through_strings() {
        let session = SessionId::new("a1b2c3").unwrap();
        let device = DeviceId::from_str("thor-a").unwrap();
        let tag = TagId::new("acme").unwrap();

        assert_eq!(session.as_str(), "a1b2c3");
        assert_eq!(device.to_string(), "thor-a");
        assert_eq!(tag, TagId::from_str(&tag.to_string()).unwrap());
        assert_eq!(
            SessionId::new("Bad"),
            Err(IdError::InvalidChar { ch: 'B', index: 0 })
        );
        assert_eq!(DeviceId::new(""), Err(IdError::Empty));
        assert!(matches!(
            TagId::new(&"x".repeat(40)),
            Err(IdError::TooLong { len: 40 })
        ));
    }

    #[test]
    fn connection_id_parses_kind_and_slug() {
        let id: ConnectionId = "com:thor-a-debug".parse().unwrap();

        assert_eq!(id.kind(), ConnectionKind::Com);
        assert_eq!(id.slug(), "thor-a-debug");
        assert_eq!(id.to_string(), "com:thor-a-debug");
        assert_eq!(
            "ssh:thor-a".parse::<ConnectionId>().unwrap().kind(),
            ConnectionKind::Ssh
        );
    }

    #[test]
    fn connection_id_rejects_bad_input_without_panicking() {
        let long = format!("com:{}", "x".repeat(33));
        let cases: [(&str, IdError); 8] = [
            ("", IdError::MissingSeparator),
            ("com", IdError::MissingSeparator),
            ("pty:local-pwsh", IdError::UnknownKind("pty".into())),
            ("COM:thor", IdError::UnknownKind("COM".into())),
            ("udp:thor", IdError::UnknownKind("udp".into())),
            ("com:", IdError::Empty),
            ("com:Thor", IdError::InvalidChar { ch: 'T', index: 0 }),
            (&long, IdError::TooLong { len: 33 }),
        ];
        for (input, want) in cases {
            assert_eq!(input.parse::<ConnectionId>(), Err(want), "{input:?}");
        }
    }

    #[test]
    fn connection_id_splits_only_at_the_first_colon() {
        // The second colon lands in the slug and is rejected there.
        assert_eq!(
            "com:a:b".parse::<ConnectionId>(),
            Err(IdError::InvalidChar { ch: ':', index: 1 })
        );
    }

    #[test]
    fn ids_serialize_as_plain_strings_and_validate_on_read() {
        let conn: ConnectionId = "ssh:thor-a".parse().unwrap();
        let json = serde_json::to_string(&conn).unwrap();

        assert_eq!(json, "\"ssh:thor-a\"");
        assert_eq!(serde_json::from_str::<ConnectionId>(&json).unwrap(), conn);
        assert!(serde_json::from_str::<ConnectionId>("\"pty:x\"").is_err());
        assert_eq!(
            serde_json::to_string(&SessionId::new("s1").unwrap()).unwrap(),
            "\"s1\""
        );
        assert!(serde_json::from_str::<DeviceId>("\"Bad Id\"").is_err());
    }

    #[test]
    fn endpoint_is_reserved_so_a_device_cannot_use_a_model_key_namespace() {
        assert_eq!(
            DeviceId::new("endpoint"),
            Err(IdError::Reserved("endpoint".into()))
        );
        assert_eq!(
            EndpointId::new("endpoint"),
            Err(IdError::Reserved("endpoint".into()))
        );
        // Only the exact word is reserved.
        assert!(DeviceId::new("endpoints").is_ok());
        assert!(DeviceId::new("my-endpoint").is_ok());
        assert!(EndpointId::new("vllm-lab").is_ok());
    }

    #[test]
    fn the_reserved_word_is_refused_when_reading_a_file_too() {
        let device: Result<DeviceId, _> = serde_json::from_str("\"endpoint\"");
        assert!(device.is_err());
        let endpoint: Result<EndpointId, _> = serde_json::from_str("\"endpoint\"");
        assert!(endpoint.is_err());
    }

    #[test]
    fn search_is_reserved_for_devices_endpoints_and_search_services() {
        let word = "search";
        assert_eq!(DeviceId::new(word), Err(IdError::Reserved(word.into())));
        assert_eq!(EndpointId::new(word), Err(IdError::Reserved(word.into())));
        assert_eq!(SearchId::new(word), Err(IdError::Reserved(word.into())));
        assert!(SearchId::new("searxng-lab").is_ok());
        assert!(SearchId::new("searches").is_ok());
        assert!(serde_json::from_str::<SearchId>("\"search\"").is_err());
        assert!(SearchId::new("endpoint").is_err());
    }

    #[test]
    fn other_ids_do_not_reserve_the_word() {
        assert!(SessionId::new("endpoint").is_ok());
        assert!(TagId::new("endpoint").is_ok());
    }

    // ADR-0049 Q3: a local terminal has its own id type, so an AI read path
    // that takes a `ConnectionId` cannot be handed one.

    #[test]
    fn a_local_shell_id_is_pty_and_a_slug() {
        let id: LocalShellId = "pty:local-pwsh".parse().unwrap();
        assert_eq!(id.slug(), "local-pwsh");
        assert_eq!(id.to_string(), "pty:local-pwsh");
    }

    #[test]
    fn a_local_shell_id_refuses_every_other_kind_and_bad_slugs() {
        let long = format!("pty:{}", "x".repeat(33));
        let cases: [(&str, IdError); 7] = [
            ("", IdError::MissingSeparator),
            ("local-pwsh", IdError::MissingSeparator),
            ("com:thor", IdError::UnknownKind("com".into())),
            ("ssh:thor", IdError::UnknownKind("ssh".into())),
            ("pty:", IdError::Empty),
            ("pty:Local", IdError::InvalidChar { ch: 'L', index: 0 }),
            (&long, IdError::TooLong { len: 33 }),
        ];
        for (input, want) in cases {
            assert_eq!(input.parse::<LocalShellId>(), Err(want), "{input:?}");
        }
    }

    #[test]
    fn the_two_id_types_never_accept_each_others_text() {
        assert!("pty:local-pwsh".parse::<ConnectionId>().is_err());
        assert!("com:thor".parse::<LocalShellId>().is_err());
        assert!(serde_json::from_str::<ConnectionId>("\"pty:local-pwsh\"").is_err());
    }

    #[test]
    fn a_local_shell_id_serializes_as_a_plain_string() {
        let id: LocalShellId = "pty:local-cmd-2".parse().unwrap();
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"pty:local-cmd-2\"");
        assert_eq!(serde_json::from_str::<LocalShellId>(&json).unwrap(), id);
        assert!(serde_json::from_str::<LocalShellId>("\"com:x\"").is_err());
    }
}
