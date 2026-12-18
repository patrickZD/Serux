//! User settings in `<SERUX_HOME>/config.toml` (DESIGN.md 4.13.1, T38).
//!
//! A file that is missing gives the defaults and is not created. A file that
//! cannot be used (not TOML, written by a newer Serux, a value out of range)
//! gives the defaults for the whole file plus a reason, and is never touched:
//! the person may want to fix it by hand. Unknown keys are ignored so an older
//! Serux can open a file a newer one extended.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::StoreError;

/// File name under `<SERUX_HOME>`.
pub const CONFIG_FILE: &str = "config.toml";
/// Format version written today.
pub const CONFIG_SCHEMA: u32 = 1;

pub const FONT_SIZE_RANGE: std::ops::RangeInclusive<u8> = 12..=18;
pub const SCROLLBACK_RANGE: std::ops::RangeInclusive<u32> = 1_000..=100_000;
pub const DEFAULT_FONT_SIZE: u8 = 13;
pub const DEFAULT_SCROLLBACK: u32 = 10_000;
/// Longest terminal font list, in characters.
pub const FONT_FAMILY_MAX: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Zh,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
    System,
}

/// How long session records or conversations are kept (DESIGN.md 4.13.2,
/// 4.9.13). Read by the clean-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Retention {
    #[serde(rename = "7d")]
    Days7,
    #[serde(rename = "30d")]
    Days30,
    #[serde(rename = "90d")]
    Days90,
    #[serde(rename = "never")]
    Never,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// `None` until the person has chosen: the window asks on first start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<Theme>,
    pub font_size: u8,
    /// The app version whose what's-new pages the person has seen or closed
    /// (DESIGN.md 3.1.13). `None` means none yet; a file without the key reads so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub whats_new_seen: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Storage {
    pub retention: Retention,
    /// How long conversation history is kept, counted from the last time a
    /// conversation was used (DESIGN.md 4.9.13). A file without the key reads
    /// as 30 days. Independent of `retention`.
    pub conversation_retention: Retention,
    /// Absolute folder for session records. `None` or empty means
    /// `<SERUX_HOME>/sessions` (DESIGN.md 4.13.1). Whether it can be used on disk
    /// is checked when it is chosen, not when the file is read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sessions_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalSettings {
    pub scrollback_lines: u32,
    /// A CSS font-family list for the terminal, such as `"MesloLGM Nerd Font", monospace`.
    /// Empty means the built-in list (DESIGN.md 4.13.1).
    pub font_family: String,
    /// Ask before closing a tab whose connection is running, or the window while
    /// any is (DESIGN.md 4.13.1). A file without the key reads as `true`.
    pub confirm_close: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub schema_version: u32,
    pub appearance: Appearance,
    pub storage: Storage,
    pub terminal: TerminalSettings,
    pub network: Network,
    pub ssh: SshSettings,
    /// `[startup]` (DESIGN.md 4.13.1, v0.3). Left out of the file while it is the
    /// default, so an older version never sees an unknown table it has to skip.
    #[serde(skip_serializing_if = "Startup::is_default")]
    pub startup: Startup,
    /// `[updates]` (DESIGN.md 4.18.3, ADR-0073).
    #[serde(skip_serializing_if = "Updates::is_default")]
    pub updates: Updates,
}

/// `[startup]` (DESIGN.md 4.13.1, AC-180). A file without the table shows the
/// welcome page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Startup {
    /// Open straight on the home page at start-up instead of the welcome page.
    pub skip_welcome: bool,
}

impl Startup {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// `[updates]` (DESIGN.md 4.18.3, ADR-0073). Left out of the file while it is the
/// default, so an older version never sees an unknown table it has to skip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Updates {
    /// Check for a newer Serux once at start-up. A file without the key reads as `true`.
    pub check_on_start: bool,
    /// The one version the person chose to skip; a higher version is offered again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_version: Option<String>,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            check_on_start: true,
            skipped_version: None,
        }
    }
}

