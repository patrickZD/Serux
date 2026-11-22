//! Property tests: the six invariants of DESIGN.md 4.9.10 hold for any
//! sequence of steps, and items and wire history stay consistent.

use proptest::prelude::*;
use serux_llm::{ContentBlock, LlmError, Redacted, Role, StopReason, StreamEvent};

use crate::events::{AiEvent, Item, ToolState, TurnError};
use crate::reduce::reduce;
use crate::state::{Control, Phase, State, Step, TurnStep};
use crate::testkit::{consent_needed, endpoint, user_message};

#[derive(Debug, Clone)]
enum Op {
    Begin,
    Retry,
    Continue,
    Abort,
    Close,
    Reset,
    Sent(bool),
    Consent(bool),
    Text(String),
    Think(String),
    ToolStart(u8),
    ToolInput(u8, bool),
    Stop(u8, bool),
    ToolDone(u8, bool),
    Fail(u8),
    Late,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => Just(Op::Begin),
        1 => Just(Op::Retry),
        1 => Just(Op::Continue),
        2 => Just(Op::Abort),
        1 => Just(Op::Close),
        1 => Just(Op::Reset),
        3 => any::<bool>().prop_map(Op::Sent),
        1 => any::<bool>().prop_map(Op::Consent),
        4 => "[a-z ]{1,6}".prop_map(Op::Text),
        1 => "[a-z]{1,4}".prop_map(Op::Think),
        3 => (0u8..4).prop_map(Op::ToolStart),
        3 => (0u8..4, any::<bool>()).prop_map(|(i, ok)| Op::ToolInput(i, ok)),
        4 => (0u8..5, any::<bool>()).prop_map(|(r, u)| Op::Stop(r, u)),
        4 => (0u8..4, any::<bool>()).prop_map(|(i, e)| Op::ToolDone(i, e)),
        2 => (0u8..5).prop_map(Op::Fail),
        1 => Just(Op::Late),
    ]
}

fn call(i: u8) -> String {
    format!("c{i}")
}

fn stop_reason(n: u8) -> StopReason {
    [
        StopReason::EndTurn,
        StopReason::ToolUse,
        StopReason::MaxTokens,
        StopReason::Refusal,
        StopReason::PauseTurn,
    ][usize::from(n % 5)]
}

fn failure(n: u8) -> TurnError {
    let errors = [
        LlmError::Network,
        LlmError::Auth,
        LlmError::Timeout,
        LlmError::Server(500),
        LlmError::ContextOverflow,
    ];
    TurnError::from_llm(&errors[usize::from(n % 5)])
}

fn turn(s: &mut State, gen_offset: u64, step: TurnStep) -> Vec<AiEvent> {
    let gen = s.gen().wrapping_sub(gen_offset);
    reduce(
        s,
        Step::Turn {
            gen,
            at_ms: 1,
            step,
        },
    )
}

fn apply(s: &mut State, op: &Op) -> Vec<AiEvent> {
    let control = |s: &mut State, c| reduce(s, Step::Control { at_ms: 1, op: c });
    match op {
        Op::Begin => {
            let input = crate::state::UserInput {
                text: "q".into(),
                refs: vec![],
            };
            control(
                s,
                Control::Begin {
                    input,
                    endpoint: endpoint(),
                },
            )
        }
        Op::Retry => control(
            s,
            Control::Retry {
                endpoint: endpoint(),
            },
        ),
        Op::Continue => control(
            s,
            Control::ContinueSteps {
                endpoint: endpoint(),
            },
        ),
        Op::Abort => control(s, Control::Abort),
        Op::Close => control(s, Control::Close),
        Op::Reset => control(s, Control::Reset),
        Op::Sent(with_user) => {
            let user = with_user.then(|| user_message("u"));
            turn(s, 0, TurnStep::Sent { user })
        }
        Op::Consent(ask) => turn(
            s,
            0,
            if *ask {
                consent_needed()
            } else {
                TurnStep::ConsentGiven
            },
        ),
        Op::Text(t) => turn(s, 0, TurnStep::Model(StreamEvent::TextDelta(t.clone()))),
        Op::Think(t) => turn(s, 0, TurnStep::Model(StreamEvent::ThinkingDelta(t.clone()))),
        Op::ToolStart(i) => turn(
            s,
            0,
            TurnStep::Model(StreamEvent::ToolCallStart {
                id: call(*i),
                name: "t".into(),
            }),
        ),
        Op::ToolInput(i, ok) => {
            let json_fragment = if *ok { "{}" } else { "{\"a\"" }.to_owned();
            turn(
                s,
                0,
                TurnStep::Model(StreamEvent::ToolCallInputDelta {
                    id: call(*i),
                    json_fragment,
                }),
            )
        }
        Op::Stop(r, usage) => {
            let usage = usage.then(|| serux_llm::Usage {
                input_tokens: 30_000,
                output_tokens: 1,
                cache_read_tokens: 0,
            });
            turn(
                s,
                0,
                TurnStep::Model(StreamEvent::Stop {
                    reason: stop_reason(*r),
                    usage,
                    refusal: None,
                }),
            )
        }
        Op::ToolDone(i, is_error) => turn(
            s,
            0,
            TurnStep::ToolDone {
                call_id: call(*i),
                content: Redacted::fixed("r"),
                is_error: *is_error,
            },
        ),
        Op::Fail(n) => turn(s, 0, TurnStep::Fail(failure(*n))),
        Op::Late => turn(s, 1, TurnStep::Model(StreamEvent::TextDelta("late".into()))),
    }
}

