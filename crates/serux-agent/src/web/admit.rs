//! May this call run now? Applies `WebGate` to one call with the turn's counts,
//! and counts it when it passes (DESIGN.md 4.9.14, AC-116).
//!
//! Called one call at a time while a turn's answer is planned, so the counts
//! are right even when the calls then run side by side. A refusal is not
//! counted.

use super::args::WebCall;
use super::env::WebEnv;
use super::gate::{decide, Call, GateInput, Verdict};
use super::text;

/// `Ok` when the call may run (and is counted). `Err` is the fixed text that is
/// its result instead.
pub(crate) fn admit(call: &WebCall, env: &WebEnv) -> Result<(), &'static str> {
    match decide(&input(call, env)) {
        Verdict::Allow => {
            match call {
                WebCall::Search(_) => env.turn().count_search(),
                WebCall::Fetch(_) => env.turn().count_fetch(),
            }
            Ok(())
        }
        // Nobody can be asked yet; the call does not run (T89d adds the asking).
        Verdict::Ask(_) => Err(text::NEEDS_ANSWER),
        Verdict::Deny(reason) => Err(text::deny(reason)),
    }
}

fn input(call: &WebCall, env: &WebEnv) -> GateInput {
    let s = env.settings();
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
        consent: s.consent,
        allowed_this_turn: Vec::new(),
        denied_this_turn: Vec::new(),
        searches_used: env.turn().searches(),
        fetches_used: env.turn().fetches(),
    }
}