impl Updates {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// `[ssh]` (DESIGN.md 4.13.1, ADR-0050). A file without the table reads as the
/// defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SshSettings {
    /// Ask after a successful password login whether to save the password.
    /// Passwords already saved are used either way.
    pub offer_save_password: bool,
}

impl Default for SshSettings {
    fn default() -> Self {
        Self {
            offer_save_password: true,
        }
    }
}

/// `network.enabled` (DESIGN.md 4.18). Kept as the text that was written: reading
/// it into a mode is `serux-network`'s job, and a value it does not recognise
/// means `limited`, so a typo here does not discard the other settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Network {
    pub enabled: String,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            enabled: "limited".to_owned(),
        }
    }
}

impl Retention {
    /// How many days records are kept, or `None` when they are kept for good.
    pub fn days(self) -> Option<i64> {
        match self {
            Retention::Days7 => Some(7),
            Retention::Days30 => Some(30),
            Retention::Days90 => Some(90),
            Retention::Never => None,
        }
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            language: None,
            theme: None,
            font_size: DEFAULT_FONT_SIZE,
            whats_new_seen: None,
        }
    }
}

impl Default for Storage {
    fn default() -> Self {
        Self {
            retention: Retention::Days30,
            conversation_retention: Retention::Days30,
            sessions_dir: None,
        }
    }
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self {
            scrollback_lines: DEFAULT_SCROLLBACK,
            font_family: String::new(),
            confirm_close: true,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA,
            appearance: Appearance::default(),
            storage: Storage::default(),
            terminal: TerminalSettings::default(),
            network: Network::default(),
            ssh: SshSettings::default(),
            startup: Startup::default(),
            updates: Updates::default(),
        }
    }
}

/// What was read: the settings in force, and why the file was not used, if so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub config: Config,
    pub problem: Option<String>,
}

