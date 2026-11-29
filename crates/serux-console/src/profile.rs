//! Console profiles: data files that say how to talk to one kind of console
//! (DESIGN.md 4.6.1, ADR-0006).
//!
//! A profile holds no code. Every pattern is compiled when the file is loaded, and
//! one that is wrong rejects the whole file, so a bad file can never be half in
//! use. The built-in `linux-posix` is compiled into the binary.
//!
//! `classify` entries are read into the rules `serux-policy` takes. They can only
//! raise the risk of a command, never lower it (RL-14), and none names R3. The
//! `commands` form is read; the `flags_of` form of DESIGN.md 4.6.1 has no
//! counterpart in the policy rule and rejects the file.

use std::fmt;

use regex::Regex;
use serde::Deserialize;
use serux_policy::ProfileRule;
use serux_types::risk::Risk;

const LINUX_POSIX: &str = include_str!("../../../profiles/linux-posix.toml");

/// The only schema this build reads.
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    LinuxShell,
    Bootloader,
    UefiShell,
    McuShell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CredentialKind {
    LoginUser,
    Password,
    SudoPassword,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strategy {
    Sentinel,
    Prompt,
    Quiet,
}

/// Why a profile file was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    /// Not valid TOML, or a field is missing or has the wrong type.
    Parse(String),
    UnsupportedSchema(u32),
    /// A pattern that does not compile, or a template without its placeholders.
    Invalid {
        field: &'static str,
        why: String,
    },
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(why) => write!(f, "cannot read the profile: {why}"),
            Self::UnsupportedSchema(v) => write!(f, "profile schema version {v} is not supported"),
            Self::Invalid { field, why } => write!(f, "profile field `{field}`: {why}"),
        }
    }
}

impl std::error::Error for ProfileError {}

#[derive(Deserialize)]
struct RawCredential {
    kind: CredentialKind,
    pattern: String,
}

