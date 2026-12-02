//! The Skill list the window shows: the `/` menu and the model picker
//! (DESIGN.md 3.6, 4.9.5, T163). Read only. The window gets names, sources,
//! versions, descriptions and a reason code for a Skill that cannot be loaded;
//! it never gets a path (RL-17) and it treats every text as plain text (RL-15).

use serde::Serialize;
use serux_agent::skills::SkillCatalog;

/// One Skill directory as the window lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillView {
    /// The Skill's name; the directory name when the name is not usable.
    pub name: String,
    /// `personal` or `builtin`.
    pub source: &'static str,
    pub version: Option<String>,
    pub description: Option<String>,
    /// Why it cannot be loaded; `None` when it can. A stable code the window
    /// translates (`SkillProblem::code`).
    pub problem: Option<&'static str>,
}

/// Every Skill directory of the catalog: the loadable ones first, by name, then
/// the ones with a problem.
pub fn views(catalog: &SkillCatalog) -> Vec<SkillView> {
    let mut out: Vec<SkillView> = catalog
        .entries()
        .iter()
        .map(|e| SkillView {
            name: e.name.clone(),
            source: e.source.as_str(),
            version: e.version.clone(),
            description: e.description.clone(),
            problem: e.problem.map(|p| p.code()),
        })
        .collect();
    out.sort_by(|a, b| {
        (a.problem.is_some(), &a.name, a.source).cmp(&(b.problem.is_some(), &b.name, b.source))
    });
    out
}

mod commands {
    use tauri::State;

    use super::{views, SkillView};
    use crate::ai_commands::AiState;

    /// The Skills on disk now (the scan is cached by directory time, so this is
    /// cheap to call when the `/` menu opens and when a message is sent).
    #[tauri::command]
    pub fn ai_skills(ai: State<'_, AiState>) -> Vec<SkillView> {
        ai.env()
            .skills()
            .map(|scanner| views(&scanner.catalog()))
            .unwrap_or_default()
    }
}

pub use commands::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serux_agent::skills::{SkillRoot, SkillSource};

    fn catalog() -> (SkillCatalog, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("serux-skillview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |root: &str, name: &str, md: &str| {
            let d = dir.join(root).join(name);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("SKILL.md"), md).unwrap();
        };
        write(
            "personal",
            "zeta",
            "---\nname: zeta\ndescription: Z skill.\nmetadata:\n  version: \"2\"\n---\nbody",
        );
        write("personal", "broken", "no frontmatter");
        write(
            "builtin",
            "alpha",
            "---\nname: alpha\ndescription: A skill.\n---\nbody",
        );
        write(
            "builtin",
            "zeta",
            "---\nname: zeta\ndescription: Z built in.\n---\nbody",
        );
        let roots = [
            SkillRoot {
                path: dir.join("personal"),
                source: SkillSource::Personal,
            },
            SkillRoot {
                path: dir.join("builtin"),
                source: SkillSource::Builtin,
            },
        ];
        (SkillCatalog::scan(&roots), dir)
    }

    #[test]
    fn skill_views_list_the_loadable_first_then_the_ones_with_a_reason_and_no_path() {
        let (catalog, dir) = catalog();
        let list = views(&catalog);
        let _ = std::fs::remove_dir_all(&dir);

        let rows: Vec<(&str, &str, Option<&str>)> = list
            .iter()
            .map(|v| (v.name.as_str(), v.source, v.problem))
            .collect();
        assert_eq!(
            rows,
            [
                ("alpha", "builtin", None),
                ("zeta", "personal", None),
                ("broken", "personal", Some("frontmatter_invalid")),
                ("zeta", "builtin", Some("overridden")),
            ]
        );
        assert_eq!(list[1].version.as_deref(), Some("2"));
        let json = serde_json::to_string(&list).unwrap();
        assert!(
            !json.contains("serux-skillview"),
            "no path leaves the app: {json}"
        );
    }
}
