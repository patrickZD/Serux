//! Scanning the two Skill roots (DESIGN.md 4.9.5).
//!
//! A scan reads each `SKILL.md` (size first, YAML second) and lists every
//! Skill directory with either a loaded summary or the reason it cannot be
//! loaded. It never writes. A missing root means no Skills.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use super::frontmatter;
use super::read::{confine_dir, read_limited, ReadError};
use super::{SkillEntry, SkillProblem, SkillRoot, SkillSource, SKILL_ENTRY};

/// Every Skill directory found in the roots, sorted by name, then source.
#[derive(Debug, Clone, Default)]
pub struct SkillCatalog {
    entries: Vec<SkillEntry>,
}

impl SkillCatalog {
    pub fn scan(roots: &[SkillRoot]) -> SkillCatalog {
        let mut entries: Vec<SkillEntry> = roots.iter().flat_map(scan_root).collect();
        mark_overridden(&mut entries);
        entries.sort_by(|a, b| (&a.name, a.source).cmp(&(&b.name, b.source)));
        SkillCatalog { entries }
    }

    pub fn entries(&self) -> &[SkillEntry] {
        &self.entries
    }
}

/// Directories that hold a `SKILL.md` (a link counts: it is listed and refused).
fn candidate_dirs(root: &Path) -> Vec<String> {
    let Ok(read) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut names: Vec<String> = read
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| root.join(n).is_dir())
        .filter(|n| std::fs::symlink_metadata(root.join(n).join(SKILL_ENTRY)).is_ok())
        .collect();
    names.sort();
    names
}

fn scan_root(root: &SkillRoot) -> Vec<SkillEntry> {
    let canon_root = std::fs::canonicalize(&root.path).ok();
    candidate_dirs(&root.path)
        .into_iter()
        .map(|dir_name| {
            let verdict = match &canon_root {
                Some(canon) => inspect(canon, &dir_name),
                None => Err(SkillProblem::Unreadable),
            };
            entry_from(root, dir_name, verdict)
        })
        .collect()
}

struct Summary {
    name: String,
    description: String,
    version: Option<String>,
}

fn entry_from(root: &SkillRoot, dir_name: String, v: Result<Summary, SkillProblem>) -> SkillEntry {
    let base = SkillEntry {
        name: dir_name.clone(),
        dir_name,
        source: root.source,
        description: None,
        version: None,
        problem: None,
        root: root.path.clone(),
    };
    match v {
        Ok(s) => SkillEntry {
            name: s.name,
            description: Some(s.description),
            version: s.version,
            ..base
        },
        Err(problem) => SkillEntry {
            problem: Some(problem),
            ..base
        },
    }
}

/// Confines the directory and its `SKILL.md`, reads the file and validates it.
fn inspect(canon_root: &Path, dir_name: &str) -> Result<Summary, SkillProblem> {
    let dir = confine_dir(canon_root, dir_name).ok_or(SkillProblem::OutsideRoot)?;
    let md = dir.join(SKILL_ENTRY);
    let canon_md = std::fs::canonicalize(&md).map_err(|_| SkillProblem::Unreadable)?;
    if canon_md != md {
        return Err(SkillProblem::OutsideRoot);
    }
    let text = read_limited(&md).map_err(|e| match e {
        ReadError::TooLarge => SkillProblem::TooLarge,
        ReadError::NotText => SkillProblem::NotText,
        _ => SkillProblem::Unreadable,
    })?;
    let parsed = frontmatter::parse(&text, dir_name)?;
    Ok(Summary {
        name: parsed.name,
        description: parsed.description,
        version: parsed.version,
    })
}

/// A personal directory hides the builtin one of the same name, by directory
/// alone: a broken personal Skill does not let the builtin one through.
fn mark_overridden(entries: &mut [SkillEntry]) {
    let personal: Vec<String> = entries
        .iter()
        .filter(|e| e.source == SkillSource::Personal)
        .map(|e| e.dir_name.clone())
        .collect();
    for e in entries
        .iter_mut()
        .filter(|e| e.source == SkillSource::Builtin)
    {
        if personal.contains(&e.dir_name) {
            e.problem = Some(SkillProblem::Overridden);
        }
    }
}

/// One stat of a watched path: when it changed and how big it is.
type Stamp = Vec<(PathBuf, Option<SystemTime>, u64)>;

fn stamp_of(roots: &[SkillRoot]) -> Stamp {
    let mut out = Stamp::new();
    let mut push = |p: PathBuf| {
        let m = std::fs::metadata(&p).ok();
        out.push((
            p,
            m.as_ref().and_then(|m| m.modified().ok()),
            m.map_or(0, |m| m.len()),
        ));
    };
    for root in roots {
        push(root.path.clone());
        for name in candidate_dirs(&root.path) {
            push(root.path.join(&name));
            push(root.path.join(&name).join(SKILL_ENTRY));
        }
    }
    out
}

/// Scans on demand and keeps the last result while the watched directories and
/// `SKILL.md` files keep the same modification time and size.
pub struct SkillScanner {
    roots: Vec<SkillRoot>,
    cache: Mutex<Option<(Stamp, Arc<SkillCatalog>)>>,
}

impl SkillScanner {
    pub fn new(roots: Vec<SkillRoot>) -> SkillScanner {
        SkillScanner {
            roots,
            cache: Mutex::new(None),
        }
    }

    pub fn catalog(&self) -> Arc<SkillCatalog> {
        let stamp = stamp_of(&self.roots);
        let mut guard = match self.cache.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let Some((old, catalog)) = guard.as_ref() {
            if *old == stamp {
                return Arc::clone(catalog);
            }
        }
        let fresh = Arc::new(SkillCatalog::scan(&self.roots));
        *guard = Some((stamp, Arc::clone(&fresh)));
        fresh
    }
}
