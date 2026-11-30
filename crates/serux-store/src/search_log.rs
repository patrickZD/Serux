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
use crate::screen_log::read_screen_lines;
use crate::{PatternProblem, StoreError};
use regex::{Regex, RegexBuilder};

/// Most hits one search returns.
pub const MAX_HITS: usize = 200;
/// Longest query, in characters.
pub const MAX_QUERY_CHARS: usize = 200;
/// Longest pattern, in characters, when the query is read as a regular expression.
pub const MAX_PATTERN_CHARS: usize = 1000;
/// Most bytes the compiled pattern may take, and the same for the engine's cache.
const PATTERN_SIZE_LIMIT: usize = 256 * 1024;
/// A search asks its caller whether to stop after this many lines.
const STOP_CHECK_LINES: u64 = 1024;
/// Most lines one window returns.
pub const MAX_WINDOW: usize = 200;

/// One line that holds the query. `line` counts text lines from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub line: u64,
    /// Record lines the hit covers: 1, or a screen row's span (DESIGN.md 4.14.7).
    pub count: u64,
    pub text: TextLine,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// More lines matched than were returned.
    pub truncated: bool,
}

/// How the query is read (DESIGN.md 4.14.7). All off: literal text, ignoring case.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    /// Letters must match in case.
    pub case_sensitive: bool,
    /// A hit must not touch a letter, digit or underscore on either side.
    pub whole_word: bool,
    /// The query is a regular expression (Rust `regex` syntax) instead of text.
    pub regex: bool,
    /// Search the rows the terminal showed (`screen_log`) instead of record lines.
    pub screen: bool,
}

/// The query as it is compared: literal text lowercased unless the search is
/// case sensitive, or a compiled pattern.
enum Matcher {
    Literal {
        needle: String,
        case_sensitive: bool,
        whole_word: bool,
    },
    Pattern {
        re: Regex,
        whole_word: bool,
    },
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Whether `start..end` of `text` has no word character right before or after it.
fn bounded(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back().is_some_and(is_word);
    let after = text[end..].chars().next().is_some_and(is_word);
    !before && !after
}

/// The byte index of the character after the one at `at`, if there is one.
fn next_char(text: &str, at: usize) -> Option<usize> {
    text[at..].chars().next().map(|c| at + c.len_utf8())
}

/// Compiles a pattern with a size limit. The engine's own error text repeats the
/// pattern, so only the kind is kept.
fn compile(query: &str, case_sensitive: bool) -> Result<Regex, StoreError> {
    if query.chars().count() > MAX_PATTERN_CHARS {
        return Err(StoreError::InvalidPattern(PatternProblem::TooLong));
    }
    RegexBuilder::new(query)
        .case_insensitive(!case_sensitive)
        .size_limit(PATTERN_SIZE_LIMIT)
        .dfa_size_limit(PATTERN_SIZE_LIMIT)
        .build()
        .map_err(|e| match e {
            regex::Error::CompiledTooBig(_) => {
                StoreError::InvalidPattern(PatternProblem::TooComplex)
            }
            _ => StoreError::InvalidPattern(PatternProblem::Syntax),
        })
}

impl Matcher {
    fn new(query: &str, options: Options) -> Result<Self, StoreError> {
        if options.regex {
            return Ok(Self::Pattern {
                re: compile(query, options.case_sensitive)?,
                whole_word: options.whole_word,
            });
        }
        Ok(Self::Literal {
            needle: if options.case_sensitive {
                query.to_owned()
            } else {
                query.to_lowercase()
            },
            case_sensitive: options.case_sensitive,
            whole_word: options.whole_word,
        })
    }

