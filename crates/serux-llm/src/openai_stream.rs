//! Maps OpenAI-compatible streaming chunks to [`StreamEvent`] (DESIGN.md 4.10.2).
//!
//! Pure, like the Anthropic mapper. Servers differ (vLLM streams tool arguments
//! piece by piece, Ollama sends each call whole, some send the arguments as a
//! JSON object), so this takes only what they all share.
//!
//! `reasoning_content` deltas (DeepSeek R1, QwQ, and compatible proxies) are
//! mapped to `ThinkingDelta`, the same event the Anthropic adapter emits for
//! extended thinking (DESIGN.md 4.10.2).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::sse::SseEvent;
use crate::{LlmError, StopReason, StreamEvent, Usage};

/// The input-token share of the context at which the UI is warned (spec Q4).
const NEAR_LIMIT_PERCENT: u64 = 80;

#[derive(Debug, Default)]
struct ToolSlot {
    id: String,
    started: bool,
}

#[derive(Debug)]
pub(crate) struct OpenAiMapper {
    context_tokens: Option<u64>,
    tools: BTreeMap<u64, ToolSlot>,
    finish: Option<StopReason>,
    usage: Option<Usage>,
    stopped: bool,
}

impl OpenAiMapper {
    pub(crate) fn new(context_tokens: Option<u64>) -> Self {
        Self {
            context_tokens,
            tools: BTreeMap::new(),
            finish: None,
            usage: None,
            stopped: false,
        }
    }

    pub(crate) fn map(&mut self, event: &SseEvent) -> Result<Vec<StreamEvent>, LlmError> {
        if event.data.trim() == "[DONE]" {
            return self.emit_stop();
        }
        let body: Value = serde_json::from_str(&event.data)
            .map_err(|_| LlmError::Protocol("sse data is not json"))?;
        if body.get("error").is_some() {
            return Err(error_from_chunk(&body));
        }
        if let Some(usage) = body.get("usage").filter(|u| u.is_object()) {
            self.usage = Some(parse_usage(usage));
        }
        let Some(choice) = body["choices"].get(0) else {
            return Ok(Vec::new());
        };
        let mut events = Vec::new();
        let delta = &choice["delta"];
        // reasoning_content: DeepSeek R1, QwQ and compatible proxies stream
        // the model's chain-of-thought here (DESIGN.md 4.10.2).
        if let Some(rc) = delta["reasoning_content"]
            .as_str()
            .filter(|t| !t.is_empty())
        {
            events.push(StreamEvent::ThinkingDelta(rc.to_owned()));
        }
        if let Some(text) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            events.push(StreamEvent::TextDelta(text.to_owned()));
        }
        if let Some(calls) = delta["tool_calls"].as_array() {
            for (position, call) in calls.iter().enumerate() {
                self.on_tool_call(position as u64, call, &mut events)?;
            }
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.finish = Some(self.stop_reason(reason)?);
        }
        Ok(events)
    }

    /// The byte stream ended. A missing `[DONE]` after a finish reason is
    /// tolerated; ending without one is a cut connection (RL-09).
    pub(crate) fn finish(
        &mut self,
        parser_has_pending: bool,
    ) -> Result<Vec<StreamEvent>, LlmError> {
        if parser_has_pending {
            return Err(LlmError::Network);
        }
        if self.stopped {
            return Ok(Vec::new());
        }
        if self.finish.is_some() {
            return self.emit_stop();
        }
        Err(LlmError::Network)
    }

    fn on_tool_call(
        &mut self,
        position: u64,
        call: &Value,
        events: &mut Vec<StreamEvent>,
    ) -> Result<(), LlmError> {
        let index = call["index"].as_u64().unwrap_or(position);
        let slot = self.tools.entry(index).or_default();
        if let Some(id) = call["id"].as_str().filter(|i| !i.is_empty()) {
            if slot.id.is_empty() {
                slot.id = id.to_owned();
            }
        }
        let function = &call["function"];
        if let Some(name) = function["name"].as_str().filter(|n| !n.is_empty()) {
            if !slot.started {
                if slot.id.is_empty() {
                    slot.id = format!("call_{index}");
                }
                slot.started = true;
                events.push(StreamEvent::ToolCallStart {
                    id: slot.id.clone(),
                    name: name.to_owned(),
                });
            }
        }
        let fragment = match &function["arguments"] {
            Value::String(text) => text.clone(),
            Value::Object(_) => function["arguments"].to_string(),
            _ => String::new(),
        };
        if fragment.is_empty() {
            return Ok(());
        }
        if !slot.started {
            return Err(LlmError::Protocol("tool arguments before the tool name"));
        }
        events.push(StreamEvent::ToolCallInputDelta {
            id: slot.id.clone(),
            json_fragment: fragment,
        });
        Ok(())
    }

    fn stop_reason(&self, reason: &str) -> Result<StopReason, LlmError> {
        match reason {
            // Ollama reports `stop` even when the turn ended in a tool call.
            "stop" if self.tools.values().any(|t| t.started) => Ok(StopReason::ToolUse),
            "stop" => Ok(StopReason::EndTurn),
            "tool_calls" | "function_call" => Ok(StopReason::ToolUse),
            "length" => Ok(StopReason::MaxTokens),
            "content_filter" => Ok(StopReason::Refusal),
            _ => Err(LlmError::Protocol("unknown finish reason")),
        }
    }

    fn emit_stop(&mut self) -> Result<Vec<StreamEvent>, LlmError> {
        if self.stopped {
            return Ok(Vec::new());
        }
        let reason = self
            .finish
            .ok_or(LlmError::Protocol("stream ended without a finish reason"))?;
        self.stopped = true;
        let mut events = Vec::new();
        if let (Some(usage), Some(limit)) = (self.usage, self.context_tokens) {
            if usage.input_tokens.saturating_mul(100) >= limit.saturating_mul(NEAR_LIMIT_PERCENT) {
                events.push(StreamEvent::ContextNearLimit {
                    used: usage.input_tokens,
                    limit,
                });
            }
        }
        events.push(StreamEvent::Stop {
            reason,
            usage: self.usage,
            refusal: None,
        });
        Ok(events)
    }
}

