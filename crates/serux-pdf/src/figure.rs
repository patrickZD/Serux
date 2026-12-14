//! Figure and scan-page detection (DESIGN.md 4.17.6, ADR-0070 G1, S1).
//!
//! The detector works on page-level facts, not on pdfium objects directly, so
//! the caller collects the facts and this module decides.

/// Facts about one page that the caller collects from pdfium.
#[derive(Debug, Clone, Default)]
pub struct PageFacts {
    /// Number of text characters on the page (`page.text().chars().len()`).
    pub char_count: usize,
    /// Whether the page contains at least one raster image object.
    pub has_image_object: bool,
    /// Total area of raster image objects on this page (in square points).
    pub image_area: f64,
    /// Area of the page itself (width * height in points).
    pub page_area: f64,
    /// Number of path segments that are neither horizontal nor vertical.
    pub diagonal_segments: usize,
    /// Whether the page text matches a figure caption pattern.
    pub caption_match: bool,
}

/// Per-page result reported to the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageStatus {
    /// The page has content that the model might want to see as an image.
    pub has_figure: bool,
    /// The page has no text layer (a scanned page).
    pub no_text_layer: bool,
}

/// Minimum fraction of the page covered by raster images to count as a figure
/// (ADR-0070 G1 condition c).
const IMAGE_AREA_RATIO: f64 = 0.10;

/// Minimum number of diagonal path segments alongside a large image
/// (ADR-0070 G1 condition c).
const MIN_DIAGONAL_SEGMENTS: usize = 12;

impl PageFacts {
    /// Decide the page status from the collected facts.
    pub fn status(&self) -> PageStatus {
        let no_text = self.char_count == 0;
        let scan_page = no_text && self.has_image_object;
        let caption = self.caption_match;
        let large_image_with_curves = self.page_area > 0.0
            && self.image_area / self.page_area > IMAGE_AREA_RATIO
            && self.diagonal_segments >= MIN_DIAGONAL_SEGMENTS;

        PageStatus {
            has_figure: scan_page || caption || large_image_with_curves,
            no_text_layer: no_text,
        }
    }
}

/// Check whether `text` contains a figure caption pattern: "Figure N", "Fig. N",
/// or the Chinese "图 N" (with or without a space before the digit).
pub fn has_caption(text: &str) -> bool {
    let lower = text.to_lowercase();
    caption_at(&lower, "figure ")
        || caption_at(&lower, "figure\u{a0}")
        || caption_at(&lower, "fig. ")
        || caption_at(&lower, "fig.\u{a0}")
        || cn_caption(text)
}

/// Look for `prefix` followed by an ASCII digit, with the prefix at a word
/// boundary (start of string or preceded by whitespace or punctuation).
fn caption_at(haystack: &str, prefix: &str) -> bool {
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(prefix) {
        let abs = start + pos;
        // Check word boundary before the match.
        let boundary = abs == 0
            || haystack.as_bytes()[abs - 1].is_ascii_whitespace()
            || haystack.as_bytes()[abs - 1].is_ascii_punctuation();
        if boundary {
            let after = abs + prefix.len();
            if haystack
                .as_bytes()
                .get(after)
                .is_some_and(|b| b.is_ascii_digit())
            {
                return true;
            }
        }
        start = abs + 1;
    }
    false
}

/// Chinese caption: "图" followed by an optional space then an ASCII digit.
fn cn_caption(text: &str) -> bool {
    let mut chars = text.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        if ch == '图' {
            match chars.peek() {
                Some((_, ' ' | '\u{a0}')) => {
                    chars.next();
                    if chars.peek().is_some_and(|(_, c)| c.is_ascii_digit()) {
                        return true;
                    }
                }
                Some((_, c)) if c.is_ascii_digit() => return true,
                _ => {}
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- caption matching ---

    #[test]
    fn figure_and_fig_with_a_number_match() {
        assert!(has_caption("Figure 1: Overview"));
        assert!(has_caption("See fig. 3 for details"));
        assert!(has_caption("(Figure 12)"));
        assert!(has_caption("Fig. 7a"));
    }

    #[test]
    fn chinese_caption_matches_with_or_without_a_space() {
        assert!(has_caption("图 3 系统架构"));
        assert!(has_caption("参见图5"));
        assert!(has_caption("图\u{a0}12"));
    }

    #[test]
    fn figure_inside_a_word_does_not_match() {
        assert!(!has_caption("Configure 5 nodes"));
        assert!(!has_caption("disfigure 2"));
    }

    #[test]
    fn figure_without_a_number_does_not_match() {
        assert!(!has_caption("Figure overview"));
        assert!(!has_caption("Fig. "));
        assert!(!has_caption("图 abc"));
        assert!(!has_caption(""));
    }

    // --- page status ---

    #[test]
    fn a_scan_page_has_no_text_and_an_image_object() {
        let facts = PageFacts {
            char_count: 0,
            has_image_object: true,
            image_area: 100.0,
            page_area: 1000.0,
            ..Default::default()
        };
        let s = facts.status();
        assert!(s.no_text_layer);
        assert!(s.has_figure);
    }

    #[test]
    fn a_blank_page_without_an_image_is_not_a_figure() {
        let facts = PageFacts {
            char_count: 0,
            has_image_object: false,
            ..Default::default()
        };
        let s = facts.status();
        assert!(s.no_text_layer);
        assert!(!s.has_figure);
    }

    #[test]
    fn a_page_with_a_large_image_and_enough_curves_is_a_figure() {
        let facts = PageFacts {
            char_count: 200,
            has_image_object: true,
            image_area: 50_000.0,
            page_area: 400_000.0,
            diagonal_segments: 15,
            caption_match: false,
        };
        let s = facts.status();
        assert!(s.has_figure);
        assert!(!s.no_text_layer);
    }

    #[test]
    fn a_large_image_without_enough_curves_is_not_a_figure() {
        // A photo with no vector content around it.
        let facts = PageFacts {
            char_count: 200,
            has_image_object: true,
            image_area: 50_000.0,
            page_area: 400_000.0,
            diagonal_segments: 5,
            caption_match: false,
        };
        assert!(!facts.status().has_figure);
    }

    #[test]
    fn a_caption_match_alone_is_enough() {
        let facts = PageFacts {
            char_count: 300,
            caption_match: true,
            ..Default::default()
        };
        assert!(facts.status().has_figure);
    }

    #[test]
    fn a_normal_text_page_is_not_a_figure() {
        let facts = PageFacts {
            char_count: 500,
            ..Default::default()
        };
        let s = facts.status();
        assert!(!s.has_figure);
        assert!(!s.no_text_layer);
    }
}
