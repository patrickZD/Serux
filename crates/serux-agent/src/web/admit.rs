//! May this call run now? Applies `WebGate` to one call with the turn's counts
//! and answers, and counts the call when it passes (DESIGN.md 4.9.14, AC-116).
//!
//! Called one call at a time, so the counts are right even when the calls then
//! run side by side. A call that is asked about or refused is not counted; the
//! person's answer is looked at again by calling this once more.

use super::args::WebCall;
use super::env::WebEnv;
use super::gate::{decide, AskKind, Call, GateInput, Verdict};
use super::text;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Admission {
    /// Counted; run it.
    Run,
    /// The person has to answer first.
    Ask(AskKind),
    /// Not run: this fixed text is the result.
    Refuse(&'static str),
}

pub(crate) fn admit(call: &WebCall, env: &WebEnv) -> Admission {
    match decide(&input(call, env)) {
        Verdict::Allow => {
            match call {
                WebCall::Search(_) => env.turn().count_search(),
                WebCall::Fetch(_) => env.turn().count_fetch(),
            }
            Admission::Run
        }
        Verdict::Ask(kind) => Admission::Ask(kind),
        Verdict::Deny(reason) => Admission::Refuse(text::deny(reason)),
    }
}

fn input(call: &WebCall, env: &WebEnv) -> GateInput {
    let s = env.settings();
    let turn = env.turn();
    GateInput {
        call: match call {
            WebCall::Search(_) => Call::Search {
                provider: s.provider_id.clone(),
            },
            WebCall::Fetch(args) => Call::Fetch {
                url: args.url.clone(),
            },
        },
        enabled_providers: s.enabled_providers.clone(),
        allowed_domains: s.allowed_domains.clone(),
        consent: turn.consent().unwrap_or(s.consent),
        allowed_this_turn: turn.allowed_once(),
        denied_this_turn: turn.denied(),
        searches_used: turn.searches(),
        fetches_used: turn.fetches(),
    }
}
