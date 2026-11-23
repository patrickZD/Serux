//! The question a web call may stop at, and the answers to it (DESIGN.md
//! 4.9.14). The card shows the question; the person answers with one of four
//! answers; the answer must fit the question.

use serde::{Deserialize, Serialize};

/// Which question is on the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WebAskKind {
    /// "Use <service> to search the web?"
    FirstUse,
    /// "Read <domain>?"
    Domain,
}

/// What a tool card says while it waits. `subject` is the service name or the
/// domain, and nothing else: no query, no address (DESIGN.md 4.9.14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WebAsk {
    pub kind: WebAskKind,
    pub subject: String,
}

/// The buttons. `Allow` and `Deny` answer the first-use question; `AllowOnce`,
/// `AllowDomain` and `Deny` answer the domain question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebAnswer {
    Allow,
    AllowOnce,
    AllowDomain,
    Deny,
}

impl WebAnswer {
    /// Whether this button exists on the card of `kind`.
    pub fn fits(self, kind: WebAskKind) -> bool {
        match kind {
            WebAskKind::FirstUse => matches!(self, WebAnswer::Allow | WebAnswer::Deny),
            WebAskKind::Domain => !matches!(self, WebAnswer::Allow),
        }
    }
}
