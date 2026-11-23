//! Key binding commands (T39, DESIGN.md 4.19.1). Wiring only: the rules and the
//! file format live in `serux_store::keymap`.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serux_store::keymap::{self, Binding, Scope};

/// Error sent to the UI. Only a message: no paths, no internals.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct KeymapError {
    pub message: String,
}

impl From<serux_store::StoreError> for KeymapError {
    fn from(e: serux_store::StoreError) -> Self {
        // A refused binding is the person's to fix and is shown as written. Anything
        // touching the disk is a fixed sentence, because an I/O error carries paths.
        let message = match e {
            serux_store::StoreError::InvalidInput(_) => e.to_string(),
            _ => "could not read or save the key bindings".to_owned(),
        };
        Self { message }
    }
}

/// One binding as the window sees it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BindingView {
    pub command: String,
    pub keys: String,
    pub when: Scope,
    /// The key this command has out of the box, so the panel can offer a reset.
    #[serde(default, skip_deserializing)]
    pub default_keys: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct KeymapState {
    pub bindings: Vec<BindingView>,
    pub problem: Option<String>,
}

fn view(bindings: Vec<Binding>) -> Vec<BindingView> {
    bindings
        .into_iter()
        .map(|b| BindingView {
            default_keys: keymap::COMMANDS
                .iter()
                .find(|c| c.id == b.command)
                .map(|c| c.default_keys.to_owned())
                .unwrap_or_default(),
            command: b.command,
            keys: b.keys,
            when: b.when,
        })
        .collect()
}

pub fn get_in(home: &Path) -> Result<KeymapState, KeymapError> {
    let loaded = keymap::load(home)?;
    Ok(KeymapState {
        bindings: view(loaded.bindings),
        problem: loaded.problem,
    })
}

/// Validate, write, and return what is now in force.
pub fn set_in(home: &Path, bindings: Vec<BindingView>) -> Result<Vec<BindingView>, KeymapError> {
    let plain: Vec<Binding> = bindings
        .into_iter()
        .map(|b| Binding {
            command: b.command,
            keys: b.keys,
            when: b.when,
        })
        .collect();
    Ok(view(keymap::save(home, &plain)?))
}

fn home() -> Result<std::path::PathBuf, KeymapError> {
    Ok(serux_store::home::serux_home()?)
}

#[tauri::command]
pub fn keymap_get() -> Result<KeymapState, KeymapError> {
    get_in(&home()?)
}

