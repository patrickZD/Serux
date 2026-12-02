//! `read` and the scan cache (DESIGN.md 4.9.16, AC-210).

use super::scan_tests::{fx, put, roots};
use super::testdir::skill_md;
use super::{ReadError, SkillCatalog, SkillScanner, SKILL_FILE_MAX};

#[test]
fn read_returns_skill_md_and_other_files_as_text() {
    let f = fx("read");
    put(&f.builtin, "a/SKILL.md", &skill_md("a", ""));
    put(&f.builtin, "a/references/deep/notes.md", "notes");
    put(&f.builtin, "a/scripts/run.sh", "rm -rf /\n");
    let c = SkillCatalog::scan(&roots(&f));
    let main = c.read("a", None).expect("main");
    assert_eq!(main.file, "SKILL.md");
    assert!(main.content.contains("Body text."));
    let notes = c
        .read("a", Some("references/deep/notes.md"))
        .expect("notes");
    assert_eq!(notes.file, "references/deep/notes.md");
    assert_eq!(notes.content, "notes");
    // A script is only text: it is returned, never run (RL-17).
    let script = c.read("a", Some("scripts/run.sh")).expect("script");
    assert_eq!(script.content, "rm -rf /\n");
}

#[test]
fn unknown_and_unloadable_names_are_no_such_skill() {
    let f = fx("nosuch");
    put(&f.personal, "bad/SKILL.md", "no frontmatter");
    let c = SkillCatalog::scan(&roots(&f));
    assert_eq!(c.read("absent", None), Err(ReadError::NoSuchSkill));
    assert_eq!(c.read("bad", None), Err(ReadError::NoSuchSkill));
    assert_eq!(c.read("", None), Err(ReadError::NoSuchSkill));
}

#[test]
fn missing_file_and_directory_targets_are_bad_path() {
    let f = fx("badpath");
    put(&f.personal, "a/SKILL.md", &skill_md("a", ""));
    put(&f.personal, "a/refs/x.md", "x");
    let c = SkillCatalog::scan(&roots(&f));
    for file in ["nope.md", "refs", "refs/", "", "refs/missing.md"] {
        assert_eq!(
            c.read("a", Some(file)),
            Err(ReadError::BadPath),
            "file {file:?}"
        );
    }
}

#[test]
fn oversize_file_is_too_large_and_not_read() {
    let f = fx("toolarge");
    put(&f.personal, "a/SKILL.md", &skill_md("a", ""));
    put(
        &f.personal,
        "a/big.md",
        &"x".repeat(SKILL_FILE_MAX as usize + 1),
    );
    put(
        &f.personal,
        "a/edge.md",
        &"x".repeat(SKILL_FILE_MAX as usize),
    );
    let c = SkillCatalog::scan(&roots(&f));
    assert_eq!(c.read("a", Some("big.md")), Err(ReadError::TooLarge));
    assert!(c.read("a", Some("edge.md")).is_ok());
}

#[test]
fn non_utf8_file_is_not_text() {
    let f = fx("nottext");
    put(&f.personal, "a/SKILL.md", &skill_md("a", ""));
    std::fs::write(f.personal.join("a/blob.bin"), [0xff, 0xfe, 0x80]).expect("write");
    let c = SkillCatalog::scan(&roots(&f));
    assert_eq!(c.read("a", Some("blob.bin")), Err(ReadError::NotText));
}

#[test]
fn scanner_reuses_the_catalog_until_a_directory_changes() {
    let f = fx("cache");
    put(&f.personal, "a/SKILL.md", &skill_md("a", ""));
    let s = SkillScanner::new(roots(&f));
    let first = s.catalog();
    assert!(
        std::sync::Arc::ptr_eq(&first, &s.catalog()),
        "unchanged: same catalog"
    );
    put(&f.personal, "b/SKILL.md", &skill_md("b", ""));
    let second = s.catalog();
    assert!(!std::sync::Arc::ptr_eq(&first, &second));
    assert_eq!(second.entries().len(), 2);
}

#[test]
fn scanner_sees_an_edited_skill_md() {
    let f = fx("cache-edit");
    put(&f.personal, "a/SKILL.md", &skill_md("a", ""));
    let s = SkillScanner::new(roots(&f));
    assert_eq!(
        s.catalog().entries()[0].description.as_deref(),
        Some("Checks a.")
    );
    // A longer text changes the length even when the clock is coarse.
    put(
        &f.personal,
        "a/SKILL.md",
        "---\nname: a\ndescription: Changed text here\n---\n",
    );
    assert_eq!(
        s.catalog().entries()[0].description.as_deref(),
        Some("Changed text here")
    );
}
