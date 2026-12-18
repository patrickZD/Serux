//! Table-driven tests of `reduce`: every step, and late steps ignored.

use serux_llm::{ContentBlock, LlmError, Opaque, RefusalDetails, Role, StopReason, StreamEvent};

use crate::events::AiEvent;

use crate::budget::MAX_AGENT_STEPS;
use crate::events::{ErrorKind, EventBody, Item, NoticeKind, ToolState, TurnError};
use crate::reduce::{reduce, STOPPED_TOOL_TEXT};
use crate::state::{Control, Phase, State, Step, TurnStep};
use crate::testkit::*;

fn net_error() -> TurnError {
    TurnError::from_llm(&LlmError::Network)
}

fn last_notice(s: &State) -> Option<NoticeKind> {
    s.items().iter().rev().find_map(|i| match i {
        Item::Notice { notice, .. } => Some(*notice),
        _ => None,
    })
}

#[test]
fn reduce_begin_starts_the_turn_and_shows_the_user_item() {
    let mut s = State::new("thor-a");
    let events = begin(&mut s, "why does boot hang");
    assert_eq!(s.phase(), Phase::Preparing);
    assert_eq!(s.turn(), 1);
    assert!(matches!(
        bodies(&events)[0],
        EventBody::TurnStarted { turn: 1, .. }
    ));
    assert!(matches!(
        bodies(&events)[1],
        EventBody::ItemCompleted {
            item: Item::User { .. }
        }
    ));
    assert_eq!(events.iter().map(|e| e.seq).collect::<Vec<_>>(), [1, 2]);
    assert!(s.unsent().is_some());
}

#[test]
fn reduce_begin_while_a_turn_runs_changes_nothing() {
    let mut s = streaming();
    let before = (s.seq(), s.items().len(), s.gen());
    assert!(begin(&mut s, "second").is_empty());
    assert_eq!((s.seq(), s.items().len(), s.gen()), before);
}

// ADR-0048: there is no confirmation step. A turn goes from `Preparing`
// straight to `Streaming`, and no event or phase mentions consent.
#[test]
fn reduce_a_turn_goes_from_preparing_straight_to_streaming_without_a_consent_step() {
    let mut s = State::new("thor-a");
    let mut all = begin(&mut s, "hi");
    assert_eq!(s.phase(), Phase::Preparing);
    all.extend(sent(&mut s));
    assert_eq!(s.phase(), Phase::Streaming);
    let json = serde_json::to_string(&all).unwrap();
    assert!(!json.contains("consent"), "{json}");
    assert!(!serde_json::to_string(&s.phase())
        .unwrap()
        .contains("consent"));
}

#[test]
fn reduce_a_text_answer_streams_then_completes_into_the_history() {
    let mut s = streaming();
    let start = text(&mut s, "The ");
    assert!(matches!(
        bodies(&start)[0],
        EventBody::ItemStarted {
            item: Item::Assistant { .. }
        }
    ));
    assert!(matches!(bodies(&start)[1], EventBody::ItemDelta { .. }));
    let more = text(&mut s, "port");
    assert_eq!(more.len(), 1, "a second delta only adds a delta");
    let end = turn_at(
        &mut s,
        250,
        TurnStep::Model(StreamEvent::Stop {
            reason: StopReason::EndTurn,
            usage: None,
            refusal: None,
        }),
    );
    assert!(matches!(
        bodies(&end)[0],
        EventBody::ItemCompleted {
            item: Item::Assistant {
                interrupted: false,
                ..
            }
        }
    ));
    // §4.9.18: SuggestionsChanged is emitted before TurnCompleted.
    assert!(matches!(
        bodies(&end)[1],
        EventBody::SuggestionsChanged { .. }
    ));
    assert!(matches!(
        bodies(&end)[2],
        EventBody::TurnCompleted {
            elapsed_ms: 250,
            ..
        }
    ));
    assert_eq!(s.phase(), Phase::Idle);
    assert_eq!(s.history().len(), 2);
    assert!(s.take_response().is_some());
}