impl Config {
    /// Refuse values outside the ranges of DESIGN.md 4.13.1. Names the key.
    pub fn validate(&self) -> Result<(), StoreError> {
        if !FONT_SIZE_RANGE.contains(&self.appearance.font_size) {
            return Err(StoreError::InvalidInput(format!(
                "appearance.font_size must be {} to {}",
                FONT_SIZE_RANGE.start(),
                FONT_SIZE_RANGE.end()
            )));
        }
        if !SCROLLBACK_RANGE.contains(&self.terminal.scrollback_lines) {
            return Err(StoreError::InvalidInput(format!(
                "terminal.scrollback_lines must be {} to {}",
                SCROLLBACK_RANGE.start(),
                SCROLLBACK_RANGE.end()
            )));
        }
        if let Some(dir) = self
            .storage
            .sessions_dir
            .as_deref()
            .filter(|d| !d.is_empty())
        {
            if dir.chars().any(char::is_control) || !Path::new(dir).is_absolute() {
                return Err(StoreError::InvalidInput(
                    "storage.sessions_dir must be an absolute path".to_owned(),
                ));
            }
        }
        let family = &self.terminal.font_family;
        if family.chars().count() > FONT_FAMILY_MAX
            || family
                .chars()
                .any(|c| c.is_control() || matches!(c, ';' | '{' | '}' | '<' | '>' | '\\'))
        {
            return Err(StoreError::InvalidInput(format!(
                "terminal.font_family must be a font list of at most {FONT_FAMILY_MAX} characters"
            )));
        }
        if let Some(version) = self.updates.skipped_version.as_deref() {
            if version.is_empty()
                || version.chars().count() > 64
                || !version
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
            {
                return Err(StoreError::InvalidInput(
                    "updates.skipped_version must be a version such as 0.3.2".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

fn parse(text: &str) -> Result<Config, String> {
    let value: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    // The version is checked before the shape: a newer file may be laid out in a
    // way this code cannot read, and the useful reason is "too new".
    match value
        .get("schema_version")
        .and_then(toml::Value::as_integer)
    {
        Some(v) if v > i64::from(CONFIG_SCHEMA) => {
            return Err(format!(
                "schema_version {v} is newer than this Serux reads ({CONFIG_SCHEMA})"
            ));
        }
        Some(_) => {}
        None => return Err("schema_version is missing".to_owned()),
    }
    let config: Config = value
        .try_into()
        .map_err(|e: toml::de::Error| e.to_string())?;
    config.validate().map_err(|e| e.to_string())?;
    Ok(config)
}

/// Read `<home>/config.toml`. Never fails because of the file's content; only a
/// read error that is not "not found" (permissions, say) is an error.
pub fn load(home: &Path) -> Result<Loaded, StoreError> {
    let text = match std::fs::read_to_string(home.join(CONFIG_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Loaded {
                config: Config::default(),
                problem: None,
            })
        }
        Err(e) => return Err(e.into()),
    };
    Ok(match parse(&text) {
        Ok(config) => Loaded {
            config,
            problem: None,
        },
        Err(why) => Loaded {
            config: Config::default(),
            problem: Some(format!("{CONFIG_FILE}: {why}")),
        },
    })
}

/// Write the settings after checking them. Temporary file, then rename, so a
/// crash never leaves half a file. A file the person broke by hand is replaced
/// only by an explicit save here, never by `load`.
pub fn save(home: &Path, config: &Config) -> Result<(), StoreError> {
    config.validate()?;
    let mut config = config.clone();
    config.schema_version = CONFIG_SCHEMA;
    let text = toml::to_string_pretty(&config).map_err(|e| StoreError::InvalidDocument {
        file: CONFIG_FILE.to_owned(),
        why: e.to_string(),
    })?;
    std::fs::create_dir_all(home)?;
    let path = home.join(CONFIG_FILE);
    let tmp = home.join("config.toml.tmp");
    std::fs::write(&tmp, text)?;
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn write(dir: &TempDir, text: &str) {
        std::fs::write(dir.path().join(CONFIG_FILE), text).expect("write");
    }

    fn read(dir: &TempDir) -> String {
        std::fs::read_to_string(dir.path().join(CONFIG_FILE)).expect("read")
    }

    #[test]
    fn a_missing_file_gives_the_defaults_and_is_not_created() {
        let dir = TempDir::new();

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.config, Config::default());
        assert_eq!(loaded.problem, None);
        assert!(!dir.path().join(CONFIG_FILE).exists());
    }

    #[test]
    fn the_defaults_are_the_ones_the_design_names() {
        let c = Config::default();

        assert_eq!(c.appearance.language, None);
        assert_eq!(c.appearance.theme, None);
        assert_eq!(c.appearance.font_size, 13);
        assert_eq!(c.storage.retention, Retention::Days30);
        assert_eq!(c.terminal.scrollback_lines, 10_000);
        assert_eq!(c.schema_version, 1);
    }

    #[test]
    fn what_was_saved_reads_back_the_same() {
        let dir = TempDir::new();
        let mut c = Config::default();
        c.appearance.language = Some(Language::Zh);
        c.appearance.theme = Some(Theme::System);
        c.appearance.font_size = 16;
        c.storage.retention = Retention::Days90;
        c.terminal.scrollback_lines = 50_000;

        save(dir.path(), &c).expect("save");
        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.config, c);
        assert_eq!(loaded.problem, None);
    }

    #[test]
    fn each_enum_value_is_written_as_the_design_spells_it() {
        let dir = TempDir::new();
        let mut c = Config::default();
        c.appearance.language = Some(Language::En);
        c.appearance.theme = Some(Theme::Light);
        c.storage.retention = Retention::Days30;

        save(dir.path(), &c).expect("save");
        let text = read(&dir);

        assert!(text.contains("language = \"en\""), "{text}");
        assert!(text.contains("theme = \"light\""), "{text}");
        assert!(text.contains("retention = \"30d\""), "{text}");
        assert!(text.contains("schema_version = 1"), "{text}");
    }

    #[test]
    fn a_choice_not_made_yet_stays_unset_in_the_file() {
        let dir = TempDir::new();

        save(dir.path(), &Config::default()).expect("save");

        let text = read(&dir);
        assert!(!text.contains("language"), "{text}");
        assert!(!text.contains("theme"), "{text}");
        assert_eq!(
            load(dir.path()).expect("load").config.appearance.language,
            None
        );
    }

    #[test]
    fn a_file_with_only_some_keys_fills_the_rest_with_defaults() {
        let dir = TempDir::new();
        write(&dir, "schema_version = 1\n[appearance]\nfont_size = 15\n");

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.problem, None);
        assert_eq!(loaded.config.appearance.font_size, 15);
        assert_eq!(loaded.config.terminal.scrollback_lines, 10_000);
        assert_eq!(loaded.config.storage.retention, Retention::Days30);
    }

    #[test]
    fn every_retention_is_written_as_the_design_spells_it_and_read_back() {
        for (value, text) in [
            (Retention::Days7, "7d"),
            (Retention::Days30, "30d"),
            (Retention::Days90, "90d"),
            (Retention::Never, "never"),
        ] {
            let dir = TempDir::new();
            let mut c = Config::default();
            c.storage.retention = value;

            save(dir.path(), &c).expect("save");

            assert!(
                read(&dir).contains(&format!("retention = \"{text}\"")),
                "{text}"
            );
            assert_eq!(
                load(dir.path()).expect("load").config.storage.retention,
                value
            );
        }
    }

    #[test]
    fn retention_conversations_defaults_to_thirty_days_for_an_old_file() {
        assert_eq!(
            Config::default().storage.conversation_retention,
            Retention::Days30
        );
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1
[storage]
retention = \"7d\"
",
        );

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.problem, None);
        assert_eq!(loaded.config.storage.retention, Retention::Days7);
        assert_eq!(
            loaded.config.storage.conversation_retention,
            Retention::Days30
        );
    }

