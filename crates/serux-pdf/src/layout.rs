//! Layout rebuild from positioned glyphs (DESIGN.md 4.17.6, ADR-0070 L1-L6).
//!
//! Input: a list of [`Glyph`] structs extracted by pdfium. Output: text in
//! reading order with words, lines, and optionally column breaks.

/// One character with its position on the page (origin in PDF points).
#[derive(Debug, Clone)]
pub struct Glyph {
    /// The character.
    pub ch: char,
    /// Left edge of the bounding box.
    pub left: f32,
    /// Right edge of the bounding box.
    pub right: f32,
    /// Baseline y (PDF coordinates: larger y is higher on the page).
    pub y: f32,
    /// Unscaled font size in points.
    pub font_size: f32,
}

/// Word-gap threshold as a fraction of font size (ADR-0070 L2).
const GAP_RATIO: f32 = 0.3;

/// Rebuild text from glyphs in reading order.
///
/// Returns one string with newlines between lines and an optional column-break
/// marker between left and right columns.
pub fn rebuild(glyphs: &[Glyph]) -> String {
    // Filter out control characters (ADR-0070 L1).
    let mut gs: Vec<&Glyph> = glyphs
        .iter()
        .filter(|g| !g.ch.is_control() && g.font_size > 0.0)
        .collect();
    if gs.is_empty() {
        return String::new();
    }
    // Try to split into two columns first.
    if let Some((mut left, mut right)) = split_columns(&gs) {
        left.sort_by(|a, b| {
            b.y.partial_cmp(&a.y)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(
                    a.left
                        .partial_cmp(&b.left)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });
        right.sort_by(|a, b| {
            b.y.partial_cmp(&a.y)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(
                    a.left
                        .partial_cmp(&b.left)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });
        let lt = lines_to_text(&cluster_lines(&left));
        let rt = lines_to_text(&cluster_lines(&right));
        if !lt.is_empty() && !rt.is_empty() {
            return format!("{lt}\n--- column break ---\n{rt}");
        }
    }
    // Single column: sort top to bottom, left to right.
    gs.sort_by(|a, b| {
        b.y.partial_cmp(&a.y)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                a.left
                    .partial_cmp(&b.left)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    lines_to_text(&cluster_lines(&gs))
}

// PLACEHOLDER_CONTINUE

/// The median of the glyph font sizes; 0 for an empty list.
fn median_font_size(gs: &[&Glyph]) -> f32 {
    let mut sizes: Vec<f32> = gs.iter().map(|g| g.font_size).collect();
    sizes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    sizes.get(sizes.len() / 2).copied().unwrap_or(0.0)
}

/// Group glyphs into lines by baseline (ADR-0070 L3). A line holds every glyph
/// whose baseline is within half a character of the line's first glyph.
fn cluster_lines<'a>(gs: &[&'a Glyph]) -> Vec<Vec<&'a Glyph>> {
    let mut lines: Vec<Vec<&Glyph>> = Vec::new();
    for g in gs {
        let fits = lines
            .last()
            .is_some_and(|line| (line[0].y - g.y).abs() <= g.font_size * 0.5);
        if fits {
            if let Some(line) = lines.last_mut() {
                line.push(g);
            }
        } else {
            lines.push(vec![g]);
        }
    }
    for line in &mut lines {
        line.sort_by(|a, b| {
            a.left
                .partial_cmp(&b.left)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
    }
    lines
}

/// Join each line into words: a gap wider than [`GAP_RATIO`] of the font size
/// becomes a space (ADR-0070 L2).
fn lines_to_text(lines: &[Vec<&Glyph>]) -> String {
    let mut out = String::new();
    for line in lines {
        let mut prev_right: Option<f32> = None;
        for g in line {
            if let Some(right) = prev_right {
                let wide = g.left - right > g.font_size * GAP_RATIO;
                let spaced = !out.ends_with(' ') && !g.ch.is_whitespace();
                if wide && spaced {
                    out.push(' ');
                }
            }
            out.push(g.ch);
            prev_right = Some(g.right);
        }
        out.push('\n');
    }
    if out.ends_with('\n') {
        out.pop();
    }
    out
}

/// Split a page into two columns at the widest empty vertical band in the middle
/// (ADR-0070 L4). Returns `None` for a single-column page or a table.
fn split_columns<'a>(gs: &[&'a Glyph]) -> Option<(Vec<&'a Glyph>, Vec<&'a Glyph>)> {
    if gs.len() < 20 {
        return None;
    }
    let min_x = gs.iter().map(|g| g.left).fold(f32::INFINITY, f32::min);
    let max_x = gs.iter().map(|g| g.right).fold(f32::NEG_INFINITY, f32::max);
    let width = max_x - min_x;
    if width < 120.0 {
        return None;
    }
    let median = median_font_size(gs);
    let band_lo = min_x + width * 0.3;
    let band_hi = max_x - width * 0.3;
    let best = widest_empty_band(gs, band_lo, band_hi)?;
    let (g0, g1) = best;
    if g1 - g0 < median {
        return None;
    }
    let mid = (g0 + g1) / 2.0;
    let center = |g: &&Glyph| (g.left + g.right) / 2.0;
    let left: Vec<&Glyph> = gs.iter().copied().filter(|g| center(g) < mid).collect();
    let right: Vec<&Glyph> = gs.iter().copied().filter(|g| center(g) >= mid).collect();
    if left.len() < 5 || right.len() < 5 {
        return None;
    }
    // Aligned baselines on both sides mean a table, not two columns: the rows
    // must stay together, so the page is read line by line.
    let lb = baselines(&left);
    let rb = baselines(&right);
    let shared = lb.iter().filter(|y| rb.contains(y)).count() as f32;
    let aligned = shared / (lb.len().min(rb.len()).max(1) as f32);
    if aligned > 0.6 {
        return None;
    }
    Some((left, right))
}

/// The widest run of x where at most two glyphs overlap, searched in
/// `[lo, hi]`. `None` when every point there is covered.
fn widest_empty_band(gs: &[&Glyph], lo: f32, hi: f32) -> Option<(f32, f32)> {
    let step = 1.0;
    let mut best: Option<(f32, f32)> = None;
    let mut run_start: Option<f32> = None;
    let mut x = lo;
    while x <= hi {
        let covered = gs
            .iter()
            .filter(|g| g.left < x + step && g.right > x)
            .count()
            > 2;
        if covered {
            if let Some(start) = run_start.take() {
                best = Some(longer(best, (start, x)));
            }
        } else if run_start.is_none() {
            run_start = Some(x);
        }
        x += step;
    }
    if let Some(start) = run_start {
        best = Some(longer(best, (start, hi + step)));
    }
    best
}

fn longer(best: Option<(f32, f32)>, run: (f32, f32)) -> (f32, f32) {
    match best {
        Some(prev) if prev.1 - prev.0 >= run.1 - run.0 => prev,
        _ => run,
    }
}

/// Distinct baselines rounded to whole points, so two rows at the same height
/// count once.
fn baselines(gs: &[&Glyph]) -> std::collections::BTreeSet<i32> {
    gs.iter().map(|g| g.y.round() as i32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a line of glyphs at `y`, starting at `x`, each `size` wide.
    fn line(text: &str, x: f32, y: f32, size: f32) -> Vec<Glyph> {
        let mut out = Vec::new();
        let mut at = x;
        for ch in text.chars() {
            out.push(Glyph {
                ch,
                left: at,
                right: at + size,
                y,
                font_size: size,
            });
            at += size;
        }
        out
    }

    #[test]
    fn a_small_gap_keeps_one_word_and_a_wide_gap_makes_two() {
        // ADR-0070 L2: a gap under 0.3 of the font size stays inside a word.
        let mut gs = line("ab", 10.0, 700.0, 10.0);
        // "b" right edge is 30; put "c" 2 points later (gap 2 < 0.3 * 10 = 3).
        gs.extend(line("c", 32.0, 700.0, 10.0));
        // Then "d" 10 points later (gap 10 > 3).
        gs.extend(line("d", 52.0, 700.0, 10.0));

        assert_eq!(rebuild(&gs), "abc d");
    }

    #[test]
    fn lines_come_out_top_to_bottom() {
        let mut gs = line("second", 10.0, 680.0, 10.0);
        gs.extend(line("first", 10.0, 700.0, 10.0));
        gs.extend(line("third", 10.0, 660.0, 10.0));

        assert_eq!(rebuild(&gs), "first\nsecond\nthird");
    }

    #[test]
    fn a_two_column_page_is_read_left_column_first() {
        // Two columns with no shared baselines: the left one is read through
        // before the right one starts (ADR-0070 L4, L6).
        let mut gs = Vec::new();
        for i in 0..6 {
            gs.extend(line("left words here", 40.0, 700.0 - i as f32 * 12.0, 10.0));
            gs.extend(line(
                "right words here",
                340.0,
                694.0 - i as f32 * 12.0,
                10.0,
            ));
        }

        let text = rebuild(&gs);

        assert!(text.contains("--- column break ---"), "{text}");
        let left_part = text.split("--- column break ---").next().unwrap();
        assert!(left_part.contains("left"), "{text}");
        assert!(!left_part.contains("right"), "{text}");
    }

    #[test]
    fn a_table_keeps_each_row_together_instead_of_splitting_columns() {
        // Same baselines on both sides: the rows must stay on one line each.
        let mut gs = Vec::new();
        for i in 0..8 {
            let y = 700.0 - i as f32 * 12.0;
            gs.extend(line("name", 40.0, y, 10.0));
            gs.extend(line("value", 340.0, y, 10.0));
        }

        let text = rebuild(&gs);

        assert!(!text.contains("--- column break ---"), "{text}");
        let first = text.lines().next().unwrap();
        assert!(
            first.starts_with("name") && first.ends_with("value"),
            "{text}"
        );
    }

    #[test]
    fn control_characters_and_empty_input_give_nothing() {
        assert_eq!(rebuild(&[]), "");
        let gs = vec![Glyph {
            ch: '\u{7}',
            left: 0.0,
            right: 5.0,
            y: 0.0,
            font_size: 10.0,
        }];
        assert_eq!(rebuild(&gs), "");
    }

    #[test]
    fn a_zero_font_size_glyph_is_left_out_rather_than_dividing_by_zero() {
        let gs = vec![
            Glyph {
                ch: 'a',
                left: 0.0,
                right: 0.0,
                y: 10.0,
                font_size: 0.0,
            },
            Glyph {
                ch: 'b',
                left: 0.0,
                right: 8.0,
                y: 0.0,
                font_size: 10.0,
            },
        ];
        assert_eq!(rebuild(&gs), "b");
    }
}