#[test]
fn reduce_thinking_and_text_are_separate_items_and_the_signed_block_is_kept() {
    let mut s = streaming();
    model(&mut s, StreamEvent::ThinkingDelta("hm".into()));
    model(
        &mut s,
        StreamEvent::OpaqueBlock(Opaque::for_tests(serde_json::json!({"type": "thinking"}))),
    );
    text(&mut s, "answer");
    stop(&mut s, StopReason::EndTurn, 10);
    let kinds: Vec<_> = s
        .items()
        .iter()
        .map(|i| matches!(i, Item::Reasoning { .. }))
        .collect();
    assert_eq!(kinds, [false, true, false]);
    let snap = s.history().snapshot();
    let blocks = &snap[1].blocks;
    assert!(matches!(blocks[0], ContentBlock::Opaque(_)));
    assert!(matches!(blocks[1], ContentBlock::Text(_)));
}

// Maintainer 2026-12-05: the thinking is recorded for display, in the order it was shown. It is
// text only; the signed block stays out of the record (DESIGN.md 4.9.10).
#[test]
fn reduce_the_in_line_records_the_thinking_text_before_the_answer_and_no_signed_block() {
    let mut s = streaming();
    model(&mut s, StreamEvent::ThinkingDelta("look at ".into()));
    model(&mut s, StreamEvent::ThinkingDelta("the log".into()));
    model(
        &mut s,
        StreamEvent::OpaqueBlock(Opaque::for_tests(serde_json::json!({"type": "thinking"}))),
    );
    text(&mut s, "answer");
    stop(&mut s, StopReason::EndTurn, 10);

    let body = s.take_response().expect("an in line");

    let blocks = body["content"].as_array().expect("blocks");
    assert_eq!(blocks.len(), 2, "{body}");
    assert_eq!(blocks[0]["type"], "thinking");
    assert_eq!(blocks[0]["text"], "look at the log");
    assert_eq!(blocks[1]["type"], "text");
}

#[test]
fn reduce_a_very_long_thinking_is_cut_at_a_character_boundary_and_says_so() {
    let mut s = streaming();
    let long = "思".repeat(crate::assistant::THINKING_RECORD_MAX_BYTES);
    model(&mut s, StreamEvent::ThinkingDelta(long));
    text(&mut s, "answer");
    stop(&mut s, StopReason::EndTurn, 10);

    let body = s.take_response().expect("an in line");

    let kept = body["content"][0]["text"].as_str().expect("text");
    assert!(
        kept.ends_with("…（已截断）"),
        "{}",
        &kept[kept.len() - 20..]
    );
    assert!(kept.len() <= crate::assistant::THINKING_RECORD_MAX_BYTES + 32);
}

#[test]
fn reduce_a_failure_mid_stream_keeps_the_text_shown_and_drops_the_message() {
    let mut s = streaming();
    text(&mut s, "half an ans");
    tool_call(&mut s, "c1", "{\"a\":");
    let events = fail(&mut s, net_error());
    assert_eq!(s.history().len(), 1, "only the user message");
    assert!(s.items().iter().any(|i| matches!(
        i,
        Item::Assistant {
            interrupted: true,
            ..
        }
    )));
    assert!(s.items().iter().any(|i| matches!(
        i,
        Item::ToolCall {
            state: ToolState::Failed,
            ..
        }
    )));
    assert!(matches!(
        bodies(&events).last(),
        Some(EventBody::TurnFailed { .. })
    ));
    assert!(s.can_retry());
}

#[test]
fn reduce_retry_depends_on_the_error() {
    let cases = [
        (LlmError::Network, true),
        (
            LlmError::RateLimited {
                retry_after_s: None,
            },
            true,
        ),
        (LlmError::Server(500), true),
        (LlmError::Auth, false),
        (LlmError::InvalidRequest, false),
        (LlmError::ContextOverflow, false),
    ];
    for (error, retryable) in cases {
        let mut s = streaming();
        fail(&mut s, TurnError::from_llm(&error));
        assert_eq!(s.can_retry(), retryable, "{error:?}");
    }
}

