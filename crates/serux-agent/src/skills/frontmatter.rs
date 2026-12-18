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

/// The head of a `SKILL.md` draft before it has a directory (ADR-0074 D14).
/// Every problem found is listed, so the drawer can show all of them at once.
pub(super) fn validate_draft(
    text: &str,
) -> Result<(String, Option<String>), Vec<super::DraftProblem>> {
    use super::DraftProblem;
    let Some(block) = frontmatter_block(text) else {
        return Err(vec![DraftProblem::FrontmatterInvalid]);
    };
    let Ok(value) = serde_saphyr::from_str::<Value>(block) else {
        return Err(vec![DraftProblem::FrontmatterInvalid]);
    };
    let Some(map) = value.as_object() else {
        return Err(vec![DraftProblem::FrontmatterInvalid]);
    };
    let mut problems = Vec::new();
    let name = match map.get("name") {
        Some(Value::String(s)) if !s.trim().is_empty() => {
            if valid_name(s) {
                Some(s.clone())
            } else {
                problems.push(DraftProblem::BadName);
                None
            }
        }
        None | Some(Value::Null) => {
            problems.push(DraftProblem::MissingName);
            None
        }
        Some(Value::String(_)) => {
            problems.push(DraftProblem::MissingName);
            None
        }
        Some(_) => {
            problems.push(DraftProblem::BadName);
            None
        }
    };
    match map.get("description") {
        Some(Value::String(s)) if !s.trim().is_empty() => {
            if s.trim().chars().count() > SKILL_DESCRIPTION_MAX {
                problems.push(DraftProblem::DescriptionTooLong);
            }
        }
        _ => problems.push(DraftProblem::MissingDescription),
    }
    let version = match map.get("metadata") {
        None | Some(Value::Null) => None,
        Some(Value::Object(meta)) => match meta.get("version") {
            None | Some(Value::Null) => None,
            Some(_) => match version_of(map.get("metadata")) {
                Some(v) => Some(v),
                None => {
                    problems.push(DraftProblem::BadVersion);
                    None
                }
            },
        },
        Some(_) => {
            problems.push(DraftProblem::BadVersion);
            None
        }
    };
    if problems.is_empty() {
        Ok((name.unwrap_or_default(), version))
    } else {
        Err(problems)
    }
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
pub(super) fn valid_name(name: &str) -> bool {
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