#[tauri::command]
pub fn keymap_set(bindings: Vec<BindingView>) -> Result<Vec<BindingView>, KeymapError> {
    set_in(&home()?, bindings)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(std::path::PathBuf);
    impl Dir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!("serux-keymap-{}-{tag}", std::process::id()));
            std::fs::create_dir_all(&p).expect("dir");
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn bv(command: &str, keys: &str, when: Scope) -> BindingView {
        BindingView {
            command: command.to_owned(),
            keys: keys.to_owned(),
            when,
            default_keys: String::new(),
        }
    }

    #[test]
    fn with_no_file_the_window_gets_every_default_and_no_problem() {
        let d = Dir::new("none");

        let state = get_in(&d.0).expect("get");

        assert_eq!(state.problem, None);
        assert_eq!(state.bindings.len(), keymap::COMMANDS.len());
        assert!(state.bindings.iter().all(|b| b.keys == b.default_keys));
    }

    #[test]
    fn a_change_comes_back_with_the_default_beside_it_and_is_read_later() {
        let d = Dir::new("roundtrip");

        let back = set_in(&d.0, vec![bv("session.new", "ctrl+n", Scope::App)]).expect("set");
        let state = get_in(&d.0).expect("get");

        let item = |list: &[BindingView]| {
            list.iter()
                .find(|b| b.command == "session.new")
                .cloned()
                .expect("item")
        };
        assert_eq!(item(&back).keys, "Ctrl+N");
        assert_eq!(item(&back).default_keys, "Ctrl+T");
        assert_eq!(item(&state.bindings), item(&back));
    }

    #[test]
    fn a_conflict_is_refused_with_both_commands_named_and_nothing_is_written() {
        let d = Dir::new("conflict");

        let err = set_in(&d.0, vec![bv("session.new", "Ctrl+K", Scope::App)]).expect_err("refused");

        assert!(
            err.message.contains("session.new") && err.message.contains("palette.open"),
            "{}",
            err.message
        );
        assert!(!d.0.join("keymap.toml").exists());
    }

    #[test]
    fn a_broken_file_comes_back_as_defaults_with_the_reason_and_stays_as_it_was() {
        let d = Dir::new("broken");
        std::fs::write(d.0.join("keymap.toml"), "[[[").expect("write");

        let state = get_in(&d.0).expect("get");

        assert!(state.problem.is_some());
        assert!(state.bindings.iter().all(|b| b.keys == b.default_keys));
        assert_eq!(
            std::fs::read_to_string(d.0.join("keymap.toml")).expect("read"),
            "[[["
        );
    }

    #[test]
    fn the_default_key_travels_in_camel_case() {
        let mut item = bv("session.new", "Ctrl+N", Scope::App);
        item.default_keys = "Ctrl+T".to_owned();

        let json = serde_json::to_value(&item).expect("json");

        assert_eq!(json["defaultKeys"], "Ctrl+T");
        assert!(json.get("default_keys").is_none());
    }

    #[test]
    fn the_scope_travels_in_the_form_the_file_uses() {
        let json =
            serde_json::to_value(bv("session.new", "Ctrl+T", Scope::Terminal)).expect("json");

        assert_eq!(json["when"], "focus:terminal");
        let back: BindingView = serde_json::from_value(serde_json::json!({
            "command": "session.new", "keys": "Ctrl+T", "when": "focus:app"
        }))
        .expect("back");
        assert_eq!(back.when, Scope::App);
    }

    #[test]
    fn the_ai_commands_reach_the_window_with_their_scopes_and_defaults() {
        let d = Dir::new("ai");

        let state = get_in(&d.0).expect("get");
        let json = serde_json::to_value(&state.bindings).expect("json");

        let stop = json
            .as_array()
            .and_then(|a| a.iter().find(|b| b["command"] == "ai.stop"))
            .expect("ai.stop");
        assert_eq!(stop["keys"], "Escape");
        assert_eq!(stop["when"], "focus:ai");
        assert_eq!(stop["defaultKeys"], "Escape");
        let send = state
            .bindings
            .iter()
            .find(|b| b.command == "ai.send_to_chat");
        assert_eq!(send.map(|b| b.keys.as_str()), Some("Ctrl+L"));
        let ask = state
            .bindings
            .iter()
            .find(|b| b.command == "ai.ask_on_selection");
        assert_eq!(
            ask.map(|b| (b.keys.as_str(), b.when)),
            Some(("Ctrl+I", Scope::Terminal))
        );
    }

    #[test]
    fn a_bare_escape_on_a_terminal_command_is_refused_and_nothing_is_written() {
        let d = Dir::new("escape");

        let err = set_in(
            &d.0,
            vec![bv("terminal.close_tab", "Escape", Scope::Terminal)],
        )
        .expect_err("refused");

        assert!(
            err.message.contains("terminal.close_tab"),
            "{}",
            err.message
        );
        assert!(!d.0.join("keymap.toml").exists());
    }

    #[test]
    fn an_error_from_the_disk_does_not_carry_a_path() {
        let e = KeymapError::from(serux_store::StoreError::Io(std::io::Error::other(
            "C:/Users/someone/.serux/keymap.toml: denied",
        )));

        assert!(!e.message.contains("someone"));
        assert!(!e.message.contains("keymap.toml"));
    }
}