    #[test]
    fn retention_conversations_is_written_under_its_own_key_and_read_back() {
        for (value, text) in [
            (Retention::Days7, "7d"),
            (Retention::Days30, "30d"),
            (Retention::Days90, "90d"),
            (Retention::Never, "never"),
        ] {
            let dir = TempDir::new();
            let mut c = Config::default();
            c.storage.retention = Retention::Days90;
            c.storage.conversation_retention = value;

            save(dir.path(), &c).expect("save");

            assert!(
                read(&dir).contains(&format!("conversation_retention = \"{text}\"")),
                "{text}"
            );
            let back = load(dir.path()).expect("load").config.storage;
            assert_eq!(back.conversation_retention, value);
            assert_eq!(back.retention, Retention::Days90, "the two are independent");
        }
    }

    #[test]
    fn retention_conversations_with_an_unknown_value_falls_the_whole_file_back() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1
[appearance]
font_size = 16
[storage]
conversation_retention = \"forever\"
",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_some());
        assert_eq!(loaded.config, Config::default());
    }

    #[test]
    fn the_network_setting_defaults_to_limited() {
        assert_eq!(Config::default().network.enabled, "limited");
    }

    #[test]
    fn the_network_setting_is_written_and_read_back_as_text() {
        let dir = TempDir::new();
        let mut c = Config::default();
        c.network.enabled = "disabled".to_owned();

        save(dir.path(), &c).expect("save");

        assert!(read(&dir).contains("enabled = \"disabled\""));
        assert_eq!(
            load(dir.path()).expect("load").config.network.enabled,
            "disabled"
        );
    }

    #[test]
    fn a_network_value_that_is_not_recognised_does_not_throw_the_whole_file_away() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1
