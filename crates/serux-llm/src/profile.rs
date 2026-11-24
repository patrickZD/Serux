//! Per-model request parameters for the Anthropic adapter (DESIGN.md section
//! 4.10.1, "model parameter table", ADR-0043 D-N).
//!
//! The `model` field of an endpoint is free text and Anthropic models do not all
//! accept the same parameters, so the adapter looks the name up here. A model
//! the table does not know gets [`Profile::minimal`]: the endpoint rejects
//! unknown parameters with a 400, and Serux does not retry with fewer of them.

/// Thinking depth, sent as `output_config.effort`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Profile {
    /// Send `thinking: {type: "adaptive"}`.
    pub adaptive_thinking: bool,
    /// Effort levels the model accepts; empty means the field is not sent.
    pub efforts: &'static [Effort],
    pub strict_tools: bool,
    pub eager_input: bool,
    /// Server-side compaction (beta header `compact-2026-01-12`).
    pub compaction: bool,
}

const ALL_EFFORTS: &[Effort] = &[
    Effort::Low,
    Effort::Medium,
    Effort::High,
    Effort::Xhigh,
    Effort::Max,
];
// Opus 4.6 and Sonnet 4.6 predate `xhigh`.
const EFFORTS_BEFORE_XHIGH: &[Effort] = &[Effort::Low, Effort::Medium, Effort::High, Effort::Max];

impl Profile {
    /// Only what every Anthropic-protocol endpoint accepts.
    pub(crate) const fn minimal() -> Self {
        Self {
            adaptive_thinking: false,
            efforts: &[],
            strict_tools: false,
            eager_input: false,
            compaction: false,
        }
    }

    /// Looks a model name up. Matches a known id exactly, or a known id followed
    /// by a snapshot date (`-20260401`, `@20260401`). Anything else, including a
    /// newer model that merely shares a prefix, is minimal.
    pub(crate) fn for_model(model: &str) -> Self {
        let id = strip_snapshot_date(model);
        // Values from the claude-api reference cached 2026-11-03. T49d's recorded
        // response from a real endpoint is the check against the live API (P-12).
        let full = |efforts| Self {
            adaptive_thinking: true,
            efforts,
            strict_tools: true,
            eager_input: true,
            compaction: true,
        };
        match id {
            "claude-fable-5-2" | "claude-opus-5-5" | "claude-opus-5" | "claude-sonnet-5-5"
            | "claude-sonnet-5" | "claude-haiku-5-5" | "claude-opus-4-8" | "claude-opus-4-7" => {
                full(ALL_EFFORTS)
            }
            "claude-opus-4-6" | "claude-sonnet-4-6" => full(EFFORTS_BEFORE_XHIGH),
            "claude-haiku-4-5" => Self {
                strict_tools: true,
                eager_input: true,
                ..Self::minimal()
            },
            _ => Self::minimal(),
        }
    }

    /// The effort to send: the requested one if the model accepts it, otherwise
    /// the nearest lower level it accepts. `None` when the model takes no effort.
    pub(crate) fn clamp_effort(&self, wanted: Effort) -> Option<Effort> {
        self.efforts.iter().copied().filter(|e| *e <= wanted).max()
    }
}

/// Effort levels `model` accepts, lowest first, from the same table the adapter
/// uses (a snapshot date is ignored). Empty when the model takes no effort,
/// including any model the table does not know. The settings window lists
/// only these (DESIGN.md 4.10.3 `effort`).
pub fn supported_efforts(model: &str) -> Vec<Effort> {
    Profile::for_model(model).efforts.to_vec()
}

