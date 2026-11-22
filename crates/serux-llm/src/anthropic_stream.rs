//! Maps Anthropic SSE events to [`StreamEvent`] (DESIGN.md section 4.10.1).
//!
//! Pure: no I/O, no clock. The transport (T49c) and the scripted replay both
//! feed it the events an [`SseParser`](crate::sse::SseParser) produced.

use std::collections::HashMap;

use serde_json::Value;

use crate::model::RefusalDetails;
use crate::sse::SseEvent;
use crate::{LlmError, Opaque, StopReason, StreamEvent, Usage};

/// A content block while it is being streamed.
#[derive(Debug)]
enum Block {
    Text,
    ToolUse {
        id: String,
    },
    /// Thinking, redacted thinking, compaction, fallback, or a type this version
    /// does not know. Collected whole and replayed byte for byte (section 4.10).
    Opaque(Value),
}

#[derive(Debug, Default)]
pub(crate) struct StreamMapper {
    blocks: HashMap<u64, Block>,
    usage: Usage,
    stop: Option<StopReason>,
    refusal: Option<RefusalDetails>,
    stopped: bool,
}

impl StreamMapper {
    pub(crate) fn map(&mut self, event: &SseEvent) -> Result<Vec<StreamEvent>, LlmError> {
        let kind = event.event.as_deref().unwrap_or("");
        if kind == "ping" {
            return Ok(Vec::new());
        }
        let body: Value = serde_json::from_str(&event.data)
            .map_err(|_| LlmError::Protocol("sse data is not json"))?;
        match kind {
            "message_start" => self.on_message_start(&body),
            "content_block_start" => self.on_block_start(&body),
            "content_block_delta" => self.on_block_delta(&body),
            "content_block_stop" => self.on_block_stop(&body),
            "message_delta" => self.on_message_delta(&body),
            "message_stop" => self.on_message_stop(),
            "error" => Err(error_from_event(&body)),
            // Unknown event names are ignored so a new one does not break the stream.
            _ => Ok(Vec::new()),
        }
    }

    /// Called when the byte stream ends. Ending before `message_stop` means the
    /// connection was cut, which is not a normal end (RL-09).
    pub(crate) fn finish(&self, parser_has_pending: bool) -> Result<(), LlmError> {
        if self.stopped && !parser_has_pending {
            Ok(())
        } else {
            Err(LlmError::Network)
        }
    }

    fn on_message_start(&mut self, body: &Value) -> Result<Vec<StreamEvent>, LlmError> {
        let usage = &body["message"]["usage"];
        self.usage.input_tokens = usage["input_tokens"].as_u64().unwrap_or(0);
        self.usage.cache_read_tokens = usage["cache_read_input_tokens"].as_u64().unwrap_or(0);
        Ok(Vec::new())
    }

    fn on_block_start(&mut self, body: &Value) -> Result<Vec<StreamEvent>, LlmError> {
        let index = block_index(body)?;
        let block = &body["content_block"];
        let (state, events) = match block["type"].as_str() {
            Some("text") => (Block::Text, Vec::new()),
            Some("tool_use") => {
                let id = str_field(block, "id")?;
                let name = str_field(block, "name")?;
                let start = StreamEvent::ToolCallStart {
                    id: id.clone(),
                    name,
                };
                (Block::ToolUse { id }, vec![start])
            }
            _ => (Block::Opaque(block.clone()), Vec::new()),
        };
        self.blocks.insert(index, state);
        Ok(events)
    }

    fn on_block_delta(&mut self, body: &Value) -> Result<Vec<StreamEvent>, LlmError> {
        let index = block_index(body)?;
        let delta = &body["delta"];
        let block = self
            .blocks
            .get_mut(&index)
            .ok_or(LlmError::Protocol("delta for a block that never started"))?;
        match (block, delta["type"].as_str()) {
            (Block::Text, Some("text_delta")) => {
                Ok(vec![StreamEvent::TextDelta(str_field(delta, "text")?)])
            }
            (Block::ToolUse { id }, Some("input_json_delta")) => {
                Ok(vec![StreamEvent::ToolCallInputDelta {
                    id: id.clone(),
                    json_fragment: str_field(delta, "partial_json")?,
                }])
            }
            (Block::Opaque(raw), _) => Ok(merge_opaque_delta(raw, delta)),
            _ => Err(LlmError::Protocol("delta does not fit its block")),
        }
    }

