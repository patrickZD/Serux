//! Session directories (DESIGN.md 4.13):
//! `<SERUX_HOME>/sessions/<YYYYMMDD-HHMMSS>-<device-slug>-<short-id>/`.
//!
//! The name format is written to disk and does not change once released.

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use serux_types::ids::{ConnectionId, DeviceId, SessionId};
use time::OffsetDateTime;

use crate::StoreError;

/// Folder under `<SERUX_HOME>` that holds all session directories.
pub const SESSIONS_DIR: &str = "sessions";
/// Length of the random `<short-id>` part.
pub const SHORT_ID_LEN: usize = 6;

/// A parsed session directory name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SessionName {
    stamp: String,
    device: DeviceId,
    id: SessionId,
}

impl SessionName {
    pub fn device(&self) -> &DeviceId {
        &self.device
    }

    pub fn id(&self) -> &SessionId {
        &self.id
    }

    /// The time in the name as (year, month, day, hour, minute, second). The
    /// name was checked when it was parsed, so these are a real date and time.
    pub fn parts(&self) -> (i32, u8, u8, u8, u8, u8) {
        let num = |from: usize, to: usize| self.stamp[from..to].parse::<u32>().unwrap_or(0);
        (
            i32::try_from(num(0, 4)).unwrap_or(0),
            u8::try_from(num(4, 6)).unwrap_or(0),
            u8::try_from(num(6, 8)).unwrap_or(0),
            u8::try_from(num(9, 11)).unwrap_or(0),
            u8::try_from(num(11, 13)).unwrap_or(0),
            u8::try_from(num(13, 15)).unwrap_or(0),
        )
    }
}

impl fmt::Display for SessionName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}-{}", self.stamp, self.device, self.id)
    }
}

impl FromStr for SessionName {
    type Err = StoreError;

    fn from_str(s: &str) -> Result<Self, StoreError> {
        let invalid = || StoreError::InvalidSessionName(s.to_owned());
        // ASCII only, so the byte slicing below cannot split a character.
        if !s.is_ascii() || s.len() < STAMP_LEN + 1 + 1 + 1 + SHORT_ID_LEN {
            return Err(invalid());
        }
        let (stamp, rest) = s.split_at(STAMP_LEN);
        let rest = rest.strip_prefix('-').ok_or_else(invalid)?;
        if !valid_stamp(stamp) {
            return Err(invalid());
        }
        // `<device-slug>-<short-id>`: the id is the fixed-length tail, so the
        // device slug may itself contain hyphens.
        let split = rest
            .len()
            .checked_sub(SHORT_ID_LEN + 1)
            .ok_or_else(invalid)?;
        let (device, id) = rest.split_at(split);
        let id = id.strip_prefix('-').ok_or_else(invalid)?;
        Ok(SessionName {
            stamp: stamp.to_owned(),
            device: DeviceId::new(device).map_err(|_| invalid())?,
            id: SessionId::new(id).map_err(|_| invalid())?,
        })
    }
}

/// Length of `YYYYMMDD-HHMMSS`.
const STAMP_LEN: usize = 15;

