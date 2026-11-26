//! Permission rules on disk: `<SERUX_HOME>/rules.toml` and the rules a device
//! profile keeps (DESIGN.md 4.8.3, 4.13.3, T124).
//!
//! The user file follows the same reading rule as `config.toml`: a file that
//! cannot be used (not TOML, written by a newer Serux, a rule out of range) gives
//! no user rules at all plus a reason, and is never overwritten by a read; the
//! person may want to mend it by hand. Unknown keys are ignored. No rule can ever
//! lower R2 or R3 (RL-02, RL-14), so a file that fails to load costs convenience,
//! not safety: the defaults are the careful ones.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serux_types::permission::RuleDecision;

use crate::StoreError;

/// File name under `<SERUX_HOME>`.
pub const RULES_FILE: &str = "rules.toml";
/// Format version written today.
pub const RULES_SCHEMA: u32 = 1;
/// Longest rule id, in characters.
pub const RULE_ID_MAX: usize = 80;
/// Longest pattern, in characters.
pub const RULE_PATTERN_MAX: usize = 200;
/// Longest note, in characters.
pub const RULE_NOTE_MAX: usize = 200;

/// A rule as it is kept in a file (DESIGN.md 4.8.3). The layer is not stored: it
/// is the file or the device it is read from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredRule {
    pub id: String,
    pub decision: RuleDecision,
    /// A console kind or profile id; absent means any console.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub console: Option<String>,
    /// The words that start the command; a last `*` stands for any more arguments.
    #[serde(rename = "match")]
    pub pattern: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl StoredRule {
    /// Is the rule inside the limits the format sets? A pattern is words, with `*`
    /// only as the last one.
    pub fn check(&self) -> Result<(), String> {
        let id_ok = !self.id.is_empty()
            && self.id.chars().count() <= RULE_ID_MAX
            && !self.id.chars().any(char::is_control);
        if !id_ok {
            return Err(format!(
                "rule id {:?} is empty, too long or has control characters",
                self.id
            ));
        }
        let words: Vec<&str> = self.pattern.split_whitespace().collect();
        let star_ok = words
            .iter()
            .enumerate()
            .all(|(i, w)| !w.contains('*') || (*w == "*" && i + 1 == words.len() && i > 0));
        if words.is_empty() || self.pattern.chars().count() > RULE_PATTERN_MAX || !star_ok {
            return Err(format!(
                "rule {:?} has a match that is empty, too long or misplaces `*`",
                self.id
            ));
        }
        if self.pattern.chars().any(char::is_control) {
            return Err(format!(
                "rule {:?} has control characters in its match",
                self.id
            ));
        }
        let long_note = self
            .note
            .as_ref()
            .is_some_and(|n| n.chars().count() > RULE_NOTE_MAX);
        let long_console = self
            .console
            .as_ref()
            .is_some_and(|c| c.is_empty() || c.chars().count() > 60);
        if long_note || long_console {
            return Err(format!(
                "rule {:?} has a note or console out of range",
                self.id
            ));
        }
        Ok(())
    }
}

/// Replace `path` in one step: a temporary file next to it, then a rename.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, bytes)?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// What happened to a rule, for the audit event `rule.changed` (DESIGN.md 4.13.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleOp {
    Add,
    Remove,
}

