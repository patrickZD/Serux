//! Key bindings in `<SERUX_HOME>/keymap.toml` (DESIGN.md 4.19.1, ADR-0032, T39).
//!
//! The file lists only the bindings that differ from the built-in defaults. A
//! file that cannot be used (not TOML, newer than this Serux, a key spelled
//! wrongly, two commands on one key in one scope) gives the defaults for the
//! whole file plus a reason, and is never touched (RL-27).

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::StoreError;

/// File name under `<SERUX_HOME>`.
pub const KEYMAP_FILE: &str = "keymap.toml";
/// Format version written today.
pub const KEYMAP_SCHEMA: u32 = 1;

/// Where a binding applies (DESIGN.md 4.19). `Ai` is the AI panel: a key there
/// runs only while the focus is inside it. `ai.send_to_chat` is registered in
/// `Terminal` and also runs while the AI input box has the focus (the window
/// decides; see `ui/src/keys/keymap.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Scope {
    #[serde(rename = "focus:terminal")]
    Terminal,
    #[serde(rename = "focus:app")]
    App,
    #[serde(rename = "focus:ai")]
    Ai,
}

/// A command Serux registers, with the key it has out of the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandDef {
    pub id: &'static str,
    pub default_keys: &'static str,
    pub scope: Scope,
}

/// The commands with a default key (DESIGN.md 4.19).
pub const COMMANDS: [CommandDef; 15] = [
    CommandDef {
        id: "terminal.next_tab",
        default_keys: "Ctrl+Tab",
        scope: Scope::App,
    },
    CommandDef {
        id: "session.new",
        default_keys: "Ctrl+T",
        scope: Scope::App,
    },
    CommandDef {
        id: "terminal.close_tab",
        default_keys: "Ctrl+W",
        scope: Scope::Terminal,
    },
    CommandDef {
        id: "device.toggle_sidebar",
        default_keys: "Ctrl+[",
        scope: Scope::App,
    },
    CommandDef {
        id: "ai.toggle_sidebar",
        default_keys: "Ctrl+]",
        scope: Scope::App,
    },
    CommandDef {
        id: "ai.ask_on_selection",
        default_keys: "Ctrl+I",
        scope: Scope::Terminal,
    },
    CommandDef {
        id: "ai.send_to_chat",
        default_keys: "Ctrl+L",
        scope: Scope::Terminal,
    },
    // The person takes the connection back from a running AI action (DESIGN.md 3.3,
    // 4.19, AC-166). The window only grabs this key while an action holds the lease.
    CommandDef {
        id: "console.takeover",
        default_keys: "Ctrl+Shift+H",
        scope: Scope::Terminal,
    },
    // A bare Esc is allowed only here: in the terminal it belongs to the device.
    CommandDef {
        id: "ai.stop",
        default_keys: "Escape",
        scope: Scope::Ai,
    },
    // T175, DESIGN.md §3.6.2: close the current chat tab in the sidebar.
    CommandDef {
        id: "ai.close_chat",
        default_keys: "Ctrl+W",
        scope: Scope::Ai,
    },
    // T175, DESIGN.md §3.6.2: switch to the next/previous chat tab.
    CommandDef {
        id: "ai.chat_next",
        default_keys: "Ctrl+PageDown",
        scope: Scope::Ai,
    },
    CommandDef {
        id: "ai.chat_prev",
        default_keys: "Ctrl+PageUp",
        scope: Scope::Ai,
    },
    CommandDef {
        id: "settings.open",
        default_keys: "Ctrl+,",
        scope: Scope::App,
    },
    CommandDef {
        id: "palette.open",
        default_keys: "Ctrl+K",
        scope: Scope::App,
    },
    // ADR-0071: show or hide the bottom panel that holds the local terminals.
    CommandDef {
        id: "view.toggle_bottom",
        default_keys: "Ctrl+`",
        scope: Scope::App,
    },
];

