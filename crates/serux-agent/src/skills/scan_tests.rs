//! Scanning, overriding and listing (DESIGN.md 4.9.5, AC-210).

use super::testdir::{skill_md, TestDir};
use super::{
    ReadError, SkillCatalog, SkillEntry, SkillProblem, SkillRoot, SkillSource, SKILL_FILE_MAX,
};

pub(super) struct Fx {
    pub t: TestDir,
    pub personal: std::path::PathBuf,
    pub builtin: std::path::PathBuf,
}

pub(super) fn fx(tag: &str) -> Fx {
    let t = TestDir::new(tag);
    let personal = t.path().join("personal");
    let builtin = t.path().join("builtin");
    std::fs::create_dir_all(&personal).expect("mkdir");
    std::fs::create_dir_all(&builtin).expect("mkdir");
    Fx {
        t,
        personal,
        builtin,
    }
}

pub(super) fn roots(f: &Fx) -> Vec<SkillRoot> {
    vec![
        SkillRoot {
            path: f.personal.clone(),
            source: SkillSource::Personal,
        },
        SkillRoot {
            path: f.builtin.clone(),
            source: SkillSource::Builtin,
        },
    ]
}

pub(super) fn put(root: &std::path::Path, rel: &str, content: &str) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
    std::fs::write(p, content).expect("write");
}

fn find<'a>(c: &'a SkillCatalog, dir: &str, source: SkillSource) -> &'a SkillEntry {
    c.entries()
        .iter()
        .find(|e| e.dir_name == dir && e.source == source)
        .unwrap_or_else(|| panic!("no entry {dir}"))
}

#[test]
fn good_skills_from_both_roots_are_listed_sorted() {
    let f = fx("good");
    put(&f.personal, "zeta/SKILL.md", &skill_md("zeta", ""));
    put(
        &f.builtin,
        "alpha/SKILL.md",
        &skill_md("alpha", "metadata:\n  version: \"1.0\"\n"),
    );
    let c = SkillCatalog::scan(&roots(&f));
    let names: Vec<_> = c.entries().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["alpha", "zeta"]);
    let a = find(&c, "alpha", SkillSource::Builtin);
    assert!(a.is_loadable());
    assert_eq!(a.version.as_deref(), Some("1.0"));
    assert_eq!(a.description.as_deref(), Some("Checks alpha."));
}

#[test]
fn missing_roots_mean_no_skills() {
    let t = TestDir::new("noroot");
    let c = SkillCatalog::scan(&[SkillRoot {
        path: t.path().join("absent"),
        source: SkillSource::Personal,
    }]);
    assert!(c.entries().is_empty());
}

#[test]
fn directories_without_skill_md_and_loose_files_are_ignored() {
    let f = fx("ignored");
    put(&f.personal, "notes/readme.txt", "x");
    put(&f.personal, "loose.md", "x");
    assert!(SkillCatalog::scan(&roots(&f)).entries().is_empty());
}

#[test]
fn problems_are_listed_with_their_reason() {
    let f = fx("problems");
    put(&f.personal, "bad-yaml/SKILL.md", "---\nname: [x\n---\n");
    put(&f.personal, "no-desc/SKILL.md", "---\nname: no-desc\n---\n");
    put(
        &f.personal,
        "Wrong_Name/SKILL.md",
        &skill_md("Wrong_Name", ""),
    );
    put(&f.personal, "dir-a/SKILL.md", &skill_md("dir-b", ""));
    let c = SkillCatalog::scan(&roots(&f));
    let p = |d: &str| find(&c, d, SkillSource::Personal).problem;
    assert_eq!(p("bad-yaml"), Some(SkillProblem::FrontmatterInvalid));
    assert_eq!(p("no-desc"), Some(SkillProblem::MissingDescription));
    assert_eq!(p("Wrong_Name"), Some(SkillProblem::BadName));
    assert_eq!(p("dir-a"), Some(SkillProblem::NameMismatch));
    // A name that cannot be typed is shown by its directory name.
    assert_eq!(
        find(&c, "Wrong_Name", SkillSource::Personal).name,
        "Wrong_Name"
    );
}

