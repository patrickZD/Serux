//! `load_skill` input and definition (DESIGN.md 4.9.16, AC-13).

use serde_json::json;

use super::skill_args::{parse_load_skill, LoadSkill};

fn refused(input: serde_json::Value) -> String {
    parse_load_skill(&input).expect_err("should be refused").0
}

#[test]
fn a_name_alone_reads_skill_md() {
    let call = parse_load_skill(&json!({"name": "flash-check"})).expect("ok");
    assert_eq!(
        call,
        LoadSkill {
            name: "flash-check".into(),
            file: None
        }
    );
}

#[test]
fn a_file_names_another_file_of_the_skill() {
    let call = parse_load_skill(&json!({"name": "a", "file": "references/x.md"})).expect("ok");
    assert_eq!(call.file.as_deref(), Some("references/x.md"));
}

#[test]
fn a_blank_file_counts_as_not_given() {
    let call = parse_load_skill(&json!({"name": "a", "file": "  "})).expect("ok");
    assert_eq!(call.file, None);
    let call = parse_load_skill(&json!({"name": "a", "file": null})).expect("ok");
    assert_eq!(call.file, None);
}

#[test]
fn bad_input_is_refused_by_field_name_only() {
    assert!(refused(json!({})).contains("name"));
    assert!(refused(json!({"name": 3})).contains("name"));
    assert!(refused(json!({"name": ""})).contains("name"));
    for bad in ["Flash", "a b", "../a", "a/b", "a_b", &"a".repeat(65)] {
        let why = refused(json!({"name": bad}));
        assert!(why.contains("name"), "{bad}: {why}");
        assert!(
            !why.contains(bad) || bad.len() < 3,
            "the value is not echoed: {why}"
        );
    }
    assert!(refused(json!({"name": "a", "file": 1})).contains("file"));
    assert!(refused(json!({"name": "a", "file": "x".repeat(300)})).contains("file"));
    assert!(refused(json!({"name": "a", "extra": 1})).contains("extra"));
    assert!(refused(json!("a")).contains("JSON"));
}