/// One binding in force.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    pub command: String,
    pub keys: String,
    pub when: Scope,
}

/// What was read: the bindings in force, and why the file was not used, if so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub bindings: Vec<Binding>,
    pub problem: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct KeymapFile {
    schema_version: u32,
    #[serde(default)]
    binding: Vec<Binding>,
}

/// The built-in bindings, in the order of [`COMMANDS`].
pub fn defaults() -> Vec<Binding> {
    COMMANDS
        .iter()
        .map(|c| Binding {
            command: c.id.to_owned(),
            keys: c.default_keys.to_owned(),
            when: c.scope,
        })
        .collect()
}

const MODIFIERS: [&str; 4] = ["Ctrl", "Alt", "Shift", "Meta"];
const NAMED: [&str; 15] = [
    "Tab",
    "Enter",
    "Escape",
    "Space",
    "Up",
    "Down",
    "Left",
    "Right",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Insert",
    "Delete",
    "Backspace",
];

fn is_function_key(key: &str) -> bool {
    key.strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=12).contains(&n))
}

/// The one spelling of a key combination, or why it is not accepted. Modifiers
/// come in the order Ctrl, Alt, Shift, Meta; the key is one character (letters
/// upper case), `F1` to `F12`, or a named key. A combination with no Ctrl, Alt
/// or Meta is refused unless it is a function key: it would take ordinary typing
/// away from the terminal.
pub fn normalize_keys(text: &str) -> Result<String, String> {
    // A key that is itself "+" is written last: "Ctrl++". Take it off first, so
    // the split below sees only the modifiers.
    let (head, plus_key) = match text.strip_suffix("++") {
        Some(rest) => (rest, true),
        None if text == "+" => ("", true),
        None => (text, false),
    };
    let mut parts: Vec<&str> = if head.is_empty() && plus_key {
        Vec::new()
    } else {
        head.split('+').collect()
    };
    let mut key: Option<String> = if plus_key { Some("+".to_owned()) } else { None };
    if key.is_none() {
        key = parts.pop().map(str::to_owned);
    }
    let mut mods = [false; 4];
    for part in parts {
        let Some(pos) = MODIFIERS.iter().position(|m| m.eq_ignore_ascii_case(part)) else {
            return Err(format!("{part:?} is not a modifier"));
        };
        if mods[pos] {
            return Err(format!("{part} is given twice"));
        }
        mods[pos] = true;
    }
    let key = key.filter(|k| !k.is_empty());
    let key = key.ok_or_else(|| "no key after the modifiers".to_owned())?;
    let key = if let Some(named) = NAMED.iter().find(|n| n.eq_ignore_ascii_case(&key)) {
        (*named).to_owned()
    } else if key.chars().count() == 1 || is_function_key(&key.to_uppercase()) {
        key.to_uppercase()
    } else {
        return Err(format!("{key:?} is not a key"));
    };
    let has_command_modifier = mods[0] || mods[1] || mods[3];
    if !has_command_modifier && !is_function_key(&key) {
        return Err("a key needs Ctrl, Alt or Meta, or must be F1 to F12".to_owned());
    }
    let mut out = String::new();
    for (name, on) in MODIFIERS.iter().zip(mods) {
        if on {
            out.push_str(name);
            out.push('+');
        }
    }
    out.push_str(&key);
    Ok(out)
}

/// Like [`normalize_keys`], but a bare `Escape` is accepted in the AI panel
/// scope. Anywhere else Esc stays with the device (vim, `less`, menus on the
/// target), so the same text is refused there (RL-27).
pub fn normalize_keys_in(text: &str, scope: Scope) -> Result<String, String> {
    if scope == Scope::Ai && text.eq_ignore_ascii_case("escape") {
        return Ok("Escape".to_owned());
    }
    normalize_keys(text)
}

