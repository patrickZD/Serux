//! `<` and `>` in all their forms.

use super::{Lexer, Op};
use crate::command::RedirOp;
use crate::error::PolicyError;

impl Lexer {
    /// A bare number just before `<` or `>` is a file descriptor (`2>`), unless
    /// a quote or an escape took part in it. Anything else is a finished word.
    fn take_fd(&mut self) -> Option<u8> {
        let is_fd = self.cur.as_ref().is_some_and(|c| {
            !c.quoted && !c.text.is_empty() && c.text.chars().all(|d| d.is_ascii_digit())
        });
        if !is_fd {
            self.flush();
            return None;
        }
        let text = self.cur.take().map(|c| c.text).unwrap_or_default();
        // A number too big for a descriptor is treated as stdout, the wider case.
        Some(text.parse::<u8>().unwrap_or(1))
    }

    pub(super) fn less(&mut self) -> Result<(), PolicyError> {
        self.take_fd();
        self.at += 1;
        match self.peek() {
            Some('<') => {
                // `<<`, `<<-` and `<<<`: a heredoc or a here-string.
                while matches!(self.peek(), Some('<' | '-')) {
                    self.at += 1;
                }
                self.op(Op::Heredoc);
            }
            Some('(') => {
                self.at += 1;
                self.substitution(PolicyError::ProcessSubstitution)?;
            }
            _ => self.op(Op::Redir(RedirOp::In)),
        }
        Ok(())
    }

    pub(super) fn greater(&mut self) -> Result<(), PolicyError> {
        let fd = self.take_fd();
        self.at += 1;
        match self.peek() {
            Some('(') => {
                self.at += 1;
                self.substitution(PolicyError::ProcessSubstitution)?;
            }
            Some('>') => {
                self.at += 1;
                let op = if fd == Some(2) {
                    RedirOp::ErrAppend
                } else {
                    RedirOp::Append
                };
                self.op(Op::Redir(op));
            }
            Some('&') => {
                self.at += 1;
                self.op(Op::OutAmp);
            }
            Some('|') => {
                self.at += 1;
                self.op(Op::Redir(RedirOp::Out));
            }
            _ => {
                let op = if fd == Some(2) {
                    RedirOp::ErrOut
                } else {
                    RedirOp::Out
                };
                self.op(Op::Redir(op));
            }
        }
        Ok(())
    }
}
