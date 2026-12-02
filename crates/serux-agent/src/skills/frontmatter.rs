//! `SKILL.md` frontmatter (DESIGN.md 4.9.5, ADR-0065).
//!
//! The caller has already checked the file size, so the YAML here is at most
//! `SKILL_FILE_MAX` bytes. `serde-saphyr` also enforces its own budgets on
//! aliases, depth and node count. Only `name`, `description` and
//! `metadata.version` are read; every other key is ignored, and nothing in it
//! can grant a permission (RL-04, RL-17).

use serde_json::Value;

use super::{SkillProblem, SKILL_DESCRIPTION_MAX, SKILL_NAME_MAX, SKILL_VERSION_MAX};

/// What Serux uses from the frontmatter. Everything else is ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Parsed {
    pub name: String,
    pub description: String,
    pub version: Option<String>,
}

/// Validates the frontmatter of `text` for the Skill in directory `dir_name`.
pub(super) fn parse(text: &str, dir_name: &str) -> Result<Parsed, SkillProblem> {
    let block = frontmatter_block(text).ok_or(SkillProblem::FrontmatterInvalid)?;
    let value: Value =
        serde_saphyr::from_str(block).map_err(|_| SkillProblem::FrontmatterInvalid)?;
    let map = value.as_object().ok_or(SkillProblem::FrontmatterInvalid)?;

    let name = match map.get("name") {
        None | Some(Value::Null) => return Err(SkillProblem::MissingName),
        Some(Value::String(s)) if s.trim().is_empty() => return Err(SkillProblem::MissingName),
        Some(Value::String(s)) => s.as_str(),
        Some(_) => return Err(SkillProblem::BadName),
    };
    let description = match map.get("description") {
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim(),
        _ => return Err(SkillProblem::MissingDescription),
    };
    if !valid_name(name) {
        return Err(SkillProblem::BadName);
    }
    if name != dir_name {
        return Err(SkillProblem::NameMismatch);
    }
    if description.chars().count() > SKILL_DESCRIPTION_MAX {
        return Err(SkillProblem::DescriptionTooLong);
    }
    Ok(Parsed {
        name: name.to_string(),
        description: description.to_string(),
        version: version_of(map.get("metadata")),
    })
}

/// The text between the first `---` line and the next line that is only `---`.
fn frontmatter_block(text: &str) -> Option<&str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let start = text.find('\n')? + 1;
    let mut offset = start;
    for line in lines {
        if line.trim_end() == "---" {
            return Some(&text[start..offset]);
        }
        offset += line.len();
    }
    None
}

/// `a-z`, `0-9`, `-`; 1 to 64 characters; no leading, trailing or doubled `-`.
fn valid_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=SKILL_NAME_MAX).contains(&n)
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
}

/// `metadata.version` when it is a short string of safe characters; anything
/// else counts as not written and the Skill still loads.
fn version_of(metadata: Option<&Value>) -> Option<String> {
    let v = metadata?.as_object()?.get("version")?.as_str()?;
    let ok = !v.is_empty()
        && v.chars().count() <= SKILL_VERSION_MAX
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'));
    ok.then(|| v.to_string())
}
