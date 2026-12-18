//! Settings commands (T38, DESIGN.md 4.13.1). Wiring only: the rules and the file
//! format live in `serux_store::config`. The window reads once at start and writes
//! when the person changes something.
//!
//! The UI speaks camelCase and the file snake_case, so the wire shapes are their
//! own types here instead of the store's.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serux_store::config::{
    self, Appearance, Config, Language, Retention, SshSettings, Startup, Storage, TerminalSettings,
    Theme, Updates,
};
use serux_store::session_dir;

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
    /// How long conversation history is kept (DESIGN.md 4.9.13). A window that
    /// does not send it leaves the stored value as it is.
    #[serde(default)]
    pub conversation_retention: Option<Retention>,
    pub scrollback_lines: u32,
    pub font_family: String,
    pub confirm_close: bool,
    /// The version whose what's-new pages were seen (DESIGN.md 3.1.13). A window
    /// that does not send it leaves the stored value as it is.
    #[serde(default)]
    pub whats_new_seen: Option<String>,
    /// Ask after an SSH password login whether to save the password (ADR-0050).
    /// A window that does not send it leaves the stored value as it is.
    #[serde(default)]
    pub offer_save_password: Option<bool>,
    /// Open on the home page at start-up instead of the welcome page (AC-180).
    /// A window that does not send it leaves the stored value as it is.
    #[serde(default)]
    pub skip_welcome: Option<bool>,
    /// Check for a newer Serux at start-up (ADR-0073). A window that does not send it
    /// leaves the stored value as it is; the skipped version is never set from here.
    #[serde(default)]
    pub check_updates_on_start: Option<bool>,
}

/// What `settings_get` returns: the settings in force, and why the file was not
/// used when it was not.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SettingsState {
    pub settings: SettingsView,
    pub problem: Option<String>,
    /// Where session records are kept now, for the panel to show.
    pub sessions_path: String,
    /// Whether `sessions_path` was chosen by the person (DESIGN.md 4.13.1).
    pub sessions_custom: bool,
}

/// The folder in force after it was chosen or reset.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionsDirView {
    pub sessions_path: String,
    pub sessions_custom: bool,
}

impl From<&Config> for SettingsView {
    fn from(c: &Config) -> Self {
        Self {
            language: c.appearance.language,
            theme: c.appearance.theme,
            font_size: c.appearance.font_size,
            retention: c.storage.retention,
            conversation_retention: Some(c.storage.conversation_retention),
            scrollback_lines: c.terminal.scrollback_lines,
            font_family: c.terminal.font_family.clone(),
            confirm_close: c.terminal.confirm_close,
            whats_new_seen: c.appearance.whats_new_seen.clone(),
            offer_save_password: Some(c.ssh.offer_save_password),
            skip_welcome: Some(c.startup.skip_welcome),
            check_updates_on_start: Some(c.updates.check_on_start),
        }
    }
}

impl SettingsView {
    /// The settings the window shows laid over `base`, which keeps everything the
    /// window does not show (the network mode, for one).
    fn over(self, base: Config) -> Config {
        let v = self;
        let conversation_retention = v
            .conversation_retention
            .unwrap_or(base.storage.conversation_retention);
        let whats_new_seen = v
            .whats_new_seen
            .or_else(|| base.appearance.whats_new_seen.clone());
        let offer_save_password = v
            .offer_save_password
            .unwrap_or(base.ssh.offer_save_password);
        let skip_welcome = v.skip_welcome.unwrap_or(base.startup.skip_welcome);
        let updates = Updates {
            check_on_start: v
                .check_updates_on_start
                .unwrap_or(base.updates.check_on_start),
            skipped_version: base.updates.skipped_version.clone(),
        };
        Config {
            appearance: Appearance {
                language: v.language,
                theme: v.theme,
                font_size: v.font_size,
                whats_new_seen,
            },
            storage: Storage {
                retention: v.retention,
                conversation_retention,
                // Chosen through its own command, never by a settings save.
                sessions_dir: base.storage.sessions_dir.clone(),
            },
            terminal: TerminalSettings {
                scrollback_lines: v.scrollback_lines,
                font_family: v.font_family,
                confirm_close: v.confirm_close,
            },
            ssh: SshSettings {
                offer_save_password,
            },
            startup: Startup { skip_welcome },
            updates,
            ..base
        }
    }
}

