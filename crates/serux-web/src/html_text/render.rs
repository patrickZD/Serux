//! The look of each element: what is written when it opens and when it closes.

use super::tags::{clean_href, heading_level};
use super::{attr, Converter, Frame, BLOCKS};

impl Converter {
    /// Writes what `name` starts with. Returns the link target and where its text
    /// begins, for a link that has a usable target.
    pub(super) fn render_open(
        &mut self,
        name: &str,
        attrs: &[(String, String)],
    ) -> Option<(String, usize)> {
        if let Some(level) = heading_level(name) {
            self.block();
            self.out.literal(&format!("{} ", "#".repeat(level)));
            return None;
        }
        match name {
            "ul" | "ol" => self.open_list(name == "ol"),
            "li" => self.open_item(),
            "pre" => self.open_pre(),
            "code" if self.pre == 0 => self.out.literal("`"),
            "br" => self.line_in_place(),
            "hr" => {
                self.block();
                self.out.literal("---");
                self.block();
            }
            "table" => {
                self.block();
                self.cells.push(0);
            }
            "tr" => {
                self.out.line_break();
                if let Some(n) = self.cells.last_mut() {
                    *n = 0;
                }
            }
            "td" | "th" => self.open_cell(),
            "dt" | "dd" => self.out.line_break(),
            "a" => return self.open_link(attrs),
            n if BLOCKS.contains(&n) => self.block(),
            _ => {}
        }
        None
    }

    fn open_list(&mut self, ordered: bool) {
        if self.lists.is_empty() {
            self.block();
        } else {
            self.out.line_break();
        }
        self.lists.push(ordered.then_some(1));
    }

    fn open_item(&mut self) {
        self.out.line_break();
        let indent = "  ".repeat(self.lists.len().saturating_sub(1));
        let marker = match self.lists.last_mut() {
            Some(Some(n)) => {
                let m = format!("{n}. ");
                *n += 1;
                m
            }
            _ => "- ".to_owned(),
        };
        self.out.literal(&format!("{indent}{marker}"));
    }

    fn open_pre(&mut self) {
        self.block();
        self.out.literal("```");
        self.out.line_break();
        self.pre += 1;
        self.pre_fresh = true;
    }

    fn open_cell(&mut self) {
        if let Some(n) = self.cells.last_mut() {
            if *n > 0 {
                self.out.separator(" | ");
            }
            *n += 1;
        }
    }

    fn open_link(&mut self, attrs: &[(String, String)]) -> Option<(String, usize)> {
        let href = clean_href(attr(attrs, "href")?)?;
        Some((href, self.out.buf.len()))
    }

    /// `<br>`: a new line, or a space inside a table cell.
    fn line_in_place(&mut self) {
        if self.pre > 0 {
            self.out.raw("\n");
        } else if self.cells.is_empty() {
            self.out.line_break();
        } else {
            self.out.text(" ");
        }
    }

    pub(super) fn render_close(&mut self, frame: &Frame) {
        let name = frame.name.as_str();
        if heading_level(name).is_some() {
            self.block();
            return;
        }
        match name {
            "ul" | "ol" => {
                self.lists.pop();
                if self.lists.is_empty() {
                    self.block();
                } else {
                    self.out.line_break();
                }
            }
            "li" | "tr" | "dt" | "dd" => self.out.line_break(),
            "pre" => {
                self.pre = self.pre.saturating_sub(1);
                self.out.line_break();
                self.out.literal("```");
                self.block();
            }
            "code" if self.pre == 0 => self.out.literal("`"),
            "table" => {
                self.cells.pop();
                self.block();
            }
            "a" => self.close_link(frame),
            n if BLOCKS.contains(&n) => self.block(),
            _ => {}
        }
    }

    /// ` (target)` after the link text, unless the text already is the target or
    /// there is none.
    fn close_link(&mut self, frame: &Frame) {
        let Some((href, start)) = &frame.link else {
            return;
        };
        let text = self.out.buf.get(*start..).unwrap_or_default().trim();
        if !text.is_empty() && text != href {
            self.out.literal(&format!(" ({href})"));
        }
    }
}
