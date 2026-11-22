//! Conversation directories: `<SERUX_HOME>/conversations/<id>/` with `meta.json`
//! (DESIGN.md 4.9.13, AC-92). `chat.jsonl` and `events.jsonl` live next to it
//! and are written elsewhere; this module never touches them.
//!
//! The directory is fixed under the home and does not follow
//! `storage.sessions_dir`. A conversation belongs to no device and no session.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serux_types::ids::DeviceId;
use time::{OffsetDateTime, UtcOffset};

use crate::json_file::{read_json, write_json};
use crate::StoreError;

/// Folder under `<SERUX_HOME>` that holds all conversations.
pub const CONVERSATIONS_DIR: &str = "conversations";
/// File name of the summary inside a conversation directory.
pub const META_FILE: &str = "meta.json";
/// File name of the redacted request and answer log.
pub const CHAT_FILE: &str = "chat.jsonl";
/// Format version written today.
pub const META_SCHEMA_VERSION: u32 = 1;
/// A conversation remembers at most this many devices.
pub const MAX_DEVICE_IDS: usize = 20;
/// The title keeps this many characters of the first message.
pub const TITLE_MAX_CHARS: usize = 60;
/// How often a clashing directory name is retried with a new suffix.
pub const MAX_CREATE_TRIES: u32 = 8;

/// `<home>/conversations`.
pub fn conversations_root(home: &Path) -> PathBuf {
    home.join(CONVERSATIONS_DIR)
}

/// `YYYYMMDD-HHMMSS-<4 lowercase hex>`, nothing else. The window sends ids, never
/// paths, and this is checked before an id is joined to a path (DESIGN.md 4.9.13).
pub fn is_valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 20
        && b[8] == b'-'
        && b[15] == b'-'
        && b[..8].iter().all(u8::is_ascii_digit)
        && b[9..15].iter().all(u8::is_ascii_digit)
        && b[16..]
            .iter()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c))
}

/// The moment an id says the conversation was created (UTC). `None` when the
/// text is not an id or names no real date.
pub fn id_time(id: &str) -> Option<OffsetDateTime> {
    if !is_valid_id(id) {
        return None;
    }
    let num = |from: usize, to: usize| id[from..to].parse::<u32>().ok();
    let month = time::Month::try_from(u8::try_from(num(4, 6)?).ok()?).ok()?;
    let date = time::Date::from_calendar_date(
        i32::try_from(num(0, 4)?).ok()?,
        month,
        u8::try_from(num(6, 8)?).ok()?,
    )
    .ok()?;
    let clock = time::Time::from_hms(
        u8::try_from(num(9, 11)?).ok()?,
        u8::try_from(num(11, 13)?).ok()?,
        u8::try_from(num(13, 15)?).ok()?,
    )
    .ok()?;
    Some(time::PrimitiveDateTime::new(date, clock).assume_utc())
}

/// Every directory under `conversations/` that is a conversation: a real
/// directory (a link is never followed) whose name is an id. Unsorted.
pub fn all_ids(home: &Path) -> Result<Vec<String>, StoreError> {
    let reader = match std::fs::read_dir(conversations_root(home)) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut ids = Vec::new();
    for entry in reader {
        let entry = entry?;
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if let (true, Ok(name)) = (is_dir, entry.file_name().into_string()) {
            if is_valid_id(&name) {
                ids.push(name);
            }
        }
    }
    Ok(ids)
}

/// The directory of a conversation, after the id is checked.
pub fn conversation_path(home: &Path, id: &str) -> Result<PathBuf, StoreError> {
    if !is_valid_id(id) {
        return Err(StoreError::InvalidInput("conversation id".to_owned()));
    }
    Ok(conversations_root(home).join(id))
}

/// Where a conversation came from when a damaged `chat.jsonl` forced a fork.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumedFrom {
    pub id: String,
    pub line: u64,
}

/// `meta.json`. Written after every turn; resume reads `chat.jsonl`, not this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationMeta {
    pub schema_version: u32,
    pub id: String,
    /// Redacted first message, shortened; empty when only reference cards were sent.
    pub title: String,
    pub device_ids: Vec<DeviceId>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    #[serde(default)]
    pub last_endpoint_id: Option<String>,
    #[serde(default)]
    pub last_model: Option<String>,
    pub turns: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_from: Option<ResumedFrom>,
}