#[test]
fn reduce_retry_after_a_failed_preparation_starts_from_the_typed_text() {
    let mut s = State::new("thor-a");
    begin(&mut s, "hi");
    fail(
        &mut s,
        TurnError::new(ErrorKind::Redaction, true, "redaction failed"),
    );
    assert!(s.unsent().is_some());
    control(
        &mut s,
        Control::Retry {
            endpoint: endpoint(),
        },
    );
    assert_eq!((s.phase(), s.turn()), (Phase::Preparing, 2));
    assert!(s.unsent().is_some());
}

#[test]
fn reduce_retry_after_a_stream_failure_resends_the_history_not_the_text() {
    let mut s = streaming();
    fail(&mut s, net_error());
    control(
        &mut s,
        Control::Retry {
            endpoint: endpoint(),
        },
    );
    assert!(s.unsent().is_none());
    assert_eq!(s.history().len(), 1, "the user message is not added again");
}

#[test]
fn reduce_retry_without_a_retryable_failure_is_ignored() {
    let mut s = State::new("thor-a");
    assert!(control(
        &mut s,
        Control::Retry {
            endpoint: endpoint()
        }
    )
    .is_empty());
    let mut s = streaming();
    fail(&mut s, TurnError::from_llm(&LlmError::Auth));
    assert!(control(
        &mut s,
        Control::Retry {
            endpoint: endpoint()
        }
    )
    .is_empty());
}

#[test]
fn reduce_a_refusal_fails_the_turn_without_a_history_entry() {
    let mut s = streaming();
    text(&mut s, "I can't");
    let events = stop(&mut s, StopReason::Refusal, 5);
    assert!(
        matches!(bodies(&events).last(), Some(EventBody::TurnFailed { error, .. }) if error.kind == ErrorKind::Refused && !error.retryable)
    );
    assert_eq!(s.history().len(), 1);
}

