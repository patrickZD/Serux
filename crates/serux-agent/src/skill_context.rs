//! What the model is told about Skills (DESIGN.md 4.9.3, 4.9.16, ADR-0065).
//!
//! Two texts: the Skill list in `<serux_context>` (the first message carries the
//! whole list, later messages only the Skills that are new or changed) and the
//! `<skill ...>` block that holds a loaded file. Both hold file content, so both
//! are untrusted text for the model and never take part in a decision (RL-04).

use std::collections::BTreeMap;

/// At most this many Skills are listed in the context (`<MAX_SKILLS_IN_CONTEXT>`).
pub const MAX_SKILLS_IN_CONTEXT: usize = 50;
/// A description is cut to this many characters in the context.
pub const SKILL_DESCRIPTION_CONTEXT_CHARS: usize = 200;

/// One loadable Skill as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillBrief {
    pub name: String,
    pub description: String,
}

/// What a message adds to the list, and what the conversation has then told the
/// model (name to cleaned description).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillsDelta {
    /// The lines for `<serux_context>`, ending with a newline.
    pub text: String,
    pub told: BTreeMap<String, String>,
}

/// One description as a single line: control characters and line breaks become
/// spaces, runs of spaces collapse, the text is cut to the limit, then escaped
/// so it cannot close the block or open another tag.
fn context_description(raw: &str) -> String {
    let flat: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<&str> = flat.split_whitespace().collect();
    let cut: String = words
        .join(" ")
        .chars()
        .take(SKILL_DESCRIPTION_CONTEXT_CHARS)
        .collect();
    crate::prompt::escape(cut.trim_end())
}

/// The lines to add to `<serux_context>`: the listed Skills (the first
/// [`MAX_SKILLS_IN_CONTEXT`] by name) that `told` does not hold yet or holds with
/// another description. `None` when there is nothing to add. A Skill that is
/// gone is not announced.
pub fn skills_delta(all: &[SkillBrief], told: &BTreeMap<String, String>) -> Option<SkillsDelta> {
    let mut sorted: Vec<&SkillBrief> = all.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let unlisted = sorted.len().saturating_sub(MAX_SKILLS_IN_CONTEXT);
    let mut text = String::new();
    let mut now = told.clone();
    for skill in sorted.into_iter().take(MAX_SKILLS_IN_CONTEXT) {
        let line = context_description(&skill.description);
        if told.get(&skill.name) != Some(&line) {
            text.push_str(&format!(
                "- {}: {line}
",
                skill.name
            ));
            now.insert(skill.name.clone(), line);
        }
    }
    if text.is_empty() {
        return None;
    }
    if unlisted > 0 {
        text.push_str(&format!(
            "- （另有 {unlisted} 个 Skill 未列出）
"
        ));
    }
    Some(SkillsDelta {
        text: format!(
            "skills:
{text}"
        ),
        told: now,
    })
}

/// The Skills a list can show: the loadable ones of a catalog.
pub fn briefs_of(catalog: &crate::skills::SkillCatalog) -> Vec<SkillBrief> {
    catalog
        .entries()
        .iter()
        .filter(|e| e.is_loadable())
        .filter_map(|e| {
            Some(SkillBrief {
                name: e.name.clone(),
                description: e.description.clone()?,
            })
        })
        .collect()
}

const CONTEXT_END: &str = "</serux_context>";

/// The context of a message: the device block with the Skill lines put inside
/// it, or a block of its own when there is no device.
pub fn merge_skills(device_block: Option<String>, skills: Option<&str>) -> Option<String> {
    match (device_block, skills) {
        (Some(block), Some(lines)) => match block.strip_suffix(CONTEXT_END) {
            Some(open) => Some(format!("{open}{lines}{CONTEXT_END}")),
            None => Some(block),
        },
        (Some(block), None) => Some(block),
        (None, Some(lines)) => Some(format!(
            "<serux_context>
{lines}{CONTEXT_END}"
        )),
        (None, None) => None,
    }
}

/// What a stored user message told the model about Skills: name to the line as
/// it was sent. Only the context block at the very start of the message counts,
/// so text of a device or a file cannot pose as a list. A resumed conversation
/// reads its history with this and does not send the list again.
pub fn told_in(message: &str) -> BTreeMap<String, String> {
    let mut told = BTreeMap::new();
    let Some(rest) = message.strip_prefix(
        "<serux_context>
",
    ) else {
        return told;
    };
    let block = rest.split(CONTEXT_END).next().unwrap_or_default();
    let mut in_list = false;
    for line in block.lines() {
        if line == "skills:" {
            in_list = true;
        } else if let (true, Some(item)) = (in_list, line.strip_prefix("- ")) {
            if let Some((name, desc)) = item.split_once(": ") {
                if is_skill_name(name) {
                    told.insert(name.to_owned(), desc.to_owned());
                }
            }
        } else {
            in_list = false;
        }
    }
    told
}

/// The row text of a `/<name>` message (`name`, `version`, `source` joined by
/// tabs), read from the `<skill ...>` block it carries after the person's words.
/// `None` when the message has no such block.
pub fn loaded_row_in(message: &str) -> Option<String> {
    let at = if message.starts_with("<skill ") {
        0
    } else {
        message.find(
            "

<skill ",
        )? + 2
    };
    let head = message[at..].lines().next()?;
    if !head.ends_with("untrusted=\"true\">") {
        return None;
    }
    let attr = |key: &str| {
        let start = head.find(&format!(" {key}=\""))? + key.len() + 3;
        let len = head[start..].find('"')?;
        Some(head[start..start + len].to_owned())
    };
    let name = attr("name").filter(|n| is_skill_name(n))?;
    let version = attr("version").unwrap_or_default();
    Some(format!("{name}	{version}	{}", attr("source")?))
}

fn is_skill_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// A loaded file in its untrusted wrapper. A `<skill` or `</skill` inside the
/// text is escaped, in any letter case, so the content cannot leave the block.
pub fn skill_block(
    name: &str,
    version: Option<&str>,
    source: &str,
    file: &str,
    content: &str,
) -> String {
    use crate::prompt::escape;
    let version = version.map_or_else(String::new, |v| format!(" version=\"{}\"", escape(v)));
    format!(
        "<skill name=\"{}\"{version} source=\"{}\" file=\"{}\" untrusted=\"true\">
{}
</skill>",
        escape(name),
        escape(source),
        escape(file),
        escape_tags(content)
    )
}

fn escape_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        let rest = &text.as_bytes()[i + 1..];
        let opens = |tag: &str| {
            rest.get(..tag.len())
                .is_some_and(|h| h.eq_ignore_ascii_case(tag.as_bytes()))
        };
        if c == '<' && (opens("skill") || opens("/skill")) {
            out.push_str("&lt;");
        } else {
            out.push(c);
        }
    }
    out
}
