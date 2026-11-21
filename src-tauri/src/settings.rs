//! Settings commands (T38, DESIGN.md 4.13.1). Wiring only: the rules and the file
//! format live in `serux_store::config`. The window reads once at start and writes
//! when the person changes something.
//!
//! The UI speaks camelCase and the file snake_case, so the wire shapes are their
//! own types here instead of the store's.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serux_store::config::{
    self, Appearance, Config, Language, Retention, Startup, Storage, TerminalSettings, Theme,
};

/// Error sent to the UI. Only a message: no paths, no internals.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct SettingsError {
    pub message: String,
}

impl From<serux_store::StoreError> for SettingsError {
    fn from(e: serux_store::StoreError) -> Self {
        // A refused value is the person's to fix and is shown as written. Anything
        // touching the disk is a fixed sentence, because an I/O error carries paths.
        let message = match e {
            serux_store::StoreError::InvalidInput(_) => e.to_string(),
            _ => "could not read or save the settings".to_owned(),
        };
        Self { message }
    }
}

/// The settings as the window sees them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub language: Option<Language>,
    pub theme: Option<Theme>,
    pub font_size: u8,
    pub retention: Retention,
    pub scrollback_lines: u32,
    pub font_family: String,
    /// Skip the welcome page at start (DESIGN.md 3.7).
    pub skip_welcome: bool,
}

/// What `settings_get` returns: the settings in force, and why the file was not
/// used when it was not.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SettingsState {
    pub settings: SettingsView,
    pub problem: Option<String>,
    /// Where session records are kept, for the panel to show. Not editable in v0.1.
    pub sessions_path: String,
}

impl From<&Config> for SettingsView {
    fn from(c: &Config) -> Self {
        Self {
            language: c.appearance.language,
            theme: c.appearance.theme,
            font_size: c.appearance.font_size,
            retention: c.storage.retention,
            scrollback_lines: c.terminal.scrollback_lines,
            font_family: c.terminal.font_family.clone(),
            skip_welcome: c.startup.skip_welcome,
        }
    }
}

impl SettingsView {
    /// The settings the window shows laid over `base`, which keeps everything the
    /// window does not show (the network mode, for one).
    fn over(self, base: Config) -> Config {
        let v = self;
        Config {
            appearance: Appearance {
                language: v.language,
                theme: v.theme,
                font_size: v.font_size,
            },
            storage: Storage {
                retention: v.retention,
            },
            terminal: TerminalSettings {
                scrollback_lines: v.scrollback_lines,
                font_family: v.font_family,
            },
            startup: Startup {
                skip_welcome: v.skip_welcome,
            },
            ..base
        }
    }
}

pub fn get_in(home: &Path) -> Result<SettingsState, SettingsError> {
    let loaded = config::load(home)?;
    Ok(SettingsState {
        settings: SettingsView::from(&loaded.config),
        problem: loaded.problem,
        sessions_path: home.join("sessions").to_string_lossy().into_owned(),
    })
}

/// Validate, write, and return what is now in force.
pub fn set_in(home: &Path, view: SettingsView) -> Result<SettingsView, SettingsError> {
    // What is on disk is the base: a setting the window cannot show is not lost by
    // saving one it can. A file that cannot be read gives the defaults as the base.
    let config = view.over(config::load(home)?.config);
    config::save(home, &config)?;
    Ok(SettingsView::from(&config))
}

fn home() -> Result<PathBuf, SettingsError> {
    Ok(serux_store::home::serux_home()?)
}

#[tauri::command]
pub fn settings_get() -> Result<SettingsState, SettingsError> {
    get_in(&home()?)
}

