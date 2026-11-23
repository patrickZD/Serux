//! Helpers shared by the unit tests and the property tests.

use serux_llm::{
    ContentBlock, Redacted, RefusalDetails, Role, StopReason, StreamEvent, Usage, WireMessage,
};

use crate::events::{AiEvent, EventBody, Preview, TurnError};
use crate::reduce::reduce;
use crate::state::{Control, EndpointRef, State, Step, TurnStep, UserInput};

pub fn endpoint() -> EndpointRef {
    EndpointRef {
        id: "main".into(),
        name: "Main".into(),
        model: "m1".into(),
        context_tokens: 32768,
    }
}

pub fn control(s: &mut State, op: Control) -> Vec<AiEvent> {
    reduce(s, Step::Control { at_ms: 0, op })
}

pub fn begin(s: &mut State, text: &str) -> Vec<AiEvent> {
    let input = UserInput {
        text: text.into(),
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

/// A step of the running turn, with the current code.
pub fn turn(s: &mut State, step: TurnStep) -> Vec<AiEvent> {
    turn_at(s, 0, step)
}

pub fn turn_at(s: &mut State, at_ms: u64, step: TurnStep) -> Vec<AiEvent> {
    let gen = s.gen();
    reduce(s, Step::Turn { gen, at_ms, step })
}

pub fn user_message(text: &'static str) -> WireMessage {
    WireMessage {
        role: Role::User,
        blocks: vec![ContentBlock::Text(Redacted::fixed(text))],
    }
}

pub fn sent(s: &mut State) -> Vec<AiEvent> {
    turn(
        s,
        TurnStep::Sent {
            user: Some(user_message("hello")),
        },
    )
}

pub fn model(s: &mut State, event: StreamEvent) -> Vec<AiEvent> {
    turn(s, TurnStep::Model(event))
}

pub fn text(s: &mut State, t: &str) -> Vec<AiEvent> {
    model(s, StreamEvent::TextDelta(t.into()))
}

pub fn stop(s: &mut State, reason: StopReason, input_tokens: u64) -> Vec<AiEvent> {
    model(
        s,
        StreamEvent::Stop {
            reason,
            usage: Some(Usage {
                input_tokens,
                output_tokens: 1,
                cache_read_tokens: 0,
            }),
            refusal: None,
        },
    )
}

/// A refusal stop that carries `details` from the endpoint.
pub fn refuse(s: &mut State, details: RefusalDetails) -> Vec<AiEvent> {
    model(
        s,
        StreamEvent::Stop {
            reason: StopReason::Refusal,
            usage: None,
            refusal: Some(details),
        },
    )
}

pub fn tool_call(s: &mut State, id: &str, input: &str) {
    model(
        s,
        StreamEvent::ToolCallStart {
            id: id.into(),
            name: "list_connections".into(),
        },
    );
    model(
        s,
        StreamEvent::ToolCallInputDelta {
            id: id.into(),
            json_fragment: input.into(),
        },
    );
}

pub fn tool_done(s: &mut State, id: &str) -> Vec<AiEvent> {
    turn(
        s,
        TurnStep::ToolDone {
            call_id: id.into(),
            content: Redacted::fixed("ok"),
            is_error: false,
            summary: String::new(),
        },
    )
}

pub fn fail(s: &mut State, error: TurnError) -> Vec<AiEvent> {
    turn(s, TurnStep::Fail(error))
}

pub fn consent_needed() -> TurnStep {
    TurnStep::AwaitConsent {
        request_id: "consent-1".into(),
        device: Some("thor-a".into()),
        endpoint_id: "main".into(),
        endpoint_name: "Main".into(),
        preview: Preview {
            text: "x".into(),
            bytes: 1,
            truncated: false,
        },
    }
}

pub fn bodies(events: &[AiEvent]) -> Vec<&EventBody> {
    events.iter().map(|e| &e.body).collect()
}

/// A turn that reached `Streaming` with one user message in the history.
pub fn streaming() -> State {
    let mut s = State::new("thor-a");
    begin(&mut s, "hi");
    sent(&mut s);
    s
}