    fn is_match(&self, text: &str) -> bool {
        match self {
            Self::Literal {
                needle,
                case_sensitive,
                whole_word,
            } if *case_sensitive => accepts_literal(text, needle, *whole_word),
            Self::Literal {
                needle, whole_word, ..
            } => accepts_literal(&text.to_lowercase(), needle, *whole_word),
            Self::Pattern { re, whole_word } => accepts_pattern(re, text, *whole_word),
        }
    }
}

/// Looks at every place the needle occurs, from the start. Without the whole
/// word option the first one is a hit. With it, an occurrence inside a longer
/// word is skipped and the search goes on from the next character.
fn accepts_literal(hay: &str, needle: &str, whole_word: bool) -> bool {
    let mut from = 0;
    while let Some(at) = hay[from..].find(needle) {
        let start = from + at;
        let end = start + needle.len();
        if !whole_word || bounded(hay, start, end) {
            return true;
        }
        match next_char(hay, start) {
            Some(next) => from = next,
            None => return false,
        }
    }
    false
}

/// Same rule as [`accepts_literal`] for a pattern: with whole word on, a match
/// touching a word character is skipped and the search resumes one character
/// after its start, with the text before it still visible to anchors.
fn accepts_pattern(re: &Regex, hay: &str, whole_word: bool) -> bool {
    if !whole_word {
        return re.is_match(hay);
    }
    let mut from = 0;
    while let Some(m) = re.find_at(hay, from) {
        if bounded(hay, m.start(), m.end()) {
            return true;
        }
        match next_char(hay, m.start()) {
            Some(next) => from = next,
            None => return false,
        }
    }
    false
}

/// The lines of the record that hold `query`, ignoring case, in order. An empty
/// query or one that is too long finds nothing and is an error, so the caller
/// does not scan a whole record for nothing.
pub fn search<R: BufRead>(source: R, query: &str, limit: usize) -> Result<Found, StoreError> {
    search_with(source, query, limit, Options::default())
}

/// [`search`] with the comparison chosen by `options`. The query is literal text
/// unless `options.regex` is on.
pub fn search_with<R: BufRead>(
    source: R,
    query: &str,
    limit: usize,
    options: Options,
) -> Result<Found, StoreError> {
    search_cancelable(source, query, limit, options, &mut || false)
}

/// [`search_with`] that asks `should_stop` after every 1024 lines read. When it
/// answers true the search ends with `StoreError::SearchCancelled`; nothing
/// partial is returned.
pub fn search_cancelable<R: BufRead>(
    source: R,
    query: &str,
    limit: usize,
    options: Options,
    should_stop: &mut dyn FnMut() -> bool,
) -> Result<Found, StoreError> {
    let query = query.trim();
    let too_long = !options.regex && query.chars().count() > MAX_QUERY_CHARS;
    if query.is_empty() || too_long {
        return Err(StoreError::InvalidInput("the search text".to_owned()));
    }
    let limit = limit.clamp(1, MAX_HITS);
    let matcher = Matcher::new(query, options)?;
    let mut found = Found {
        hits: Vec::new(),
        truncated: false,
    };
    let mut seen = 0u64;
    let mut cancelled = false;
    each_line(source, options.screen, |at, count, line| {
        seen += 1;
        if seen.is_multiple_of(STOP_CHECK_LINES) && should_stop() {
            cancelled = true;
            return Ok(false);
        }
        if !matcher.is_match(&line.text) {
            return Ok(true);
        }
        if found.hits.len() == limit {
            // One more than asked for was seen, so there is more to find.
            found.truncated = true;
            return Ok(false);
        }
        found.hits.push(Hit {
            line: at,
            count,
            text: line,
        });
        Ok(true)
    })?;
    if cancelled {
        return Err(StoreError::SearchCancelled);
    }
    Ok(found)
}

/// Each line a search looks at: the record lines, or the screen rows when
/// `screen` is on. `sink` gets the line's number, how many record lines it
/// covers, and the line, and returns `false` to stop.
fn each_line<R: BufRead>(
    source: R,
    screen: bool,
    mut sink: impl FnMut(u64, u64, TextLine) -> Result<bool, StoreError>,
) -> Result<(), StoreError> {
    if screen {
        return read_screen_lines(source, 0, u64::MAX, |row| {
            sink(row.first, row.count, row.line)
        });
    }
    let mut number = 0u64;
    read_lines(source, |line| {
        let at = number;
        number += 1;
        sink(at, 1, line)
    })?;
    Ok(())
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

/// A run of consecutive record lines: where it starts and how many there are.
/// Numbered the same way as `window` and `search`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub from: u64,
    pub count: u64,
}

/// The last `n` lines of the record (all of them when it is shorter). Reads the
/// whole record once, since a line number needs the line count.
pub fn tail_span<R: BufRead>(source: R, n: u64) -> Result<Span, StoreError> {
    let mut total = 0u64;
    read_lines(source, |_| {
        total += 1;
        Ok(true)
    })?;
    let count = n.min(total);
    Ok(Span {
        from: total - count,
        count,
    })
}

/// The lines received or sent between `from_ms` and `to_ms` (milliseconds since
/// the Unix epoch, both ends included): from the first such line to the last.
/// `count` is 0 when no line falls inside or the range is reversed.
pub fn time_span<R: BufRead>(source: R, from_ms: i64, to_ms: i64) -> Result<Span, StoreError> {
    let mut number = 0u64;
    let mut first: Option<u64> = None;
    let mut last = 0u64;
    read_lines(source, |line| {
        let at = number;
        number += 1;
        let ms = line.at.unix_timestamp_nanos().div_euclid(1_000_000);
        if ms >= i128::from(from_ms) && ms <= i128::from(to_ms) {
            first.get_or_insert(at);
            last = at;
        }
        Ok(true)
    })?;
    Ok(match first {
        Some(from) => Span {
            from,
            count: last - from + 1,
        },
        None => Span { from: 0, count: 0 },
    })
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

    /// One received line per entry, each at the given second of 2026-11-20 00:00:00 UTC.
    fn timed(seconds: &[i64]) -> Vec<u8> {
        let base = datetime!(2026-11-20 00:00:00 UTC);
        let mut out = Vec::new();
        for (i, s) in seconds.iter().enumerate() {
            let at = base + time::Duration::seconds(*s);
            let text = format!("l{i}\n");
            out.extend(
                serde_json::to_vec(&data_frame(Direction::Rx, at, text.as_bytes())).expect("json"),
            );
            out.push(b'\n');
        }
        out
    }

    fn ms_at(second: i64) -> i64 {
        datetime!(2026-11-20 00:00:00 UTC).unix_timestamp() * 1000 + second * 1000
    }

    #[test]
    fn the_last_n_lines_start_at_total_minus_n() {
        let bytes = rx(&["a\n", "b\n", "c\n", "d\n", "e\n"]);

        assert_eq!(
            tail_span(&bytes[..], 2).expect("span"),
            Span { from: 3, count: 2 }
        );
        assert_eq!(
            tail_span(&bytes[..], 5).expect("span"),
            Span { from: 0, count: 5 }
        );
    }

    #[test]
    fn asking_for_more_lines_than_there_are_gives_all_of_them() {
        let bytes = rx(&["a\n", "b\n"]);

        assert_eq!(
            tail_span(&bytes[..], 50).expect("span"),
            Span { from: 0, count: 2 }
        );
        assert_eq!(
            tail_span(&rx(&[])[..], 5).expect("span"),
            Span { from: 0, count: 0 }
        );
        assert_eq!(
            tail_span(&bytes[..], 0).expect("span"),
            Span { from: 2, count: 0 }
        );
    }

    #[test]
    fn a_time_span_is_the_first_to_the_last_line_inside_it_both_ends_included() {
        let bytes = timed(&[0, 10, 20, 30, 40]);

        let span = time_span(&bytes[..], ms_at(10), ms_at(30)).expect("span");

        assert_eq!(span, Span { from: 1, count: 3 });
    }

    #[test]
    fn a_time_span_with_no_line_inside_is_empty() {
        let bytes = timed(&[0, 10, 20]);

        assert_eq!(
            time_span(&bytes[..], ms_at(11), ms_at(19))
                .expect("span")
                .count,
            0
        );
        assert_eq!(
            time_span(&bytes[..], ms_at(50), ms_at(60))
                .expect("span")
                .count,
            0
        );
        assert_eq!(
            time_span(&bytes[..], ms_at(30), ms_at(10))
                .expect("span")
                .count,
            0
        );
    }

    #[test]
    fn a_time_span_and_a_window_number_lines_the_same_way() {
        let bytes = timed(&[0, 10, 20, 30]);

        let span = time_span(&bytes[..], ms_at(20), ms_at(30)).expect("span");
        let w = window(&bytes[..], span.from, span.count as usize).expect("w");

        let texts: Vec<&str> = w.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(texts, ["l2", "l3"]);
    }

    fn lines_found(bytes: &[u8], query: &str, options: Options) -> Vec<String> {
        search_with(bytes, query, 50, options)
            .expect("search")
            .hits
            .into_iter()
            .map(|h| h.text.text)
            .collect()
    }

    #[test]
    fn match_case_keeps_only_the_exact_case() {
        let bytes = rx(&["Error one\n", "error two\n", "ERROR three\n"]);
        let exact = Options {
            case_sensitive: true,
            ..Options::default()
        };

        assert_eq!(lines_found(&bytes, "error", exact), ["error two"]);
        assert_eq!(lines_found(&bytes, "error", Options::default()).len(), 3);
    }

    #[test]
    fn whole_word_skips_a_hit_inside_a_longer_word() {
        let bytes = rx(&["foo bar\n", "foobar\n", "bar_x\n", "(bar)\n", "bar\n"]);
        let word = Options {
            whole_word: true,
            ..Options::default()
        };

        assert_eq!(
            lines_found(&bytes, "bar", word),
            ["foo bar", "(bar)", "bar"]
        );
    }

    #[test]
    fn whole_word_looks_past_a_first_hit_that_is_inside_a_word() {
        // "foobar" holds "bar" first, then the word "bar" follows.
        let bytes = rx(&["foobar bar\n"]);
        let word = Options {
            whole_word: true,
            ..Options::default()
        };

        assert_eq!(lines_found(&bytes, "bar", word), ["foobar bar"]);
    }

    #[test]
    fn whole_word_and_match_case_work_together() {
        let bytes = rx(&["Bar bar\n", "Bar\n"]);
        let both = Options {
            whole_word: true,
            case_sensitive: true,
            regex: false,
            screen: false,
        };

        assert_eq!(lines_found(&bytes, "bar", both), ["Bar bar"]);
    }

    #[test]
    fn the_text_stays_literal_with_whole_word_on() {
        let bytes = rx(&["a.c\n", "abc\n"]);
        let word = Options {
            whole_word: true,
            ..Options::default()
        };

        assert_eq!(lines_found(&bytes, "a.c", word), ["a.c"]);
    }

    fn pattern() -> Options {
        Options {
            regex: true,
            ..Options::default()
        }
    }

    #[test]
    fn a_pattern_matches_lines_and_ignores_case_by_default() {
        let bytes = rx(&["Link 12 up\n", "link down\n", "boot\n"]);

        assert_eq!(lines_found(&bytes, r"link \d+", pattern()), ["Link 12 up"]);
    }

    #[test]
    fn a_pattern_keeps_case_when_match_case_is_on() {
        let bytes = rx(&["Err 1\n", "err 2\n"]);
        let exact = Options {
            case_sensitive: true,
            ..pattern()
        };

        assert_eq!(lines_found(&bytes, r"err \d", exact), ["err 2"]);
        assert_eq!(lines_found(&bytes, r"err \d", pattern()).len(), 2);
    }

    #[test]
    fn a_pattern_reads_alternation_and_anchors_on_the_escaped_line() {
        let bytes = rx(&["panic: x\n", "ok\n", "warn: y\n"]);

        assert_eq!(
            lines_found(&bytes, "^(panic|warn):", pattern()),
            ["panic: x", "warn: y"]
        );
    }

    #[test]
    fn a_pattern_with_whole_word_skips_a_match_inside_a_longer_word() {
        let bytes = rx(&[
            "foo bar\n",
            "foobar\n",
            "bar_x\n",
            "(bar)\n",
            "foobar bar\n",
        ]);
        let word = Options {
            whole_word: true,
            ..pattern()
        };

        assert_eq!(
            lines_found(&bytes, "ba.", word),
            ["foo bar", "(bar)", "foobar bar"]
        );
    }

    #[test]
    fn a_pattern_with_whole_word_looks_past_a_first_match_that_is_cut_short() {
        // The leftmost match of `a+` in "aab a" is "aa" followed by b; the word "a" comes later.
        let bytes = rx(&["aab a\n", "aab\n"]);
        let word = Options {
            whole_word: true,
            ..pattern()
        };

        assert_eq!(lines_found(&bytes, "a+", word), ["aab a"]);
    }

    #[test]
    fn an_invalid_pattern_is_refused_with_a_code_and_no_engine_text() {
        let err = search_with(&rx(&["a\n"])[..], "(unclosed", 10, pattern()).expect_err("refused");

        assert!(matches!(
            err,
            StoreError::InvalidPattern(PatternProblem::Syntax)
        ));
        assert!(!err.to_string().contains("unclosed"));
        assert_eq!(PatternProblem::Syntax.code(), "pattern_invalid");
    }

    #[test]
    fn a_pattern_over_the_length_limit_is_refused_but_one_at_it_is_not() {
        let at_limit = "a".repeat(MAX_PATTERN_CHARS);
        let over = "a".repeat(MAX_PATTERN_CHARS + 1);

        assert!(search_with(&rx(&["a\n"])[..], &at_limit, 10, pattern()).is_ok());
        // The literal query limit does not apply to a pattern, the pattern one does.
        assert!(matches!(
            search_with(&rx(&["a\n"])[..], &over, 10, pattern()),
            Err(StoreError::InvalidPattern(PatternProblem::TooLong))
        ));
    }

    #[test]
    fn a_pattern_that_compiles_too_large_is_refused() {
        let err = search_with(&rx(&["a\n"])[..], r"(\w{50}){50}", 10, pattern()).expect_err("big");

        assert!(matches!(
            err,
            StoreError::InvalidPattern(PatternProblem::TooComplex)
        ));
    }

    #[test]
    fn a_pattern_search_stops_at_the_hit_cap_and_says_there_is_more() {
        let many: Vec<&str> = (0..300).map(|_| "hit\n").collect();

        let found = search_with(&rx(&many)[..], "h.t", 100_000, pattern()).expect("s");

        assert_eq!(found.hits.len(), MAX_HITS);
        assert!(found.truncated);
    }

    #[test]
    fn a_pattern_finds_chinese_text_and_whole_word_ignores_it_as_a_neighbour() {
        let bytes = rx(&["链路 已连接\n", "链路断开\n"]);
        let word = Options {
            whole_word: true,
            ..pattern()
        };

        assert_eq!(
            lines_found(&bytes, "链路.*连接", pattern()),
            ["链路 已连接"]
        );
        // The word rule is the same as for literal text: ASCII letters, digits, underscore.
        assert_eq!(lines_found(&bytes, "链路", word).len(), 2);
    }

    #[test]
    fn a_pattern_leaves_the_literal_search_alone() {
        let bytes = rx(&["a.c\n", "abc\n"]);

        assert_eq!(lines_found(&bytes, "a.c", Options::default()), ["a.c"]);
        assert_eq!(lines_found(&bytes, "a.c", pattern()).len(), 2);
    }

    fn many_lines(n: usize) -> Vec<u8> {
        let lines: Vec<String> = (0..n).map(|i| format!("row {i}\n")).collect();
        rx(&lines.iter().map(String::as_str).collect::<Vec<_>>())
    }

    #[test]
    fn a_search_asks_to_stop_every_1024_lines_and_stops_when_told() {
        for options in [Options::default(), pattern()] {
            let bytes = many_lines(3000);
            let mut asked = 0;

            let result = search_cancelable(&bytes[..], "nomatch", 10, options, &mut || {
                asked += 1;
                asked == 2
            });

            assert!(matches!(result, Err(StoreError::SearchCancelled)));
            // Asked after lines 1024 and 2048, not before and not between.
            assert_eq!(asked, 2);
        }
    }

    #[test]
    fn a_search_that_is_never_told_to_stop_finishes() {
        let bytes = many_lines(2500);

        let found = search_cancelable(&bytes[..], "row 2499", 10, pattern(), &mut || false)
            .expect("search");

        assert_eq!(found.hits.len(), 1);
    }
}
