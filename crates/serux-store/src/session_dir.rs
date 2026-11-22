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
/// The model conversation log inside a session directory (DESIGN.md 4.13).
pub const CHAT_FILE: &str = "chat.jsonl";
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

/// The folder session directories live in: `storage.sessions_dir` from
/// `config.toml` when set, else `<home>/sessions` (DESIGN.md 4.13.1). Read each
/// time, so a change applies to the next session without a restart. A file that
/// cannot be used gives the default, the same as everywhere else in the config.
pub fn sessions_root(home: &Path) -> PathBuf {
    let custom = crate::config::load(home)
        .ok()
        .and_then(|l| l.config.storage.sessions_dir)
        .filter(|d| !d.is_empty());
    match custom {
        Some(dir) => PathBuf::from(dir),
        None => home.join(SESSIONS_DIR),
    }
}

/// Check a folder the person chose for session records (DESIGN.md 4.13.1) and
/// create it when it is missing. The `InvalidInput` text is a code the window
/// translates: `sessionsDir.empty`, `notAbsolute`, `notDirectory`, `symlink`,
/// `cannotCreate`, `notWritable`. Nothing existing in the folder is touched.
pub fn validate_sessions_dir(dir: &str) -> Result<PathBuf, StoreError> {
    let refuse = |code: &str| StoreError::InvalidInput(format!("sessionsDir.{code}"));
    if dir.trim().is_empty() {
        return Err(refuse("empty"));
    }
    let path = PathBuf::from(dir);
    if !path.is_absolute() || dir.chars().any(char::is_control) {
        return Err(refuse("notAbsolute"));
    }
    // A link is refused rather than followed: records must not land somewhere
    // the person did not see in the picker.
    match std::fs::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_symlink() => return Err(refuse("symlink")),
        Ok(m) if !m.is_dir() => return Err(refuse("notDirectory")),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(&path).map_err(|_| refuse("cannotCreate"))?;
        }
        Err(_) => return Err(refuse("cannotCreate")),
    }
    // A probe file is the only reliable test of "writable" across platforms.
    let probe = path.join(format!(".serux-probe-{}", std::process::id()));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(|_| refuse("notWritable"))?;
    std::fs::remove_file(&probe).map_err(|_| refuse("notWritable"))?;
    Ok(path)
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
    let root = sessions_root(home);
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
    let root = sessions_root(home);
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
    let path = sessions_root(home).join(parsed.to_string());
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

    fn choose(home: &Path, dir: &Path) {
        let mut c = crate::config::Config::default();
        c.storage.sessions_dir = Some(dir.to_string_lossy().into_owned());
        crate::config::save(home, &c).unwrap();
    }

    #[test]
    fn the_root_is_the_default_until_a_folder_is_chosen() {
        let home = TempDir::new();
        assert_eq!(sessions_root(home.path()), home.path().join(SESSIONS_DIR));

        let elsewhere = TempDir::new();
        choose(home.path(), elsewhere.path());
        assert_eq!(sessions_root(home.path()), elsewhere.path());
    }

    #[test]
    fn create_list_and_open_all_use_the_chosen_folder_and_leave_old_ones_alone() {
        let home = TempDir::new();
        let old = create(home.path(), &thor(), now()).unwrap();
        std::fs::write(old.path.join("conn-x.jsonl"), b"raw\r\n").unwrap();
        let elsewhere = TempDir::new();
        choose(home.path(), elsewhere.path());

        let fresh = create(home.path(), &thor(), now()).unwrap();

        assert_eq!(fresh.path.parent().unwrap(), elsewhere.path());
        assert_eq!(list(home.path()).unwrap(), vec![fresh.clone()]);
        assert_eq!(open(home.path(), &fresh.name.to_string()).unwrap(), fresh);
        assert!(matches!(
            open(home.path(), &old.name.to_string()),
            Err(StoreError::SessionNotFound(_))
        ));
        // Nothing moved, nothing changed, in the old folder.
        assert_eq!(
            std::fs::read(old.path.join("conn-x.jsonl")).unwrap(),
            b"raw\r\n"
        );
    }

    #[test]
    fn a_broken_config_gives_the_default_root() {
        let home = TempDir::new();
        std::fs::write(home.path().join("config.toml"), "[[[").unwrap();

        assert_eq!(sessions_root(home.path()), home.path().join(SESSIONS_DIR));
    }

    #[test]
    fn a_good_folder_is_accepted_and_the_probe_is_removed() {
        let d = TempDir::new();
        let sub = d.path().join("a").join("b");

        let path = validate_sessions_dir(sub.to_str().unwrap()).unwrap();

        assert_eq!(path, sub);
        assert!(sub.is_dir());
        assert_eq!(std::fs::read_dir(&sub).unwrap().count(), 0);
    }

    #[test]
    fn an_existing_folder_keeps_what_is_in_it() {
        let d = TempDir::new();
        std::fs::write(d.path().join("keep.txt"), b"x").unwrap();

        validate_sessions_dir(d.path().to_str().unwrap()).unwrap();

        assert_eq!(std::fs::read(d.path().join("keep.txt")).unwrap(), b"x");
    }

    fn code(r: Result<PathBuf, StoreError>) -> String {
        match r {
            Err(StoreError::InvalidInput(c)) => c,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn an_empty_or_relative_path_is_refused() {
        assert_eq!(code(validate_sessions_dir("")), "sessionsDir.empty");
        assert_eq!(code(validate_sessions_dir("   ")), "sessionsDir.empty");
        assert_eq!(
            code(validate_sessions_dir("rel/dir")),
            "sessionsDir.notAbsolute"
        );
    }

    #[test]
    fn a_file_is_not_a_folder() {
        let d = TempDir::new();
        let f = d.path().join("f");
        std::fs::write(&f, b"x").unwrap();

        assert_eq!(
            code(validate_sessions_dir(f.to_str().unwrap())),
            "sessionsDir.notDirectory"
        );
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_refused() {
        let d = TempDir::new();
        let f = d.path().join("f");
        std::fs::write(&f, b"x").unwrap();

        // A path below a file cannot be created.
        let r = validate_sessions_dir(f.join("sub").to_str().unwrap());

        assert!(
            matches!(code(r).as_str(), "sessionsDir.cannotCreate"),
            "below a file"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_folder_is_refused_as_not_writable() {
        use std::os::unix::fs::PermissionsExt;
        let d = TempDir::new();
        let ro = d.path().join("ro");
        std::fs::create_dir(&ro).unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
        // Root ignores the mode, so only check where the mode is enforced.
        if std::fs::write(ro.join("p"), b"").is_err() {
            assert_eq!(
                code(validate_sessions_dir(ro.to_str().unwrap())),
                "sessionsDir.notWritable"
            );
        }
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_refused() {
        let d = TempDir::new();
        let target = d.path().join("t");
        std::fs::create_dir(&target).unwrap();
        let link = d.path().join("l");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        assert_eq!(
            code(validate_sessions_dir(link.to_str().unwrap())),
            "sessionsDir.symlink"
        );
    }

    #[test]
    fn conn_log_name_has_no_colon() {
        let id: ConnectionId = "com:thor-a-debug".parse().unwrap();

        assert_eq!(conn_log_file_name(&id), "conn-com-thor-a-debug.jsonl");
    }
}
