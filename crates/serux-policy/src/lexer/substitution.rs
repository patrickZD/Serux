//! `$(...)`, backticks, `<(...)` and `>(...)`: marked, and read for what they run.

use super::Lexer;
use crate::error::PolicyError;
use crate::parse;

impl Lexer {
    /// `at` is just after the opening `(`. Marks the word as not read and lists
    /// the commands inside, so one hidden here is still judged.
    pub(super) fn substitution(&mut self, why: PolicyError) -> Result<(), PolicyError> {
        let end = self
            .close_paren(self.at)
            .ok_or(PolicyError::UnbalancedSubstitution)?;
        let text: String = self.chars[self.at..end].iter().collect();
        self.at = end + 1;
        self.note_substitution(why, &text)
    }

    pub(super) fn backtick(&mut self) -> Result<(), PolicyError> {
        let start = self.at + 1;
        let mut i = start;
        while let Some(&c) = self.chars.get(i) {
            match c {
                '\\' => i += 2,
                '`' => {
                    let text: String = self.chars[start..i].iter().collect();
                    self.at = i + 1;
                    return self.note_substitution(PolicyError::Backtick, &text);
                }
                _ => i += 1,
            }
        }
        Err(PolicyError::UnbalancedSubstitution)
    }

    fn note_substitution(&mut self, why: PolicyError, text: &str) -> Result<(), PolicyError> {
        let cur = self.cur();
        cur.dynamic = true;
        cur.marks.push(why);
        let commands = parse::commands(text, self.depth + 1)?;
        self.inner.extend(commands);
        Ok(())
    }

    /// The `)` that closes a `(` already read, seen from `from`. Quotes, escapes
    /// and nested parentheses are skipped.
    fn close_paren(&self, from: usize) -> Option<usize> {
        let mut open = 1usize;
        let mut i = from;
        while let Some(&c) = self.chars.get(i) {
            match c {
                '\\' => i += 1,
                '\'' => i = self.skip_to(i + 1, '\'')?,
                '"' => i = self.skip_double(i + 1)?,
                '(' => open += 1,
                ')' => {
                    open -= 1;
                    if open == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    /// The index of the next `end` at or after `from`.
    fn skip_to(&self, from: usize, end: char) -> Option<usize> {
        (from..self.chars.len()).find(|&i| self.chars[i] == end)
    }

    /// The closing `"` of a double-quoted string that starts at `from`.
    fn skip_double(&self, from: usize) -> Option<usize> {
        let mut i = from;
        while let Some(&c) = self.chars.get(i) {
            match c {
                '\\' => i += 1,
                '"' => return Some(i),
                _ => {}
            }
            i += 1;
        }
        None
    }
}