/// Check a full set of bindings: known commands, the scope each was registered
/// with, valid spellings, and one command per key in one scope. Returns the
/// bindings with keys in their canonical spelling.
pub fn validate(bindings: &[Binding]) -> Result<Vec<Binding>, StoreError> {
    let mut out = Vec::with_capacity(bindings.len());
    for b in bindings {
        let Some(def) = COMMANDS.iter().find(|c| c.id == b.command) else {
            // Unknown commands are skipped when reading; here they are an error so a
            // typo in a save is not silently dropped.
            return Err(StoreError::InvalidInput(format!(
                "unknown command {:?}",
                b.command
            )));
        };
        if b.when != def.scope {
            return Err(StoreError::InvalidInput(format!(
                "{} belongs to a different scope",
                b.command
            )));
        }
        let keys = normalize_keys_in(&b.keys, b.when)
            .map_err(|why| StoreError::InvalidInput(format!("{}: {why}", b.command)))?;
        out.push(Binding {
            command: b.command.clone(),
            keys,
            when: b.when,
        });
    }
    check_conflicts(&merge(&out))?;
    Ok(out)
}

/// The defaults with the given overrides laid over them.
pub fn merge(overrides: &[Binding]) -> Vec<Binding> {
    defaults()
        .into_iter()
        .map(|d| {
            overrides
                .iter()
                .find(|o| o.command == d.command)
                .cloned()
                .unwrap_or(d)
        })
        .collect()
}

fn check_conflicts(bindings: &[Binding]) -> Result<(), StoreError> {
    let mut seen: HashMap<(Scope, &str), &str> = HashMap::new();
    for b in bindings {
        if let Some(other) = seen.insert((b.when, b.keys.as_str()), b.command.as_str()) {
            return Err(StoreError::InvalidInput(format!(
                "{} is used by both {} and {}",
                b.keys, other, b.command
            )));
        }
    }
    Ok(())
}

fn parse(text: &str) -> Result<Vec<Binding>, String> {
    let value: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    match value
        .get("schema_version")
        .and_then(toml::Value::as_integer)
    {
        Some(v) if v > i64::from(KEYMAP_SCHEMA) => {
            return Err(format!(
                "schema_version {v} is newer than this Serux reads ({KEYMAP_SCHEMA})"
            ));
        }
        Some(_) => {}
        None => return Err("schema_version is missing".to_owned()),
    }
    let file: KeymapFile = value
        .try_into()
        .map_err(|e: toml::de::Error| e.to_string())?;
    // Commands this version does not know are left out, so a file written by a
    // newer Serux still opens.
    let known: Vec<Binding> = file
        .binding
        .into_iter()
        .filter(|b| COMMANDS.iter().any(|c| c.id == b.command))
        .collect();
    validate(&known).map_err(|e| e.to_string())
}

/// Read `<home>/keymap.toml`. Never fails because of the file's content; only a
/// read error that is not "not found" is an error.
pub fn load(home: &Path) -> Result<Loaded, StoreError> {
    let text = match std::fs::read_to_string(home.join(KEYMAP_FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Loaded {
                bindings: defaults(),
                problem: None,
            })
        }
        Err(e) => return Err(e.into()),
    };
    Ok(match parse(&text) {
        Ok(overrides) => Loaded {
            bindings: merge(&overrides),
            problem: None,
        },
        Err(why) => Loaded {
            bindings: defaults(),
            problem: Some(format!("{KEYMAP_FILE}: {why}")),
        },
    })
}