#[derive(Deserialize)]
struct RawCompletion {
    strategy: Strategy,
    template: String,
    begin_pattern: String,
    end_pattern: String,
    fallback: Option<Strategy>,
    quiet_ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawClassify {
    risk: String,
    commands: Vec<String>,
}

#[derive(Deserialize)]
struct Raw {
    schema_version: u32,
    id: String,
    kind: ProfileKind,
    display_name: String,
    line_ending: String,
    #[serde(default)]
    char_delay_ms: u64,
    prompt_patterns: Vec<String>,
    #[serde(default)]
    boot_patterns: Vec<String>,
    credential_prompts: Vec<RawCredential>,
    pager_patterns: Vec<String>,
    interrupt: String,
    completion: RawCompletion,
    #[serde(default)]
    classify: Vec<RawClassify>,
}

/// How a command is wrapped and its end found. The two patterns still hold
/// `{nonce}`; the sentinel executor fills it in per action.
#[derive(Debug, Clone)]
pub struct Completion {
    pub strategy: Strategy,
    pub template: String,
    pub begin_pattern: String,
    pub end_pattern: String,
    pub fallback: Option<Strategy>,
    pub quiet_ms: u64,
}

/// A profile whose patterns have all been compiled.
#[derive(Debug, Clone)]
pub struct Profile {
    pub id: String,
    pub kind: ProfileKind,
    pub display_name: String,
    pub line_ending: String,
    pub char_delay_ms: u64,
    pub interrupt: String,
    pub completion: Completion,
    prompts: Vec<Regex>,
    boots: Vec<Regex>,
    credentials: Vec<(CredentialKind, Regex)>,
    pagers: Vec<Regex>,
    classify: Vec<ProfileRule>,
}

fn compile(field: &'static str, pattern: &str) -> Result<Regex, ProfileError> {
    Regex::new(pattern).map_err(|e| ProfileError::Invalid {
        field,
        why: e.to_string(),
    })
}

fn compile_all(field: &'static str, patterns: &[String]) -> Result<Vec<Regex>, ProfileError> {
    patterns.iter().map(|p| compile(field, p)).collect()
}

/// The two completion patterns must compile once `{nonce}` is a real value.
fn check_completion(c: &RawCompletion) -> Result<(), ProfileError> {
    let invalid = |field, why: &str| ProfileError::Invalid {
        field,
        why: why.to_owned(),
    };
    if !c.template.contains("{cmd}") || !c.template.contains("{nonce}") {
        return Err(invalid("template", "needs both {cmd} and {nonce}"));
    }
    for (field, pattern) in [
        ("begin_pattern", &c.begin_pattern),
        ("end_pattern", &c.end_pattern),
    ] {
        if !pattern.contains("{nonce}") {
            return Err(invalid(field, "needs {nonce}"));
        }
        compile(field, &pattern.replace("{nonce}", "00ff"))?;
    }
    Ok(())
}

/// Turn the `[[classify]]` entries into policy rules. An entry only raises a risk
/// (RL-14), so only R1 and R2 are accepted: R0 could never take effect and would
/// look like a way to mark a command read-only, and R3 and U are not for a file.
fn classify_rules(entries: &[RawClassify]) -> Result<Vec<ProfileRule>, ProfileError> {
    let invalid = |why: String| ProfileError::Invalid {
        field: "classify",
        why,
    };
    let mut rules = Vec::new();
    for entry in entries {
        let risk = match entry.risk.as_str() {
            "R1" => Risk::R1,
            "R2" => Risk::R2,
            other => return Err(invalid(format!("risk `{other}` is not R1 or R2"))),
        };
        if entry.commands.is_empty() {
            return Err(invalid("`commands` is empty".to_owned()));
        }
        for command in &entry.commands {
            let mut words = command.split_whitespace();
            let program = words
                .next()
                .filter(|p| !p.contains('/'))
                .ok_or_else(|| invalid(format!("`{command}` has no plain program name")))?;
            rules.push(ProfileRule {
                program: program.to_owned(),
                sub: words.map(str::to_owned).collect(),
                risk,
            });
        }
    }
    Ok(rules)
}

impl Profile {
    /// Read a profile from TOML text. Any problem rejects the whole file.
    pub fn parse(text: &str) -> Result<Self, ProfileError> {
        let raw: Raw = toml::from_str(text).map_err(|e| ProfileError::Parse(e.to_string()))?;
        if raw.schema_version != SCHEMA_VERSION {
            return Err(ProfileError::UnsupportedSchema(raw.schema_version));
        }
        check_completion(&raw.completion)?;
        let credentials = raw
            .credential_prompts
            .iter()
            .map(|c| Ok((c.kind, compile("credential_prompts", &c.pattern)?)))
            .collect::<Result<_, ProfileError>>()?;
        let c = raw.completion;
        Ok(Self {
            id: raw.id,
            kind: raw.kind,
            display_name: raw.display_name,
            line_ending: raw.line_ending,
            char_delay_ms: raw.char_delay_ms,
            interrupt: raw.interrupt,
            prompts: compile_all("prompt_patterns", &raw.prompt_patterns)?,
            boots: compile_all("boot_patterns", &raw.boot_patterns)?,
            credentials,
            pagers: compile_all("pager_patterns", &raw.pager_patterns)?,
            classify: classify_rules(&raw.classify)?,
            completion: Completion {
                strategy: c.strategy,
                template: c.template,
                begin_pattern: c.begin_pattern,
                end_pattern: c.end_pattern,
                fallback: c.fallback,
                quiet_ms: c.quiet_ms,
            },
        })
    }

    /// The built-in profile for a Linux shell. It is part of the binary, so a
    /// failure here is a bug that the tests catch.
    pub fn linux_posix() -> Result<Self, ProfileError> {
        Self::parse(LINUX_POSIX)
    }

    /// The classifications this profile adds. They only raise a risk (RL-14).
    pub fn classify_rules(&self) -> &[ProfileRule] {
        &self.classify
    }

    /// `line` (the unfinished last line) ends in a shell prompt.
    pub fn is_prompt(&self, line: &str) -> bool {
        self.prompts.iter().any(|p| p.is_match(line))
    }

    /// `line` (a finished line) looks like boot output.
    pub fn is_boot_line(&self, line: &str) -> bool {
        self.boots.iter().any(|p| p.is_match(line))
    }

    /// Which credential prompt `line` ends in, if any. The first listed wins.
    pub fn credential_prompt(&self, line: &str) -> Option<CredentialKind> {
        self.credentials
            .iter()
            .find(|(_, p)| p.is_match(line))
            .map(|(kind, _)| *kind)
    }

    /// `line` is a pager's prompt.
    pub fn is_pager(&self, line: &str) -> bool {
        self.pagers.iter().any(|p| p.is_match(line))
    }
}