/// The payload of `rule.changed`: `op`, `layer`, `rule_id`, `decision`, `match`,
/// `console`. The caller writes the event before it changes the rule, and does not
/// change it when the event cannot be written (RL-10).
pub fn rule_changed_payload(
    op: RuleOp,
    layer: serux_types::permission::RuleLayer,
    rule: &StoredRule,
) -> serde_json::Value {
    serde_json::json!({
        "op": match op { RuleOp::Add => "add", RuleOp::Remove => "remove" },
        "layer": layer,
        "rule_id": rule.id,
        "decision": rule.decision,
        "match": rule.pattern,
        "console": rule.console,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RulesFile {
    schema_version: u32,
    #[serde(default, rename = "rule")]
    rules: Vec<StoredRule>,
}

/// What reading the user file gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedRules {
    /// The rules in force; empty when the file was missing or could not be used.
    pub rules: Vec<StoredRule>,
    /// Why the file was not used, if it was not.
    pub problem: Option<String>,
}

fn parse(text: &str) -> Result<Vec<StoredRule>, String> {
    let value: toml::Value = toml::from_str(text).map_err(|e| e.to_string())?;
    match value
        .get("schema_version")
        .and_then(toml::Value::as_integer)
    {
        Some(v) if v > i64::from(RULES_SCHEMA) => {
            return Err(format!(
                "schema_version {v} is newer than this Serux reads ({RULES_SCHEMA})"
            ))
        }
        Some(_) => {}
        None => return Err("schema_version is missing".to_owned()),
    }
    let file: RulesFile = value
        .try_into()
        .map_err(|e: toml::de::Error| e.to_string())?;
    let mut seen = std::collections::HashSet::new();
    for rule in &file.rules {
        rule.check()?;
        if !seen.insert(rule.id.as_str()) {
            return Err(format!("rule id {:?} appears more than once", rule.id));
        }
    }
    Ok(file.rules)
}

/// Read `rules.toml`. Never fails on what the file says: a bad file is a reason,
/// not an error. Only a disk that cannot be read is an `Err`.
pub fn load(home: &Path) -> Result<LoadedRules, StoreError> {
    let path = home.join(RULES_FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(LoadedRules {
                rules: Vec::new(),
                problem: None,
            })
        }
        Err(e) => return Err(e.into()),
    };
    Ok(match parse(&text) {
        Ok(rules) => LoadedRules {
            rules,
            problem: None,
        },
        Err(why) => LoadedRules {
            rules: Vec::new(),
            problem: Some(format!("{RULES_FILE}: {why}")),
        },
    })
}

/// Write the user rules after checking them: temporary file, then rename, so a
/// crash never leaves half a file. An empty list removes the file's rules but
/// keeps the file, so the version it was written with stays on record.
pub fn save(home: &Path, rules: &[StoredRule]) -> Result<(), StoreError> {
    let mut seen = std::collections::HashSet::new();
    for rule in rules {
        rule.check().map_err(StoreError::InvalidInput)?;
        if !seen.insert(rule.id.as_str()) {
            return Err(StoreError::InvalidInput(format!(
                "rule id {:?} appears more than once",
                rule.id
            )));
        }
    }
    let file = RulesFile {
        schema_version: RULES_SCHEMA,
        rules: rules.to_vec(),
    };
    let text = toml::to_string_pretty(&file).map_err(|e| StoreError::InvalidDocument {
        file: RULES_FILE.to_owned(),
        why: e.to_string(),
    })?;
    std::fs::create_dir_all(home)?;
    write_atomic(&home.join(RULES_FILE), text.as_bytes())
}

/// Delete one user rule by id (F-PERM-07). `Ok(false)` when there is no such rule.
/// A file that cannot be read is not rewritten: the rule is not deleted from a
/// file that was not understood.
pub fn remove(home: &Path, id: &str) -> Result<bool, StoreError> {
    let loaded = load(home)?;
    if let Some(problem) = loaded.problem {
        return Err(StoreError::InvalidDocument {
            file: RULES_FILE.to_owned(),
            why: problem,
        });
    }
    let before = loaded.rules.len();
    let kept: Vec<StoredRule> = loaded.rules.into_iter().filter(|r| r.id != id).collect();
    if kept.len() == before {
        return Ok(false);
    }
    save(home, &kept)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn rule(id: &str, decision: RuleDecision, pattern: &str) -> StoredRule {
        StoredRule {
            id: id.to_owned(),
            decision,
            console: None,
            pattern: pattern.to_owned(),
            note: None,
        }
    }

    fn write(dir: &TempDir, text: &str) {
        std::fs::write(dir.path().join(RULES_FILE), text).expect("write");
    }

    fn read(dir: &TempDir) -> String {
        std::fs::read_to_string(dir.path().join(RULES_FILE)).expect("read")
    }

    #[test]
    fn a_missing_file_is_no_rules_and_is_not_created() {
        let dir = TempDir::new();
        let loaded = load(dir.path()).expect("load");
        assert!(loaded.rules.is_empty());
        assert!(loaded.problem.is_none());
        assert!(!dir.path().join(RULES_FILE).exists());
    }

    #[test]
    fn what_was_saved_reads_back_and_has_the_documented_keys() {
        let dir = TempDir::new();
        let mut one = rule(
            "dev-allow-tegrastats",
            RuleDecision::Allow,
            "tegrastats --interval *",
        );
        one.console = Some("linux_shell".to_owned());
        one.note = Some("read-only sampling".to_owned());
        let two = rule("deny-reboot", RuleDecision::Deny, "reboot");

        save(dir.path(), &[one.clone(), two.clone()]).expect("save");

        let text = read(&dir);
        assert!(text.contains("schema_version = 1"), "{text}");
        assert!(text.contains("[[rule]]"), "{text}");
        assert!(
            text.contains("match = \"tegrastats --interval *\""),
            "{text}"
        );
        assert!(text.contains("decision = \"allow\""), "{text}");
        assert!(text.contains("console = \"linux_shell\""), "{text}");
        assert!(
            !text.contains("console = \"\""),
            "an unset console is not written: {text}"
        );
        assert_eq!(load(dir.path()).expect("load").rules, vec![one, two]);
    }

    #[test]
    fn no_temporary_file_is_left_behind() {
        let dir = TempDir::new();
        save(dir.path(), &[rule("a", RuleDecision::Ask, "ls *")]).expect("save");
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .expect("dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![RULES_FILE.to_owned()]);
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let dir = TempDir::new();
        write(
            &dir,
            "schema_version = 1\nfuture = 1\n[[rule]]\nid = \"a\"\ndecision = \"ask\"\nmatch = \"ls *\"\nlater = true\n",
        );
        let loaded = load(dir.path()).expect("load");
        assert!(loaded.problem.is_none(), "{:?}", loaded.problem);
        assert_eq!(loaded.rules.len(), 1);
    }

    #[test]
    fn a_file_that_cannot_be_used_gives_no_rules_a_reason_and_is_left_alone() {
        for (name, text) in [
            ("not toml", "schema_version = 1\n[[rule\n"),
            ("no version", "[[rule]]\nid = \"a\"\ndecision = \"ask\"\nmatch = \"ls\"\n"),
            ("newer", "schema_version = 2\n"),
            ("unknown decision", "schema_version = 1\n[[rule]]\nid = \"a\"\ndecision = \"yolo\"\nmatch = \"ls\"\n"),
            ("no decision", "schema_version = 1\n[[rule]]\nid = \"a\"\nmatch = \"ls\"\n"),
            ("no match", "schema_version = 1\n[[rule]]\nid = \"a\"\ndecision = \"ask\"\n"),
            ("empty match", "schema_version = 1\n[[rule]]\nid = \"a\"\ndecision = \"ask\"\nmatch = \"  \"\n"),
            ("star in the middle", "schema_version = 1\n[[rule]]\nid = \"a\"\ndecision = \"ask\"\nmatch = \"ls * x\"\n"),
            ("star glued to a word", "schema_version = 1\n[[rule]]\nid = \"a\"\ndecision = \"ask\"\nmatch = \"ls -l*\"\n"),
            ("only a star", "schema_version = 1\n[[rule]]\nid = \"a\"\ndecision = \"ask\"\nmatch = \"*\"\n"),
            ("empty id", "schema_version = 1\n[[rule]]\nid = \"\"\ndecision = \"ask\"\nmatch = \"ls\"\n"),
            ("repeated id", "schema_version = 1\n[[rule]]\nid = \"a\"\ndecision = \"ask\"\nmatch = \"ls\"\n[[rule]]\nid = \"a\"\ndecision = \"deny\"\nmatch = \"cat\"\n"),
        ] {
            let dir = TempDir::new();
            write(&dir, text);

            let loaded = load(dir.path()).expect("load");

            assert!(loaded.rules.is_empty(), "{name}");
            assert!(loaded.problem.as_deref().is_some_and(|p| p.starts_with(RULES_FILE)), "{name}: {:?}", loaded.problem);
            assert_eq!(read(&dir), text, "{name}: the file was changed");
        }
    }

    #[test]
    fn save_refuses_a_rule_out_of_range_and_writes_nothing() {
        let dir = TempDir::new();
        let long = "x".repeat(RULE_PATTERN_MAX + 1);
        for bad in [
            rule("", RuleDecision::Ask, "ls"),
            rule("a", RuleDecision::Ask, ""),
            rule("a", RuleDecision::Ask, "ls * x"),
            rule("a", RuleDecision::Ask, &long),
            rule(&"i".repeat(RULE_ID_MAX + 1), RuleDecision::Ask, "ls"),
        ] {
            assert!(save(dir.path(), &[bad]).is_err());
        }
        assert!(save(
            dir.path(),
            &[
                rule("a", RuleDecision::Ask, "ls"),
                rule("a", RuleDecision::Deny, "cat")
            ]
        )
        .is_err());
        assert!(!dir.path().join(RULES_FILE).exists());
    }

    #[test]
    fn a_rule_is_removed_by_id_and_the_others_stay() {
        let dir = TempDir::new();
        save(
            dir.path(),
            &[
                rule("a", RuleDecision::Ask, "ls *"),
                rule("b", RuleDecision::Deny, "reboot"),
            ],
        )
        .expect("save");

        assert!(remove(dir.path(), "a").expect("remove"));
        assert!(!remove(dir.path(), "a").expect("again"));

        let left = load(dir.path()).expect("load").rules;
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].id, "b");
    }

    #[test]
    fn a_file_that_was_not_understood_is_not_rewritten_by_a_removal() {
        let dir = TempDir::new();
        let broken = "schema_version = 2\n";
        write(&dir, broken);

        assert!(remove(dir.path(), "a").is_err());
        assert_eq!(read(&dir), broken);
    }

    #[test]
    fn the_audit_payload_has_the_documented_fields() {
        use serux_types::permission::RuleLayer;
        let mut r = rule("dev-allow-ls", RuleDecision::Allow, "ls *");
        r.console = Some("linux_shell".to_owned());

        let add = rule_changed_payload(RuleOp::Add, RuleLayer::Device, &r);
        assert_eq!(add["op"], "add");
        assert_eq!(add["layer"], "device");
        assert_eq!(add["rule_id"], "dev-allow-ls");
        assert_eq!(add["decision"], "allow");
        assert_eq!(add["match"], "ls *");
        assert_eq!(add["console"], "linux_shell");

        let remove = rule_changed_payload(
            RuleOp::Remove,
            RuleLayer::User,
            &rule("a", RuleDecision::Deny, "cat"),
        );
        assert_eq!(remove["op"], "remove");
        assert_eq!(remove["layer"], "user");
        assert!(remove["console"].is_null());
    }
}