fn parse_usage(usage: &Value) -> Usage {
    Usage {
        input_tokens: usage["prompt_tokens"].as_u64().unwrap_or(0),
        output_tokens: usage["completion_tokens"].as_u64().unwrap_or(0),
        cache_read_tokens: usage["prompt_tokens_details"]["cached_tokens"]
            .as_u64()
            .unwrap_or(0),
    }
}

fn error_from_chunk(body: &Value) -> LlmError {
    let error = &body["error"];
    let code = error["code"]
        .as_str()
        .or_else(|| error["type"].as_str())
        .unwrap_or("");
    match code {
        "context_length_exceeded" => LlmError::ContextOverflow,
        "rate_limit_exceeded" | "rate_limit_error" => LlmError::RateLimited {
            retry_after_s: None,
        },
        "invalid_api_key" | "authentication_error" => LlmError::Auth,
        _ => LlmError::Protocol("error object in stream"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sse::SseParser;

    fn fixture(name: &str) -> Vec<u8> {
        let path = format!(
            "{}/../../tests/fixtures/sse/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read(&path).unwrap_or_else(|e| panic!("fixture {path}: {e}"))
    }

    fn replay_with(
        bytes: &[u8],
        chunk: usize,
        context_tokens: Option<u64>,
    ) -> (Vec<StreamEvent>, Result<(), LlmError>) {
        let mut parser = SseParser::default();
        let mut mapper = OpenAiMapper::new(context_tokens);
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
        match mapper.finish(parser.has_pending()) {
            Ok(mut tail) => {
                out.append(&mut tail);
                (out, Ok(()))
            }
            Err(e) => (out, Err(e)),
        }
    }

    fn replay(name: &str, chunk: usize) -> (Vec<StreamEvent>, Result<(), LlmError>) {
        replay_with(&fixture(name), chunk, None)
    }

    fn usage(input: u64, output: u64) -> Option<Usage> {
        Some(Usage {
            input_tokens: input,
            output_tokens: output,
            cache_read_tokens: 0,
        })
    }

    #[test]
    fn vllm_style_stream_gives_text_then_incremental_tool_calls_then_one_stop() {
        let (events, end) = replay("openai-vllm.txt", usize::MAX);
        assert_eq!(end, Ok(()));
        assert_eq!(
            events,
            vec![
                StreamEvent::TextDelta("Reading ".into()),
                StreamEvent::TextDelta("the screen.".into()),
                StreamEvent::ToolCallStart {
                    id: "call_1".into(),
                    name: "read_recent".into()
                },
                StreamEvent::ToolCallInputDelta {
                    id: "call_1".into(),
                    json_fragment: "{\"lines\"".into()
                },
                StreamEvent::ToolCallInputDelta {
                    id: "call_1".into(),
                    json_fragment: ": 20}".into()
                },
                StreamEvent::ToolCallStart {
                    id: "call_2".into(),
                    name: "read_recent".into()
                },
                StreamEvent::ToolCallInputDelta {
                    id: "call_2".into(),
                    json_fragment: "{\"lines\":5}".into()
                },
                StreamEvent::Stop {
                    reason: StopReason::ToolUse,
                    usage: usage(120, 18),
                    refusal: None,
                },
            ]
        );
    }

    #[test]
    fn ollama_style_stream_has_no_thinking_events_and_stop_after_tools_means_tool_use() {
        let (events, end) = replay("openai-ollama.txt", usize::MAX);
        assert_eq!(end, Ok(()));
        assert!(!events
            .iter()
            .any(|e| matches!(e, StreamEvent::ThinkingDelta(_))));
        assert_eq!(
            events[0],
            StreamEvent::ToolCallStart {
                id: "call_abc".into(),
                name: "read_recent".into()
            }
        );
        assert_eq!(
            events[1],
            StreamEvent::ToolCallInputDelta {
                id: "call_abc".into(),
                json_fragment: "{\"lines\":10}".into()
            }
        );
        assert_eq!(
            events[2],
            StreamEvent::Stop {
                reason: StopReason::ToolUse,
                usage: usage(80, 9),
                refusal: None,
            }
        );
    }

    #[test]
    fn an_endpoint_that_sends_the_whole_call_at_once_still_gives_start_then_full_input() {
        let (events, end) = replay("openai-no-delta.txt", usize::MAX);
        assert_eq!(
            end,
            Ok(()),
            "a missing [DONE] after finish_reason is tolerated"
        );
        assert_eq!(
            events,
            vec![
                StreamEvent::TextDelta("Checking.".into()),
                StreamEvent::ToolCallStart {
                    id: "call_0".into(),
                    name: "read_recent".into()
                },
                StreamEvent::ToolCallInputDelta {
                    id: "call_0".into(),
                    json_fragment: "{\"lines\":3}".into()
                },
                StreamEvent::Stop {
                    reason: StopReason::ToolUse,
                    usage: None,
                    refusal: None,
                },
            ]
        );
    }

    #[test]
    fn the_result_does_not_depend_on_how_the_bytes_are_chunked() {
        for name in [
            "openai-vllm.txt",
            "openai-ollama.txt",
            "openai-no-delta.txt",
        ] {
            let whole = replay(name, usize::MAX);
            for size in [1, 3, 17, 100] {
                assert_eq!(replay(name, size), whole, "{name} in {size}-byte chunks");
            }
        }
    }

    fn finish_chunk(reason: &str) -> Vec<u8> {
        format!(
            "data: {{\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"{reason}\"}}]}}\n\ndata: [DONE]\n\n"
        )
        .into_bytes()
    }

    fn stop_reason_of(reason: &str) -> Result<StopReason, LlmError> {
        let (events, end) = replay_with(&finish_chunk(reason), usize::MAX, None);
        end?;
        match events.last() {
            Some(StreamEvent::Stop { reason, .. }) => Ok(*reason),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn finish_reasons_map_to_stop_reasons() {
        assert_eq!(stop_reason_of("stop"), Ok(StopReason::EndTurn));
        assert_eq!(stop_reason_of("length"), Ok(StopReason::MaxTokens));
        assert_eq!(stop_reason_of("content_filter"), Ok(StopReason::Refusal));
        assert_eq!(stop_reason_of("tool_calls"), Ok(StopReason::ToolUse));
        assert!(matches!(
            stop_reason_of("brand_new"),
            Err(LlmError::Protocol(_))
        ));
    }

    fn with_prompt_tokens(n: u64) -> Vec<u8> {
        format!(
            "data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"x\"}},\"finish_reason\":\"stop\"}}]}}\n\n\
             data: {{\"choices\":[],\"usage\":{{\"prompt_tokens\":{n},\"completion_tokens\":1}}}}\n\n\
             data: [DONE]\n\n"
        )
        .into_bytes()
    }

    fn near_limit(prompt: u64, context: Option<u64>) -> Option<StreamEvent> {
        let (events, end) = replay_with(&with_prompt_tokens(prompt), usize::MAX, context);
        assert_eq!(end, Ok(()));
        events
            .into_iter()
            .find(|e| matches!(e, StreamEvent::ContextNearLimit { .. }))
    }

    #[test]
    fn the_near_limit_event_fires_at_eighty_percent_and_not_before() {
        assert_eq!(near_limit(799, Some(1000)), None);
        let at = StreamEvent::ContextNearLimit {
            used: 800,
            limit: 1000,
        };
        assert_eq!(near_limit(800, Some(1000)), Some(at));
        assert!(near_limit(1000, Some(1000)).is_some());
    }

    #[test]
    fn without_a_known_context_size_the_near_limit_event_never_fires() {
        assert_eq!(near_limit(1_000_000, None), None);
    }

    #[test]
    fn the_near_limit_event_comes_before_the_stop() {
        let (events, _) = replay_with(&with_prompt_tokens(900), usize::MAX, Some(1000));
        let near = events
            .iter()
            .position(|e| matches!(e, StreamEvent::ContextNearLimit { .. }));
        let stop = events
            .iter()
            .position(|e| matches!(e, StreamEvent::Stop { .. }));
        assert!(near.expect("near") < stop.expect("stop"));
    }

    #[test]
    fn a_stream_cut_before_any_finish_reason_is_a_network_error() {
        let bytes = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"par\"}}]}\n\n";
        let (events, end) = replay_with(bytes, usize::MAX, None);
        assert_eq!(events, vec![StreamEvent::TextDelta("par".into())]);
        assert_eq!(end, Err(LlmError::Network));
    }

    #[test]
    fn reasoning_content_deltas_become_thinking_events() {
        let (events, end) = replay("openai-reasoning.txt", usize::MAX);
        assert_eq!(end, Ok(()));
        assert_eq!(
            events[0],
            StreamEvent::ThinkingDelta("Let me check ".into())
        );
        assert_eq!(events[1], StreamEvent::ThinkingDelta("the logs.".into()));
        assert_eq!(
            events[2],
            StreamEvent::TextDelta("The service is healthy.".into())
        );
        assert!(matches!(events.last(), Some(StreamEvent::Stop { .. })));
    }

    #[test]
    fn empty_reasoning_content_is_not_emitted() {
        let bytes =
            b"data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"\"}}]}\n\n\
            data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"}}]}\n\n\
            data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n\
            data: [DONE]\n\n";
        let (events, end) = replay_with(bytes, usize::MAX, None);
        assert_eq!(end, Ok(()));
        assert!(!events
            .iter()
            .any(|e| matches!(e, StreamEvent::ThinkingDelta(_))));
        assert_eq!(events[0], StreamEvent::TextDelta("ok".into()));
    }
}