/// Save the bindings that differ from the defaults. An empty list restores the
/// defaults by writing a file with no bindings. Checked first; temporary file,
/// then rename.
pub fn save(home: &Path, overrides: &[Binding]) -> Result<Vec<Binding>, StoreError> {
    let checked = validate(overrides)?;
    let defaults = defaults();
    let differing: Vec<Binding> = checked
        .into_iter()
        .filter(|b| !defaults.contains(b))
        .collect();
    let text = toml::to_string_pretty(&KeymapFile {
        schema_version: KEYMAP_SCHEMA,
        binding: differing.clone(),
    })
    .map_err(|e| StoreError::InvalidDocument {
        file: KEYMAP_FILE.to_owned(),
        why: e.to_string(),
    })?;
    std::fs::create_dir_all(home)?;
    let path = home.join(KEYMAP_FILE);
    let tmp = home.join("keymap.toml.tmp");
    std::fs::write(&tmp, text)?;
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(merge(&differing))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn b(command: &str, keys: &str, when: Scope) -> Binding {
        Binding {
            command: command.to_owned(),
            keys: keys.to_owned(),
            when,
        }
    }

    fn write(dir: &TempDir, text: &str) {
        std::fs::write(dir.path().join(KEYMAP_FILE), text).expect("write");
    }

    fn read(dir: &TempDir) -> String {
        std::fs::read_to_string(dir.path().join(KEYMAP_FILE)).expect("read")
    }

    fn keys_of(list: &[Binding], command: &str) -> String {
        list.iter()
            .find(|x| x.command == command)
            .map(|x| x.keys.clone())
            .expect("command present")
    }

    #[test]
    fn the_defaults_are_the_commands_of_the_design() {
        let d = defaults();

        let got: Vec<(&str, &str, Scope)> = d
            .iter()
            .map(|x| (x.command.as_str(), x.keys.as_str(), x.when))
            .collect();
        assert_eq!(
            got,
            vec![
                ("terminal.next_tab", "Ctrl+Tab", Scope::App),
                ("session.new", "Ctrl+T", Scope::App),
                ("terminal.close_tab", "Ctrl+W", Scope::Terminal),
                ("device.toggle_sidebar", "Ctrl+[", Scope::App),
                ("ai.toggle_sidebar", "Ctrl+]", Scope::App),
                ("ai.ask_on_selection", "Ctrl+I", Scope::Terminal),
                ("ai.send_to_chat", "Ctrl+L", Scope::Terminal),
                ("console.takeover", "Ctrl+Shift+H", Scope::Terminal),
                ("ai.stop", "Escape", Scope::Ai),
                ("ai.close_chat", "Ctrl+W", Scope::Ai),
                ("ai.chat_next", "Ctrl+PageDown", Scope::Ai),
                ("ai.chat_prev", "Ctrl+PageUp", Scope::Ai),
                ("settings.open", "Ctrl+,", Scope::App),
                ("palette.open", "Ctrl+K", Scope::App),
                ("view.toggle_bottom", "Ctrl+`", Scope::App),
            ]
        );
    }

    #[test]
    fn the_ai_commands_have_their_keys_and_scopes() {
        let d = defaults();
        let find = |id: &str| d.iter().find(|x| x.command == id).cloned().expect(id);

        assert_eq!(find("ai.toggle_sidebar").keys, "Ctrl+]");
        assert_eq!(find("ai.toggle_sidebar").when, Scope::App);
        assert_eq!(find("ai.ask_on_selection").keys, "Ctrl+I");
        assert_eq!(find("ai.ask_on_selection").when, Scope::Terminal);
        assert_eq!(find("ai.send_to_chat").keys, "Ctrl+L");
        assert_eq!(find("ai.send_to_chat").when, Scope::Terminal);
        assert_eq!(find("ai.stop").keys, "Escape");
        assert_eq!(find("ai.stop").when, Scope::Ai);
        assert_eq!(find("ai.close_chat").keys, "Ctrl+W");
        assert_eq!(find("ai.close_chat").when, Scope::Ai);
        assert_eq!(find("ai.chat_next").keys, "Ctrl+PageDown");
        assert_eq!(find("ai.chat_next").when, Scope::Ai);
        assert_eq!(find("ai.chat_prev").keys, "Ctrl+PageUp");
        assert_eq!(find("ai.chat_prev").when, Scope::Ai);
        assert_eq!(
            d.iter().filter(|x| x.command.starts_with("ai.")).count(),
            7,
            "ai.* commands: toggle_sidebar, ask, send_to_chat, stop, close_chat, chat_next, chat_prev"
        );
    }

    #[test]
    fn the_ai_scope_serializes_as_focus_ai() {
        let json = serde_json::to_value(Scope::Ai).expect("json");

        assert_eq!(json, "focus:ai");
    }

    #[test]
    fn a_bare_escape_is_for_the_ai_panel_only() {
        let dir = TempDir::new();

        // Esc is the key vim and other full-screen programs need, so no terminal or
        // app command may take it (RL-27).
        assert!(save(
            dir.path(),
            &[b("terminal.close_tab", "Escape", Scope::Terminal)]
        )
        .is_err());
        assert!(save(dir.path(), &[b("session.new", "escape", Scope::App)]).is_err());
        assert!(save(
            dir.path(),
            &[b("ai.ask_on_selection", "Escape", Scope::Terminal)]
        )
        .is_err());
        assert!(!dir.path().join(KEYMAP_FILE).exists());

        let saved = save(dir.path(), &[b("ai.stop", "Ctrl+Shift+S", Scope::Ai)]).expect("save");
        assert_eq!(keys_of(&saved, "ai.stop"), "Ctrl+Shift+S");
        let back = save(dir.path(), &[b("ai.stop", "escape", Scope::Ai)]).expect("save");
        assert_eq!(keys_of(&back, "ai.stop"), "Escape");
    }

    #[test]
    fn a_plain_letter_is_still_refused_in_the_ai_scope() {
        let dir = TempDir::new();

        assert!(save(dir.path(), &[b("ai.stop", "Q", Scope::Ai)]).is_err());
    }

    #[test]
    fn an_ai_command_cannot_move_to_another_scope() {
        let dir = TempDir::new();

        assert!(save(dir.path(), &[b("ai.stop", "Ctrl+Q", Scope::App)]).is_err());
        assert!(save(dir.path(), &[b("ai.send_to_chat", "Ctrl+L", Scope::App)]).is_err());
    }

    #[test]
    fn two_ai_commands_on_one_key_in_one_scope_are_refused_but_other_scopes_may_share() {
        let dir = TempDir::new();

        let err = save(
            dir.path(),
            &[b("ai.send_to_chat", "Ctrl+I", Scope::Terminal)],
        )
        .expect_err("same scope");
        assert!(err.to_string().contains("ai.ask_on_selection"), "{err}");

        // Ctrl+K is the palette in the app scope; the terminal scope may reuse it.
        let saved = save(
            dir.path(),
            &[b("ai.send_to_chat", "Ctrl+K", Scope::Terminal)],
        )
        .expect("other scope");
        assert_eq!(keys_of(&saved, "ai.send_to_chat"), "Ctrl+K");
    }

    #[test]
    fn a_file_from_before_the_ai_commands_reads_with_their_defaults() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1
[[binding]]
command = \"session.new\"
keys = \"Ctrl+N\"
when = \"focus:app\"
",
        );

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.problem, None);
        assert_eq!(keys_of(&loaded.bindings, "session.new"), "Ctrl+N");
        assert_eq!(keys_of(&loaded.bindings, "ai.ask_on_selection"), "Ctrl+I");
        assert_eq!(keys_of(&loaded.bindings, "ai.send_to_chat"), "Ctrl+L");
        assert_eq!(keys_of(&loaded.bindings, "ai.stop"), "Escape");
    }

    #[test]
    fn a_file_that_gives_escape_to_a_terminal_command_falls_back_to_the_defaults() {
        let dir = TempDir::new();
        let text = "schema_version = 1
[[binding]]
command = \"terminal.close_tab\"
keys = \"Escape\"
when = \"focus:terminal\"
";
        write(&dir, text);

        let loaded = load(dir.path()).expect("load");

        assert!(loaded.problem.is_some());
        assert_eq!(loaded.bindings, defaults());
        assert_eq!(read(&dir), text);
    }

    #[test]
    fn the_defaults_have_no_conflict_and_are_all_valid() {
        let d = defaults();

        assert!(validate(&d).is_ok());
        for x in &d {
            assert_eq!(
                normalize_keys_in(&x.keys, x.when).as_deref(),
                Ok(x.keys.as_str())
            );
        }
    }

    #[test]
    fn keys_are_written_one_way() {
        assert_eq!(normalize_keys("ctrl+t").as_deref(), Ok("Ctrl+T"));
        assert_eq!(
            normalize_keys("SHIFT+ctrl+h").as_deref(),
            Ok("Ctrl+Shift+H")
        );
        assert_eq!(
            normalize_keys("Meta+Alt+Ctrl+Shift+x").as_deref(),
            Ok("Ctrl+Alt+Shift+Meta+X")
        );
        assert_eq!(normalize_keys("ctrl+tab").as_deref(), Ok("Ctrl+Tab"));
        assert_eq!(normalize_keys("ctrl+pageup").as_deref(), Ok("Ctrl+PageUp"));
        assert_eq!(normalize_keys("f5").as_deref(), Ok("F5"));
        assert_eq!(normalize_keys("Ctrl+,").as_deref(), Ok("Ctrl+,"));
        assert_eq!(normalize_keys("Ctrl+[").as_deref(), Ok("Ctrl+["));
        assert_eq!(normalize_keys("ctrl+]").as_deref(), Ok("Ctrl+]"));
        assert_eq!(normalize_keys("Ctrl++").as_deref(), Ok("Ctrl++"));
    }

    #[test]
    fn a_function_key_needs_no_modifier() {
        assert_eq!(normalize_keys("F1").as_deref(), Ok("F1"));
        assert_eq!(normalize_keys("F12").as_deref(), Ok("F12"));
        assert!(normalize_keys("F13").is_err());
        assert!(normalize_keys("F0").is_err());
    }

    #[test]
    fn a_key_that_would_take_ordinary_typing_is_refused() {
        for text in ["T", "Shift+T", "Tab", "Enter", "Space", "Shift+Tab", "Up"] {
            assert!(normalize_keys(text).is_err(), "{text}");
        }
    }

    #[test]
    fn alt_and_meta_alone_are_enough() {
        assert_eq!(normalize_keys("Alt+Left").as_deref(), Ok("Alt+Left"));
        assert_eq!(normalize_keys("Meta+K").as_deref(), Ok("Meta+K"));
    }

    #[test]
    fn spellings_that_are_not_keys_are_refused() {
        for text in [
            "",
            "Ctrl",
            "Ctrl+",
            "Ctrl+Shift",
            "Ctrl+Ctrl+T",
            "Ctrl+Foo",
            "Foo+T",
            "Ctrl+TT",
            "Ctrl+T+W",
        ] {
            assert!(normalize_keys(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn a_missing_file_gives_the_defaults_and_is_not_created() {
        let dir = TempDir::new();

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.bindings, defaults());
        assert_eq!(loaded.problem, None);
        assert!(!dir.path().join(KEYMAP_FILE).exists());
    }

    #[test]
    fn a_file_lays_its_bindings_over_the_defaults() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1\n[[binding]]\ncommand = \"session.new\"\nkeys = \"ctrl+n\"\nwhen = \"focus:app\"\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.problem, None);
        assert_eq!(keys_of(&loaded.bindings, "session.new"), "Ctrl+N");
        assert_eq!(keys_of(&loaded.bindings, "settings.open"), "Ctrl+,");
        assert_eq!(loaded.bindings.len(), COMMANDS.len());
    }

    #[test]
    fn a_file_that_is_not_toml_falls_back_and_is_left_alone() {
        let dir = TempDir::new();
        let broken = "schema_version = 1\n[[binding\n";
        write(&dir, broken);

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.bindings, defaults());
        assert!(loaded.problem.is_some_and(|p| p.contains("keymap.toml")));
        assert_eq!(read(&dir), broken);
    }

    #[test]
    fn a_newer_file_falls_back_with_a_reason_that_says_so() {
        let dir = TempDir::new();
        let newer = "schema_version = 2\n[[binding]]\ncommand = 5\n";
        write(&dir, newer);

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.bindings, defaults());
        assert!(loaded.problem.is_some_and(|p| p.contains("newer")));
        assert_eq!(read(&dir), newer);
    }

    #[test]
    fn a_file_with_no_version_falls_back() {
        let dir = TempDir::new();
        write(
            &dir,
            "[[binding]]\ncommand = \"session.new\"\nkeys = \"Ctrl+N\"\nwhen = \"focus:app\"\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.bindings, defaults());
        assert!(loaded.problem.is_some_and(|p| p.contains("schema_version")));
    }

    #[test]
    fn a_misspelt_key_sends_the_whole_file_back_to_the_defaults() {
        let dir = TempDir::new();
        // One good binding and one bad: the good one is not kept either.
        let text = "schema_version = 1\n\
            [[binding]]\ncommand = \"session.new\"\nkeys = \"Ctrl+N\"\nwhen = \"focus:app\"\n\
            [[binding]]\ncommand = \"settings.open\"\nkeys = \"Ctrl+Nope\"\nwhen = \"focus:app\"\n";
        write(&dir, text);

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.bindings, defaults());
        assert!(loaded.problem.is_some_and(|p| p.contains("settings.open")));
        assert_eq!(read(&dir), text);
    }

    #[test]
    fn two_commands_on_one_key_in_one_scope_fall_back() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1\n[[binding]]\ncommand = \"session.new\"\nkeys = \"Ctrl+K\"\nwhen = \"focus:app\"\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.bindings, defaults());
        let why = loaded.problem.expect("problem");
        assert!(why.contains("Ctrl+K"), "{why}");
        assert!(
            why.contains("session.new") && why.contains("palette.open"),
            "{why}"
        );
    }

    #[test]
    fn the_same_key_in_two_scopes_is_allowed() {
        let dir = TempDir::new();
        // Ctrl+T is session.new in the app scope; the terminal scope may reuse it.
        write(
            &dir,
            "schema_version = 1\n[[binding]]\ncommand = \"terminal.close_tab\"\nkeys = \"Ctrl+T\"\nwhen = \"focus:terminal\"\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.problem, None);
        assert_eq!(keys_of(&loaded.bindings, "terminal.close_tab"), "Ctrl+T");
        assert_eq!(keys_of(&loaded.bindings, "session.new"), "Ctrl+T");
    }

    #[test]
    fn a_binding_in_the_wrong_scope_for_its_command_falls_back() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1\n[[binding]]\ncommand = \"terminal.close_tab\"\nkeys = \"Ctrl+W\"\nwhen = \"focus:app\"\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.bindings, defaults());
        assert!(loaded.problem.is_some());
    }

    #[test]
    fn a_command_this_version_does_not_know_is_ignored() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1\n[[binding]]\ncommand = \"ai.new_chat\"\nkeys = \"Ctrl+N\"\nwhen = \"focus:app\"\n\
             [[binding]]\ncommand = \"session.new\"\nkeys = \"Ctrl+N\"\nwhen = \"focus:app\"\n",
        );

        let loaded = load(dir.path()).expect("load");

        assert_eq!(loaded.problem, None);
        assert_eq!(keys_of(&loaded.bindings, "session.new"), "Ctrl+N");
    }

    #[test]
    fn what_was_saved_reads_back_and_only_the_differences_are_written() {
        let dir = TempDir::new();
        let mut all = defaults();
        all.retain(|x| x.command != "session.new");
        all.push(b("session.new", "ctrl+n", Scope::App));

        let saved = save(dir.path(), &all).expect("save");
        let text = read(&dir);
        let loaded = load(dir.path()).expect("load");

        assert_eq!(keys_of(&saved, "session.new"), "Ctrl+N");
        assert_eq!(loaded.bindings, saved);
        assert_eq!(text.matches("[[binding]]").count(), 1, "{text}");
        assert!(
            text.contains("Ctrl+N") && text.contains("schema_version = 1"),
            "{text}"
        );
    }

    #[test]
    fn saving_the_defaults_writes_a_file_with_no_bindings() {
        let dir = TempDir::new();
        save(dir.path(), &[b("session.new", "Ctrl+N", Scope::App)]).expect("save");

        let back = save(dir.path(), &[]).expect("reset");

        assert_eq!(back, defaults());
        assert!(!read(&dir).contains("[[binding]]"));
        assert_eq!(load(dir.path()).expect("load").bindings, defaults());
    }

    #[test]
    fn saving_a_conflict_is_refused_with_both_commands_named_and_writes_nothing() {
        let dir = TempDir::new();

        let err = save(dir.path(), &[b("session.new", "Ctrl+K", Scope::App)])
            .expect_err("refused")
            .to_string();

        assert!(
            err.contains("session.new") && err.contains("palette.open"),
            "{err}"
        );
        assert!(!dir.path().join(KEYMAP_FILE).exists());
    }

    #[test]
    fn saving_a_conflict_with_a_default_that_is_not_in_the_list_is_still_refused() {
        let dir = TempDir::new();

        // Only one binding is sent; the clash is with a default the caller left out.
        assert!(save(dir.path(), &[b("settings.open", "Ctrl+T", Scope::App)]).is_err());
    }

    #[test]
    fn swapping_two_keys_in_one_save_is_not_a_conflict() {
        let dir = TempDir::new();

        let saved = save(
            dir.path(),
            &[
                b("session.new", "Ctrl+K", Scope::App),
                b("palette.open", "Ctrl+T", Scope::App),
            ],
        )
        .expect("save");

        assert_eq!(keys_of(&saved, "session.new"), "Ctrl+K");
        assert_eq!(keys_of(&saved, "palette.open"), "Ctrl+T");
    }

    #[test]
    fn saving_an_unknown_command_or_a_wrong_scope_or_a_bad_key_is_refused() {
        let dir = TempDir::new();

        assert!(save(dir.path(), &[b("nope.nothing", "Ctrl+N", Scope::App)]).is_err());
        assert!(save(dir.path(), &[b("terminal.close_tab", "Ctrl+W", Scope::App)]).is_err());
        assert!(save(dir.path(), &[b("session.new", "N", Scope::App)]).is_err());
        assert!(!dir.path().join(KEYMAP_FILE).exists());
    }

    #[test]
    fn a_refused_save_keeps_the_earlier_file() {
        let dir = TempDir::new();
        save(dir.path(), &[b("session.new", "Ctrl+N", Scope::App)]).expect("save");
        let before = read(&dir);

        assert!(save(dir.path(), &[b("session.new", "Ctrl+K", Scope::App)]).is_err());

        assert_eq!(read(&dir), before);
    }

    #[test]
    fn saving_leaves_no_temporary_file_and_makes_the_folder_if_needed() {
        let dir = TempDir::new();
        let home = dir.path().join("fresh");

        save(&home, &[]).expect("save");

        assert!(home.join(KEYMAP_FILE).exists());
        assert!(!home.join("keymap.toml.tmp").exists());
    }

    #[test]
    fn a_broken_file_is_replaced_only_by_an_explicit_save() {
        let dir = TempDir::new();
        write(&dir, "not toml [[[");
        let _ = load(dir.path()).expect("load");
        assert_eq!(read(&dir), "not toml [[[");

        save(dir.path(), &[]).expect("save");

        assert!(read(&dir).contains("schema_version = 1"));
    }
}