pub fn get_in(home: &Path) -> Result<SettingsState, SettingsError> {
    let loaded = config::load(home)?;
    Ok(SettingsState {
        settings: SettingsView::from(&loaded.config),
        problem: loaded.problem,
        sessions_path: session_dir::sessions_root(home)
            .to_string_lossy()
            .into_owned(),
        sessions_custom: loaded
            .config
            .storage
            .sessions_dir
            .is_some_and(|d| !d.is_empty()),
    })
}

/// Choose the folder for new session records, or go back to the default with
/// `None` (DESIGN.md 4.13.1). The folder is checked first; nothing is moved.
pub fn set_sessions_dir_in(
    home: &Path,
    dir: Option<&str>,
) -> Result<SessionsDirView, SettingsError> {
    let mut config = config::load(home)?.config;
    config.storage.sessions_dir = match dir {
        Some(d) => Some(
            session_dir::validate_sessions_dir(d)?
                .to_string_lossy()
                .into_owned(),
        ),
        None => None,
    };
    config::save(home, &config)?;
    Ok(SessionsDirView {
        sessions_path: session_dir::sessions_root(home)
            .to_string_lossy()
            .into_owned(),
        sessions_custom: dir.is_some(),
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

/// Ask for a folder in a system dialog. `None` means the dialog was closed. The
/// dialog is opened here, so the page never gets a dialog permission.
#[tauri::command]
pub async fn settings_pick_sessions_dir(app: tauri::AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog()
        .file()
        .blocking_pick_folder()
        .and_then(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn settings_set_sessions_dir(dir: Option<String>) -> Result<SessionsDirView, SettingsError> {
    set_sessions_dir_in(&home()?, dir.as_deref())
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
            conversation_retention: Some(Retention::Days7),
            scrollback_lines: 20_000,
            font_family: "MesloLGM Nerd Font".to_owned(),
            confirm_close: false,
            whats_new_seen: None,
            offer_save_password: Some(false),
            skip_welcome: Some(true),
            check_updates_on_start: Some(false),
        }
    }

    #[test]
    fn skip_welcome_is_camel_case_and_survives_a_save() {
        let d = Dir::new("skip-welcome");

        set_in(&d.0, view()).expect("set");
        let json = serde_json::to_value(get_in(&d.0).expect("get").settings).expect("json");

        assert_eq!(json["skipWelcome"], true);
        let text = std::fs::read_to_string(d.0.join("config.toml")).expect("read");
        assert!(text.contains("skip_welcome = true"), "{text}");
    }

    #[test]
    fn skip_welcome_a_window_that_does_not_send_it_keeps_what_is_on_disk() {
        let d = Dir::new("skip-welcome-keep");
        set_in(&d.0, view()).expect("set");

        set_in(
            &d.0,
            SettingsView {
                skip_welcome: None,
                ..view()
            },
        )
        .expect("set again");

        assert_eq!(get_in(&d.0).expect("get").settings.skip_welcome, Some(true));
    }

    #[test]
    fn skip_welcome_with_no_file_the_welcome_page_is_shown() {
        let d = Dir::new("skip-welcome-default");
        assert_eq!(
            get_in(&d.0).expect("get").settings.skip_welcome,
            Some(false)
        );
    }

    #[test]
    fn updates_the_check_setting_is_camel_case_and_survives_a_save() {
        let d = Dir::new("updates-check");

        set_in(&d.0, view()).expect("set");
        let json = serde_json::to_value(get_in(&d.0).expect("get").settings).expect("json");

        assert_eq!(json["checkUpdatesOnStart"], false);
        let text = std::fs::read_to_string(d.0.join("config.toml")).expect("read");
        assert!(text.contains("check_on_start = false"), "{text}");
    }

    #[test]
    fn updates_a_window_that_does_not_send_the_setting_keeps_what_is_on_disk() {
        let d = Dir::new("updates-keep");
        set_in(&d.0, view()).expect("set");

        set_in(
            &d.0,
            SettingsView {
                check_updates_on_start: None,
                ..view()
            },
        )
        .expect("set again");

        assert_eq!(
            get_in(&d.0).expect("get").settings.check_updates_on_start,
            Some(false)
        );
    }

    #[test]
    fn updates_with_no_file_the_check_is_on() {
        let d = Dir::new("updates-default");
        assert_eq!(
            get_in(&d.0).expect("get").settings.check_updates_on_start,
            Some(true)
        );
    }

    #[test]
    fn updates_saving_settings_keeps_the_skipped_version() {
        let d = Dir::new("updates-skipped");
        std::fs::write(
            d.0.join("config.toml"),
            "schema_version = 1\n[updates]\nskipped_version = \"0.3.2\"\n",
        )
        .expect("write");

        set_in(&d.0, view()).expect("set");

        let text = std::fs::read_to_string(d.0.join("config.toml")).expect("read");
        assert!(text.contains("skipped_version = \"0.3.2\""), "{text}");
    }

    #[test]
    fn ssh_password_the_offer_setting_is_camel_case_and_survives_a_save() {
        let d = Dir::new("offer");

        set_in(&d.0, view()).expect("set");
        let state = get_in(&d.0).expect("get");
        let json = serde_json::to_value(&state.settings).expect("json");

        assert_eq!(json["offerSavePassword"], false);
        let text = std::fs::read_to_string(d.0.join("config.toml")).expect("read");
        assert!(text.contains("offer_save_password = false"), "{text}");
    }

    #[test]
    fn ssh_password_a_window_that_does_not_send_the_setting_keeps_what_is_on_disk() {
        let d = Dir::new("offer-keep");
        set_in(&d.0, view()).expect("set");

        set_in(
            &d.0,
            SettingsView {
                offer_save_password: None,
                ..view()
            },
        )
        .expect("set again");

        assert_eq!(
            get_in(&d.0).expect("get").settings.offer_save_password,
            Some(false)
        );
    }

    #[test]
    fn ssh_password_with_no_file_the_offer_is_on() {
        let d = Dir::new("offer-default");
        assert_eq!(
            get_in(&d.0).expect("get").settings.offer_save_password,
            Some(true)
        );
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
        assert!(state.settings.confirm_close);
    }

    #[test]
    fn the_close_confirmation_is_camel_case_and_survives_a_save() {
        let d = Dir::new("confirm");

        set_in(&d.0, view()).expect("set");
        let state = get_in(&d.0).expect("get");
        let json = serde_json::to_value(&state.settings).expect("json");

        assert_eq!(json["confirmClose"], false);
        assert!(!state.settings.confirm_close);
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
    fn a_chosen_folder_is_reported_kept_across_settings_saves_and_nothing_is_moved() {
        let d = Dir::new("choose");
        let old = serux_store::session_dir::create(
            &d.0,
            &serux_types::ids::DeviceId::new("thor-a").expect("id"),
            time::OffsetDateTime::now_utc(),
        )
        .expect("create");
        let target = d.0.join("elsewhere");

        let r = set_sessions_dir_in(&d.0, target.to_str()).expect("set");
        set_in(&d.0, view()).expect("save settings");
        let state = get_in(&d.0).expect("get");

        assert!(r.sessions_custom);
        assert_eq!(PathBuf::from(&state.sessions_path), target);
        assert!(state.sessions_custom);
        assert!(old.path.is_dir(), "the old record stays");
        assert_eq!(std::fs::read_dir(&target).expect("dir").count(), 0);
    }

    #[test]
    fn a_refused_folder_leaves_the_file_as_it_was() {
        let d = Dir::new("refuse");
        set_in(&d.0, view()).expect("set");
        let before = std::fs::read(d.0.join("config.toml")).expect("read");

        let err = set_sessions_dir_in(&d.0, Some("relative/dir")).expect_err("refused");

        assert!(
            err.message.contains("sessionsDir.notAbsolute"),
            "{}",
            err.message
        );
        assert_eq!(
            std::fs::read(d.0.join("config.toml")).expect("read"),
            before
        );
    }

    #[test]
    fn going_back_to_the_default_drops_the_key() {
        let d = Dir::new("reset");
        set_sessions_dir_in(&d.0, d.0.join("x").to_str()).expect("set");

        let r = set_sessions_dir_in(&d.0, None).expect("reset");

        assert!(!r.sessions_custom);
        assert_eq!(PathBuf::from(r.sessions_path), d.0.join("sessions"));
        let text = std::fs::read_to_string(d.0.join("config.toml")).expect("read");
        assert!(!text.contains("sessions_dir"));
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
        assert_eq!(json["retention"], "90d");
        assert_eq!(json["conversationRetention"], "7d");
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

    #[test]
    fn a_window_that_does_not_send_the_conversation_retention_leaves_it_as_stored() {
        let d = Dir::new("conv-keep");
        let mut c = Config::default();
        c.storage.conversation_retention = Retention::Never;
        config::save(&d.0, &c).expect("save");
        let mut json = serde_json::to_value(view()).expect("json");
        json.as_object_mut()
            .expect("object")
            .remove("conversationRetention");
        let from_old_window: SettingsView = serde_json::from_value(json).expect("view");

        let saved = set_in(&d.0, from_old_window).expect("set");

        assert_eq!(saved.conversation_retention, Some(Retention::Never));
        assert_eq!(saved.retention, Retention::Days90);
    }

    #[test]
    fn the_conversation_retention_is_saved_when_the_window_sends_it() {
        let d = Dir::new("conv-set");

        let saved = set_in(&d.0, view()).expect("set");

        assert_eq!(saved.conversation_retention, Some(Retention::Days7));
        let on_disk = config::load(&d.0).expect("load").config.storage;
        assert_eq!(on_disk.conversation_retention, Retention::Days7);
    }

    #[test]
    fn a_window_that_does_not_send_the_whats_new_version_leaves_it_as_stored() {
        let d = Dir::new("wn-keep");
        let mut c = Config::default();
        c.appearance.whats_new_seen = Some("0.2.0".to_owned());
        config::save(&d.0, &c).expect("save");
        let mut json = serde_json::to_value(view()).expect("json");
        json.as_object_mut().expect("object").remove("whatsNewSeen");
        let from_old_window: SettingsView = serde_json::from_value(json).expect("view");

        let saved = set_in(&d.0, from_old_window).expect("set");

        assert_eq!(saved.whats_new_seen.as_deref(), Some("0.2.0"));
        assert_eq!(saved.retention, Retention::Days90);
    }

    #[test]
    fn the_whats_new_version_is_camel_case_and_saved_when_the_window_sends_it() {
        let d = Dir::new("wn-set");
        let mut v = view();
        v.whats_new_seen = Some("0.2.0".to_owned());

        let saved = set_in(&d.0, v).expect("set");

        let json = serde_json::to_value(&saved).expect("json");
        assert_eq!(json["whatsNewSeen"], "0.2.0");
        let on_disk = config::load(&d.0).expect("load").config.appearance;
        assert_eq!(on_disk.whats_new_seen.as_deref(), Some("0.2.0"));
        assert_eq!(
            get_in(&d.0)
                .expect("get")
                .settings
                .whats_new_seen
                .as_deref(),
            Some("0.2.0")
        );
    }
}