fn failure(events: &[AiEvent]) -> TurnError {
    match bodies(events).last() {
        Some(EventBody::TurnFailed { error, .. }) => error.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn reduce_a_refusal_passes_the_category_and_explanation_to_the_turn_error() {
    let mut s = streaming();
    let events = refuse(
        &mut s,
        RefusalDetails {
            category: Some("cyber".into()),
            explanation: Some("declined".into()),
        },
    );

    let error = failure(&events);

    assert_eq!(error.kind, ErrorKind::Refused);
    assert_eq!(error.category.as_deref(), Some("cyber"));
    assert_eq!(error.explanation.as_deref(), Some("declined"));
    // The message stays the fixed sentence; the provider's text is a separate field.
    assert_eq!(error.message, "the model declined to answer");
}

#[test]
fn reduce_a_refusal_without_details_has_no_category_or_explanation() {
    let mut s = streaming();
    let error = failure(&stop(&mut s, StopReason::Refusal, 5));

    assert_eq!((error.category, error.explanation), (None, None));
}

#[test]
fn a_turn_error_serializes_category_and_explanation_in_camel_case() {
    let mut error = TurnError::new(ErrorKind::Refused, false, "x");
    error.category = Some("cyber".into());
    error.explanation = Some("declined".into());

    let json = serde_json::to_value(&error).expect("json");

    assert_eq!(json["category"], "cyber");
    assert_eq!(json["explanation"], "declined");
}

#[test]
fn reduce_max_tokens_completes_with_the_reason() {
    let mut s = streaming();
    text(&mut s, "cut");
    let events = stop(&mut s, StopReason::MaxTokens, 5);
    assert!(
        matches!(bodies(&events).last(), Some(EventBody::TurnCompleted { stop_reason, .. }) if stop_reason == "max_tokens")
    );
}

#[test]
fn reduce_max_tokens_leaves_a_notice_after_the_cut_off_answer() {
    let mut s = streaming();
    text(&mut s, "cut");
    stop(&mut s, StopReason::MaxTokens, 5);
    assert_eq!(last_notice(&s), Some(NoticeKind::OutputLimit));
    assert_eq!(s.phase(), Phase::Idle);
}

#[test]
fn reduce_an_answer_that_ended_normally_has_no_output_limit_notice() {
    let mut s = streaming();
    text(&mut s, "done");
    stop(&mut s, StopReason::EndTurn, 5);
    assert_eq!(last_notice(&s), None);
}

#[test]
fn reduce_stop_ends_the_turn_in_every_active_phase() {
    for prep in [0, 1, 2] {
        let mut s = State::new("thor-a");
        begin(&mut s, "hi");
        if prep >= 1 {
            sent(&mut s);
        }
        if prep >= 2 {
            text(&mut s, "partial");
        }
        let events = control(&mut s, Control::Abort);
        assert_eq!(s.phase(), Phase::Idle, "{prep}");
        assert!(matches!(
            bodies(&events).last(),
            Some(EventBody::TurnStopped { turn: 1 })
        ));
        assert_eq!(last_notice(&s), Some(NoticeKind::Stopped));
        assert!(!s.can_retry());
    }
}

#[test]
fn reduce_steps_of_a_stopped_turn_are_ignored() {
    let mut s = streaming();
    let old = s.gen();
    control(&mut s, Control::Abort);
    let seq = s.seq();
    let late = reduce(
        &mut s,
        Step::Turn {
            gen: old,
            at_ms: 1,
            step: TurnStep::Model(StreamEvent::TextDelta("late".into())),
        },
    );
    assert!(late.is_empty());
    assert_eq!(s.seq(), seq);
    assert!(!s
        .items()
        .iter()
        .any(|i| matches!(i, Item::Assistant { text, .. } if text == "late")));
}

#[test]
fn reduce_steps_with_a_wrong_code_or_in_the_wrong_phase_are_ignored() {
    let mut s = State::new("thor-a");
    begin(&mut s, "hi");
    let wrong = s.gen() + 7;
    assert!(reduce(
        &mut s,
        Step::Turn {
            gen: wrong,
            at_ms: 0,
            step: TurnStep::Sent { user: None }
        }
    )
    .is_empty());
    assert!(
        model(&mut s, StreamEvent::TextDelta("x".into())).is_empty(),
        "not streaming yet"
    );
    assert!(tool_done(&mut s, "c1").is_empty());
}

#[test]
fn reduce_a_tool_turn_returns_all_results_in_one_message_then_asks_again() {
    let mut s = streaming();
    tool_call(&mut s, "c1", "{}");
    tool_call(&mut s, "c2", "{\"x\":1}");
    stop(&mut s, StopReason::ToolUse, 20);
    assert_eq!(s.phase(), Phase::RunningTools);
    assert_eq!(s.tools_to_run().len(), 2);
    tool_done(&mut s, "c2");
    assert_eq!(s.phase(), Phase::RunningTools);
    tool_done(&mut s, "c1");
    assert_eq!(s.phase(), Phase::Preparing);
    let snap = s.history().snapshot();
    assert_eq!(snap.len(), 3);
    let ids: Vec<_> = snap[2]
        .blocks
        .iter()
        .map(|b| match b {
            ContentBlock::ToolResult { id, .. } => id.clone(),
            _ => String::new(),
        })
        .collect();
    assert_eq!(ids, ["c1", "c2"], "results follow the order of the calls");
    assert_eq!(snap[2].role, Role::User);
}

#[test]
fn reduce_unreadable_tool_arguments_get_an_error_result_without_running() {
    let mut s = streaming();
    tool_call(&mut s, "c1", "{\"a\":");
    stop(&mut s, StopReason::ToolUse, 20);
    assert!(s.tools_to_run().is_empty());
    assert_eq!(s.phase(), Phase::Preparing);
    let snap = s.history().snapshot();
    assert!(matches!(
        &snap[2].blocks[0],
        ContentBlock::ToolResult { is_error: true, .. }
    ));
}

#[test]
fn reduce_stopping_during_tools_answers_every_call() {
    let mut s = streaming();
    tool_call(&mut s, "c1", "{}");
    tool_call(&mut s, "c2", "{}");
    stop(&mut s, StopReason::ToolUse, 20);
    tool_done(&mut s, "c1");
    control(&mut s, Control::Abort);
    let snap = s.history().snapshot();
    assert_eq!(snap.len(), 3);
    match (&snap[2].blocks[0], &snap[2].blocks[1]) {
        (
            ContentBlock::ToolResult {
                content: a,
                is_error: false,
                ..
            },
            ContentBlock::ToolResult {
                content: b,
                is_error: true,
                ..
            },
        ) => {
            assert_eq!(a.as_str(), "ok", "a finished result is kept");
            assert_eq!(b.as_str(), STOPPED_TOOL_TEXT);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn reduce_the_step_limit_pauses_and_continue_starts_the_count_again() {
    let mut s = streaming();
    for round in 0..MAX_AGENT_STEPS {
        tool_call(&mut s, &format!("c{round}"), "{}");
        stop(&mut s, StopReason::ToolUse, 20);
        let events = tool_done(&mut s, &format!("c{round}"));
        if round + 1 < MAX_AGENT_STEPS {
            turn(&mut s, TurnStep::Sent { user: None });
        } else {
            assert!(matches!(
                bodies(&events).last(),
                Some(EventBody::StepLimit {
                    steps: MAX_AGENT_STEPS,
                    ..
                })
            ));
        }
    }
    assert_eq!(s.phase(), Phase::PausedAtStepLimit);
    assert!(control(
        &mut s,
        Control::Retry {
            endpoint: endpoint()
        }
    )
    .is_empty());
    control(
        &mut s,
        Control::ContinueSteps {
            endpoint: endpoint(),
        },
    );
    assert_eq!(s.phase(), Phase::Preparing);
    assert_eq!(control(&mut s, Control::Abort).len(), 2);
}

#[test]
fn reduce_context_near_is_noted_once_per_crossing() {
    let mut s = streaming();
    text(&mut s, "a");
    stop(&mut s, StopReason::EndTurn, 26_300);
    let near = |s: &State| {
        s.items()
            .iter()
            .filter(|i| {
                matches!(
                    i,
                    Item::Notice {
                        notice: NoticeKind::ContextNear,
                        ..
                    }
                )
            })
            .count()
    };
    assert_eq!(near(&s), 1);
    begin(&mut s, "again");
    sent(&mut s);
    text(&mut s, "b");
    stop(&mut s, StopReason::EndTurn, 27_000);
    assert_eq!(near(&s), 1, "still above, no second notice");
}

#[test]
fn reduce_a_compaction_block_is_noted() {
    let mut s = streaming();
    model(
        &mut s,
        StreamEvent::OpaqueBlock(Opaque::for_tests(serde_json::json!({"type": "compaction"}))),
    );
    assert_eq!(last_notice(&s), Some(NoticeKind::Compacted));
}

#[test]
fn reduce_new_starts_over_under_a_new_conversation_id() {
    let mut s = streaming();
    text(&mut s, "half");
    control(&mut s, Control::Abort);
    let events = control(&mut s, Control::Reset { id: "c2".into() });
    assert!(matches!(bodies(&events)[0], EventBody::Reset));
    assert_eq!(
        events[0].conversation, "thor-a",
        "Reset still carries the old id"
    );
    assert_eq!(events[1].conversation, "c2");
    assert!(matches!(
        bodies(&events)[1],
        EventBody::ConversationChanged { id } if id == "c2"
    ));
    assert!(!s.opened());
    assert_eq!(
        (s.phase(), s.items().len(), s.history().len()),
        (Phase::Idle, 0, 0)
    );
}

#[test]
fn reduce_switching_endpoint_adds_a_notice_and_only_when_idle() {
    let mut s = State::new("thor-a");
    control(
        &mut s,
        Control::Switched {
            endpoint: endpoint(),
        },
    );
    assert_eq!(last_notice(&s), Some(NoticeKind::Switched));
    let mut busy = streaming();
    assert!(control(
        &mut busy,
        Control::Switched {
            endpoint: endpoint()
        }
    )
    .is_empty());
}

// Maintainer 2026-11-29: picking another model did nothing on screen. The window learns the
// endpoint only from a snapshot, and a switch that keeps the conversation (ADR-0060) sends no
// snapshot, so the picker kept the old model. The switch now says which endpoint is in use.
#[test]
fn reduce_switching_endpoint_tells_the_window_which_one_is_in_use() {
    let mut s = State::new("thor-a");
    let events = control(
        &mut s,
        Control::Switched {
            endpoint: endpoint(),
        },
    );
    let to = events.iter().find_map(|e| match &e.body {
        EventBody::EndpointChanged { endpoint } => Some(endpoint.id.clone()),
        _ => None,
    });
    assert_eq!(to.as_deref(), Some("main"));
}

#[test]
fn reduce_seq_rises_by_one_with_every_event() {
    let mut s = State::new("thor-a");
    let mut all = begin(&mut s, "hi");
    all.extend(sent(&mut s));
    all.extend(text(&mut s, "a"));
    all.extend(text(&mut s, "b"));
    all.extend(stop(&mut s, StopReason::EndTurn, 1));
    let seqs: Vec<_> = all.iter().map(|e| e.seq).collect();
    assert_eq!(seqs, (1..=seqs.len() as u64).collect::<Vec<_>>());
}

#[test]
fn reduce_opening_the_files_sets_the_id_once_and_new_clears_it() {
    let mut s = State::new("c1");
    begin(&mut s, "hi");
    assert!(!s.opened());
    let events = turn(&mut s, TurnStep::Opened { id: "c1x".into() });
    assert!(s.opened());
    assert_eq!(s.conversation(), "c1x");
    assert!(matches!(
        bodies(&events)[0],
        EventBody::ConversationChanged { id } if id == "c1x"
    ));
    assert_eq!(events[0].conversation, "c1x");
    // A late step after the turn ended changes nothing.
    control(&mut s, Control::Abort);
    assert!(turn(&mut s, TurnStep::Opened { id: "zz".into() }).is_empty());
    control(&mut s, Control::Reset { id: "c2".into() });
    assert!(!s.opened());
}

// T181, AC-219: 14650 tokens against a limit of 1,000,000 is 1.5%, never a
// warning. Each case is a way the limit could have been the wrong one.
fn big() -> crate::state::EndpointRef {
    crate::state::EndpointRef {
        context_tokens: 1_000_000,
        ..endpoint()
    }
}

fn near_notices(s: &State) -> usize {
    s.items()
        .iter()
        .filter(|i| {
            matches!(
                i,
                Item::Notice {
                    notice: NoticeKind::ContextNear,
                    ..
                }
            )
        })
        .count()
}

fn begin_on(s: &mut State, endpoint: crate::state::EndpointRef) {
    use crate::state::UserInput;
    control(
        s,
        Control::Begin {
            input: UserInput {
                text: "hi".into(),
                refs: vec![],
                confirmed_images: vec![],
                skill: None,
            },
            endpoint,
        },
    );
    sent(s);
}

#[test]
fn context_near_a_new_conversation_on_a_1m_endpoint_does_not_warn_at_14650() {
    let mut s = State::new("thor-a");
    begin_on(&mut s, big());
    text(&mut s, "a");
    stop(&mut s, StopReason::EndTurn, 14_650);
    assert_eq!(s.meter().limit(), 1_000_000);
    assert_eq!(near_notices(&s), 0);
}

#[test]
fn context_near_a_switch_to_a_1m_endpoint_takes_the_new_limit() {
    let mut s = State::new("thor-a");
    control(&mut s, Control::Switched { endpoint: big() });
    assert_eq!(s.meter().limit(), 1_000_000);
    begin_on(&mut s, big());
    text(&mut s, "a");
    stop(&mut s, StopReason::EndTurn, 14_650);
    assert_eq!(near_notices(&s), 0);
}

#[test]
fn context_near_a_second_turn_keeps_the_limit_and_the_count_does_not_pile_up() {
    let mut s = State::new("thor-a");
    begin_on(&mut s, big());
    text(&mut s, "a");
    stop(&mut s, StopReason::EndTurn, 7_000);
    begin_on(&mut s, big());
    text(&mut s, "b");
    stop(&mut s, StopReason::EndTurn, 14_650);
    // The meter is the report of the last response plus what came after it, not
    // a running sum of every report.
    assert!(s.meter().used() < 20_000, "used {}", s.meter().used());
    assert_eq!(near_notices(&s), 0);
}

#[test]
fn reduce_a_lower_step_limit_pauses_earlier() {
    let mut s = streaming();
    s.max_steps = crate::budget::ASIDE_MAX_STEPS;
    for round in 0..crate::budget::ASIDE_MAX_STEPS {
        tool_call(&mut s, &format!("c{round}"), "{}");
        stop(&mut s, StopReason::ToolUse, 20);
        tool_done(&mut s, &format!("c{round}"));
        if round + 1 < crate::budget::ASIDE_MAX_STEPS {
            assert_eq!(s.phase(), Phase::Preparing);
            turn(&mut s, TurnStep::Sent { user: None });
        }
    }
    assert_eq!(s.phase(), Phase::PausedAtStepLimit);
}

// T168, AC-44: a command the person ran with the "run" button of a suggestion (observe mode)
// is a row of the task timeline. It happens outside any turn, so it is a control step.
#[test]
fn reduce_a_command_the_person_ran_becomes_a_notice_item_even_when_idle() {
    let mut s = State::new("thor-a");
    let events = control(
        &mut s,
        Control::UserRan {
            text: "uname -a\t0\t412".into(),
        },
    );
    assert_eq!(last_notice(&s), Some(NoticeKind::UserRun));
    assert!(matches!(
        bodies(&events)[0],
        EventBody::ItemCompleted {
            item: Item::Notice {
                notice: NoticeKind::UserRun,
                ..
            }
        }
    ));
    assert_eq!(s.phase(), Phase::Idle);
}

#[test]
fn reduce_a_command_the_person_ran_while_a_turn_streams_is_shown_too() {
    let mut s = streaming();
    let before = s.phase();
    let events = control(
        &mut s,
        Control::UserRan {
            text: "ip a\t0\t90".into(),
        },
    );
    assert_eq!(last_notice(&s), Some(NoticeKind::UserRun));
    assert_eq!(events.len(), 1);
    assert_eq!(s.phase(), before);
}

/// ADR-0068 L2: after a login tool call completes, the inline password is
/// replaced with `[REDACTED]` in both the slot and the wire history.
#[test]
fn reduce_login_password_is_redacted_after_tool_done() {
    use serux_llm::Redacted;
    let mut s = streaming();
    // Simulate the model emitting a login tool call with an inline password.
    // Cannot use `tool_call` helper: it hardcodes name = "list_connections".
    model(
        &mut s,
        StreamEvent::ToolCallStart {
            id: "toolu_L".into(),
            name: "login".into(),
        },
    );
    model(
        &mut s,
        StreamEvent::ToolCallInputDelta {
            id: "toolu_L".into(),
            json_fragment: r#"{"connection":"com:thor","username":"root","password":"hunter2"}"#
                .into(),
        },
    );
    stop(&mut s, StopReason::ToolUse, 20);
    // The slot should still hold the raw password before tool_done.
    assert_eq!(s.slots[0].input["password"], "hunter2");
    // Complete the tool call.
    turn(
        &mut s,
        TurnStep::ToolDone {
            call_id: "toolu_L".into(),
            content: Redacted::fixed("logged in"),
            is_error: false,
            summary: "ok".into(),
        },
    );
    // The wire history's ToolCall input must be scrubbed.
    let snap = s.history().snapshot();
    let assistant_msg = snap
        .iter()
        .find(|m| m.role == Role::Assistant)
        .expect("assistant message");
    for block in &assistant_msg.blocks {
        if let ContentBlock::ToolCall { input, .. } = block {
            assert_eq!(
                input["password"], "[REDACTED]",
                "RL-03: password must not persist in wire history"
            );
            assert!(!input.to_string().contains("hunter2"));
        }
    }
}

#[test]
fn reduce_stream_retry_discards_partial_items_and_stays_streaming() {
    let mut s = State::new("c1");
    begin(&mut s, "hi");
    sent(&mut s);
    assert_eq!(s.phase(), Phase::Streaming);
    // Model sends some text, then the stream breaks.
    text(&mut s, "partial answer");
    let events = turn(&mut s, TurnStep::StreamRetry { attempt: 1 });
    // Phase stays Streaming for the retry.
    assert_eq!(s.phase(), Phase::Streaming);
    // A stream_retry notice was emitted.
    assert_eq!(last_notice(&s), Some(NoticeKind::StreamRetry));
    // The partial text item was marked as interrupted.
    let interrupted = s.items().iter().any(|i| {
        matches!(
            i,
            Item::Assistant {
                interrupted: true,
                ..
            }
        )
    });
    assert!(interrupted);
    // Events include the notice.
    assert!(events.iter().any(|e| matches!(
        &e.body,
        EventBody::ItemCompleted {
            item: Item::Notice {
                notice: NoticeKind::StreamRetry,
                ..
            }
        }
    )));
}

// DESIGN.md 4.9.18: a resumed conversation shows the follow-ups of its last answer, and the
// tag is not left in the text.
fn resume_data(items: Vec<Item>) -> crate::state::ResumeData {
    crate::state::ResumeData {
        id: "old".into(),
        endpoint: endpoint(),
        history: Vec::new(),
        items,
        times: Vec::new(),
        used_tokens: 0,
        dropped_turns: 0,
        answer_seqs: std::collections::HashMap::new(),
        todos: Vec::new(),
        partial_at: None,
        announce: true,
    }
}

fn answer(item_id: u64, text: &str, interrupted: bool) -> Item {
    Item::Assistant {
        item_id,
        text: text.into(),
        interrupted,
    }
}

#[test]
fn reduce_resume_restores_the_follow_ups_of_the_last_answer_and_strips_the_tag() {
    let mut s = State::new("old");
    let text = "Done.\n<suggested_followups>[\"A?\", \"B?\"]</suggested_followups>";
    let events = control(
        &mut s,
        Control::Resume(Box::new(resume_data(vec![answer(1, text, false)]))),
    );
    assert_eq!(s.suggestions(), ["A?", "B?"]);
    assert!(s
        .items()
        .iter()
        .any(|i| matches!(i, Item::Assistant { text, .. } if text == "Done.")));
    let shown = events.iter().any(|e| {
        matches!(&e.body, EventBody::ItemCompleted { item: Item::Assistant { text, .. } } if text == "Done.")
    });
    assert!(shown, "the window gets the cleaned text");
    assert!(events.iter().any(|e| matches!(
        &e.body,
        EventBody::SuggestionsChanged { suggestions } if suggestions.len() == 2
    )));
}

#[test]
fn reduce_resume_ignores_the_tag_of_an_interrupted_or_earlier_answer() {
    let tagged = "x<suggested_followups>[\"A?\"]</suggested_followups>";
    let mut cut = State::new("old");
    control(
        &mut cut,
        Control::Resume(Box::new(resume_data(vec![answer(1, tagged, true)]))),
    );
    assert!(cut.suggestions().is_empty());

    let mut earlier = State::new("old");
    let items = vec![answer(1, tagged, false), answer(2, "plain", false)];
    control(&mut earlier, Control::Resume(Box::new(resume_data(items))));
    assert!(earlier.suggestions().is_empty());
}
