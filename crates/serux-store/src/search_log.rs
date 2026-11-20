//! Search in a connection's session record (DESIGN.md 4.14.7, T41d).
//!
//! The terminal's own search only reaches the scrollback. This reads the byte log
//! from disk, cuts it into the same lines the text log export writes, and looks
//! for the query in them. It only reads, one frame at a time, and stops as soon as
//! it has what it was asked for.
//!
//! The text searched is the escaped text of the line, as the export writes it, so
//! what is found is what the person would see in the exported file.

use std::io::BufRead;

use crate::export_log::{read_lines, TextLine};
use crate::StoreError;

/// Most hits one search returns.
pub const MAX_HITS: usize = 200;
/// Longest query, in characters.
pub const MAX_QUERY_CHARS: usize = 200;
/// Most lines one window returns.
pub const MAX_WINDOW: usize = 200;

/// One line that holds the query. `line` counts text lines from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub line: u64,
    pub text: TextLine,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// More lines matched than were returned.
    pub truncated: bool,
}

/// The lines of the record that hold `query`, ignoring case, in order. An empty
/// query or one that is too long finds nothing and is an error, so the caller
/// does not scan a whole record for nothing.
pub fn search<R: BufRead>(source: R, query: &str, limit: usize) -> Result<Found, StoreError> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > MAX_QUERY_CHARS {
        return Err(StoreError::InvalidInput("the search text".to_owned()));
    }
    let limit = limit.clamp(1, MAX_HITS);
    let needle = query.to_lowercase();
    let mut found = Found {
        hits: Vec::new(),
        truncated: false,
    };
    let mut number = 0u64;
    read_lines(source, |line| {
        let at = number;
        number += 1;
        if !line.text.to_lowercase().contains(&needle) {
            return Ok(true);
        }
        if found.hits.len() == limit {
            // One more than asked for was seen, so there is more to find.
            found.truncated = true;
            return Ok(false);
        }
        found.hits.push(Hit {
            line: at,
            text: line,
        });
        Ok(true)
    })?;
    Ok(found)
}