#[test]
fn oversize_skill_md_is_not_parsed() {
    let f = fx("big");
    let big = format!(
        "{}{}",
        skill_md("big", ""),
        "x".repeat(SKILL_FILE_MAX as usize)
    );
    put(&f.personal, "big/SKILL.md", &big);
    let c = SkillCatalog::scan(&roots(&f));
    assert_eq!(
        find(&c, "big", SkillSource::Personal).problem,
        Some(SkillProblem::TooLarge)
    );
}

#[test]
fn non_utf8_skill_md_is_not_text() {
    let f = fx("bin");
    std::fs::create_dir_all(f.personal.join("bin")).expect("mkdir");
    std::fs::write(f.personal.join("bin/SKILL.md"), [0xff, 0xfe, 0x00, 0x80]).expect("write");
    let c = SkillCatalog::scan(&roots(&f));
    assert_eq!(
        find(&c, "bin", SkillSource::Personal).problem,
        Some(SkillProblem::NotText)
    );
}

#[test]
fn personal_directory_overrides_builtin_even_when_broken() {
    let f = fx("override-bad");
    put(&f.builtin, "flash/SKILL.md", &skill_md("flash", ""));
    put(&f.personal, "flash/SKILL.md", "---\nbroken: [\n---\n");
    let c = SkillCatalog::scan(&roots(&f));
    let personal = find(&c, "flash", SkillSource::Personal);
    assert_eq!(personal.problem, Some(SkillProblem::FrontmatterInvalid));
    let builtin = find(&c, "flash", SkillSource::Builtin);
    assert_eq!(builtin.problem, Some(SkillProblem::Overridden));
    // No fallback to the builtin one (DESIGN.md 4.9.5).
    assert_eq!(c.read("flash", None), Err(ReadError::NoSuchSkill));
}

#[test]
fn personal_directory_overrides_builtin_when_good() {
    let f = fx("override-good");
    put(&f.builtin, "flash/SKILL.md", &skill_md("flash", ""));
    put(
        &f.personal,
        "flash/SKILL.md",
        &skill_md("flash", "metadata:\n  version: \"2\"\n"),
    );
    let c = SkillCatalog::scan(&roots(&f));
    let t = c.read("flash", None).expect("personal loads");
    assert_eq!(t.source, SkillSource::Personal);
    assert_eq!(t.version.as_deref(), Some("2"));
}

/// The shared fixtures also feed the window tests (T163) and the demo (C2).
#[test]
fn shared_fixture_directories_scan_as_documented() {
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/skills");
    let c = SkillCatalog::scan(&[
        SkillRoot {
            path: base.join("personal"),
            source: SkillSource::Personal,
        },
        SkillRoot {
            path: base.join("builtin"),
            source: SkillSource::Builtin,
        },
    ]);
    let ok: Vec<_> = c
        .entries()
        .iter()
        .filter(|e| e.is_loadable())
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(ok, ["flash-check", "help", "uart-debug"]);
    let bad = find(&c, "no-description", SkillSource::Personal);
    assert_eq!(bad.problem, Some(SkillProblem::MissingDescription));
    let t = c
        .read("flash-check", Some("references/commands.md"))
        .expect("reference");
    assert!(t.content.contains("/proc/mtd"));
}

#[test]
fn p4_windows_device_names_are_refused() {
    let f = fx("devnames");
    put(&f.personal, "a/SKILL.md", &skill_md("a", ""));
    let c = SkillCatalog::scan(&roots(&f));
    for file in ["NUL", "con.txt", "refs/COM1", "lpt9.md", "AUX"] {
        assert_eq!(
            c.read("a", Some(file)),
            Err(ReadError::BadPath),
            "file {file:?}"
        );
    }
}
