use super::*;

fn r(bytes: &[u8]) -> String {
    render(bytes)
}

#[test]
fn plain_text_and_chinese_text_stay_as_they_are() {
    assert_eq!(r(b"link up"), "link up");
    assert_eq!(r("链路 已连接".as_bytes()), "链路 已连接");
}

#[test]
fn a_carriage_return_goes_back_to_the_start_and_later_text_writes_over() {
    assert_eq!(r(b"50%\r60%"), "60%");
    assert_eq!(r(b"abc\rX"), "Xbc");
    assert_eq!(r(b"ok\r\r"), "ok");
}

#[test]
fn a_backspace_moves_left_and_erase_in_line_clears_to_the_end() {
    assert_eq!(r(b"ab\x08\x1b[K"), "a");
    assert_eq!(r(b"ab\x08\x08\x08\x08c"), "cb");
    assert_eq!(r(b"abcd\x1b[2D\x1b[0K"), "ab");
}

#[test]
fn erase_in_line_also_clears_to_the_start_or_the_whole_row() {
    assert_eq!(r(b"abcd\x1b[2D\x1b[1K"), "   d");
    assert_eq!(r(b"abcd\x1b[2D\x1b[2Kx"), "  x");
}

#[test]
fn the_cursor_moves_right_and_left_by_the_count_given() {
    assert_eq!(r(b"abc\x1b[2DX"), "aXc");
    assert_eq!(r(b"a\x1b[3Cb"), "a   b");
    assert_eq!(r(b"abc\x1b[DX"), "abX");
    assert_eq!(r(b"a\x1b[0Cb"), "a b");
}

#[test]
fn characters_are_deleted_and_blanks_inserted_at_the_cursor() {
    assert_eq!(r(b"abcd\x1b[3D\x1b[P"), "acd");
    assert_eq!(r(b"abcd\x1b[3D\x1b[2P"), "ad");
    assert_eq!(r(b"abcd\x1b[3D\x1b[2@"), "a  bcd");
    assert_eq!(r(b"abcd\x1b[3D\x1b[@X"), "aXbcd");
}

#[test]
fn a_tab_moves_to_the_next_column_that_is_a_multiple_of_eight() {
    assert_eq!(r(b"a\tb"), "a       b");
    assert_eq!(r(b"12345678\tb"), "12345678        b");
}

#[test]
fn colours_titles_modes_bells_and_other_controls_draw_nothing() {
    assert_eq!(r(b"\x1b]0;user@ubuntu: ~\x07ok\x07"), "ok");
    assert_eq!(r(b"\x1b]0;title\x1b\\ok"), "ok");
    assert_eq!(r(b"\x1b[?2004h\x1b[01;32mok\x1b[00m"), "ok");
    assert_eq!(r(b"\x1b(Bok\x1b=\x1b7"), "ok");
    assert_eq!(r(b"a\x00b\x7fc"), "abc");
    assert_eq!(r("a\u{85}b".as_bytes()), "ab");
    // Moves to another row cannot be drawn in one row, so they are dropped.
    assert_eq!(r(b"ab\x1b[Ac"), "abc");
}

#[test]
fn a_sequence_cut_off_at_the_end_draws_nothing() {
    assert_eq!(r(b"ok\x1b]0;tit"), "ok");
    assert_eq!(r(b"ok\x1b[01;3"), "ok");
    assert_eq!(r(b"ok\x1b"), "ok");
}

#[test]
fn bytes_that_are_not_utf8_are_written_as_the_record_writes_them() {
    // "中" in GBK is D6 D0.
    assert_eq!(r(&[0xD6, 0xD0, b'A']), "\\xD6\\xD0A");
    assert_eq!(r(&[b'a', 0xE4, 0xB8]), "a\\xE4\\xB8");
}

#[test]
fn a_wide_character_takes_two_columns() {
    assert_eq!(r("中文\x08\x08\x1b[K".as_bytes()), "中");
    assert_eq!(r("中\x1b[2Dx".as_bytes()), "x");
}

#[test]
fn writing_over_half_a_wide_character_blanks_the_other_half() {
    // The cursor lands on the left half of 中, then on its right half.
    assert_eq!(r("a中b\x1b[3DX".as_bytes()), "aX b");
    assert_eq!(r("a中b\x1b[2DX".as_bytes()), "a Xb");
}

#[test]
fn a_command_recalled_from_history_is_drawn_over_the_old_one() {
    // Up arrow: readline moves back over "ls -la", writes the older command and erases the rest.
    assert_eq!(
        r(b"$ ls -la\x08\x08\x08\x08\x08\x08ip -br a\x1b[K"),
        "$ ip -br a"
    );
    assert_eq!(
        r(b"$ ip -br address\x08\x08\x08\x08\x08\x08\x1b[K"),
        "$ ip -br a"
    );
}

#[test]
fn tab_completion_adds_the_rest_of_the_word() {
    assert_eq!(r(b"$ ip -br addr\x07ess "), "$ ip -br address");
}

#[test]
fn a_huge_move_or_insert_stays_within_the_column_limit() {
    let far = r(b"\x1b[999999999Cx");
    let inserted = r(b"ab\x08\x1b[999999999@c");

    assert_eq!(far, "");
    assert!(
        inserted.chars().count() <= MAX_COLUMNS,
        "{}",
        inserted.len()
    );
    assert!(inserted.starts_with("ac"));
}

#[test]
fn trailing_blanks_are_left_out() {
    assert_eq!(r(b"lo  UNKNOWN  \r"), "lo  UNKNOWN");
    assert_eq!(r(b"   "), "");
}
