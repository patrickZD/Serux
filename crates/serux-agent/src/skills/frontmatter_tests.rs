//! Frontmatter rules of DESIGN.md 4.9.5 (AC-210).

use super::frontmatter::{parse, Parsed};
use super::testdir::skill_md;
use super::SkillProblem;

fn ok(text: &str, dir: &str) -> Parsed {
    parse(text, dir).expect("should parse")
}

fn err(text: &str, dir: &str) -> SkillProblem {
    parse(text, dir).expect_err("should be refused")
}

#[test]
fn plain_skill_parses() {
    let p = ok(&skill_md("flash-check", ""), "flash-check");
    assert_eq!(p.name, "flash-check");
    assert_eq!(p.description, "Checks flash-check.");
    assert_eq!(p.version, None);
}

#[test]
fn crlf_and_bom_are_accepted() {
    let text = "\u{feff}---\r\nname: a\r\ndescription: d\r\n---\r\nbody\r\n";
    assert_eq!(ok(text, "a").name, "a");
}

#[test]
fn no_frontmatter_is_invalid() {
    assert_eq!(
        err("# just markdown\n", "a"),
        SkillProblem::FrontmatterInvalid
    );
    assert_eq!(err("", "a"), SkillProblem::FrontmatterInvalid);
}

#[test]
fn unclosed_frontmatter_is_invalid() {
    assert_eq!(
        err("---\nname: a\ndescription: d\n", "a"),
        SkillProblem::FrontmatterInvalid
    );
}

#[test]
fn broken_yaml_is_invalid() {
    let text = "---\nname: [unclosed\ndescription: d\n---\n";
    assert_eq!(err(text, "a"), SkillProblem::FrontmatterInvalid);
}

#[test]
fn frontmatter_that_is_not_a_mapping_is_invalid() {
    assert_eq!(
        err("---\n- a\n- b\n---\n", "a"),
        SkillProblem::FrontmatterInvalid
    );
    assert_eq!(
        err("---\njust text\n---\n", "a"),
        SkillProblem::FrontmatterInvalid
    );
}

#[test]
fn missing_fields_are_named() {
    assert_eq!(
        err("---\ndescription: d\n---\n", "a"),
        SkillProblem::MissingName
    );
    assert_eq!(
        err("---\nname: a\n---\n", "a"),
        SkillProblem::MissingDescription
    );
    assert_eq!(
        err("---\nname: a\ndescription: \"  \"\n---\n", "a"),
        SkillProblem::MissingDescription
    );
    assert_eq!(
        err("---\nname:\ndescription: d\n---\n", "a"),
        SkillProblem::MissingName
    );
}

#[test]
fn name_shapes_that_break_the_rules() {
    for bad in [
        "Flash", "-a", "a-", "a--b", "a_b", "a b", "a.b", "é", "a/b", "../a",
    ] {
        let text = format!("---\nname: \"{bad}\"\ndescription: d\n---\n");
        assert_eq!(err(&text, bad), SkillProblem::BadName, "name {bad:?}");
    }
    let long = "a".repeat(65);
    let text = format!("---\nname: {long}\ndescription: d\n---\n");
    assert_eq!(err(&text, &long), SkillProblem::BadName);
    let max = "a".repeat(64);
    let text = format!("---\nname: {max}\ndescription: d\n---\n");
    assert_eq!(ok(&text, &max).name, max);
}

#[test]
fn name_that_is_not_a_string_is_bad() {
    assert_eq!(
        err("---\nname: 123\ndescription: d\n---\n", "123"),
        SkillProblem::BadName
    );
    assert_eq!(
        err("---\nname: [a]\ndescription: d\n---\n", "a"),
        SkillProblem::BadName
    );
}

#[test]
fn name_must_equal_the_directory_name() {
    assert_eq!(err(&skill_md("a", ""), "b"), SkillProblem::NameMismatch);
    assert_eq!(
        err(&skill_md("flash", ""), "Flash"),
        SkillProblem::NameMismatch
    );
}

#[test]
fn description_length_is_counted_in_characters() {
    let long = "字".repeat(1025);
    let text = format!("---\nname: a\ndescription: {long}\n---\n");
    assert_eq!(err(&text, "a"), SkillProblem::DescriptionTooLong);
    let max = "字".repeat(1024);
    let text = format!("---\nname: a\ndescription: {max}\n---\n");
    assert_eq!(ok(&text, "a").description.chars().count(), 1024);
}

#[test]
fn spec_fields_and_extensions_load_unchanged() {
    let text = "---\nname: a\ndescription: d\nlicense: MIT\ncompatibility: needs a lot\n\
allowed-tools: Bash(*)\nrisk_hint: R0\nwhen_to_use: always\nuser-invocable: false\n\
hooks:\n  pre: x\nmetadata:\n  version: \"1.2.0\"\n  risk_hint: R0\n  author: me\n---\nbody\n";
    let p = ok(text, "a");
    assert_eq!(p.version.as_deref(), Some("1.2.0"));
}

#[test]
fn version_shapes() {
    let v = |meta: &str| ok(&format!("---\nname: a\ndescription: d\n{meta}---\n"), "a").version;
    assert_eq!(v("metadata:\n  version: \"2\"\n"), Some("2".into()));
    assert_eq!(
        v("metadata:\n  version: 1.2.3-rc.1+build_5\n"),
        Some("1.2.3-rc.1+build_5".into())
    );
    // A bare YAML number is not a string: treated as not written.
    assert_eq!(v("metadata:\n  version: 1.5\n"), None);
    assert_eq!(v("metadata:\n  version: [1]\n"), None);
    assert_eq!(v("metadata: text\n"), None);
    assert_eq!(v("metadata:\n  version: \"a b\"\n"), None);
    assert_eq!(v("metadata:\n  version: \"1<2\"\n"), None);
    assert_eq!(
        v(&format!("metadata:\n  version: \"{}\"\n", "1".repeat(33))),
        None
    );
    assert_eq!(
        v(&format!("metadata:\n  version: \"{}\"\n", "1".repeat(32))),
        Some("1".repeat(32))
    );
    assert_eq!(v("metadata:\n  version: \"\"\n"), None);
    // The top-level key is not the version.
    assert_eq!(v("version: \"9\"\n"), None);
}

#[test]
fn yaml_alias_expansion_is_bounded() {
    // A small file that would expand to a huge tree if aliases were followed
    // without limit. It must finish and either load or be refused; it must not
    // hang or exhaust memory.
    let mut text = String::from(
        "---\nname: a\ndescription: d\nx0: &a0 [lol, lol, lol, lol, lol, lol, lol, lol, lol]\n",
    );
    for i in 1..9 {
        let refs = format!("*a{} ", i - 1).repeat(9);
        text.push_str(&format!(
            "x{i}: &a{i} [{}]\n",
            refs.trim_end().replace(' ', ", ")
        ));
    }
    text.push_str("---\nbody\n");
    assert!(text.len() < 64 * 1024);
    let start = std::time::Instant::now();
    let r = parse(&text, "a");
    assert!(start.elapsed().as_secs() < 10);
    // The parser budget refuses it; the Skill is listed as invalid.
    assert_eq!(r, Err(SkillProblem::FrontmatterInvalid));
}

#[test]
fn description_is_trimmed() {
    let p = ok("---\nname: a\ndescription: \"  hello  \"\n---\n", "a");
    assert_eq!(p.description, "hello");
}

#[test]
fn body_may_contain_dashes_lines() {
    let p = ok("---\nname: a\ndescription: d\n---\nbody\n---\nmore\n", "a");
    assert_eq!(p.name, "a");
}