    fn on_block_stop(&mut self, body: &Value) -> Result<Vec<StreamEvent>, LlmError> {
        let index = block_index(body)?;
        match self.blocks.remove(&index) {
            Some(Block::Opaque(raw)) => {
                Ok(vec![StreamEvent::OpaqueBlock(Opaque::from_response(raw))])
            }
            Some(_) => Ok(Vec::new()),
            None => Err(LlmError::Protocol("stop for a block that never started")),
        }
    }

    fn on_message_delta(&mut self, body: &Value) -> Result<Vec<StreamEvent>, LlmError> {
        if let Some(reason) = body["delta"]["stop_reason"].as_str() {
            let reason = parse_stop_reason(reason)?;
            // Only a refusal carries `stop_details`; the text in it is the
            // provider's, so it is bounded before anything else sees it.
            self.refusal = (reason == StopReason::Refusal)
                .then(|| RefusalDetails::from_wire(&body["delta"]["stop_details"]));
            self.stop = Some(reason);
        }
        if let Some(out) = body["usage"]["output_tokens"].as_u64() {
            self.usage.output_tokens = out;
        }
        Ok(Vec::new())
    }

    fn on_message_stop(&mut self) -> Result<Vec<StreamEvent>, LlmError> {
        let reason = self
            .stop
            .ok_or(LlmError::Protocol("message ended without a stop reason"))?;
        self.stopped = true;
        Ok(vec![StreamEvent::Stop {
            reason,
            usage: Some(self.usage),
            refusal: self.refusal.take(),
        }])
    }
}

fn block_index(body: &Value) -> Result<u64, LlmError> {
    body["index"]
        .as_u64()
        .ok_or(LlmError::Protocol("block event without an index"))
}

fn str_field(value: &Value, key: &'static str) -> Result<String, LlmError> {
    value[key]
        .as_str()
        .map(str::to_owned)
        .ok_or(LlmError::Protocol("missing string field"))
}

fn parse_stop_reason(reason: &str) -> Result<StopReason, LlmError> {
    match reason {
        "end_turn" | "stop_sequence" => Ok(StopReason::EndTurn),
        "tool_use" => Ok(StopReason::ToolUse),
        "max_tokens" => Ok(StopReason::MaxTokens),
        "refusal" => Ok(StopReason::Refusal),
        "pause_turn" => Ok(StopReason::PauseTurn),
        _ => Err(LlmError::Protocol("unknown stop reason")),
    }
}