fn strip_snapshot_date(model: &str) -> &str {
    let is_date = |s: &str| s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit());
    for sep in ['-', '@'] {
        if let Some((head, tail)) = model.rsplit_once(sep) {
            if is_date(tail) {
                return head;
            }
        }
    }
    model
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: &[Effort] = &[
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::Xhigh,
        Effort::Max,
    ];

    #[test]
    fn current_flagship_models_get_every_feature() {
        for id in [
            "claude-fable-5-2",
            "claude-opus-5-5",
            "claude-opus-5",
            "claude-sonnet-5-5",
        ] {
            let p = Profile::for_model(id);
            assert!(p.adaptive_thinking, "{id}");
            assert_eq!(p.efforts, ALL, "{id}");
            assert!(p.strict_tools && p.eager_input && p.compaction, "{id}");
        }
    }

    /// The settings window lists exactly these levels (DESIGN.md 4.10.3 `effort`).
    #[test]
    fn supported_efforts_follow_the_model_table() {
        const BEFORE_XHIGH: &[Effort] = &[Effort::Low, Effort::Medium, Effort::High, Effort::Max];
        let cases: &[(&str, &[Effort])] = &[
            ("claude-fable-5-2", ALL),
            ("claude-opus-5-5", ALL),
            ("claude-opus-5", ALL),
            ("claude-sonnet-5-5", ALL),
            ("claude-sonnet-5", ALL),
            ("claude-haiku-5-5", ALL),
            ("claude-opus-4-8", ALL),
            ("claude-opus-4-7", ALL),
            ("claude-opus-4-6", BEFORE_XHIGH),
            ("claude-sonnet-4-6", BEFORE_XHIGH),
            ("claude-haiku-4-5", &[]),
            ("claude-opus-5-6", &[]),
            ("qwen3", &[]),
            ("", &[]),
        ];
        for (id, want) in cases {
            let got = supported_efforts(id);
            assert_eq!(got, want.to_vec(), "{id}");
            // The window's "default (high)" label relies on this.
            assert!(got.is_empty() || got.contains(&Effort::High), "{id}");
        }
    }

    #[test]
    fn supported_efforts_ignore_a_snapshot_date() {
        assert_eq!(supported_efforts("claude-opus-5-5-20260401"), ALL.to_vec());
        assert_eq!(
            supported_efforts("claude-sonnet-4-6@20260101"),
            supported_efforts("claude-sonnet-4-6")
        );
        assert!(supported_efforts("claude-haiku-4-5-20251001").is_empty());
    }

    #[test]
    fn haiku_4_5_has_no_thinking_effort_or_compaction() {
        let p = Profile::for_model("claude-haiku-4-5");
        assert!(!p.adaptive_thinking);
        assert!(p.efforts.is_empty());
        assert!(!p.compaction);
        assert!(p.strict_tools && p.eager_input);
    }

    #[test]
    fn opus_and_sonnet_4_6_have_no_xhigh() {
        for id in ["claude-opus-4-6", "claude-sonnet-4-6"] {
            let p = Profile::for_model(id);
            assert!(!p.efforts.contains(&Effort::Xhigh), "{id}");
            assert!(p.efforts.contains(&Effort::Max), "{id}");
        }
    }

    #[test]
    fn a_date_suffix_or_an_at_suffix_still_matches_the_same_model() {
        assert_eq!(
            Profile::for_model("claude-opus-5-5-20260401"),
            Profile::for_model("claude-opus-5-5")
        );
        assert_eq!(
            Profile::for_model("claude-sonnet-4-6@20260101"),
            Profile::for_model("claude-sonnet-4-6")
        );
    }

    #[test]
    fn a_name_that_only_starts_like_a_known_model_is_minimal() {
        // A future `claude-opus-5-6` must not inherit `claude-opus-5`'s parameters.
        for id in [
            "claude-opus-5-6",
            "claude-opus-50",
            "claude-opus-5-5-fast",
            "gpt-x",
            "",
            "llama3",
        ] {
            assert_eq!(Profile::for_model(id), Profile::minimal(), "{id}");
        }
    }

    #[test]
    fn minimal_sends_nothing_optional() {
        let p = Profile::minimal();
        assert!(!p.adaptive_thinking && !p.strict_tools && !p.eager_input);
        assert!(!p.compaction && p.efforts.is_empty());
    }

    #[test]
    fn an_unsupported_effort_steps_down_to_the_nearest_lower_one() {
        let p = Profile::for_model("claude-opus-4-6");
        assert_eq!(p.clamp_effort(Effort::Xhigh), Some(Effort::High));
        assert_eq!(p.clamp_effort(Effort::Max), Some(Effort::Max));
        assert_eq!(Profile::minimal().clamp_effort(Effort::High), None);
    }
}
