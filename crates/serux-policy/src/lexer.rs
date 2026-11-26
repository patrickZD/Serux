//! Cuts a command line into words and operators (DESIGN.md 4.8.2, plan 5.1).
//!
//! A small POSIX subset: single and double quotes, backslash, `;` `&&` `||` `|`
//! `&`, line breaks and the redirects. Whatever it does not read it marks, never
//! guesses: `$(...)`, backticks, `<(...)`, heredocs. Text inside a substitution is
//! cut as well and handed back as `inner`, so a command hidden in one is judged.

use crate::command::{Command, RedirOp, Word};
use crate::error::PolicyError;

/// How deep substitutions may nest before the text is refused.
const MAX_NESTING: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Op {
    Seq,
    /// A line break: a separator, but a blank line is nothing.
    Newline,
    And,
    Or,
    Pipe,
    Amp,
    Redir(RedirOp),
    /// `>&`: a stream join when a descriptor follows, a file otherwise.
    OutAmp,
    Heredoc,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Token {
    Word { word: Word, marks: Vec<PolicyError> },
    Op(Op),
}

/// The cut line and the commands found inside its substitutions.
pub(crate) struct Lexed {
    pub tokens: Vec<Token>,
    pub inner: Vec<Command>,
}

/// A word being built.
#[derive(Default)]
struct Cur {
    text: String,
    dynamic: bool,
    /// A quote or an escape took part, so an empty text is still a word and
    /// a digit is not a file descriptor.
    quoted: bool,
    marks: Vec<PolicyError>,
}

struct Lexer {
    chars: Vec<char>,
    at: usize,
    depth: usize,
    tokens: Vec<Token>,
    inner: Vec<Command>,
    cur: Option<Cur>,
}

pub(crate) fn lex(text: &str, depth: usize) -> Result<Lexed, PolicyError> {
    if depth > MAX_NESTING {
        return Err(PolicyError::TooDeep);
    }
    let mut lexer = Lexer {
        chars: text.chars().collect(),
        at: 0,
        depth,
        tokens: Vec::new(),
        inner: Vec::new(),
        cur: None,
    };
    lexer.run()?;
    Ok(Lexed {
        tokens: lexer.tokens,
        inner: lexer.inner,
    })
}

impl Lexer {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.at + offset).copied()
    }

    fn cur(&mut self) -> &mut Cur {
        self.cur.get_or_insert_with(Cur::default)
    }

    fn push(&mut self, c: char) {
        self.cur().text.push(c);
    }

    fn flush(&mut self) {
        if let Some(cur) = self.cur.take() {
            // A substitution leaves no text of its own, but the word and what it
            // is marked with must not be lost.
            if !cur.text.is_empty() || cur.quoted || !cur.marks.is_empty() {
                // A bare `[` is the `test` program, not the start of a glob.
                let dynamic = cur.dynamic && (cur.text != "[" || cur.quoted);
                let word = Word {
                    text: cur.text,
                    dynamic,
                };
                self.tokens.push(Token::Word {
                    word,
                    marks: cur.marks,
                });
            }
        }
    }

    fn op(&mut self, op: Op) {
        self.flush();
        self.tokens.push(Token::Op(op));
    }

    fn run(&mut self) -> Result<(), PolicyError> {
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\r' => {
                    self.flush();
                    self.at += 1;
                }
                '\n' => self.simple(Op::Newline),
                ';' => self.simple(Op::Seq),
                '|' => self.pipe(),
                '&' => self.amp(),
                '<' => self.less()?,
                '>' => self.greater()?,
                '\'' => self.single_quote()?,
                '"' => self.double_quote()?,
                '\\' => self.backslash()?,
                '$' => self.dollar(false)?,
                '`' => self.backtick()?,
                '(' | ')' => return Err(PolicyError::Subshell),
                '#' if self.cur.is_none() => return Err(PolicyError::Comment),
                '*' | '?' | '[' | '{' => {
                    self.cur().dynamic = true;
                    self.push(c);
                    self.at += 1;
                }
                '~' if self.cur.is_none() => {
                    self.cur().dynamic = true;
                    self.push(c);
                    self.at += 1;
                }
                _ => {
                    self.push(c);
                    self.at += 1;
                }
            }
        }
        self.flush();
        Ok(())
    }

    fn simple(&mut self, op: Op) {
        self.at += 1;
        self.op(op);
    }

    fn pipe(&mut self) {
        self.at += 1;
        if self.peek() == Some('|') {
            self.at += 1;
            self.op(Op::Or);
        } else {
            self.op(Op::Pipe);
        }
    }

    fn amp(&mut self) {
        self.at += 1;
        match self.peek() {
            Some('&') => {
                self.at += 1;
                self.op(Op::And);
            }
            Some('>') => {
                self.at += 1;
                let all = if self.peek() == Some('>') {
                    self.at += 1;
                    RedirOp::AllAppend
                } else {
                    RedirOp::AllOut
                };
                self.op(Op::Redir(all));
            }
            _ => self.op(Op::Amp),
        }
    }
}

mod quoting;
mod redirects;
mod substitution;
