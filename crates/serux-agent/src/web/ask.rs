//! The question a web call may stop at, and the answers to it (DESIGN.md
//! 4.9.14). The card shows the question; the person answers with one of four
//! answers; the answer must fit the question.

use serde::{Deserialize, Serialize};

use crate::tools::Question;

/// Which question is on the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WebAskKind {
    /// "Use <service> to search the web?"
    FirstUse,
    /// "Read <domain>?"
    Domain,
    /// `request_user_action` (DESIGN.md 4.9.2): the person is asked to do
    /// something physical. `subject` is what to do, `detail` what to expect.
    UserAction,
    /// `ask_user` (DESIGN.md 4.9.16): the card of 1 to 4 questions. `subject` is
    /// empty; the questions are in `WebAsk::questions`.
    Questions,
    /// `read_pdf` with `render` (ADR-0070 G3): "Send these pages as images?".
    /// `subject` is the page range, nothing else. Answered with `Allow` or `Deny`.
    PdfImages,
    /// `read_pdf` on an encrypted file: "This PDF needs a password." `detail` is
    /// set when an earlier password was wrong. Answered with a `PdfPassword`
    /// through its own command, never with a button (RL-03).
    PdfPassword,
}

/// What a tool card says while it waits. `subject` is the service name or the
/// domain, and nothing else: no query, no address (DESIGN.md 4.9.14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WebAsk {
    pub kind: WebAskKind,
    pub subject: String,
    /// What the person should see afterwards. Only `UserAction` has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The questions of an `ask_user` card, shown as plain text (RL-15). Empty
    /// for every other kind.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
    /// The pages of a `PdfImages` card, by token. The window asks the app for
    /// the pixels with the token; none travel in the card (RL-15). Empty otherwise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<PageThumb>,
}

/// One page on a `PdfImages` card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageThumb {
    pub page: u32,
    /// The token the window reads the pixels with.
    pub id: String,
}

/// The person's answer to a `UserAction` card: which button, and what they
/// typed. The text goes to the model, redacted, as the person wrote it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UserReply {
    /// `true` for "done", `false` for "can't do it".
    pub done: bool,
    #[serde(default)]
    pub text: String,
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
            WebAskKind::FirstUse | WebAskKind::PdfImages => {
                matches!(self, WebAnswer::Allow | WebAnswer::Deny)
            }
            WebAskKind::Domain => !matches!(self, WebAnswer::Allow),
            // Answered with a `UserReply`, never with one of the four buttons.
            WebAskKind::UserAction | WebAskKind::Questions | WebAskKind::PdfPassword => false,
        }
    }
}

/// A PDF password. Zeroed on drop; `Debug` never shows it, and it is not
/// `Serialize`, so it cannot reach an event, a record or a request (RL-03).
pub struct PdfPassword(zeroize::Zeroizing<String>);

impl PdfPassword {
    pub fn new(text: String) -> Self {
        Self(zeroize::Zeroizing::new(text))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for PdfPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PdfPassword(..)")
    }
}