[network]
enabled = \"banana\"
[appearance]
font_size = 16
",
        );

        let loaded = load(dir.path()).expect("load");

        // The text is kept as written; `serux-network` reads it as limited.
        assert_eq!(loaded.problem, None);
        assert_eq!(loaded.config.appearance.font_size, 16);
        assert_eq!(loaded.config.network.enabled, "banana");
    }

    #[test]
    fn retention_in_days_is_what_the_clean_up_reads() {
        assert_eq!(Retention::Days7.days(), Some(7));
        assert_eq!(Retention::Days30.days(), Some(30));
        assert_eq!(Retention::Days90.days(), Some(90));
        assert_eq!(Retention::Never.days(), None);
    }

    #[test]
    fn the_sessions_dir_is_absent_by_default_and_not_written_when_absent() {
        let dir = TempDir::new();

        save(dir.path(), &Config::default()).expect("save");

        assert_eq!(Config::default().storage.sessions_dir, None);
        assert!(!read(&dir).contains("sessions_dir"));
    }

    #[test]
    fn a_sessions_dir_round_trips_and_a_file_without_it_still_reads() {
        let dir = TempDir::new();
        let mut c = Config::default();
        let chosen = dir.path().join("rec").to_string_lossy().into_owned();
        c.storage.sessions_dir = Some(chosen.clone());

        save(dir.path(), &c).expect("save");
        assert_eq!(
            load(dir.path()).expect("load").config.storage.sessions_dir,
            Some(chosen)
        );

        write(&dir, "schema_version = 1\n[storage]\nretention = \"7d\"\n");
        let old = load(dir.path()).expect("load");
        assert_eq!(old.problem, None);
        assert_eq!(old.config.storage.sessions_dir, None);
    }

    #[test]
    fn a_relative_sessions_dir_in_the_file_falls_the_whole_file_back() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1\n[storage]\nsessions_dir = \"rel/dir\"\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.expect("problem").contains("sessions_dir"));
        assert_eq!(loaded.config, Config::default());
    }

    #[test]
    fn an_empty_sessions_dir_is_accepted_and_means_the_default() {
        let mut c = Config::default();
        c.storage.sessions_dir = Some(String::new());

        assert!(c.validate().is_ok());
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1\nfuture = 1\n[appearance]\nfont_size = 14\nsparkle = true\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.problem, None);
        assert_eq!(loaded.config.appearance.font_size, 14);
    }

    #[test]
    fn a_file_that_is_not_toml_falls_back_and_is_left_alone() {
        let dir = TempDir::new();
        let broken = "schema_version = 1\n[appearance\nfont_size = ";
        write(&dir, broken);

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.config, Config::default());
        assert!(loaded.problem.is_some_and(|p| p.contains("config.toml")));
        assert_eq!(read(&dir), broken);
    }

    #[test]
    fn a_newer_file_falls_back_with_a_reason_that_says_so_and_is_left_alone() {
        let dir = TempDir::new();
        let newer = "schema_version = 2\n[appearance]\nfont_size = \"huge\"\n";
        write(&dir, newer);

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.config, Config::default());
        let why = loaded.problem.expect("problem");
        assert!(why.contains("newer"), "{why}");
        assert_eq!(read(&dir), newer);
    }

    #[test]
    fn a_file_with_no_version_falls_back() {
        let dir = TempDir::new();
        write(&dir, "[appearance]\nfont_size = 15\n");

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.config, Config::default());
        assert!(loaded.problem.is_some_and(|p| p.contains("schema_version")));
    }

    #[test]
    fn a_value_out_of_range_sends_the_whole_file_back_to_the_defaults() {
        let dir = TempDir::new();
        // One good key and one bad: the good one is not kept, so what is shown is
        // never a half-read mix.
        let text = "schema_version = 1\n[appearance]\nfont_size = 30\n[terminal]\nscrollback_lines = 5000\n";
        write(&dir, text);

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.config, Config::default());
        assert!(loaded.problem.is_some_and(|p| p.contains("font_size")));
        assert_eq!(read(&dir), text);
    }

    #[test]
    fn an_unknown_enum_value_falls_back() {
        let dir = TempDir::new();
        write(&dir, "schema_version = 1\n[appearance]\ntheme = \"neon\"\n");

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.config, Config::default());
        assert!(loaded.problem.is_some());
    }

    #[test]
    fn the_terminal_font_is_empty_by_default_and_kept_when_written() {
        assert_eq!(Config::default().terminal.font_family, "");
        let dir = TempDir::new();
        let mut c = Config::default();
        c.terminal.font_family = "\"MesloLGM Nerd Font\", monospace".to_owned();

        save(dir.path(), &c).expect("save");

        assert_eq!(
            load(dir.path()).expect("load").config.terminal.font_family,
            "\"MesloLGM Nerd Font\", monospace"
        );
    }

    #[test]
    fn a_file_from_before_the_font_setting_still_loads() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1
