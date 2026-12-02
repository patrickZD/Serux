//! Where the Skills are (DESIGN.md 4.9.5, ADR-0065): the personal directory
//! `<SERUX_HOME>/skills/` and the `knowledge/skills/` that ships with the
//! installer. Serux only reads them; neither is created here.

use std::path::{Path, PathBuf};

use serux_agent::skills::{SkillRoot, SkillSource};

/// The two roots, personal first. `resources` is the installer's resource
/// directory, when it is known.
pub fn roots_in(home: &Path, resources: Option<&Path>) -> Vec<SkillRoot> {
    let mut roots = vec![SkillRoot {
        path: home.join("skills"),
        source: SkillSource::Personal,
    }];
    if let Some(dir) = resources {
        roots.push(SkillRoot {
            path: dir.join("knowledge").join("skills"),
            source: SkillSource::Builtin,
        });
    }
    roots
}

/// The roots of the running app. A development build has no installed
/// resources, so it reads the repository's own `knowledge/skills/`.
pub fn roots(app: &tauri::AppHandle, home: &Path) -> Vec<SkillRoot> {
    use tauri::Manager;
    let installed = app.path().resource_dir().ok();
    let resources = installed
        .filter(|dir| dir.join("knowledge").join("skills").is_dir())
        .or_else(dev_resources);
    roots_in(home, resources.as_deref())
}

/// The repository root of a development build; nothing in a release build.
fn dev_resources() -> Option<PathBuf> {
    cfg!(debug_assertions).then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_roots_the_personal_directory_comes_first_and_the_bundled_one_second() {
        let roots = roots_in(Path::new("/home/serux"), Some(Path::new("/opt/serux")));
        assert_eq!(roots.len(), 2);
        assert_eq!(roots[0].source, SkillSource::Personal);
        assert_eq!(roots[0].path, Path::new("/home/serux").join("skills"));
        assert_eq!(roots[1].source, SkillSource::Builtin);
        assert_eq!(
            roots[1].path,
            Path::new("/opt/serux").join("knowledge").join("skills")
        );
    }

    #[test]
    fn skill_roots_without_installed_resources_only_the_personal_directory_is_read() {
        let roots = roots_in(Path::new("/home/serux"), None);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].source, SkillSource::Personal);
    }
}
