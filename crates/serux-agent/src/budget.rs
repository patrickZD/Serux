//! Context metering and tool-result budgets (DESIGN.md 4.9.12, ADR-0043 D-M, AC-76).
//!
//! Pure functions and plain data: no clock, no I/O.

/// `<TOOL_RESULT_MAX_BYTES>`: the ceiling of one tool result.
pub const TOOL_RESULT_MAX_BYTES: u64 = 16 * 1024;
/// A single result never gets less than this, however small the context.
pub const MIN_RESULT_BYTES: u64 = 2 * 1024;
/// With less than this left in the turn's total, a tool does not run.
pub const MIN_REMAINING_BYTES: u64 = 1024;
/// Bytes per token, the estimate used for text appended since the last report.
pub const BYTES_PER_TOKEN: u64 = 3;
/// `<MAX_AGENT_STEPS>`: tool calls in one user turn before the turn pauses.
pub const MAX_AGENT_STEPS: u32 = 30;
/// `<ASIDE_MAX_STEPS>`: tool calls in one `/aside` question (DESIGN.md 4.9.17 (f)).
pub const ASIDE_MAX_STEPS: u32 = 6;
/// `<STOP_LATENCY_MS>`: how fast a stop must show in the event stream.
pub const STOP_LATENCY_MS: u64 = 200;
/// Context size of an OpenAI-compatible endpoint that does not say.
pub const DEFAULT_CONTEXT_TOKENS: u64 = 32768;

/// The fixed result a tool returns once the budget is gone. The model sees it.
pub const BUDGET_EXHAUSTED: &str =
    "本回合的读取额度已用完。请基于已读到的内容给出结论，或请用户缩小范围、新开对话。";

/// Upper limit of one tool result: 10% of the context, between 2 KiB and 16 KiB.
pub fn single_result_limit(context_tokens: u64) -> u64 {
    (context_tokens.saturating_mul(BYTES_PER_TOKEN) / 10)
        .clamp(MIN_RESULT_BYTES, TOOL_RESULT_MAX_BYTES)
}

/// Total bytes of tool results one user turn may use: 40% of the context.
pub fn turn_total(context_tokens: u64) -> u64 {
    context_tokens.saturating_mul(BYTES_PER_TOKEN) * 40 / 100
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allowance {
    /// The tool may run and return at most this many bytes.
    Bytes(u64),
    /// The tool must not run; it returns [`BUDGET_EXHAUSTED`] as an error.
    Exhausted,
}

/// What a tool may return now. `used` is what this user turn has read so far.
/// `near_limit` is the context meter's 80% state.
pub fn allowance(context_tokens: u64, used: u64, near_limit: bool) -> Allowance {
    let remaining = turn_total(context_tokens).saturating_sub(used);
    if near_limit || remaining < MIN_REMAINING_BYTES {
        return Allowance::Exhausted;
    }
    Allowance::Bytes(single_result_limit(context_tokens).min(remaining))
}

/// Two numbers: what the last response reported, and a guess for what was
/// added since. A warning fires once per crossing of 80% of the limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextMeter {
    limit: u64,
    measured: u64,
    estimated: u64,
    warned: bool,
}

impl ContextMeter {
    pub fn new(limit: u64) -> Self {
        Self {
            limit: limit.max(1),
            measured: 0,
            estimated: 0,
            warned: false,
        }
    }

    pub fn limit(&self) -> u64 {
        self.limit
    }

    pub fn used(&self) -> u64 {
        self.measured.saturating_add(self.estimated)
    }

    /// Text appended to the history after the last report.
    pub fn add_text(&mut self, bytes: usize) {
        let tokens = (bytes as u64).div_ceil(BYTES_PER_TOKEN);
        self.estimated = self.estimated.saturating_add(tokens);
    }

    /// The response reported its input size: the guess starts over from it.
    pub fn measured(&mut self, input_tokens: u64) {
        self.measured = input_tokens;
        self.estimated = 0;
    }

    pub fn is_near(&self) -> bool {
        self.used().saturating_mul(100) >= self.limit.saturating_mul(80)
    }

    /// True once when the meter crosses 80%; again only after it fell below.
    pub fn should_warn(&mut self) -> bool {
        if !self.is_near() {
            self.warned = false;
            return false;
        }
        !std::mem::replace(&mut self.warned, true)
    }

    /// The history was replaced (new conversation): nothing is used any more.
    pub fn clear(&mut self) {
        self.measured = 0;
        self.estimated = 0;
        self.warned = false;
    }

    pub fn set_limit(&mut self, limit: u64) {
        self.limit = limit.max(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_single_limit_follows_the_context_and_stays_in_bounds() {
        let cases: [(u64, u64); 6] = [
            (1_000, 2048),
            (4_096, 2048),
            (32_768, 9830),
            (100_000, 16 * 1024),
            (1_000_000, 16 * 1024),
            (u64::MAX, 16 * 1024),
        ];
        for (context, expected) in cases {
            assert_eq!(single_result_limit(context), expected, "{context}");
        }
    }

    #[test]
    fn the_turn_total_is_forty_percent_of_the_context_in_bytes() {
        assert_eq!(turn_total(32_768), 39_321);
        assert_eq!(turn_total(1_000_000), 1_200_000);
        assert_eq!(turn_total(0), 0);
    }

    #[test]
    fn the_allowance_is_the_smaller_of_the_single_limit_and_what_is_left() {
        assert_eq!(allowance(32_768, 0, false), Allowance::Bytes(9830));
        assert_eq!(allowance(32_768, 35_000, false), Allowance::Bytes(4321));
        assert_eq!(allowance(1_000_000, 0, false), Allowance::Bytes(16 * 1024));
    }

    #[test]
    fn under_one_kib_left_or_near_the_limit_the_tool_does_not_run() {
        assert_eq!(
            allowance(32_768, 39_321 - 1023, false),
            Allowance::Exhausted
        );
        assert_eq!(
            allowance(32_768, 39_321 - 1024, false),
            Allowance::Bytes(1024)
        );
        assert_eq!(allowance(32_768, u64::MAX, false), Allowance::Exhausted);
        assert_eq!(allowance(32_768, 0, true), Allowance::Exhausted);
    }

    #[test]
    fn the_meter_adds_a_guess_to_the_last_report_and_the_report_replaces_the_guess() {
        let mut m = ContextMeter::new(1000);
        m.measured(500);
        m.add_text(300);
        assert_eq!(m.used(), 600);
        m.measured(650);
        assert_eq!(m.used(), 650);
    }

    #[test]
    fn the_warning_fires_once_per_crossing_of_eighty_percent() {
        let mut m = ContextMeter::new(1000);
        m.measured(799);
        assert!(!m.should_warn());
        m.measured(800);
        assert!(m.should_warn());
        assert!(!m.should_warn(), "not again while above");
        m.measured(100);
        assert!(!m.should_warn());
        m.measured(900);
        assert!(m.should_warn(), "fires again after falling and crossing");
    }

    #[test]
    fn a_byte_counts_as_a_third_of_a_token_rounded_up() {
        let mut m = ContextMeter::new(1000);
        m.add_text(1);
        assert_eq!(m.used(), 1);
        m.add_text(5);
        assert_eq!(m.used(), 3);
    }
}
