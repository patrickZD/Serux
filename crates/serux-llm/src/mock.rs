//! Scripted adapter for tests and dry runs. No network, no clock.

use std::collections::VecDeque;

use crate::adapter::Dialect;
use crate::{LlmError, StreamEvent};

/// Plays back a fixed script. Two modes (todo T48): a list of already parsed
/// events, or the raw bytes of a recorded SSE response split into chunks.
#[derive(Debug, Clone)]
pub struct ScriptedAdapter {
    pub(crate) script: Script,
}

#[derive(Debug, Clone)]
pub(crate) enum Script {
    Events(VecDeque<Result<StreamEvent, LlmError>>),
    /// Raw SSE bytes, read with the parser and mapper of the given dialect.
    SseChunks(VecDeque<Vec<u8>>, Dialect),
}

impl ScriptedAdapter {
    pub fn events(events: Vec<Result<StreamEvent, LlmError>>) -> Self {
        Self {
            script: Script::Events(events.into()),
        }
    }

    pub fn sse_chunks(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            script: Script::SseChunks(chunks.into(), Dialect::Anthropic),
        }
    }

    /// Recorded OpenAI-compatible SSE. `context_tokens` is the endpoint's context
    /// size, which decides when `ContextNearLimit` fires.
    pub fn openai_sse_chunks(chunks: Vec<Vec<u8>>, context_tokens: Option<u64>) -> Self {
        Self {
            script: Script::SseChunks(chunks.into(), Dialect::OpenAi { context_tokens }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Adapter, Io, StopReason, TurnRequest};

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("test runtime")
            .block_on(f)
    }

    #[test]
    fn scripted_events_play_back_in_order_then_end() {
        let adapter = Adapter::Scripted(ScriptedAdapter::events(vec![
            Ok(StreamEvent::TextDelta("hel".into())),
            Ok(StreamEvent::TextDelta("lo".into())),
            Ok(StreamEvent::Stop {
                reason: StopReason::EndTurn,
                usage: None,
            }),
            Err(LlmError::Network),
        ]));
        let io = Io::for_tests();
        let got = block_on(async {
            let mut stream = adapter
                .start(TurnRequest::empty(), &io)
                .await
                .expect("start");
            let mut out = Vec::new();
            while let Some(item) = stream.next().await {
                out.push(item);
            }
            out
        });
        assert_eq!(got.len(), 4);
        assert!(matches!(&got[0], Ok(StreamEvent::TextDelta(t)) if t == "hel"));
        assert!(matches!(
            &got[2],
            Ok(StreamEvent::Stop {
                reason: StopReason::EndTurn,
                ..
            })
        ));
        assert!(matches!(&got[3], Err(LlmError::Network)));
    }

    #[test]
    fn scripted_sse_chunks_replay_bytes_unchanged() {
        let chunks = vec![b"event: ping\nda".to_vec(), b"ta: {}\n\n".to_vec()];
        let adapter = Adapter::Scripted(ScriptedAdapter::sse_chunks(chunks.clone()));
        let io = Io::for_tests();
        let got = block_on(async {
            let mut stream = adapter
                .start(TurnRequest::empty(), &io)
                .await
                .expect("start");
            let mut out = Vec::new();
            while let Some(chunk) = stream.next_raw_chunk().await {
                out.push(chunk);
            }
            out
        });
        assert_eq!(got, chunks);
    }

    fn replay_fixture(name: &str, chunk: usize) -> Vec<Result<StreamEvent, LlmError>> {
        let path = format!(
            "{}/../../tests/fixtures/sse/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let bytes = std::fs::read(&path).expect("fixture");
        let chunks = bytes.chunks(chunk).map(<[u8]>::to_vec).collect();
        let adapter = Adapter::Scripted(ScriptedAdapter::sse_chunks(chunks));
        let io = Io::for_tests();
        block_on(async {
            let mut stream = adapter
                .start(TurnRequest::empty(), &io)
                .await
                .expect("start");
            let mut out = Vec::new();
            while let Some(item) = stream.next().await {
                out.push(item);
            }
            out
        })
    }

    #[test]
    fn a_recorded_sse_response_replays_through_the_anthropic_parser() {
        let got = replay_fixture("anthropic-text.txt", 5);
        assert_eq!(got.len(), 3);
        assert!(matches!(&got[0], Ok(StreamEvent::TextDelta(t)) if t == "The port "));
        assert!(matches!(
            &got[2],
            Ok(StreamEvent::Stop {
                reason: StopReason::EndTurn,
                ..
            })
        ));
    }

    #[test]
    fn a_recorded_response_cut_short_ends_with_a_network_error_after_its_events() {
        let got = replay_fixture("anthropic-cut.txt", 9);
        assert_eq!(got.len(), 1);
        assert!(matches!(&got[0], Err(LlmError::Network)));
    }

    #[test]
    fn a_recorded_openai_response_replays_through_the_openai_mapper() {
        let path = format!(
            "{}/../../tests/fixtures/sse/openai-vllm.txt",
            env!("CARGO_MANIFEST_DIR")
        );
        let bytes = std::fs::read(path).expect("fixture");
        let chunks = bytes.chunks(11).map(<[u8]>::to_vec).collect();
        let adapter = Adapter::Scripted(ScriptedAdapter::openai_sse_chunks(chunks, Some(150)));
        let io = Io::for_tests();
        let got = block_on(async {
            let mut stream = adapter
                .start(TurnRequest::empty(), &io)
                .await
                .expect("start");
            let mut out = Vec::new();
            while let Some(item) = stream.next().await {
                out.push(item.expect("event"));
            }
            out
        });
        assert!(got.contains(&StreamEvent::ContextNearLimit {
            used: 120,
            limit: 150
        }));
        assert!(matches!(
            got.last(),
            Some(StreamEvent::Stop {
                reason: StopReason::ToolUse,
                ..
            })
        ));
    }
}
