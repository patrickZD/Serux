use super::*;

#[test]
fn no_tag_returns_text_unchanged() {
    let e = extract("Hello, check the logs.");
    assert_eq!(e.text, "Hello, check the logs.");
    assert!(e.suggestions.is_empty());
}

#[test]
fn valid_tag_extracts_suggestions_and_cleans_text() {
    let text = "Here is my answer.\n\n\
        <suggested_followups>[\"Check signal\", \"View dmesg\", \"Compare config\"]</suggested_followups>";
    let e = extract(text);
    assert_eq!(e.text, "Here is my answer.");
    assert_eq!(
        e.suggestions,
        vec!["Check signal", "View dmesg", "Compare config"]
    );
}

#[test]
fn tag_with_whitespace_inside() {
    let text = "Done.\n<suggested_followups>\n  [\"A\", \"B\"]\n</suggested_followups>";
    let e = extract(text);
    assert_eq!(e.text, "Done.");
    assert_eq!(e.suggestions, vec!["A", "B"]);
}

#[test]
fn malformed_json_returns_unchanged() {
    let text = "Answer.\n<suggested_followups>not json</suggested_followups>";
    let e = extract(text);
    assert_eq!(
        e.text,
        "Answer.\n<suggested_followups>not json</suggested_followups>"
    );
    assert!(e.suggestions.is_empty());
}

#[test]
fn missing_close_tag_returns_unchanged() {
    let text = "Answer.\n<suggested_followups>[\"A\"]";
    let e = extract(text);
    assert_eq!(e.text, "Answer.\n<suggested_followups>[\"A\"]");
    assert!(e.suggestions.is_empty());
}

#[test]
fn empty_array_gives_no_suggestions() {
    let text = "Answer.\n<suggested_followups>[]</suggested_followups>";
    let e = extract(text);
    assert_eq!(e.text, "Answer.");
    assert!(e.suggestions.is_empty());
}

// PLACEHOLDER_MORE_TESTS
#[test]
fn blank_entries_are_filtered() {
    let text = "Done.\n<suggested_followups>[\"A\", \"  \", \"B\"]</suggested_followups>";
    let e = extract(text);
    assert_eq!(e.suggestions, vec!["A", "B"]);
}

#[test]
fn more_than_three_suggestions_are_capped() {
    let text = "Done.\n<suggested_followups>[\"A\",\"B\",\"C\",\"D\",\"E\"]</suggested_followups>";
    let e = extract(text);
    assert_eq!(e.suggestions.len(), 3);
    assert_eq!(e.suggestions, vec!["A", "B", "C"]);
}

#[test]
fn long_suggestion_is_truncated() {
    let long = "a".repeat(200);
    let text = format!("Done.\n<suggested_followups>[\"{long}\"]</suggested_followups>");
    let e = extract(&text);
    assert_eq!(e.suggestions.len(), 1);
    assert!(e.suggestions[0].len() <= MAX_SUGGESTION_BYTES);
}

#[test]
fn cjk_truncation_does_not_split_char() {
    // 60 CJK chars = 180 bytes; 61 chars = 183 bytes, should truncate to 180.
    let cjk = "检".repeat(61); // 3 bytes each = 183 bytes
    let text = format!("Done.\n<suggested_followups>[\"{cjk}\"]</suggested_followups>");
    let e = extract(&text);
    assert_eq!(e.suggestions[0].len(), 180);
    // Must be valid UTF-8.
    assert!(e.suggestions[0].is_char_boundary(e.suggestions[0].len()));
}

#[test]
fn text_after_close_tag_is_kept() {
    let text = "Before.\n<suggested_followups>[\"A\"]</suggested_followups>\nAfter.";
    let e = extract(text);
    assert_eq!(e.text, "Before.\nAfter.");
    assert_eq!(e.suggestions, vec!["A"]);
}

#[test]
fn non_string_array_returns_unchanged() {
    let text = "Done.\n<suggested_followups>[1, 2, 3]</suggested_followups>";
    let e = extract(text);
    // serde_json::from_str::<Vec<String>> fails on numbers.
    assert_eq!(e.text, text);
    assert!(e.suggestions.is_empty());
}
