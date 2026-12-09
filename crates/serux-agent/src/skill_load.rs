//! Loading one Skill file for the model (DESIGN.md 4.9.16, T162). One path for
//! both triggers, the `load_skill` tool and `/<name>`: read inside the Skill
//! directory, write `skill.loaded`, and only then hand the text on (RL-10).
//! The file is untrusted data (RL-04) and is redacted by the caller (RL-08).

use crate::ports::{SkillLoaded, TurnPort};
use crate::skill_context::skill_block;
use crate::skills::{ReadError, SkillText};

/// Who asked for the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Via {
    /// The model called `load_skill`.
    Ai,
    /// The person typed `/<name>`.
    User,
}

impl Via {
    fn as_str(self) -> &'static str {
        match self {
            Via::Ai => "ai",
            Via::User => "user",
        }
    }
}

/// Why a file was not loaded. Each has one fixed sentence and no path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoadFail {
    NoSuchSkill,
    BadPath,
    TooLarge,
    NotText,
    Audit,
}

impl LoadFail {
    pub(crate) fn text(self) -> &'static str {
        match self {
            LoadFail::NoSuchSkill => "错误：no_such_skill。没有这个 Skill。",
            LoadFail::BadPath => "错误：bad_path。这个文件不能读取。",
            LoadFail::TooLarge => "错误：too_large。这个文件太大，没有读取。",
            LoadFail::NotText => "错误：not_text。这个文件不是文本。",
            LoadFail::Audit => "错误：audit_failed。审计记录写不进去，Skill 内容没有返回。",
        }
    }
}

impl From<ReadError> for LoadFail {
    fn from(e: ReadError) -> Self {
        match e {
            ReadError::NoSuchSkill => LoadFail::NoSuchSkill,
            ReadError::BadPath => LoadFail::BadPath,
            ReadError::TooLarge => LoadFail::TooLarge,
            ReadError::NotText => LoadFail::NotText,
        }
    }
}

/// Bytes the block adds around the file text, with room to spare.
const WRAP_ALLOWANCE: u64 = 512;

/// Reads the file and writes `skill.loaded`. `max_bytes` is what the context may
/// take; a file that does not fit is refused before anything is written.
pub(crate) fn load(
    port: &dyn TurnPort,
    name: &str,
    file: Option<&str>,
    via: Via,
    max_bytes: u64,
) -> Result<SkillText, LoadFail> {
    let text = port.skill_catalog().read(name, file)?;
    if text.content.len() as u64 + WRAP_ALLOWANCE > max_bytes {
        return Err(LoadFail::TooLarge);
    }
    let record = SkillLoaded {
        name: text.name.clone(),
        version: text.version.clone(),
        source: text.source.as_str(),
        file: text.file.clone(),
        content: text.content.clone(),
        via: via.as_str(),
    };
    port.audit_skill_loaded(&record)
        .map_err(|_| LoadFail::Audit)?;
    Ok(text)
}

/// The untrusted block of a loaded file, before redaction.
pub(crate) fn block_of(text: &SkillText) -> String {
    // The names are appended after the audited bytes; the audit hash covers the file only.
    let body = if text.others.is_empty() {
        text.content.clone()
    } else {
        format!(
            "{}

[other files, read one at a time with load_skill and file: {}]",
            text.content,
            text.others.join(", ")
        )
    };
    skill_block(
        &text.name,
        text.version.as_deref(),
        text.source.as_str(),
        &text.file,
        &body,
    )
}