/// `YYYYMMDD-HHMMSS` with a real calendar date and a real time of day.
fn valid_stamp(stamp: &str) -> bool {
    let bytes = stamp.as_bytes();
    let digits_ok = bytes.len() == STAMP_LEN
        && bytes.iter().enumerate().all(|(i, b)| {
            if i == 8 {
                *b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    if !digits_ok {
        return false;
    }
    let num = |from: usize, to: usize| stamp[from..to].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day)) = (num(0, 4), num(4, 6), num(6, 8)) else {
        return false;
    };
    let (Some(hour), Some(minute), Some(second)) = (num(9, 11), num(11, 13), num(13, 15)) else {
        return false;
    };
    let date_ok = u8::try_from(month)
        .ok()
        .and_then(|m| time::Month::try_from(m).ok())
        .and_then(|m| time::Date::from_calendar_date(year as i32, m, day as u8).ok())
        .is_some();
    date_ok && hour < 24 && minute < 60 && second < 60
}

const MAX_CREATE_TRIES: u32 = 20;

/// `YYYYMMDD-HHMMSS` of `now`, in the offset `now` carries.
fn format_stamp(now: OffsetDateTime) -> String {
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

/// Six lowercase letters and digits. `RandomState` is seeded by the operating
/// system, which is enough for a name that only has to avoid clashes.
fn random_short_id() -> String {
    use std::hash::{BuildHasher, Hasher};

    const ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    let mut n = hasher.finish();
    let mut out = String::with_capacity(SHORT_ID_LEN);
    for _ in 0..SHORT_ID_LEN {
        out.push(char::from(ALPHABET[(n % 36) as usize]));
        n /= 36;
    }
    out
}

/// A session directory that exists on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionDir {
    pub name: SessionName,
    pub path: PathBuf,
}

/// Create a new session directory for `device`. `now` is written as given,
/// so the caller chooses UTC or local time.
pub fn create(
    home: &Path,
    device: &DeviceId,
    now: OffsetDateTime,
) -> Result<SessionDir, StoreError> {
    let root = home.join(SESSIONS_DIR);
    std::fs::create_dir_all(&root)?;
    let stamp = format_stamp(now);
    // `create_dir` fails when the name exists, so a clash is retried with a
    // new short id instead of reusing another session's directory.
    for _ in 0..MAX_CREATE_TRIES {
        let id = SessionId::new(&random_short_id())
            .map_err(|e| StoreError::InvalidSessionName(format!("generated id rejected: {e}")))?;
        let name = SessionName {
            stamp: stamp.clone(),
            device: device.clone(),
            id,
        };
        let path = root.join(name.to_string());
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(SessionDir { name, path }),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(StoreError::Io(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not find an unused session directory name",
    )))
}

/// All session directories, oldest first. Entries that do not follow the
/// naming rule are skipped, and a missing `sessions/` folder is an empty list.
pub fn list(home: &Path) -> Result<Vec<SessionDir>, StoreError> {
    let root = home.join(SESSIONS_DIR);
    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let Some(text) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if let Ok(name) = text.parse::<SessionName>() {
            found.push(SessionDir {
                name,
                path: entry.path(),
            });
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

/// Open one session by directory name. The name is validated first, so it
/// cannot point outside `sessions/`.
pub fn open(home: &Path, name: &str) -> Result<SessionDir, StoreError> {
    // Parsing first guarantees the name has no separators or `..`.
    let parsed: SessionName = name.parse()?;
    let path = home.join(SESSIONS_DIR).join(parsed.to_string());
    if !path.is_dir() {
        return Err(StoreError::SessionNotFound(name.to_owned()));
    }
    Ok(SessionDir { name: parsed, path })
}

/// File name of a connection's byte log. The `:` of the connection ID becomes
/// `-` because Windows file names cannot contain it.
pub fn conn_log_file_name(id: &ConnectionId) -> String {
    format!("conn-{}-{}.jsonl", id.kind().as_str(), id.slug())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;
    use time::macros::datetime;

    fn thor() -> DeviceId {
        DeviceId::new("thor-a").unwrap()
    }

    fn now() -> OffsetDateTime {
        datetime!(2026-11-17 13:04:05 UTC)
    }

    #[test]
    fn name_parses_and_prints_back_unchanged() {
        let text = "20261117-130405-thor-a-k3x9q2";
        let name: SessionName = text.parse().unwrap();

        assert_eq!(name.device().as_str(), "thor-a");
        assert_eq!(name.id().as_str(), "k3x9q2");
        assert_eq!(name.to_string(), text);
    }

    #[test]
    fn name_rejects_malformed_input() {
        let bad = [
            "",
            "..",
            "../x",
            "20261117-130405-thor",
            "20261117-130405--k3x9q2",
            "2026111-130405-thor-k3x9q2",
            "20261317-130405-thor-k3x9q2",
            "20261117-250405-thor-k3x9q2",
            "20261117-130405-Thor-k3x9q2",
            "20261117-130405-thor-k3x9q",
            "20261117-130405-thor-k3x9q22",
            "20261117-130405-a/b-k3x9q2",
            "20261117-130405-a\\b-k3x9q2",
            "设备-20261117-130405-thor-k3x9q2",
        ];
        for name in bad {
            assert!(
                matches!(
                    name.parse::<SessionName>(),
                    Err(StoreError::InvalidSessionName(_))
                ),
                "{name:?}"
            );
        }
    }

    #[test]
    fn create_makes_a_named_directory_under_sessions() {
        let home = TempDir::new();
        let dir = create(home.path(), &thor(), now()).unwrap();

        assert!(dir.path.is_dir());
        assert_eq!(dir.path.parent().unwrap(), home.path().join(SESSIONS_DIR));
        let text = dir.name.to_string();
        assert!(text.starts_with("20261117-130405-thor-a-"), "{text}");
        assert_eq!(dir.name.id().as_str().len(), SHORT_ID_LEN);
        assert_eq!(dir.path.file_name().unwrap().to_str().unwrap(), text);
    }

    #[test]
    fn created_names_are_legal_on_windows() {
        let home = TempDir::new();
        let text = create(home.path(), &thor(), now())
            .unwrap()
            .name
            .to_string();

        assert!(!text.contains(|c| "<>:\"/\\|?*".contains(c)), "{text}");
    }

    #[test]
    fn two_sessions_in_the_same_second_do_not_collide() {
        let home = TempDir::new();
        let mut seen = std::collections::HashSet::new();
        for _ in 0..30 {
            let dir = create(home.path(), &thor(), now()).unwrap();
            assert!(seen.insert(dir.name.to_string()));
        }
    }

    #[test]
    fn list_is_oldest_first_and_skips_foreign_entries() {
        let home = TempDir::new();
        let later = create(home.path(), &thor(), datetime!(2026-11-18 09:00:00 UTC)).unwrap();
        let earlier = create(home.path(), &thor(), now()).unwrap();
        let root = home.path().join(SESSIONS_DIR);
        std::fs::create_dir(root.join("not-a-session")).unwrap();
        std::fs::write(
            root.join("20261117-130405-thor-a-abcdef"),
            b"a file, not a dir",
        )
        .unwrap();

        let names: Vec<_> = list(home.path())
            .unwrap()
            .into_iter()
            .map(|d| d.name)
            .collect();

        assert_eq!(names, vec![earlier.name, later.name]);
    }

    #[test]
    fn list_without_a_sessions_folder_is_empty() {
        let home = TempDir::new();

        assert_eq!(list(home.path()).unwrap(), vec![]);
    }

    #[test]
    fn open_finds_a_created_session() {
        let home = TempDir::new();
        let made = create(home.path(), &thor(), now()).unwrap();

        assert_eq!(open(home.path(), &made.name.to_string()).unwrap(), made);
    }

    #[test]
    fn open_reports_missing_and_rejects_traversal() {
        let home = TempDir::new();

        assert!(matches!(
            open(home.path(), "20261117-130405-thor-a-abcdef"),
            Err(StoreError::SessionNotFound(_))
        ));
        for name in ["../x", "..", "a/b", "..\\x"] {
            assert!(
                matches!(
                    open(home.path(), name),
                    Err(StoreError::InvalidSessionName(_))
                ),
                "{name:?}"
            );
        }
    }

    #[test]
    fn conn_log_name_has_no_colon() {
        let id: ConnectionId = "com:thor-a-debug".parse().unwrap();

        assert_eq!(conn_log_file_name(&id), "conn-com-thor-a-debug.jsonl");
    }
}