impl ConversationMeta {
    pub fn new(id: &str, now: OffsetDateTime) -> Self {
        Self {
            schema_version: META_SCHEMA_VERSION,
            id: id.to_owned(),
            title: String::new(),
            device_ids: Vec::new(),
            created_at: now,
            updated_at: now,
            last_endpoint_id: None,
            last_model: None,
            turns: 0,
            resumed_from: None,
        }
    }

    /// Remember a device in order of first appearance, without repeats, up to
    /// `MAX_DEVICE_IDS`. Returns whether the list changed.
    pub fn add_device(&mut self, device: &DeviceId) -> bool {
        if self.device_ids.len() >= MAX_DEVICE_IDS || self.device_ids.contains(device) {
            return false;
        }
        self.device_ids.push(device.clone());
        true
    }
}

/// A new conversation directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationDir {
    pub id: String,
    pub path: PathBuf,
}

/// Create the directory and its first `meta.json` (`turns` 0).
pub fn create(home: &Path, now: OffsetDateTime) -> Result<ConversationDir, StoreError> {
    create_with(home, now, &mut random_suffix)
}

/// A new id (`YYYYMMDD-HHMMSS-<4 hex>`, UTC). Nothing is created.
pub fn new_id(now: OffsetDateTime) -> String {
    format!("{}-{:04x}", format_stamp(now), random_suffix())
}

