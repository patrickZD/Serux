//! Skill directories: scanning, `SKILL.md` frontmatter and the path-safe reader
//! (DESIGN.md 4.9.5, 4.9.16, ADR-0065, RL-17).
//!
//! A Skill is a directory with a `SKILL.md` (the open Agent Skills format). This
//! module only reads: it never writes, never runs a script and never lets a
//! `risk_hint` or `allowed-tools` value reach a decision (RL-04, RL-17). The roots
//! are passed in by the app (`<SERUX_HOME>/skills/` and the bundled
//! `knowledge/skills/`); this crate does no path discovery of its own.

#[cfg(test)]
mod escape_tests;
mod frontmatter;
#[cfg(test)]
mod frontmatter_tests;
mod read;
#[cfg(test)]
mod read_tests;
mod scan;
#[cfg(test)]
mod scan_tests;
#[cfg(test)]
pub(crate) mod testdir;

use std::path::PathBuf;

pub use read::{ReadError, SkillText};
pub use scan::{SkillCatalog, SkillScanner};

/// Largest single file read into the context, in bytes (`<SKILL_FILE_MAX>`).
pub const SKILL_FILE_MAX: u64 = 64 * 1024;
/// Most other file names a `SKILL.md` read tells the model about.
pub const SKILL_LISTED_FILES_MAX: usize = 50;
/// Longest `metadata.version` accepted, in characters (`<SKILL_VERSION_MAX>`).
pub const SKILL_VERSION_MAX: usize = 32;
/// Longest `name`, in characters (Agent Skills specification).
pub const SKILL_NAME_MAX: usize = 64;
/// Longest `description`, in characters (Agent Skills specification).
pub const SKILL_DESCRIPTION_MAX: usize = 1024;
/// The entry file of every Skill directory.
pub const SKILL_ENTRY: &str = "SKILL.md";

/// Whether `name` is a valid Skill name (DESIGN.md 4.9.5): 1 to 64 characters
/// of `a-z`, `0-9` and `-`, no leading, trailing or doubled `-`.
pub fn is_valid_name(name: &str) -> bool {
    frontmatter::valid_name(name)
}

/// Why a Skill draft cannot be saved (ADR-0074 D14). Codes are stable strings
/// the window translates; the loader's own problems are reused where they match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftProblem {
    FrontmatterInvalid,
    MissingName,
    MissingDescription,
    BadName,
    DescriptionTooLong,
    /// `metadata.version` is written but not a valid value.
    BadVersion,
    /// The text is larger than [`SKILL_FILE_MAX`].
    TooLarge,
}

impl DraftProblem {
    pub fn code(self) -> &'static str {
        match self {
            DraftProblem::FrontmatterInvalid => "frontmatter_invalid",
            DraftProblem::MissingName => "missing_name",
            DraftProblem::MissingDescription => "missing_description",
            DraftProblem::BadName => "bad_name",
            DraftProblem::DescriptionTooLong => "description_too_long",
            DraftProblem::BadVersion => "bad_version",
            DraftProblem::TooLarge => "too_large",
        }
    }
}

/// What a valid draft holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftHead {
    pub name: String,
    pub version: Option<String>,
}

/// Checks a `SKILL.md` draft with the loader's rules (DESIGN.md 4.9.5, 4.9.7).
/// Every failing rule is listed, in a stable order; an empty list means valid.
pub fn validate_draft(text: &str) -> Result<DraftHead, Vec<DraftProblem>> {
    if text.len() as u64 > SKILL_FILE_MAX {
        return Err(vec![DraftProblem::TooLarge]);
    }
    frontmatter::validate_draft(text).map(|(name, version)| DraftHead { name, version })
}

/// Which root a Skill came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SkillSource {
    /// `<SERUX_HOME>/skills/`. Wins over the bundled directory of the same name.
    Personal,
    /// `knowledge/skills/`, shipped with the installer.
    Builtin,
}

impl SkillSource {
    /// The word written to the audit log and shown in the window.
    pub fn as_str(self) -> &'static str {
        match self {
            SkillSource::Personal => "personal",
            SkillSource::Builtin => "builtin",
        }
    }
}

/// One directory to scan, with the source it stands for.
#[derive(Debug, Clone)]
pub struct SkillRoot {
    pub path: PathBuf,
    pub source: SkillSource,
}

/// Why a Skill is listed but cannot be loaded. The window turns each into a
/// translated sentence; the wire form is [`SkillProblem::code`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillProblem {
    /// No frontmatter block, or the YAML in it does not parse.
    FrontmatterInvalid,
    MissingName,
    MissingDescription,
    /// `name` breaks the character rules.
    BadName,
    /// `name` is valid but differs from the directory name.
    NameMismatch,
    DescriptionTooLong,
    /// `SKILL.md` is larger than [`SKILL_FILE_MAX`].
    TooLarge,
    /// `SKILL.md` is not UTF-8 text.
    NotText,
    /// The Skill directory (or its `SKILL.md`) resolves outside its root.
    OutsideRoot,
    /// A personal Skill directory of the same name hides this builtin one.
    Overridden,
    /// `SKILL.md` could not be read.
    Unreadable,
}

impl SkillProblem {
    pub fn code(self) -> &'static str {
        match self {
            SkillProblem::FrontmatterInvalid => "frontmatter_invalid",
            SkillProblem::MissingName => "missing_name",
            SkillProblem::MissingDescription => "missing_description",
            SkillProblem::BadName => "bad_name",
            SkillProblem::NameMismatch => "name_mismatch",
            SkillProblem::DescriptionTooLong => "description_too_long",
            SkillProblem::TooLarge => "too_large",
            SkillProblem::NotText => "not_text",
            SkillProblem::OutsideRoot => "outside_root",
            SkillProblem::Overridden => "overridden",
            SkillProblem::Unreadable => "unreadable",
        }
    }
}

/// One Skill directory found by a scan.
#[derive(Debug, Clone)]
pub struct SkillEntry {
    /// The directory name. Shown when `name` is not usable.
    pub dir_name: String,
    pub source: SkillSource,
    /// `name` when it is valid, else the directory name.
    pub name: String,
    /// Trimmed. `None` when the Skill has no usable description.
    pub description: Option<String>,
    /// `metadata.version`, when it holds a valid value.
    pub version: Option<String>,
    /// `None` means the Skill can be loaded.
    pub problem: Option<SkillProblem>,
    pub(crate) root: PathBuf,
}

impl SkillEntry {
    pub fn is_loadable(&self) -> bool {
        self.problem.is_none()
    }
}
