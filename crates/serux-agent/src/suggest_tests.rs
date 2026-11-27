//! What counts as a suggested command (T141, ADR-0042).

use super::{commands_in, MAX_COMMAND_BYTES};

fn one(block: &str) -> Vec<String> {
    commands_in(&format!("Try this:\n\n{block}\n\nThen look."))
}

#[test]
fn a_block_with_one_command_line_is_offered() {
    assert_eq!(
        one("```bash\nip addr show eth0\n```"),
        ["ip addr show eth0"]
    );
    assert_eq!(one("```\ndmesg | tail\n```"), ["dmesg | tail"]);
    assert_eq!(one("~~~sh\nuname -a\n~~~"), ["uname -a"]);
}

#[test]
fn a_prompt_and_blank_lines_around_the_command_are_dropped() {
    assert_eq!(one("```console\n\n$ ls /tmp\n\n```"), ["ls /tmp"]);
}

#[test]
fn a_block_with_two_command_lines_is_not_offered() {
    assert!(one("```bash\ncd /tmp\nls\n```").is_empty());
}

#[test]
fn a_comment_a_continuation_and_control_characters_are_not_offered() {
    assert!(one("```bash\n# reboot later\n```").is_empty());
    assert!(one("```bash\ncat /etc/hosts \\\n```").is_empty());
    assert!(one("```bash\nls\u{1b}[31m\n```").is_empty());
    assert!(one("```bash\n\n```").is_empty());
}

#[test]
fn a_block_labelled_with_a_language_is_not_a_command() {
    assert!(one("```python\nprint(1)\n```").is_empty());
    assert!(one("```json\n{\"a\": 1}\n```").is_empty());
}

#[test]
fn an_unclosed_block_and_inline_code_are_not_offered() {
    assert!(commands_in("```bash\nls /tmp\n").is_empty());
    assert!(commands_in("Run `ls /tmp` now").is_empty());
}

#[test]
fn a_long_line_is_not_offered() {
    let long = "a".repeat(MAX_COMMAND_BYTES + 1);
    assert!(one(&format!("```\n{long}\n```")).is_empty());
}

#[test]
fn the_same_command_twice_is_offered_once_and_the_order_is_kept() {
    let text = "```\nls\n```\n```\npwd\n```\n```\nls\n```";
    assert_eq!(commands_in(text), ["ls", "pwd"]);
}

#[test]
fn a_longer_fence_is_closed_only_by_an_equal_or_longer_one() {
    let text = "````\nls\n```\nmore\n````";
    assert!(commands_in(text).is_empty());
}