/// Folds a delta into an opaque block. Thinking text and signatures are known;
/// any other `*_delta` is merged by the same rule, because a block kind this
/// version has never seen must still round-trip: a string field is appended to
/// an existing string, anything else replaces the field. Thinking text is also
/// returned as a display event.
fn merge_opaque_delta(raw: &mut Value, delta: &Value) -> Vec<StreamEvent> {
    let Some(fields) = delta.as_object() else {
        return Vec::new();
    };
    let Some(target) = raw.as_object_mut() else {
        return Vec::new();
    };
    let mut shown = Vec::new();
    for (key, value) in fields.iter().filter(|(k, _)| k.as_str() != "type") {
        match (target.get_mut(key), value.as_str()) {
            (Some(Value::String(existing)), Some(more)) => existing.push_str(more),
            _ => {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    if fields.get("type").and_then(Value::as_str) == Some("thinking_delta") {
        if let Some(text) = fields.get("thinking").and_then(Value::as_str) {
            shown.push(StreamEvent::ThinkingDelta(text.to_owned()));
        }
    }
    shown
}

fn error_from_event(body: &Value) -> LlmError {
    match body["error"]["type"].as_str() {
        Some("overloaded_error") => LlmError::Server(529),
        Some("api_error") => LlmError::Server(500),
        Some("rate_limit_error") => LlmError::RateLimited {
            retry_after_s: None,
        },
        Some("authentication_error" | "permission_error") => LlmError::Auth,
        Some("invalid_request_error") => LlmError::InvalidRequest,
        _ => LlmError::Protocol("error event"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MAX_CATEGORY_CHARS, MAX_EXPLANATION_CHARS};
    use crate::sse::SseParser;

    fn fixture(name: &str) -> Vec<u8> {
        let path = format!(
            "{}/../../tests/fixtures/sse/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read(&path).unwrap_or_else(|e| panic!("fixture {path}: {e}"))
    }

    /// Replays a fixture through the parser and mapper in `chunk`-byte pieces.
    fn replay(name: &str, chunk: usize) -> (Vec<StreamEvent>, Result<(), LlmError>) {
        let bytes = fixture(name);
        let mut parser = SseParser::default();
        let mut mapper = StreamMapper::default();
        let mut out = Vec::new();
        for piece in bytes.chunks(chunk) {
            let events = match parser.push(piece) {
                Ok(events) => events,
                Err(e) => return (out, Err(e)),
            };
            for event in events {
                match mapper.map(&event) {
                    Ok(mut mapped) => out.append(&mut mapped),
                    Err(e) => return (out, Err(e)),
                }
            }
        }
        let end = mapper.finish(parser.has_pending());
        (out, end)
    }

    #[test]
    fn text_stream_gives_deltas_then_one_stop_with_usage() {
        let (events, end) = replay("anthropic-text.txt", usize::MAX);
        assert_eq!(end, Ok(()));
        assert_eq!(
            events,
            vec![
                StreamEvent::TextDelta("The port ".into()),
                StreamEvent::TextDelta("is up.".into()),
                StreamEvent::Stop {
                    reason: StopReason::EndTurn,
                    usage: Some(Usage {
                        input_tokens: 25,
                        output_tokens: 9,
                        cache_read_tokens: 4
                    }),
                    refusal: None,
                },
            ]
        );
    }

    #[test]
    fn the_result_does_not_depend_on_how_the_bytes_are_chunked() {
        for name in [
            "anthropic-text.txt",
            "anthropic-thinking.txt",
            "anthropic-two-tools.txt",
        ] {
            let whole = replay(name, usize::MAX);
            for size in [1, 2, 3, 7, 64] {
                assert_eq!(replay(name, size), whole, "{name} in {size}-byte chunks");
            }
        }
    }

    #[test]
    fn thinking_streams_as_deltas_and_is_kept_whole_with_its_signature() {
        let (events, end) = replay("anthropic-thinking.txt", usize::MAX);
        assert_eq!(end, Ok(()));
        assert_eq!(
            events[0],
            StreamEvent::ThinkingDelta("Check the link ".into())
        );
        assert_eq!(events[1], StreamEvent::ThinkingDelta("state first.".into()));
        let StreamEvent::OpaqueBlock(block) = &events[2] else {
            panic!("{:?}", events[2])
        };
        assert_eq!(
            block.raw(),
            &serde_json::json!({
                "type": "thinking",
                "thinking": "Check the link state first.",
                "signature": "SIG_FIXED"
            })
        );
        assert_eq!(events[3], StreamEvent::TextDelta("Link is down.".into()));
    }

    #[test]
    fn two_tool_calls_keep_their_ids_and_input_fragments() {
        let (events, end) = replay("anthropic-two-tools.txt", usize::MAX);
        assert_eq!(end, Ok(()));
        let starts: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::ToolCallStart { id, name } => Some((id.as_str(), name.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(
            starts,
            vec![("toolu_A", "read_recent"), ("toolu_B", "read_recent")]
        );
        let a: String = events
            .iter()
            .filter_map(|e| match e {
                StreamEvent::ToolCallInputDelta { id, json_fragment } if id == "toolu_A" => {
                    Some(json_fragment.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(a, "{\"lines\": 20}");
        assert!(matches!(
            events.last(),
            Some(StreamEvent::Stop {
                reason: StopReason::ToolUse,
                ..
            })
        ));
    }

    #[test]
    fn max_tokens_and_refusal_are_reported_as_their_own_stop_reasons() {
        let (events, _) = replay("anthropic-max-tokens.txt", usize::MAX);
        assert!(matches!(
            events.last(),
            Some(StreamEvent::Stop {
                reason: StopReason::MaxTokens,
                ..
            })
        ));
        let (events, end) = replay("anthropic-refusal.txt", usize::MAX);
        assert_eq!(end, Ok(()));
        assert!(matches!(
            events.last(),
            Some(StreamEvent::Stop {
                reason: StopReason::Refusal,
                ..
            })
        ));
    }

    #[test]
    fn a_fallback_block_is_kept_unchanged_for_the_next_request() {
        let (events, end) = replay("anthropic-fallback.txt", usize::MAX);
        assert_eq!(end, Ok(()));
        let StreamEvent::OpaqueBlock(block) = &events[0] else {
            panic!("{:?}", events[0])
        };
        assert_eq!(block.raw()["type"], "fallback");
        assert_eq!(block.raw()["to"]["model"], "claude-opus-4-8");
        assert_eq!(events[1], StreamEvent::TextDelta("Done.".into()));
    }

    #[test]
    fn a_stream_cut_off_mid_event_is_a_network_error_not_a_normal_end() {
        let (events, end) = replay("anthropic-cut.txt", usize::MAX);
        assert!(events.is_empty());
        assert_eq!(end, Err(LlmError::Network));
    }

    #[test]
    fn an_overloaded_error_event_maps_to_a_server_error() {
        let (_, end) = replay("anthropic-error.txt", usize::MAX);
        assert_eq!(end, Err(LlmError::Server(529)));
    }

    #[test]
    fn a_delta_for_a_block_that_never_started_is_a_protocol_error() {
        let mut mapper = StreamMapper::default();
        let event = SseEvent {
            event: Some("content_block_delta".into()),
            data: r#"{"type":"content_block_delta","index":3,"delta":{"type":"text_delta","text":"x"}}"#
                .into(),
        };
        assert!(matches!(mapper.map(&event), Err(LlmError::Protocol(_))));
    }

    #[test]
    fn an_unknown_stop_reason_is_a_protocol_error() {
        let mut mapper = StreamMapper::default();
        let delta = SseEvent {
            event: Some("message_delta".into()),
            data: r#"{"type":"message_delta","delta":{"stop_reason":"brand_new"},"usage":{"output_tokens":1}}"#
                .into(),
        };
        assert!(matches!(mapper.map(&delta), Err(LlmError::Protocol(_))));
    }

    #[test]
    fn message_stop_without_any_stop_reason_is_a_protocol_error() {
        let mut mapper = StreamMapper::default();
        let stop = SseEvent {
            event: Some("message_stop".into()),
            data: r#"{"type":"message_stop"}"#.into(),
        };
        assert!(matches!(mapper.map(&stop), Err(LlmError::Protocol(_))));
    }

    fn stop_with(details: &str) -> StreamEvent {
        let mut mapper = StreamMapper::default();
        let delta = format!(
            r#"{{"type":"message_delta","delta":{{"stop_reason":"refusal","stop_details":{details}}},"usage":{{"output_tokens":0}}}}"#
        );
        let sse = |name: &str, body: &str| SseEvent {
            event: Some(name.to_owned()),
            data: body.to_owned(),
        };
        mapper.map(&sse("message_delta", &delta)).expect("delta");
        let mut out = mapper
            .map(&sse("message_stop", r#"{"type":"message_stop"}"#))
            .expect("stop");
        out.pop().expect("a stop event")
    }

    fn refusal_of(event: StreamEvent) -> Option<RefusalDetails> {
        match event {
            StreamEvent::Stop { refusal, .. } => refusal,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_refusal_carries_the_category_and_explanation_from_stop_details() {
        let (events, _) = replay("anthropic-refusal.txt", usize::MAX);

        let refusal = refusal_of(events.last().cloned().expect("stop"));

        assert_eq!(
            refusal,
            Some(RefusalDetails {
                category: Some("cyber".into()),
                explanation: Some("declined".into()),
            })
        );
    }

    #[test]
    fn a_stop_that_is_not_a_refusal_has_no_details() {
        let (events, _) = replay("anthropic-text.txt", usize::MAX);

        assert_eq!(refusal_of(events.last().cloned().expect("stop")), None);
    }

    #[test]
    fn a_refusal_without_stop_details_has_none_and_a_missing_field_stays_missing() {
        let event = stop_with(r#"{"type":"refusal"}"#);

        assert_eq!(refusal_of(event), Some(RefusalDetails::default()));
    }

    #[test]
    fn the_explanation_is_cut_to_the_limit_and_stripped_of_control_characters() {
        let long = format!("a\\u001b[31m{}", "b".repeat(MAX_EXPLANATION_CHARS * 2));
        let event = stop_with(&format!(
            r#"{{"type":"refusal","category":"cyber","explanation":"{long}"}}"#
        ));

        let text = refusal_of(event)
            .and_then(|r| r.explanation)
            .expect("explanation");

        assert_eq!(text.chars().count(), MAX_EXPLANATION_CHARS);
        assert!(!text.chars().any(char::is_control));
        assert!(text.starts_with("a[31m"));
    }

    #[test]
    fn a_category_that_is_not_a_short_code_is_dropped() {
        for bad in [
            "has space",
            "<b>x</b>",
            "",
            &"x".repeat(MAX_CATEGORY_CHARS + 1),
        ] {
            let event = stop_with(&format!(r#"{{"type":"refusal","category":"{bad}"}}"#));

            assert_eq!(refusal_of(event).and_then(|r| r.category), None, "{bad}");
        }
        let ok = stop_with(r#"{"type":"refusal","category":"bio.weapons-1_x"}"#);
        assert_eq!(
            refusal_of(ok).and_then(|r| r.category).as_deref(),
            Some("bio.weapons-1_x")
        );
    }
}
