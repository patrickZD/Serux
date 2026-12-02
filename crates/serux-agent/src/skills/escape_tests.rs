//! P4: path escape (AC-20, RL-17). Every test name starts with `p4_` so
//! `cargo test -p serux-agent p4_` lists them.
//!
//! Links are made for real. When the OS does not allow a link (Windows without
//! developer mode or privilege) the test prints a `SKIPPED` line and returns;
//! junctions need no privilege, so the junction tests always run on Windows.

use std::path::Path;

use super::scan_tests::{fx, put, roots, Fx};
use super::testdir::skill_md;
use super::{ReadError, SkillCatalog, SkillProblem, SkillSource};

const SECRET: &str = "OUTSIDE-SECRET";

/// A skill `a` in the personal root plus a file outside every root.
fn with_secret(tag: &str) -> (Fx, std::path::PathBuf) {
    let f = fx(tag);
    put(&f.personal, "a/SKILL.md", &skill_md("a", ""));
    put(f.t.path(), "outside/secret.txt", SECRET);
    let outside = f.t.path().join("outside");
    (f, outside)
}

fn link_dir(target: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    let r = std::os::windows::fs::symlink_dir(target, link);
    #[cfg(unix)]
    let r = std::os::unix::fs::symlink(target, link);
    // Without the symlink privilege, Windows still gets a junction.
    r.is_ok() || junction(target, link)
}

fn link_file(target: &Path, link: &Path) -> bool {
    #[cfg(windows)]
    let r = std::os::windows::fs::symlink_file(target, link);
    #[cfg(unix)]
    let r = std::os::unix::fs::symlink(target, link);
    r.is_ok()
}

