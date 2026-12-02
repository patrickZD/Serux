//! `load_skill` input (DESIGN.md 4.9.16). Checked by hand like every tool: a
//! field the schema does not name is refused, and the reason names the field,
//! never the value. Whether `file` stays inside the Skill directory is decided
//! when it is read (`skills::SkillCatalog::read`), not here.

use serde_json::Value;

use super::args::{only, refuse, without_blank};
use super::ArgError;

/// Longest `file`, in characters.
pub const MAX_SKILL_FILE_CHARS: usize = 256;

/// A checked `load_skill` call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadSkill {
    pub name: String,
    /// A path inside the Skill directory; `None` reads `SKILL.md`.
    pub file: Option<String>,
}

pub fn parse_load_skill(input: &Value) -> Result<LoadSkill, ArgError> {
    let fields = input
        .as_object()
        .ok_or_else(|| ArgError("参数无效：入参必须是 JSON 对象".to_owned()))?;
    let fields = without_blank(fields, &["file"]);
    only(&fields, &["name", "file"])?;
    let name = fields
        .get("name")
        .and_then(Value::as_str)
        .filter(|n| valid_name(n))
        .ok_or_else(|| refuse("name", "必填，Skill 列表里的名字"))?;
    let file = match fields.get("file") {
        None => None,
        Some(Value::String(f)) if f.chars().count() <= MAX_SKILL_FILE_CHARS => Some(f.clone()),
        Some(_) => return Err(refuse("file", "必须是不超过 256 字符的相对路径")),
    };
    Ok(LoadSkill {
        name: name.to_owned(),
        file,
    })
}

/// The shape of a Skill name: `a-z`, `0-9`, `-`, 1 to 64 characters.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}
