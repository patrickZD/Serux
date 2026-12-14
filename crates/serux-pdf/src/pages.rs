//! The `pages` argument of `read_pdf` (DESIGN.md 4.17.6, ADR-0070 P5).
//!
//! `"5"` is one page, `"1-10"` a range, `"3-"` from page 3 to the end. Pages count
//! from 1. A call reads at most [`MAX_PAGES_PER_CALL`] pages; the rest is left for
//! the next call, and the caller says which page that is.

use std::fmt;

/// Most pages one call reads (ADR-0070 P5).
pub const MAX_PAGES_PER_CALL: u32 = 20;

/// A parsed `pages` value: the first page and, unless open-ended, the last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRange {
    first: u32,
    last: Option<u32>,
}

/// Why a `pages` value was refused. The words are fixed so the model gets the
/// same answer every time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRangeError {
    /// Empty, not a number, a sign, or more than one dash.
    Syntax,
    /// Page 0, which does not exist: pages count from 1.
    Zero,
    /// A range that runs backwards, such as `5-3`.
    Reversed,
    /// The first page is past the end of the document.
    PastEnd,
}

impl fmt::Display for PageRangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Syntax => "pages must look like 5, 1-10 or 3-",
            Self::Zero => "pages count from 1",
            Self::Reversed => "the first page must not come after the last",
            Self::PastEnd => "the first page is past the end of the document",
        };
        f.write_str(text)
    }
}

impl std::error::Error for PageRangeError {}

fn number(text: &str) -> Result<u32, PageRangeError> {
    // `parse` accepts a leading `+`, which is not part of the syntax.
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(PageRangeError::Syntax);
    }
    // A number too large for u32 is no page of any real document.
    text.parse::<u32>().map_err(|_| PageRangeError::Syntax)
}

impl PageRange {
    /// The default when `pages` is left out: the first [`MAX_PAGES_PER_CALL`] pages.
    pub fn first_pages() -> Self {
        Self {
            first: 1,
            last: Some(MAX_PAGES_PER_CALL),
        }
    }

    /// Parse `"5"`, `"1-10"` or `"3-"`. Surrounding spaces are ignored.
    pub fn parse(text: &str) -> Result<Self, PageRangeError> {
        let text = text.trim();
        let (first, last) = match text.split_once('-') {
            None => {
                let page = number(text)?;
                (page, Some(page))
            }
            Some((from, "")) => (number(from)?, None),
            Some((from, to)) => (number(from)?, Some(number(to)?)),
        };
        if first == 0 || last == Some(0) {
            return Err(PageRangeError::Zero);
        }
        if last.is_some_and(|last| last < first) {
            return Err(PageRangeError::Reversed);
        }
        Ok(Self { first, last })
    }

    /// The pages to read in a document of `total` pages, and the page the next
    /// call should start at when the limit cut the range short.
    pub fn resolve(&self, total: u32) -> Result<Resolved, PageRangeError> {
        if self.first > total {
            return Err(PageRangeError::PastEnd);
        }
        let wanted_last = self.last.map_or(total, |last| last.min(total));
        let limit_last = self.first.saturating_add(MAX_PAGES_PER_CALL - 1);
        let last = wanted_last.min(limit_last);
        let next = if last < wanted_last {
            last.checked_add(1)
        } else {
            None
        };
        Ok(Resolved {
            first: self.first,
            last,
            next,
        })
    }
}

/// A range fitted to one document and to the per-call limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolved {
    pub first: u32,
    pub last: u32,
    /// The page a following call should start at, when this one was cut short.
    pub next: Option<u32>,
}

impl Resolved {
    /// How many pages the call reads.
    pub fn count(&self) -> u32 {
        self.last - self.first + 1
    }

    /// The pages in order, as numbers from 1.
    pub fn iter(&self) -> impl Iterator<Item = u32> {
        self.first..=self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_page_a_range_and_an_open_range_are_valid() {
        // ADR-0070 P5, AC-228.
        assert_eq!(
            PageRange::parse("5")
                .unwrap()
                .resolve(100)
                .unwrap()
                .iter()
                .collect::<Vec<_>>(),
            [5]
        );
        let ten = PageRange::parse("1-10").unwrap().resolve(100).unwrap();
        assert_eq!((ten.first, ten.last, ten.next), (1, 10, None));
        let open = PageRange::parse("3-").unwrap().resolve(8).unwrap();
        assert_eq!((open.first, open.last, open.next), (3, 8, None));
    }

    #[test]
    fn spaces_around_the_value_are_ignored() {
        assert_eq!(
            PageRange::parse("  2-4 ").unwrap(),
            PageRange::parse("2-4").unwrap()
        );
    }

    #[test]
    fn page_zero_a_reversed_range_and_non_numbers_are_refused() {
        // Table-driven: each of these must be refused, with its own reason.
        let cases = [
            ("0", PageRangeError::Zero),
            ("0-3", PageRangeError::Zero),
            ("3-0", PageRangeError::Zero),
            ("5-3", PageRangeError::Reversed),
            ("a", PageRangeError::Syntax),
            ("", PageRangeError::Syntax),
            ("-", PageRangeError::Syntax),
            ("-5", PageRangeError::Syntax),
            ("1-2-3", PageRangeError::Syntax),
            ("+3", PageRangeError::Syntax),
            ("1,2", PageRangeError::Syntax),
            ("1.5", PageRangeError::Syntax),
            ("99999999999", PageRangeError::Syntax),
        ];
        for (text, want) in cases {
            assert_eq!(PageRange::parse(text), Err(want), "{text:?}");
        }
    }

    #[test]
    fn a_call_reads_at_most_twenty_pages_and_says_where_to_go_on() {
        let cut = PageRange::parse("1-50").unwrap().resolve(100).unwrap();
        assert_eq!((cut.first, cut.last, cut.count()), (1, 20, 20));
        assert_eq!(cut.next, Some(21));

        let open = PageRange::parse("5-").unwrap().resolve(100).unwrap();
        assert_eq!((open.first, open.last, open.next), (5, 24, Some(25)));

        // Exactly the limit is not cut short.
        let exact = PageRange::parse("1-20").unwrap().resolve(100).unwrap();
        assert_eq!((exact.last, exact.next), (20, None));
    }

    #[test]
    fn the_default_is_the_first_twenty_pages_or_the_whole_short_document() {
        let long = PageRange::first_pages().resolve(100).unwrap();
        assert_eq!((long.first, long.last, long.next), (1, 20, None));
        let short = PageRange::first_pages().resolve(3).unwrap();
        assert_eq!((short.first, short.last, short.next), (1, 3, None));
    }

    #[test]
    fn a_range_is_fitted_to_the_document_and_a_start_past_the_end_is_refused() {
        let fitted = PageRange::parse("2-50").unwrap().resolve(6).unwrap();
        assert_eq!((fitted.first, fitted.last, fitted.next), (2, 6, None));
        assert_eq!(
            PageRange::parse("7").unwrap().resolve(6),
            Err(PageRangeError::PastEnd)
        );
        assert_eq!(
            PageRange::parse("7-").unwrap().resolve(6),
            Err(PageRangeError::PastEnd)
        );
    }

    #[test]
    fn a_start_near_the_largest_page_number_does_not_overflow() {
        let range = PageRange::parse("4294967295-").unwrap();
        assert_eq!(range.resolve(10), Err(PageRangeError::PastEnd));
        assert_eq!(range.resolve(u32::MAX).unwrap().count(), 1);
    }
}