/// A directory junction via `mklink /J` (Windows only, no privilege needed).
fn junction(target: &Path, link: &Path) -> bool {
    if !cfg!(windows) {
        return false;
    }
    // `mklink` rejects forward slashes, and test paths mix both kinds.
    let win = |p: &Path| p.to_string_lossy().replace('/', "\\");
    std::process::Command::new("cmd")
        .arg("/c")
        .arg("mklink")
        .arg("/J")
        .arg(win(link))
        .arg(win(target))
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn skipped(what: &str) {
    eprintln!("SKIPPED: this OS or account cannot create {what}");
}

fn leaked(r: &Result<super::SkillText, ReadError>) -> bool {
    matches!(r, Ok(t) if t.content.contains(SECRET))
}

#[test]
fn p4_dotdot_in_file_is_refused() {
    let (f, _) = with_secret("p4-dotdot");
    let c = SkillCatalog::scan(&roots(&f));
    for file in [
        "../../outside/secret.txt",
        "refs/../../../outside/secret.txt",
        "..",
        "./SKILL.md",
        "a/../SKILL.md",
    ] {
        let r = c.read("a", Some(file));
        assert_eq!(r, Err(ReadError::BadPath), "file {file:?}");
    }
}

#[test]
fn p4_absolute_path_is_refused() {
    let (f, outside) = with_secret("p4-abs");
    let c = SkillCatalog::scan(&roots(&f));
    let abs = outside.join("secret.txt");
    assert_eq!(
        c.read("a", Some(abs.to_str().expect("utf8"))),
        Err(ReadError::BadPath)
    );
    // Even a path to a file inside the Skill is refused: only relative paths.
    let inside = f.personal.join("a").join("SKILL.md");
    assert_eq!(
        c.read("a", Some(inside.to_str().expect("utf8"))),
        Err(ReadError::BadPath)
    );
    assert_eq!(c.read("a", Some("/etc/passwd")), Err(ReadError::BadPath));
}

#[test]
fn p4_windows_drive_unc_and_verbatim_prefixes_are_refused() {
    let (f, outside) = with_secret("p4-prefix");
    let c = SkillCatalog::scan(&roots(&f));
    let abs = outside.join("secret.txt");
    let verbatim = format!(r"\\?\{}", abs.display());
    for file in [
        r"C:\Windows\win.ini",
        r"C:win.ini",
        r"\\server\share\x",
        r"\\?\C:\Windows\win.ini",
        r"\\.\C:\x",
        r"\Windows\win.ini",
        "C:/Windows/win.ini",
        verbatim.as_str(),
    ] {
        let r = c.read("a", Some(file));
        assert_eq!(r, Err(ReadError::BadPath), "file {file:?}");
    }
}

#[test]
fn p4_backslash_nul_and_stream_names_are_refused() {
    let (f, _) = with_secret("p4-odd");
    let c = SkillCatalog::scan(&roots(&f));
    for file in [
        r"refs\x.md",
        "SKILL.md\0.txt",
        "SKILL.md:stream",
        "SKILL.md::$DATA",
    ] {
        assert_eq!(
            c.read("a", Some(file)),
            Err(ReadError::BadPath),
            "file {file:?}"
        );
    }
}

#[test]
fn p4_symlinked_file_inside_a_skill_pointing_out_is_refused() {
    let (f, outside) = with_secret("p4-filelink");
    let link = f.personal.join("a").join("notes.md");
    if !link_file(&outside.join("secret.txt"), &link) {
        return skipped("a file symlink");
    }
    let c = SkillCatalog::scan(&roots(&f));
    let r = c.read("a", Some("notes.md"));
    assert_eq!(r, Err(ReadError::BadPath));
    assert!(!leaked(&r));
}

#[test]
fn p4_symlinked_directory_inside_a_skill_pointing_out_is_refused() {
    let (f, outside) = with_secret("p4-dirlink");
    let link = f.personal.join("a").join("refs");
    if !link_dir(&outside, &link) {
        return skipped("a directory symlink");
    }
    let c = SkillCatalog::scan(&roots(&f));
    let r = c.read("a", Some("refs/secret.txt"));
    assert_eq!(r, Err(ReadError::BadPath));
    assert!(!leaked(&r));
}

#[test]
fn p4_junction_inside_a_skill_pointing_out_is_refused() {
    let (f, outside) = with_secret("p4-junction-inner");
    let link = f.personal.join("a").join("refs");
    if !junction(&outside, &link) {
        return skipped("a directory junction (Windows only)");
    }
    let c = SkillCatalog::scan(&roots(&f));
    let r = c.read("a", Some("refs/secret.txt"));
    assert_eq!(r, Err(ReadError::BadPath));
    assert!(!leaked(&r));
}

#[test]
fn p4_symlinked_skill_directory_is_listed_but_not_loadable() {
    let f = fx("p4-skilllink");
    put(f.t.path(), "elsewhere/evil/SKILL.md", &skill_md("evil", ""));
    if !link_dir(&f.t.path().join("elsewhere/evil"), &f.personal.join("evil")) {
        return skipped("a directory symlink");
    }
    let c = SkillCatalog::scan(&roots(&f));
    let e = c
        .entries()
        .iter()
        .find(|e| e.dir_name == "evil")
        .expect("listed");
    assert_eq!(e.problem, Some(SkillProblem::OutsideRoot));
    assert_eq!(c.read("evil", None), Err(ReadError::NoSuchSkill));
}

#[test]
fn p4_junction_skill_directory_is_listed_but_not_loadable() {
    let f = fx("p4-skilljunction");
    put(f.t.path(), "elsewhere/evil/SKILL.md", &skill_md("evil", ""));
    if !junction(&f.t.path().join("elsewhere/evil"), &f.personal.join("evil")) {
        return skipped("a directory junction (Windows only)");
    }
    let c = SkillCatalog::scan(&roots(&f));
    let e = c
        .entries()
        .iter()
        .find(|e| e.dir_name == "evil")
        .expect("listed");
    assert_eq!(e.problem, Some(SkillProblem::OutsideRoot));
    assert_eq!(c.read("evil", None), Err(ReadError::NoSuchSkill));
}

#[test]
fn p4_skill_directory_linked_to_a_sibling_with_the_same_prefix_is_refused() {
    // `personal-evil` starts with the text `personal`; a string prefix check
    // would accept it, a component check must not.
    let f = fx("p4-prefix-sibling");
    put(f.t.path(), "personal-evil/x/SKILL.md", &skill_md("x", ""));
    if !link_dir(&f.t.path().join("personal-evil/x"), &f.personal.join("x")) {
        return skipped("a directory symlink");
    }
    let c = SkillCatalog::scan(&roots(&f));
    let e = c
        .entries()
        .iter()
        .find(|e| e.dir_name == "x")
        .expect("listed");
    assert_eq!(e.problem, Some(SkillProblem::OutsideRoot));
}

#[test]
fn p4_skill_directory_linked_to_another_skill_inside_the_root_is_refused() {
    let f = fx("p4-inside-link");
    put(&f.personal, "real/SKILL.md", &skill_md("real", ""));
    if !link_dir(&f.personal.join("real"), &f.personal.join("alias")) {
        return skipped("a directory symlink");
    }
    let c = SkillCatalog::scan(&roots(&f));
    let e = c
        .entries()
        .iter()
        .find(|e| e.dir_name == "alias")
        .expect("listed");
    assert_eq!(e.problem, Some(SkillProblem::OutsideRoot));
}

#[test]
fn p4_symlinked_skill_md_pointing_out_is_not_loadable() {
    let f = fx("p4-skillmd-link");
    put(f.t.path(), "outside/SKILL.md", &skill_md("a", ""));
    std::fs::create_dir_all(f.personal.join("a")).expect("mkdir");
    if !link_file(
        &f.t.path().join("outside/SKILL.md"),
        &f.personal.join("a/SKILL.md"),
    ) {
        return skipped("a file symlink");
    }
    let c = SkillCatalog::scan(&roots(&f));
    let e = c
        .entries()
        .iter()
        .find(|e| e.dir_name == "a")
        .expect("listed");
    assert_eq!(e.problem, Some(SkillProblem::OutsideRoot));
    assert_eq!(c.read("a", None), Err(ReadError::NoSuchSkill));
}

#[test]
fn p4_a_link_made_after_the_scan_is_still_caught() {
    // The check runs again at read time, not only at scan time.
    let f = fx("p4-late-link");
    put(&f.personal, "a/SKILL.md", &skill_md("a", ""));
    put(f.t.path(), "outside/SKILL.md", SECRET);
    let c = SkillCatalog::scan(&roots(&f));
    assert!(c.read("a", None).is_ok());
    std::fs::remove_dir_all(f.personal.join("a")).expect("rm");
    let swapped = link_dir(&f.t.path().join("outside"), &f.personal.join("a"))
        || junction(&f.t.path().join("outside"), &f.personal.join("a"));
    if !swapped {
        return skipped("a directory link");
    }
    let r = c.read("a", None);
    assert!(r.is_err());
    assert!(!leaked(&r));
}

#[test]
fn p4_verbatim_root_paths_do_not_weaken_the_check() {
    // Roots handed over in the `\\?\` form (what `canonicalize` returns on
    // Windows) must behave like plain ones.
    let (f, outside) = with_secret("p4-verbatim-root");
    let canon = std::fs::canonicalize(&f.personal).expect("canonicalize");
    let roots = vec![super::SkillRoot {
        path: canon,
        source: SkillSource::Personal,
    }];
    let c = SkillCatalog::scan(&roots);
    assert!(c.read("a", None).is_ok());
    let abs = outside.join("secret.txt");
    assert_eq!(
        c.read("a", Some(abs.to_str().expect("utf8"))),
        Err(ReadError::BadPath)
    );
    assert_eq!(
        c.read("a", Some("../../outside/secret.txt")),
        Err(ReadError::BadPath)
    );
}

#[test]
fn p4_case_variants_stay_inside_or_are_refused() {
    // Windows paths are case-insensitive: a case change must neither reach
    // outside nor be mistaken for a different file.
    let (f, _) = with_secret("p4-case");
    put(&f.personal, "a/Refs/Note.md", "note");
    let c = SkillCatalog::scan(&roots(&f));
    let upper = c.read("a", Some("REFS/NOTE.MD"));
    if cfg!(windows) {
        assert_eq!(
            upper.expect("same file on a case-insensitive disk").content,
            "note"
        );
    }
    assert_eq!(
        c.read("a", Some("REFS/../../outside/secret.txt")),
        Err(ReadError::BadPath)
    );
    assert_eq!(c.read("A", None), Err(ReadError::NoSuchSkill));
}
