//! From tokens to commands (DESIGN.md 4.8.2): joins words into commands, takes
//! redirects out of the arguments and strips wrappers.

use std::iter::Peekable;
use std::vec::IntoIter;

use crate::command::{Command, Connector, RedirOp, Redirect, Word};
use crate::error::PolicyError;
use crate::lexer::{lex, Op, Token};
use crate::wrappers;

type Tokens = Peekable<IntoIter<Token>>;

/// The commands of `text`, wrappers stripped, then the commands found inside
/// its substitutions. `depth` is how deep inside substitutions this text is.
pub(crate) fn commands(text: &str, depth: usize) -> Result<Vec<Command>, PolicyError> {
    let lexed = lex(text, depth)?;
    let mut out = assemble(lexed.tokens)?;
    for command in &mut out {
        wrappers::strip(command);
    }
    out.extend(lexed.inner);
    Ok(out)
}

fn connector(op: &Op) -> Option<Connector> {
    match op {
        Op::Seq | Op::Newline => Some(Connector::Seq),
        Op::And => Some(Connector::And),
        Op::Or => Some(Connector::Or),
        Op::Pipe => Some(Connector::Pipe),
        Op::Amp => Some(Connector::Background),
        _ => None,
    }
}

fn assemble(tokens: Vec<Token>) -> Result<Vec<Command>, PolicyError> {
    let mut out: Vec<Command> = Vec::new();
    let mut cur = Command::empty();
    let mut iter: Tokens = tokens.into_iter().peekable();
    while let Some(token) = iter.next() {
        match token {
            Token::Word { word, marks } => {
                marks.into_iter().for_each(|m| cur.mark(m));
                cur.argv.push(word);
            }
            Token::Op(Op::Heredoc) => cur.mark(PolicyError::Heredoc),
            Token::Op(Op::Redir(op)) => {
                let target = next_word(&mut iter, &mut cur)?;
                cur.redirects.push(Redirect {
                    op,
                    target: Some(target),
                });
            }
            Token::Op(Op::OutAmp) => {
                let redirect = out_amp(&mut iter, &mut cur)?;
                cur.redirects.push(redirect);
            }
            Token::Op(Op::Newline) if cur.is_blank() => {}
            Token::Op(op) => {
                if cur.is_blank() {
                    return Err(PolicyError::EmptyCommand);
                }
                cur.then = connector(&op);
                out.push(std::mem::replace(&mut cur, Command::empty()));
            }
        }
    }
    finish(out, cur)
}

/// The last command, and the check that a line does not end on `&&`, `||` or `|`.
fn finish(mut out: Vec<Command>, cur: Command) -> Result<Vec<Command>, PolicyError> {
    if cur.is_blank() {
        let dangling = out.last().is_some_and(|c| {
            matches!(
                c.then,
                Some(Connector::And | Connector::Or | Connector::Pipe)
            )
        });
        return if dangling {
            Err(PolicyError::EmptyCommand)
        } else {
            Ok(out)
        };
    }
    out.push(cur);
    Ok(out)
}

/// The word after a redirect operator; its marks go to the command.
fn next_word(iter: &mut Tokens, cur: &mut Command) -> Result<Word, PolicyError> {
    match iter.next() {
        Some(Token::Word { word, marks }) => {
            marks.into_iter().for_each(|m| cur.mark(m));
            Ok(word)
        }
        _ => Err(PolicyError::MissingRedirectTarget),
    }
}

/// `>&`: a stream join when a descriptor or `-` follows, both streams to a file otherwise.
fn out_amp(iter: &mut Tokens, cur: &mut Command) -> Result<Redirect, PolicyError> {
    let word = next_word(iter, cur)?;
    let is_descriptor = !word.dynamic
        && (word.text == "-"
            || (!word.text.is_empty() && word.text.chars().all(|c| c.is_ascii_digit())));
    Ok(if is_descriptor {
        Redirect {
            op: RedirOp::Dup,
            target: None,
        }
    } else {
        Redirect {
            op: RedirOp::AllOut,
            target: Some(word),
        }
    })
}