[terminal]
scrollback_lines = 5000
",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_none());
        assert_eq!(loaded.config.terminal.scrollback_lines, 5000);
        assert_eq!(loaded.config.terminal.font_family, "");
    }

    #[test]
    fn confirming_before_closing_a_running_session_is_on_by_default() {
        assert!(Config::default().terminal.confirm_close);
    }

    #[test]
    fn a_file_from_before_the_close_setting_reads_as_confirming() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1
[terminal]
scrollback_lines = 5000
",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_none());
        assert!(loaded.config.terminal.confirm_close);
    }

    #[test]
    fn turning_the_close_confirmation_off_is_kept_when_written() {
        let dir = TempDir::new();
        let mut c = Config::default();
        c.terminal.confirm_close = false;

        save(dir.path(), &c).expect("save");

        let text = std::fs::read_to_string(dir.path().join("config.toml")).expect("read");
        assert!(text.contains("confirm_close = false"), "{text}");
        assert!(
            !load(dir.path())
                .expect("load")
                .config
                .terminal
                .confirm_close
        );
    }

    // AC-180, DESIGN.md 4.13.1: `[startup] skip_welcome`.
    #[test]
    fn the_welcome_page_is_shown_by_default() {
        assert!(!Config::default().startup.skip_welcome);
    }

    #[test]
    fn a_file_without_the_startup_table_shows_the_welcome_page() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1
[appearance]
font_size = 15
",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_none());
        assert!(!loaded.config.startup.skip_welcome);
    }

    #[test]
    fn skipping_the_welcome_page_is_written_and_read_back() {
        let dir = TempDir::new();
        let mut c = Config::default();
        c.startup.skip_welcome = true;

        save(dir.path(), &c).expect("save");

        let text = read(&dir);
        assert!(text.contains("[startup]"), "{text}");
        assert!(text.contains("skip_welcome = true"), "{text}");
        assert!(load(dir.path()).expect("load").config.startup.skip_welcome);
    }

    #[test]
    fn showing_the_welcome_page_leaves_no_startup_table_in_the_file() {
        let dir = TempDir::new();

        save(dir.path(), &Config::default()).expect("save");

        let text = read(&dir);
        assert!(!text.contains("startup"), "{text}");
        assert!(!text.contains("skip_welcome"), "{text}");
    }

    #[test]
    fn a_skip_welcome_that_is_not_a_boolean_makes_the_file_fall_back() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1
[startup]
skip_welcome = \"yes\"
",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_some());
        assert!(!loaded.config.startup.skip_welcome);
    }

    #[test]
    fn a_close_setting_that_is_not_a_boolean_makes_the_file_fall_back() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1
[terminal]
confirm_close = \"no\"
",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_some());
        assert!(loaded.config.terminal.confirm_close);
    }

    #[test]
    fn a_file_without_the_whats_new_key_reads_as_never_shown() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1
[appearance]
font_size = 14
",
        );

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.problem, None);
        assert_eq!(loaded.config.appearance.whats_new_seen, None);
        assert_eq!(loaded.config.appearance.font_size, 14);
    }

    #[test]
    fn the_whats_new_version_is_written_and_read_back() {
        let dir = TempDir::new();
        let mut c = Config::default();
        c.appearance.whats_new_seen = Some("0.2.0".to_owned());

        save(dir.path(), &c).expect("save");

        assert!(
            read(&dir).contains("whats_new_seen = \"0.2.0\""),
            "{}",
            read(&dir)
        );
        let loaded = load(dir.path()).expect("load");
        assert_eq!(
            loaded.config.appearance.whats_new_seen.as_deref(),
            Some("0.2.0")
        );
    }

    #[test]
    fn an_unset_whats_new_version_is_not_written() {
        let dir = TempDir::new();

        save(dir.path(), &Config::default()).expect("save");

        assert!(!read(&dir).contains("whats_new_seen"), "{}", read(&dir));
    }

    #[test]
    fn a_whats_new_version_that_is_not_text_makes_the_file_fall_back() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1