fn tool_ids(blocks: &[ContentBlock]) -> Vec<&str> {
    blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::ToolCall { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect()
}

fn result_ids(blocks: &[ContentBlock]) -> Vec<&str> {
    blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::ToolResult { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect()
}

/// Invariant 1: every call has its result in the next user message, and back.
fn check_pairs(s: &State) -> Result<(), TestCaseError> {
    let history = s.history().snapshot();
    for (i, message) in history.iter().enumerate() {
        let calls = tool_ids(&message.blocks);
        let results = result_ids(&message.blocks);
        let is_open_tail = i + 1 == history.len() && s.phase() == Phase::RunningTools;
        if message.role == Role::Assistant && !calls.is_empty() && !is_open_tail {
            let next = history.get(i + 1);
            prop_assert!(
                next.is_some_and(|n| n.role == Role::User && result_ids(&n.blocks) == calls)
            );
        }
        if !results.is_empty() {
            let before = i.checked_sub(1).map(|j| &history[j]);
            prop_assert!(
                before.is_some_and(|b| b.role == Role::Assistant && tool_ids(&b.blocks) == results)
            );
        }
    }
    Ok(())
}

/// Invariants 2 and 3: nothing interrupted or half received is in the history.
fn check_complete_only(s: &State) -> Result<(), TestCaseError> {
    let text_items: Vec<&str> = s
        .items()
        .iter()
        .filter_map(|i| match i {
            Item::Assistant {
                text,
                interrupted: false,
                ..
            } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    for message in s
        .history()
        .snapshot()
        .iter()
        .filter(|m| m.role == Role::Assistant)
    {
        for block in &message.blocks {
            if let ContentBlock::Text(t) = block {
                prop_assert!(text_items.contains(&t.as_str()));
            }
            if let ContentBlock::ToolCall { id, .. } = block {
                let item = s
                    .items()
                    .iter()
                    .find(|i| matches!(i, Item::ToolCall { call_id, .. } if call_id == id));
                let settled = item.is_some_and(|i| {
                    !matches!(
                        i,
                        Item::ToolCall {
                            state: ToolState::Generating,
                            ..
                        }
                    )
                });
                prop_assert!(settled);
            }
        }
    }
    Ok(())
}

/// The turn is over: nothing of it may linger.
fn check_settled(s: &State) -> Result<(), TestCaseError> {
    if !s.phase().is_active() {
        prop_assert!(s.draft.is_empty() && s.slots.is_empty());
        let lingering = s.items().iter().any(|i| {
            matches!(
                i,
                Item::ToolCall {
                    state: ToolState::Generating | ToolState::Running,
                    ..
                }
            )
        });
        prop_assert!(!lingering);
    }
    if s.phase() != Phase::Streaming {
        prop_assert!(s.draft.is_empty());
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn invariants_hold_for_any_step_sequence(ops in prop::collection::vec(op(), 1..80)) {
        let mut s = State::new("thor-a");
        let mut last_seq = 0;
        for op in &ops {
            for event in apply(&mut s, op) {
                prop_assert_eq!(event.seq, last_seq + 1);
                last_seq = event.seq;
            }
            check_pairs(&s)?;
            check_complete_only(&s)?;
            check_settled(&s)?;
            prop_assert_eq!(s.seq(), last_seq);
        }
    }

    #[test]
    fn invariants_a_stop_at_any_point_leaves_a_settled_conversation(
        ops in prop::collection::vec(op(), 0..40)
    ) {
        let mut s = State::new("thor-a");
        for op in &ops {
            apply(&mut s, op);
        }
        apply(&mut s, &Op::Abort);
        prop_assert!(!s.phase().is_active());
        prop_assert!(s.slots.is_empty() && s.draft.is_empty());
        check_pairs(&s)?;
    }
}
