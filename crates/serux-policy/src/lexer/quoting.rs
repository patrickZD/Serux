//! Quotes, escapes and `$`.

use super::Lexer;
use crate::error::PolicyError;

/// Characters after `$` that make a one-character parameter (`$?`, `$#`, `$1`).
const SPECIAL_PARAMS: &str = "?#$!*@-0123456789";

fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

impl Lexer {
    pub(super) fn single_quote(&mut self) -> Result<(), PolicyError> {
        self.at += 1;
        self.cur().quoted = true;
        loop {
            match self.peek() {
                None => return Err(PolicyError::UnterminatedQuote),
                Some('\'') => {
                    self.at += 1;
                    return Ok(());
                }
                Some(c) => {
                    self.push(c);
                    self.at += 1;
                }
            }
        }
    }

    pub(super) fn double_quote(&mut self) -> Result<(), PolicyError> {
        self.at += 1;
        self.cur().quoted = true;
        loop {
            match self.peek() {
                None => return Err(PolicyError::UnterminatedQuote),
                Some('"') => {
                    self.at += 1;
                    return Ok(());
                }
                Some('\\') => self.escape_in_double_quote()?,
                Some('$') => self.dollar(true)?,
                Some('`') => self.backtick()?,
                Some(c) => {
                    self.push(c);
                    self.at += 1;
                }
            }
        }
    }

    /// Inside double quotes a backslash only escapes `$`, a backtick, `"`, `\` and a line break.
    fn escape_in_double_quote(&mut self) -> Result<(), PolicyError> {
        match self.peek_at(1) {
            None => Err(PolicyError::UnterminatedQuote),
            Some('\n') => {
                self.at += 2;
                Ok(())
            }
            Some(next @ ('$' | '`' | '"' | '\\')) => {
                self.push(next);
                self.at += 2;
                Ok(())
            }
            Some(_) => {
                self.push('\\');
                self.at += 1;
                Ok(())
            }
        }
    }

    pub(super) fn backslash(&mut self) -> Result<(), PolicyError> {
        match self.peek_at(1) {
            None => Err(PolicyError::TrailingBackslash),
            Some('\n') => {
                self.at += 2;
                Ok(())
            }
            Some(next) => {
                self.cur().quoted = true;
                self.push(next);
                self.at += 2;
                Ok(())
            }
        }
    }

    /// `$` in or out of double quotes. `in_quotes` stops `$'...'` from being read.
    pub(super) fn dollar(&mut self, in_quotes: bool) -> Result<(), PolicyError> {
        self.at += 1;
        match self.peek() {
            Some('(') => {
                self.at += 1;
                self.substitution(PolicyError::CommandSubstitution)
            }
            Some('{') => self.braced_parameter(),
            Some(c) if is_name_start(c) => {
                self.cur().dynamic = true;
                self.push('$');
                while let Some(c) = self
                    .peek()
                    .filter(|c| is_name_start(*c) || c.is_ascii_digit())
                {
                    self.push(c);
                    self.at += 1;
                }
                Ok(())
            }
            Some(c) if SPECIAL_PARAMS.contains(c) => {
                self.cur().dynamic = true;
                self.push('$');
                self.push(c);
                self.at += 1;
                Ok(())
            }
            Some('\'') if !in_quotes => {
                // `$'...'` turns escapes into characters: what runs is not what is written.
                self.cur().dynamic = true;
                self.push('$');
                Ok(())
            }
            _ => {
                self.push('$');
                Ok(())
            }
        }
    }

    fn braced_parameter(&mut self) -> Result<(), PolicyError> {
        self.cur().dynamic = true;
        self.push('$');
        loop {
            match self.peek() {
                None => return Err(PolicyError::UnbalancedSubstitution),
                Some('}') => {
                    self.push('}');
                    self.at += 1;
                    return Ok(());
                }
                Some(c) => {
                    self.push(c);
                    self.at += 1;
                }
            }
        }
    }
}