#[tauri::command]
pub fn settings_set(settings: SettingsView) -> Result<SettingsView, SettingsError> {
    set_in(&home()?, settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            let p =
                std::env::temp_dir().join(format!("serux-settings-{}-{tag}", std::process::id()));
            std::fs::create_dir_all(&p).expect("dir");
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn view() -> SettingsView {
        SettingsView {
            language: Some(Language::Zh),
            theme: Some(Theme::Dark),
            font_size: 15,
            retention: Retention::Days90,
            scrollback_lines: 20_000,
            font_family: "MesloLGM Nerd Font".to_owned(),
            skip_welcome: true,
        }
    }

    #[test]
    fn with_no_file_the_window_gets_the_defaults_and_no_problem() {
        let d = Dir::new("none");

        let state = get_in(&d.0).expect("get");

        assert_eq!(state.problem, None);
        assert_eq!(state.settings.font_size, 13);
        assert_eq!(state.settings.language, None);
        assert_eq!(state.settings.scrollback_lines, 10_000);
        assert_eq!(state.settings.font_family, "");
    }

    #[test]
    fn the_sessions_folder_is_reported_under_the_home() {
        let d = Dir::new("path");

        let state = get_in(&d.0).expect("get");

        assert_eq!(
            std::path::PathBuf::from(state.sessions_path),
            d.0.join("sessions")
        );
    }

    #[test]
    fn what_is_set_is_what_comes_back_and_what_is_read_later() {
        let d = Dir::new("roundtrip");

        let back = set_in(&d.0, view()).expect("set");
        let state = get_in(&d.0).expect("get");

        assert_eq!(back, view());
        assert_eq!(state.settings, view());
    }

    #[test]
    fn saving_from_the_window_keeps_a_network_setting_the_window_cannot_see() {
        let d = Dir::new("keep-network");
        std::fs::write(
            d.0.join("config.toml"),
            "schema_version = 1
[network]
enabled = \"disabled\"
",
        )
        .expect("write");

        set_in(&d.0, view()).expect("set");

        let loaded = config::load(&d.0).expect("load");
        assert_eq!(loaded.config.network.enabled, "disabled");
        assert_eq!(loaded.config.appearance.font_size, 15);
        assert!(loaded.config.startup.skip_welcome);
    }

    #[test]
    fn saving_over_a_broken_file_writes_the_default_network_setting_and_nothing_odd() {
        let d = Dir::new("broken-network");
        std::fs::write(d.0.join("config.toml"), "[[[").expect("write");

        set_in(&d.0, view()).expect("set");

        assert_eq!(
            config::load(&d.0).expect("load").config.network.enabled,
            "limited"
        );
    }

    #[test]
    fn a_value_out_of_range_is_refused_with_the_key_and_nothing_is_written() {
        let d = Dir::new("range");
        let mut v = view();
        v.font_size = 40;

        let err = set_in(&d.0, v).expect_err("refused");

        assert!(err.message.contains("font_size"), "{}", err.message);
        assert!(!d.0.join("config.toml").exists());
    }

    #[test]
    fn a_broken_file_comes_back_as_defaults_with_the_reason_and_stays_as_it_was() {
        let d = Dir::new("broken");
        std::fs::write(d.0.join("config.toml"), "[[[").expect("write");

        let state = get_in(&d.0).expect("get");

        assert!(state.problem.is_some());
        assert_eq!(state.settings.font_size, 13);
        assert_eq!(
            std::fs::read_to_string(d.0.join("config.toml")).expect("read"),
            "[[["
        );
    }

    #[test]
    fn the_wire_form_is_camel_case_with_the_design_spellings() {
        let json = serde_json::to_value(view()).expect("json");

        assert_eq!(json["fontSize"], 15);
        assert_eq!(json["scrollbackLines"], 20_000);
        assert_eq!(json["fontFamily"], "MesloLGM Nerd Font");
        assert_eq!(json["skipWelcome"], true);
        assert_eq!(json["retention"], "90d");
        assert_eq!(json["language"], "zh");
        assert_eq!(json["theme"], "dark");
    }

    #[test]
    fn an_unset_choice_travels_as_null() {
        let mut v = view();
        v.language = None;

        let json = serde_json::to_value(&v).expect("json");

        assert!(json["language"].is_null());
        let back: SettingsView = serde_json::from_value(json).expect("back");
        assert_eq!(back.language, None);
    }

    #[test]
    fn an_error_from_the_disk_does_not_carry_a_path() {
        let e = SettingsError::from(serux_store::StoreError::Io(std::io::Error::other(
            "C:\\Users\\someone\\.serux\\config.toml: denied",
        )));

        assert!(!e.message.contains("someone"));
        assert!(!e.message.contains("config.toml"));
    }
}
