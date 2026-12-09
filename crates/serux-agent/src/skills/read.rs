//! Path-safe reading of Skill files (DESIGN.md 4.9.16, AC-20, RL-17).
//!
//! The rule: canonicalize the root, the Skill directory and the target, and
//! compare whole path components, never text prefixes. A symlink, a Windows
//! junction, `..`, an absolute path or a `\\?\` prefix that leads out of the
//! Skill directory fails the comparison. Every refusal of a `file` argument is
//! the same `BadPath`, so the answer does not describe the directory layout.

use std::io::Read;
use std::path::{Path, PathBuf};

use super::{SkillCatalog, SkillSource, SKILL_ENTRY, SKILL_FILE_MAX, SKILL_LISTED_FILES_MAX};

/// Why a read was refused. Each maps to one fixed sentence (DESIGN.md 4.9.16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    NoSuchSkill,
    BadPath,
    TooLarge,
    NotText,
}

/// One file read from a Skill directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillText {
    pub name: String,
    pub version: Option<String>,
    pub source: SkillSource,
    /// Path inside the Skill directory, `/`-separated.
    pub file: String,
    pub content: String,
    /// With `SKILL.md`: the other files of the directory, by relative name only
    /// (never their content), so the model can ask for one at a time.
    pub others: Vec<String>,
}

impl SkillCatalog {
    /// Reads `SKILL.md` or, with `file`, another file inside the Skill directory.
    pub fn read(&self, name: &str, file: Option<&str>) -> Result<SkillText, ReadError> {
        let entry = self
            .entries()
            .iter()
            .find(|e| e.is_loadable() && e.name == name)
            .ok_or(ReadError::NoSuchSkill)?;
        let parts = relative_parts(file.unwrap_or(SKILL_ENTRY)).ok_or(ReadError::BadPath)?;
        let canon_root = std::fs::canonicalize(&entry.root).map_err(|_| ReadError::BadPath)?;
        let dir = confine_dir(&canon_root, &entry.dir_name).ok_or(ReadError::BadPath)?;
        let target = resolve_inside(&dir, &parts).ok_or(ReadError::BadPath)?;
        let content = read_limited(&target)?;
        let others = if file.is_none() {
            list_others(&dir)
        } else {
            Vec::new()
        };
        Ok(SkillText {
            name: entry.name.clone(),
            version: entry.version.clone(),
            source: entry.source,
            file: parts.join("/"),
            content,
            others,
        })
    }
}

/// Deepest directory level listed below the Skill directory.
const LIST_DEPTH_MAX: usize = 3;

/// Relative names of the regular files below `dir` other than `SKILL.md`, sorted
/// and capped. Names only: nothing is opened. Symlinks and junctions are not
/// followed or listed, and a name `load_skill` could not take back is left out.
fn list_others(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    collect(dir, "", 0, &mut found);
    found.retain(|n| n != SKILL_ENTRY);
    found.sort();
    found.truncate(SKILL_LISTED_FILES_MAX);
    found
}

fn collect(dir: &Path, prefix: &str, depth: usize, found: &mut Vec<String>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for item in read.flatten() {
        let Some(name) = item.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Ok(kind) = item.file_type() else { continue };
        if !listable(&name) || kind.is_symlink() {
            continue;
        }
        let rel = format!("{prefix}{name}");
        if kind.is_file() {
            found.push(rel);
        } else if kind.is_dir() && depth < LIST_DEPTH_MAX {
            collect(&item.path(), &format!("{rel}/"), depth + 1, found);
        }
    }
}

/// Plain names only: letters, digits and `. _ -`, which `relative_parts` accepts too.
fn listable(name: &str) -> bool {
    !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        && relative_parts(name).is_some()
}

/// The Skill directory `<root>/<dir_name>` after resolving links, which must be
/// exactly that child of the canonical root: a link to anywhere else, even to a
/// sibling Skill inside the same root, is refused.
pub(super) fn confine_dir(canon_root: &Path, dir_name: &str) -> Option<PathBuf> {
    let canon = std::fs::canonicalize(canon_root.join(dir_name)).ok()?;
    (canon == canon_root.join(dir_name)).then_some(canon)
}

/// `rel` under `dir`, resolved, when the result is a file inside `dir`.
pub(super) fn resolve_inside(dir: &Path, parts: &[&str]) -> Option<PathBuf> {
    let mut path = dir.to_path_buf();
    path.extend(parts);
    let target = std::fs::canonicalize(&path).ok()?;
    let inside = target.starts_with(dir) && target != dir;
    (inside && std::fs::metadata(&target).ok()?.is_file()).then_some(target)
}

/// Splits a model- or user-supplied relative path. Only plain names joined by
/// `/` pass: no empty part, `.`, `..`, drive or stream marker (`:`), backslash,
/// NUL or Windows device name. An absolute path fails on its first part.
pub(super) fn relative_parts(rel: &str) -> Option<Vec<&str>> {
    if rel.is_empty() || rel.contains(['\\', ':', '\0']) {
        return None;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    parts.iter().all(|p| plain_name(p)).then_some(parts)
}

fn plain_name(part: &str) -> bool {
    if part.is_empty() || part == "." || part == ".." {
        return false;
    }
    let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ((stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.len() == 4
        && stem.ends_with(|c: char| c.is_ascii_digit()));
    !device
}

/// Reads a file after checking its size, so a large file is never loaded and
/// never reaches the YAML parser. The read itself is capped too, in case the
/// file grows between the check and the read.
pub(super) fn read_limited(path: &Path) -> Result<String, ReadError> {
    let meta = std::fs::metadata(path).map_err(|_| ReadError::BadPath)?;
    if meta.len() > SKILL_FILE_MAX {
        return Err(ReadError::TooLarge);
    }
    let file = std::fs::File::open(path).map_err(|_| ReadError::BadPath)?;
    let mut bytes = Vec::new();
    file.take(SKILL_FILE_MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ReadError::BadPath)?;
    if bytes.len() as u64 > SKILL_FILE_MAX {
        return Err(ReadError::TooLarge);
    }
    String::from_utf8(bytes).map_err(|_| ReadError::NotText)
}