[appearance]
whats_new_seen = 2
",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_some());
        assert_eq!(loaded.config.appearance.whats_new_seen, None);
    }

    #[test]
    fn a_font_list_that_is_not_a_font_list_is_refused() {
        for bad in [
            "a;b",
            "a{b",
            "a}b",
            "<b>",
            r"a\b",
            "a\nb",
            "a\u{0}b",
            &"x".repeat(201),
        ] {
            let mut c = Config::default();
            c.terminal.font_family = bad.to_owned();
            assert!(c.validate().is_err(), "{bad:?}");
        }
        for ok in [
            "",
            "MesloLGM Nerd Font",
            "\"MesloLGM Nerd Font\", 'Cascadia Mono', monospace",
            "微软雅黑",
            &"x".repeat(200),
        ] {
            let mut c = Config::default();
            c.terminal.font_family = ok.to_owned();
            assert!(c.validate().is_ok(), "{ok:?}");
        }
    }

    #[test]
    fn the_range_edges_are_accepted_and_one_past_them_is_not() {
        for ok in [12u8, 18] {
            let mut c = Config::default();
            c.appearance.font_size = ok;
            assert!(c.validate().is_ok(), "font {ok}");
        }
        for bad in [11u8, 19] {
            let mut c = Config::default();
            c.appearance.font_size = bad;
            assert!(c.validate().is_err(), "font {bad}");
        }
        for ok in [1_000u32, 100_000] {
            let mut c = Config::default();
            c.terminal.scrollback_lines = ok;
            assert!(c.validate().is_ok(), "scrollback {ok}");
        }
        for bad in [999u32, 100_001] {
            let mut c = Config::default();
            c.terminal.scrollback_lines = bad;
            assert!(c.validate().is_err(), "scrollback {bad}");
        }
    }

    #[test]
    fn saving_a_value_out_of_range_is_refused_with_the_key_named_and_writes_nothing() {
        let dir = TempDir::new();
        let mut c = Config::default();
        c.terminal.scrollback_lines = 5;

        let err = save(dir.path(), &c).expect_err("refused").to_string();

        assert!(err.contains("scrollback_lines"), "{err}");
        assert!(!dir.path().join(CONFIG_FILE).exists());
    }

    #[test]
    fn a_refused_save_keeps_the_earlier_file() {
        let dir = TempDir::new();
        let mut good = Config::default();
        good.appearance.font_size = 17;
        save(dir.path(), &good).expect("save");
        let before = read(&dir);
        let mut bad = good.clone();
        bad.appearance.font_size = 99;

        assert!(save(dir.path(), &bad).is_err());

        assert_eq!(read(&dir), before);
    }

    #[test]
    fn saving_always_writes_the_current_version() {
        let dir = TempDir::new();
        let c = Config {
            schema_version: 7,
            ..Config::default()
        };

        save(dir.path(), &c).expect("save");

        assert!(read(&dir).contains("schema_version = 1"));
    }

    #[test]
    fn saving_leaves_no_temporary_file_and_makes_the_folder_if_needed() {
        let dir = TempDir::new();
        let home = dir.path().join("fresh");

        save(&home, &Config::default()).expect("save");

        assert!(home.join(CONFIG_FILE).exists());
        assert!(!home.join("config.toml.tmp").exists());
    }

    #[test]
    fn a_broken_file_is_replaced_only_by_an_explicit_save() {
        let dir = TempDir::new();
        write(&dir, "not toml at all [[[");
        let _ = load(dir.path()).expect("load");
        assert_eq!(read(&dir), "not toml at all [[[");

        save(dir.path(), &Config::default()).expect("save");

        assert!(read(&dir).contains("schema_version = 1"));
    }

    // ADR-0073: `[updates]` (start-up update check and the skipped version).

    #[test]
    fn updates_checking_at_start_is_on_by_default_with_nothing_skipped() {
        let u = Config::default().updates;

        assert!(u.check_on_start);
        assert_eq!(u.skipped_version, None);
    }

    #[test]
    fn updates_a_file_without_the_table_reads_as_the_defaults() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1\n[terminal]\nscrollback_lines = 5000\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_none());
        assert_eq!(loaded.config.updates, Updates::default());
    }

    #[test]
    fn updates_the_defaults_leave_no_table_in_the_file() {
        let dir = TempDir::new();

        save(dir.path(), &Config::default()).expect("save");

        let text = read(&dir);
        assert!(!text.contains("updates"), "{text}");
        assert!(!text.contains("check_on_start"), "{text}");
    }

    #[test]
    fn updates_turning_the_check_off_and_a_skipped_version_round_trip() {
        let dir = TempDir::new();
        let mut c = Config::default();
        c.updates.check_on_start = false;
        c.updates.skipped_version = Some("0.3.2".to_owned());

        save(dir.path(), &c).expect("save");

        let text = read(&dir);
        assert!(text.contains("[updates]"), "{text}");
        assert!(text.contains("check_on_start = false"), "{text}");
        assert!(text.contains("skipped_version = \"0.3.2\""), "{text}");
        assert_eq!(load(dir.path()).expect("load").config.updates, c.updates);
    }

    #[test]
    fn updates_a_skipped_version_alone_keeps_the_check_on() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1\n[updates]\nskipped_version = \"0.3.2\"\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_none());
        assert!(loaded.config.updates.check_on_start);
        assert_eq!(
            loaded.config.updates.skipped_version.as_deref(),
            Some("0.3.2")
        );
    }

    #[test]
    fn updates_a_check_setting_that_is_not_a_boolean_makes_the_file_fall_back() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1\n[updates]\ncheck_on_start = \"no\"\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_some());
        assert!(loaded.config.updates.check_on_start);
    }

    #[test]
    fn updates_a_skipped_version_that_is_not_a_version_is_refused() {
        for bad in ["", "0.3 2", "0.3.2\n", "a/b", &"1".repeat(65)] {
            let mut c = Config::default();
            c.updates.skipped_version = Some(bad.to_owned());
            let err = c.validate().expect_err(bad).to_string();
            assert!(err.contains("skipped_version"), "{err}");
        }
        for ok in ["0.3.2", "v0.3.2", "0.3.2-beta.1", "0.3.2+build5"] {
            let mut c = Config::default();
            c.updates.skipped_version = Some(ok.to_owned());
            assert!(c.validate().is_ok(), "{ok}");
        }
    }

    // ADR-0050: whether a successful password login asks to save the password.

    #[test]
    fn ssh_password_offering_to_save_is_on_by_default() {
        assert!(Config::default().ssh.offer_save_password);
    }

    #[test]
    fn ssh_password_a_file_without_an_ssh_table_reads_as_offering() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1\n[terminal]\nscrollback_lines = 5000\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_none());
        assert!(loaded.config.ssh.offer_save_password);
        assert_eq!(loaded.config.terminal.scrollback_lines, 5000);
    }

    #[test]
    fn ssh_password_turning_the_offer_off_is_kept_when_written() {
        let dir = TempDir::new();
        let mut c = Config::default();
        c.ssh.offer_save_password = false;

        save(dir.path(), &c).expect("save");

        let text = read(&dir);
        assert!(text.contains("[ssh]"), "{text}");
        assert!(text.contains("offer_save_password = false"), "{text}");
        assert!(
            !load(dir.path())
                .expect("load")
                .config
                .ssh
                .offer_save_password
        );
    }
}