/// `count` lines starting at line `from`, for showing a hit with what is around it.
pub fn window<R: BufRead>(source: R, from: u64, count: usize) -> Result<Vec<TextLine>, StoreError> {
    let count = count.min(MAX_WINDOW);
    let mut out = Vec::new();
    if count == 0 {
        return Ok(out);
    }
    let mut number = 0u64;
    read_lines(source, |line| {
        let at = number;
        number += 1;
        if at >= from {
            out.push(line);
        }
        Ok(out.len() < count)
    })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_codec::{data_frame, secret_frame};
    use serux_types::frame::Direction;
    use time::macros::datetime;

    fn log(lines: &[(&str, Direction)]) -> Vec<u8> {
        let at = datetime!(2026-11-20 00:00:00 UTC);
        let mut out = Vec::new();
        for (text, dir) in lines {
            out.extend(serde_json::to_vec(&data_frame(*dir, at, text.as_bytes())).expect("json"));
            out.push(b'\n');
        }
        out
    }

    fn rx(lines: &[&str]) -> Vec<u8> {
        log(&lines
            .iter()
            .map(|l| (*l, Direction::Rx))
            .collect::<Vec<_>>())
    }

    #[test]
    fn it_finds_the_lines_that_hold_the_text_with_their_numbers() {
        let found = search(
            &rx(&["boot\n", "link up\n", "idle\n", "link down\n"])[..],
            "link",
            10,
        )
        .expect("search");

        let numbers: Vec<u64> = found.hits.iter().map(|h| h.line).collect();
        assert_eq!(numbers, [1, 3]);
        assert_eq!(found.hits[0].text.text, "link up");
        assert!(!found.truncated);
    }

    #[test]
    fn case_does_not_matter() {
        let found = search(&rx(&["ERROR: bad\n"])[..], "error", 10).expect("search");

        assert_eq!(found.hits.len(), 1);
    }

    #[test]
    fn the_query_is_text_and_not_a_pattern() {
        let found = search(&rx(&["a.c\n", "abc\n", "a*c\n"])[..], "a.c", 10).expect("search");

        assert_eq!(found.hits.len(), 1);
        assert_eq!(found.hits[0].text.text, "a.c");
    }

    #[test]
    fn spaces_around_the_query_are_not_part_of_it() {
        let found = search(&rx(&["link up\n"])[..], "  link  ", 10).expect("search");

        assert_eq!(found.hits.len(), 1);
    }

    #[test]
    fn a_line_in_two_frames_is_found_as_one_line() {
        let found = search(&rx(&["Pass", "word: \n"])[..], "password", 10).expect("search");

        assert_eq!(found.hits.len(), 1);
    }

    #[test]
    fn a_hit_says_which_way_the_line_went() {
        let bytes = log(&[("ls\n", Direction::Tx), ("file\n", Direction::Rx)]);

        let found = search(&bytes[..], "ls", 10).expect("search");

        assert_eq!(found.hits[0].text.dir, Direction::Tx);
    }

    #[test]
    fn what_is_searched_is_the_escaped_text_the_export_writes() {
        let found = search(&rx(&["a\x1b[0mb\n"])[..], "\\x1b", 10).expect("search");

        assert_eq!(found.hits.len(), 1);
        assert!(search(&rx(&["a\x1b[0mb\n"])[..], "\u{1b}", 10)
            .expect("search")
            .hits
            .is_empty());
    }

    #[test]
    fn a_credential_line_is_found_only_by_its_fixed_text() {
        let at = datetime!(2026-11-20 00:00:00 UTC);
        let mut bytes = serde_json::to_vec(&secret_frame(Direction::Tx, at)).expect("json");
        bytes.push(b'\n');

        assert_eq!(
            search(&bytes[..], "secret redacted", 10)
                .expect("search")
                .hits
                .len(),
            1
        );
        assert!(search(&bytes[..], "hunter2", 10)
            .expect("search")
            .hits
            .is_empty());
    }

    #[test]
    fn it_stops_at_the_limit_and_says_there_is_more() {
        let lines: Vec<String> = (0..10).map(|i| format!("hit {i}\n")).collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();

        let found = search(&rx(&refs)[..], "hit", 3).expect("search");

        assert_eq!(found.hits.len(), 3);
        assert!(found.truncated);
        assert_eq!(found.hits[2].line, 2);
    }

    #[test]
    fn exactly_the_limit_is_not_truncated() {
        let found = search(&rx(&["hit\n", "hit\n", "hit\n"])[..], "hit", 3).expect("search");

        assert_eq!(found.hits.len(), 3);
        assert!(!found.truncated);
    }

    #[test]
    fn the_limit_is_held_to_the_most_there_is_and_at_least_one() {
        let many: Vec<&str> = (0..300).map(|_| "hit\n").collect();

        assert_eq!(
            search(&rx(&many)[..], "hit", 100_000)
                .expect("s")
                .hits
                .len(),
            MAX_HITS
        );
        assert_eq!(search(&rx(&many)[..], "hit", 0).expect("s").hits.len(), 1);
    }

    #[test]
    fn an_empty_or_blank_or_too_long_query_is_refused() {
        for q in ["", "   ", &"x".repeat(MAX_QUERY_CHARS + 1)] {
            assert!(matches!(
                search(&rx(&["a\n"])[..], q, 10),
                Err(StoreError::InvalidInput(_))
            ));
        }
        assert!(search(&rx(&["a\n"])[..], &"x".repeat(MAX_QUERY_CHARS), 10).is_ok());
    }

    #[test]
    fn nothing_found_is_an_empty_list() {
        let found = search(&rx(&["a\n"])[..], "zzz", 10).expect("search");

        assert!(found.hits.is_empty());
        assert!(!found.truncated);
    }

    #[test]
    fn an_empty_record_finds_nothing() {
        assert!(search(&b""[..], "a", 10).expect("search").hits.is_empty());
    }

    #[test]
    fn a_damaged_record_is_an_error() {
        assert!(search(&b"not json\nnot json\n"[..], "a", 10).is_err());
    }

    #[test]
    fn it_stops_reading_once_it_has_enough() {
        // A damaged line after the hits is never reached, so the search succeeds.
        let mut bytes = rx(&["hit\n", "hit\n", "hit\n"]);
        bytes.extend(b"not json\nnot json\n");

        let found = search(&bytes[..], "hit", 1).expect("search");

        assert!(found.truncated);
    }

    #[test]
    fn a_window_is_the_lines_from_a_number() {
        let w = window(&rx(&["a\n", "b\n", "c\n", "d\n", "e\n"])[..], 1, 3).expect("window");

        let texts: Vec<&str> = w.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["b", "c", "d"]);
    }

    #[test]
    fn a_window_past_the_end_is_what_is_left_or_nothing() {
        let bytes = rx(&["a\n", "b\n"]);

        assert_eq!(window(&bytes[..], 1, 10).expect("w").len(), 1);
        assert!(window(&bytes[..], 5, 10).expect("w").is_empty());
        assert!(window(&bytes[..], 0, 0).expect("w").is_empty());
    }

    #[test]
    fn a_window_is_held_to_the_most_there_is() {
        let many: Vec<&str> = (0..300).map(|_| "x\n").collect();

        assert_eq!(
            window(&rx(&many)[..], 0, 100_000).expect("w").len(),
            MAX_WINDOW
        );
    }

    #[test]
    fn a_window_and_a_search_number_lines_the_same_way() {
        let bytes = rx(&["a\n", "b\n", "needle\n", "c\n"]);
        let hit = search(&bytes[..], "needle", 5).expect("s").hits[0].clone();

        let w = window(&bytes[..], hit.line, 1).expect("w");

        assert_eq!(w[0].text, "needle");
    }
}