/// Create the directory for an id handed out earlier by `new_id`. When the name
/// is taken (or not an id at all) a new one is chosen as in `create`, so the
/// returned id may differ from the one asked for.
pub fn create_named(
    home: &Path,
    id: &str,
    now: OffsetDateTime,
) -> Result<ConversationDir, StoreError> {
    if is_valid_id(id) {
        std::fs::create_dir_all(conversations_root(home))?;
        let path = conversations_root(home).join(id);
        match std::fs::create_dir(&path) {
            Ok(()) => return finish_create(id.to_owned(), path, now),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    create(home, now)
}

/// `create` with the suffix source injected, so a clash can be tested.
pub fn create_with(
    home: &Path,
    now: OffsetDateTime,
    suffix: &mut dyn FnMut() -> u16,
) -> Result<ConversationDir, StoreError> {
    let root = conversations_root(home);
    std::fs::create_dir_all(&root)?;
    let stamp = format_stamp(now);
    for _ in 0..MAX_CREATE_TRIES {
        let id = format!("{stamp}-{:04x}", suffix());
        let path = root.join(&id);
        // `create_dir` fails when the name exists: never reuse a directory.
        match std::fs::create_dir(&path) {
            Ok(()) => return finish_create(id, path, now),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(StoreError::Io(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not find an unused conversation directory name",
    )))
}

fn finish_create(
    id: String,
    path: PathBuf,
    now: OffsetDateTime,
) -> Result<ConversationDir, StoreError> {
    if let Err(e) = write_meta(&path, &ConversationMeta::new(&id, now)) {
        // Only our own, still empty directory: `remove_dir` refuses anything else.
        let _ = std::fs::remove_dir(&path);
        return Err(e);
    }
    Ok(ConversationDir { id, path })
}

fn format_stamp(now: OffsetDateTime) -> String {
    let t = now.to_offset(UtcOffset::UTC);
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        t.year(),
        u8::from(t.month()),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

/// Four hex digits. `RandomState` is seeded by the operating system, enough for
/// a suffix that only has to avoid clashes within one second.
fn random_suffix() -> u16 {
    use std::hash::{BuildHasher, Hasher};

    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    // Keeping the low 16 bits is the point.
    (hasher.finish() & 0xffff) as u16
}

/// Write `meta.json` through a temporary file and a rename.
pub fn write_meta(dir: &Path, meta: &ConversationMeta) -> Result<(), StoreError> {
    write_json(&dir.join(META_FILE), meta)
}

/// Read `meta.json`. A newer `schema_version` is `UnsupportedSchema` and the
/// file is left alone. The `id` must equal the directory name.
pub fn read_meta(dir: &Path) -> Result<ConversationMeta, StoreError> {
    let meta: ConversationMeta =
        read_json(&dir.join(META_FILE), META_FILE, META_SCHEMA_VERSION)?
            .ok_or_else(|| StoreError::InvalidMeta("meta.json is missing".to_owned()))?;
    let name = dir.file_name().and_then(|n| n.to_str());
    if name != Some(meta.id.as_str()) {
        return Err(StoreError::InvalidMeta(
            "id does not match the directory".to_owned(),
        ));
    }
    Ok(meta)
}

/// The list title from the first user message. `redacted` must already be
/// redacted (RL-03, RL-08): whitespace becomes single spaces, the first 60
/// characters stay, a cut adds an ellipsis.
pub fn title_from(redacted: &str) -> String {
    let merged = redacted.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = merged.chars();
    let head: String = chars.by_ref().take(TITLE_MAX_CHARS).collect();
    if chars.next().is_some() {
        format!("{head}\u{2026}")
    } else {
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use time::macros::datetime;

    fn now() -> OffsetDateTime {
        datetime!(2026-11-22 15:30:45 UTC)
    }

    fn dev(s: &str) -> DeviceId {
        DeviceId::new(s).unwrap()
    }

    #[test]
    fn an_id_has_the_stamp_and_four_hex_digits_and_sorts_by_time() {
        let home = TempDir::new();
        let a = create_with(home.path(), now(), &mut || 0xa3f9).unwrap();
        let later = datetime!(2026-11-22 15:30:46 UTC);
        let b = create_with(home.path(), later, &mut || 0x0001).unwrap();

        assert_eq!(a.id, "20261122-153045-a3f9");
        assert!(is_valid_id(&a.id) && is_valid_id(&b.id));
        assert!(a.id < b.id);
        assert!(a.path.is_dir());
    }

    #[test]
    fn the_stamp_is_utc_whatever_offset_the_clock_has() {
        let home = TempDir::new();
        let local = datetime!(2026-11-22 23:30:45 +8);

        let dir = create_with(home.path(), local, &mut || 1).unwrap();

        assert_eq!(dir.id, "20261122-153045-0001");
    }

    #[test]
    fn create_writes_a_first_meta_with_no_turns() {
        let home = TempDir::new();
        let dir = create(home.path(), now()).unwrap();

        let meta = read_meta(&dir.path).unwrap();

        assert_eq!(meta.id, dir.id);
        assert_eq!((meta.turns, meta.schema_version), (0, 1));
        assert_eq!(meta.created_at, now());
    }

    #[test]
    fn a_clashing_name_is_retried_with_another_suffix() {
        let home = TempDir::new();
        create_with(home.path(), now(), &mut || 7).unwrap();
        let mut tries = [7_u16, 7, 9].into_iter();

        let second = create_with(home.path(), now(), &mut || tries.next().unwrap()).unwrap();

        assert_eq!(second.id, "20261122-153045-0009");
    }

    #[test]
    fn after_eight_clashes_creation_fails_and_reuses_nothing() {
        let home = TempDir::new();
        let first = create_with(home.path(), now(), &mut || 7).unwrap();
        std::fs::write(first.path.join("chat.jsonl"), "keep\n").unwrap();
        let mut calls = 0;

        let result = create_with(home.path(), now(), &mut || {
            calls += 1;
            7
        });

        assert!(matches!(result, Err(StoreError::Io(_))));
        assert_eq!(calls, MAX_CREATE_TRIES);
        assert_eq!(
            std::fs::read_to_string(first.path.join("chat.jsonl")).unwrap(),
            "keep\n"
        );
    }

    #[test]
    fn bad_ids_are_refused_before_a_path_is_built() {
        let home = TempDir::new();
        for bad in [
            "",
            "..",
            "../x",
            "20261122-153045-a3f",
            "20261122-153045-a3f9a",
            "20261122-153045-A3F9",
            "20261122-153045-g3f9",
            "20261122_153045-a3f9",
            "20261122-153045-a3f9/",
            "2026112-1153045-a3f9",
            "20261122-153045-a3f\\",
        ] {
            assert!(!is_valid_id(bad), "{bad}");
            assert!(conversation_path(home.path(), bad).is_err(), "{bad}");
        }
        assert!(conversation_path(home.path(), "20261122-153045-a3f9").is_ok());
    }

    #[test]
    fn title_rules_follow_the_table() {
        let sixty = "a".repeat(60);
        let cases: [(&str, String); 8] = [
            ("  hello \n\t world  ", "hello world".to_owned()),
            ("", String::new()),
            ("   \n ", String::new()),
            (&sixty, sixty.clone()),
            (&format!("{sixty}b"), format!("{sixty}\u{2026}")),
            (
                &"\u{6c49}".repeat(61),
                format!("{}\u{2026}", "\u{6c49}".repeat(60)),
            ),
            (
                &format!("{}\u{1F600}x", "a".repeat(59)),
                format!("{}\u{1F600}\u{2026}", "a".repeat(59)),
            ),
            ("a  b\r\nc", "a b c".to_owned()),
        ];
        for (input, want) in cases {
            assert_eq!(title_from(input), want, "{input:?}");
        }
    }

    #[test]
    fn meta_round_trips_and_keeps_resumed_from() {
        let home = TempDir::new();
        let dir = create(home.path(), now()).unwrap();
        let mut meta = read_meta(&dir.path).unwrap();
        meta.title = "t".to_owned();
        meta.turns = 3;
        meta.last_endpoint_id = Some("main".to_owned());
        meta.last_model = Some("m1".to_owned());
        meta.add_device(&dev("thor-a"));
        meta.resumed_from = Some(ResumedFrom {
            id: "20261121-000000-0000".to_owned(),
            line: 12,
        });

        write_meta(&dir.path, &meta).unwrap();

        assert_eq!(read_meta(&dir.path).unwrap(), meta);
    }

    #[test]
    fn a_newer_schema_is_unreadable_and_left_untouched() {
        let home = TempDir::new();
        let dir = create(home.path(), now()).unwrap();
        let text = r#"{"schema_version": 2, "anything": true}"#;
        std::fs::write(dir.path.join(META_FILE), text).unwrap();

        let err = read_meta(&dir.path).unwrap_err();

        assert!(matches!(
            err,
            StoreError::UnsupportedSchema { found: 2, .. }
        ));
        assert_eq!(
            std::fs::read_to_string(dir.path.join(META_FILE)).unwrap(),
            text
        );
    }

    #[test]
    fn a_missing_field_or_a_missing_file_or_a_foreign_id_is_invalid() {
        let home = TempDir::new();
        let dir = create(home.path(), now()).unwrap();
        let mut value: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.path.join(META_FILE)).unwrap())
                .unwrap();

        value["id"] = "20260101-000000-0000".into();
        std::fs::write(dir.path.join(META_FILE), value.to_string()).unwrap();
        assert!(matches!(
            read_meta(&dir.path),
            Err(StoreError::InvalidMeta(_))
        ));

        value.as_object_mut().unwrap().remove("turns");
        std::fs::write(dir.path.join(META_FILE), value.to_string()).unwrap();
        assert!(read_meta(&dir.path).is_err());

        std::fs::remove_file(dir.path.join(META_FILE)).unwrap();
        assert!(matches!(
            read_meta(&dir.path),
            Err(StoreError::InvalidMeta(_))
        ));
    }

    #[test]
    fn devices_keep_first_seen_order_without_repeats_and_stop_at_twenty() {
        let mut meta = ConversationMeta::new("20261122-153045-0001", now());

        assert!(meta.add_device(&dev("b")));
        assert!(meta.add_device(&dev("a")));
        assert!(!meta.add_device(&dev("b")));
        for i in 0..30 {
            meta.add_device(&dev(&format!("d{i}")));
        }

        assert_eq!(meta.device_ids.len(), MAX_DEVICE_IDS);
        assert_eq!(meta.device_ids[0], dev("b"));
        assert_eq!(meta.device_ids[1], dev("a"));
    }

    #[test]
    fn a_new_id_is_valid_and_create_named_takes_it_when_free() {
        let home = TempDir::new();
        let now = datetime!(2026-11-22 10:00:00 UTC);
        let id = new_id(now);

        let dir = create_named(home.path(), &id, now).unwrap();

        assert!(is_valid_id(&id));
        assert_eq!(dir.id, id);
        assert!(dir.path.join(META_FILE).is_file());
    }

    #[test]
    fn create_named_moves_to_another_name_when_the_id_is_taken_and_leaves_it_alone() {
        let home = TempDir::new();
        let now = datetime!(2026-11-22 10:00:00 UTC);
        let taken = conversations_root(home.path()).join("20261122-100000-abcd");
        std::fs::create_dir_all(&taken).unwrap();
        std::fs::write(taken.join("chat.jsonl"), "keep").unwrap();

        let dir = create_named(home.path(), "20261122-100000-abcd", now).unwrap();

        assert_ne!(dir.id, "20261122-100000-abcd");
        assert!(is_valid_id(&dir.id));
        assert_eq!(
            std::fs::read_to_string(taken.join("chat.jsonl")).unwrap(),
            "keep"
        );
    }
}
