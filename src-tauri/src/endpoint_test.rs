//! "Test connection" for a model endpoint (T52, DESIGN.md 4.10.3, F-LLM-03).
//!
//! Sends one small fixed request and streams what comes back to the window. An
//! OpenAI-compatible endpoint is probed for tool calls first, and the answer is
//! written back to its `tools` setting. No device content is involved: the
//! prompt is a fixed string.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serux_llm::{
    Adapter, AnthropicAdapter, ContentBlock, Io, LlmError, OpenAiAdapter, Redacted, Role,
    StreamEvent, ToolSupport as Probe, TurnRequest, WireMessage,
};
use serux_network::Mode;
use serux_store::endpoints::{self, Endpoint, Protocol};
use tauri::ipc::Channel;

use crate::egress::mode_in;
use crate::endpoint_commands::{set_tools_in, EndpointError};
use crate::endpoint_runtime::{
    anthropic_config, openai_config, ModelEgress, VaultKeys, IDLE_TIMEOUT, MODEL_REFUSED,
};

/// The one request the test sends. Fixed text: nothing from a device or a person.
const TEST_PROMPT: &str = "Reply with the single word: pong.";
const TEST_MAX_TOKENS: u32 = 64;

/// What the window gets while a test runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TestEvent {
    /// A piece of the model's answer.
    Text { text: String },
    /// An OpenAI-compatible endpoint was probed: `yes` or `no`.
    ToolsProbed { tools: String },
    Done {
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        /// From sending the request to the end of the answer, as the search test
        /// reports its time. The tools probe before it is not counted.
        elapsed_ms: u64,
    },
}

/// Timing of one test. The defaults are the product values; tests shorten the backoff.
#[derive(Debug, Clone)]
pub struct Timing {
    pub idle_timeout: Duration,
    pub backoff_base: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            idle_timeout: IDLE_TIMEOUT,
            backoff_base: Duration::from_secs(1),
        }
    }
}

fn err(code: &'static str, message: &str) -> EndpointError {
    EndpointError {
        code,
        message: message.to_owned(),
    }
}

/// The window's words for a failure. No response body, no key, no address.
fn explain(e: &LlmError, mode: Mode) -> EndpointError {
    match e {
        LlmError::EgressDenied if mode == Mode::Disabled => err(
            "networkDisabled",
            "network access is turned off, so only a local endpoint can be tested",
        ),
        LlmError::EgressDenied => err("networkRefused", MODEL_REFUSED),
        LlmError::Auth => err(
            "auth",
            "the endpoint did not accept the key, or no key is saved",
        ),
        LlmError::NotFound => err(
            "addressNotFound",
            "the endpoint address or model was not found",
        ),
        LlmError::InvalidRequest => err(
            "invalidRequest",
            "the endpoint rejected the request settings",
        ),
        LlmError::RateLimited { .. } => {
            err("rateLimited", "the endpoint is rate limiting requests")
        }
        LlmError::Server(_) => err("server", "the endpoint returned a server error"),
        LlmError::Timeout => err("timeout", "the endpoint did not answer in time"),
        LlmError::Network => err("network", "could not reach the endpoint"),
        LlmError::Refusal => err("refusal", "the model declined the test request"),
        LlmError::Protocol(detail) => err("protocol", detail),
        _ => err(
            "protocol",
            "the endpoint answered in a way Serux cannot parse",
        ),
    }
}

fn user_turn() -> TurnRequest {
    TurnRequest {
        system: None,
        history: vec![Arc::new(WireMessage {
            role: Role::User,
            blocks: vec![ContentBlock::Text(Redacted::fixed(TEST_PROMPT))],
        })],
        tools: Vec::new(),
        max_tokens: TEST_MAX_TOKENS,
    }
}

fn adapter_for(endpoint: &Endpoint, mode: Mode, timing: &Timing) -> Result<Adapter, LlmError> {
    Ok(match endpoint.protocol {
        Protocol::Anthropic => {
            let mut cfg = anthropic_config(endpoint, mode);
            cfg.backoff_base = timing.backoff_base;
            Adapter::Anthropic(AnthropicAdapter::new(cfg)?)
        }
        Protocol::Openai => {
            let mut cfg = openai_config(endpoint, mode);
            cfg.backoff_base = timing.backoff_base;
            Adapter::OpenAi(OpenAiAdapter::new(cfg)?)
        }
    })
}

/// Probes an OpenAI-compatible endpoint and stores the answer. A probe that
/// fails for any reason other than "the model answered without the tool" leaves
/// the stored value alone.
async fn probe_and_store(
    home: &Path,
    endpoint: &Endpoint,
    adapter: &Adapter,
    io: &Io<'_>,
    mode: Mode,
    emit: &mut (dyn FnMut(TestEvent) + Send),
) -> Result<(), EndpointError> {
    let Adapter::OpenAi(openai) = adapter else {
        return Ok(());
    };
    let found = openai
        .probe_tools(io)
        .await
        .map_err(|e| explain(&e, mode))?;
    let tools = if found == Probe::Yes { "yes" } else { "no" };
    set_tools_in(home, endpoint.id.as_str(), tools)?;
    emit(TestEvent::ToolsProbed {
        tools: tools.to_owned(),
    });
    Ok(())
}

/// Runs one streamed turn and forwards its text. Ends with `Done` or an error.
async fn stream_turn(
    adapter: &Adapter,
    io: &Io<'_>,
    mode: Mode,
    emit: &mut (dyn FnMut(TestEvent) + Send),
) -> Result<(), EndpointError> {
    let began = std::time::Instant::now();
    let mut stream = adapter
        .start(user_turn(), io)
        .await
        .map_err(|e| explain(&e, mode))?;
    while let Some(item) = stream.next().await {
        match item.map_err(|e| explain(&e, mode))? {
            StreamEvent::TextDelta(text) => emit(TestEvent::Text { text }),
            StreamEvent::Stop { usage, .. } => {
                emit(TestEvent::Done {
                    input_tokens: usage.map(|u| u.input_tokens),
                    output_tokens: usage.map(|u| u.output_tokens),
                    // A test that ran for more than u64 milliseconds is not one.
                    elapsed_ms: u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX),
                });
            }
            // Thinking, tool calls and the rest are not part of a connection test.
            _ => {}
        }
    }
    Ok(())
}

/// Runs the test: probe if needed, then one streamed request. `emit` receives
/// the events in order; the result is the failure, if any.
pub async fn run_test(
    home: &Path,
    keys: &VaultKeys,
    id: &str,
    timing: &Timing,
    emit: &mut (dyn FnMut(TestEvent) + Send),
) -> Result<(), EndpointError> {
    let loaded = endpoints::load(home)?;
    if let Some(why) = loaded.problem {
        return Err(EndpointError {
            code: "fileProblem",
            message: why,
        });
    }
    let all = loaded.endpoints;
    let endpoint = all
        .endpoints
        .iter()
        .find(|e| e.id.as_str() == id)
        .ok_or_else(|| err("notFound", "no such endpoint"))?;
    let mode = mode_in(home);
    // The whitelist comes from the file as it is now: a deleted endpoint is gone.
    let egress = ModelEgress::new(mode, &all);
    let io = Io {
        egress: &egress,
        keys,
        idle_timeout: timing.idle_timeout,
    };
    let adapter = adapter_for(endpoint, mode, timing).map_err(|e| explain(&e, mode))?;
    probe_and_store(home, endpoint, &adapter, &io, mode, emit).await?;
    stream_turn(&adapter, &io, mode, emit).await
}

/// "Test connection". The result streams to the window through `on_event`; the
/// command's own result is the failure, if any.
#[tauri::command]
pub async fn endpoint_test(id: String, on_event: Channel<TestEvent>) -> Result<(), EndpointError> {
    let home = serux_store::home::serux_home()?;
    let vault = serux_store::credential::CredentialVault::os().ok();
    // Without a credential store the test still runs for an endpoint that has
    // no key; one that needs a key fails with `auth`.
    let keys = match vault {
        Some(vault) => VaultKeys::new(vault),
        None => VaultKeys::empty(),
    };
    let mut send = |event: TestEvent| {
        let _ = on_event.send(event);
    };
    run_test(&home, &keys, &id, &Timing::default(), &mut send).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serux_store::credential::CredentialVault;
    use serux_store::endpoints;
    use serux_store::testutil::{mock_vault, TempDir};
    use serux_types::secret::WriteBytes;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    const KEY: &str = "CANARY-sk-test-4d2b";
    const ANTHROPIC_TEXT: &[u8] = include_bytes!("../../tests/fixtures/sse/anthropic-text.txt");

    fn run<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(f)
    }

    fn http(status: u16, body: &[u8]) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status} X\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n"
        )
        .into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn chunk(delta: &str, finish: &str) -> String {
        format!("data: {{\"choices\":[{{\"index\":0,\"delta\":{delta},\"finish_reason\":{finish}}}]}}\n\n")
    }

    fn openai_text() -> Vec<u8> {
        format!(
            "{}{}data: [DONE]\n\n",
            chunk("{\"content\":\"pong\"}", "null"),
            chunk("{}", "\"stop\"")
        )
        .into_bytes()
    }

    fn openai_ping_call() -> Vec<u8> {
        let call = "{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"serux_ping\",\"arguments\":\"{}\"}}]}";
        format!(
            "{}{}data: [DONE]\n\n",
            chunk(call, "null"),
            chunk("{}", "\"tool_calls\"")
        )
        .into_bytes()
    }

    /// Serves the given responses, one per connection, the last one repeating.
    struct Fake {
        port: u16,
        hits: Arc<AtomicUsize>,
        seen: Arc<Mutex<Vec<String>>>,
    }

    async fn serve(responses: Vec<Vec<u8>>) -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let hits = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (h, s) = (hits.clone(), seen.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let n = h.fetch_add(1, Ordering::SeqCst);
                let mut buf = vec![0u8; 16384];
                let read = sock.read(&mut buf).await.unwrap_or(0);
                s.lock()
                    .expect("lock")
                    .push(String::from_utf8_lossy(&buf[..read]).to_string());
                let reply = responses[n.min(responses.len() - 1)].clone();
                let _ = sock.write_all(&reply).await;
            }
        });
        Fake { port, hits, seen }
    }

    fn write_home(dir: &TempDir, endpoint: &str, mode: Option<&str>) {
        std::fs::write(
            dir.path().join("endpoints.toml"),
            format!("schema_version = 1\ndefault = \"t\"\n\n{endpoint}"),
        )
        .expect("endpoints");
        if let Some(mode) = mode {
            std::fs::write(
                dir.path().join("config.toml"),
                format!("schema_version = 1\n[network]\nenabled = \"{mode}\"\n"),
            )
            .expect("config");
        }
    }

    fn anthropic_endpoint(port: u16) -> String {
        format!(
            "[[endpoint]]\nid = \"t\"\nname = \"T\"\nprotocol = \"anthropic\"\nbase_url = \"http://127.0.0.1:{port}\"\nmodel = \"claude-opus-5-5\"\nlocation = \"private\"\nkey_ref = \"cred://endpoint/t\"\n"
        )
    }

    fn openai_endpoint(port: u16) -> String {
        format!(
            "[[endpoint]]\nid = \"t\"\nname = \"T\"\nprotocol = \"openai\"\nbase_url = \"http://127.0.0.1:{port}/v1\"\nmodel = \"qwen3\"\nlocation = \"private\"\nkey_ref = \"cred://endpoint/t\"\ncontext_tokens = 32768\n"
        )
    }

    fn vault_with_key() -> CredentialVault {
        let vault = mock_vault();
        let reference = serux_store::meta::CredentialRef::parse("cred://endpoint/t").unwrap();
        vault
            .save(&reference, &WriteBytes::secret(KEY.as_bytes().to_vec()))
            .unwrap();
        vault
    }

    async fn test(
        dir: &TempDir,
        vault: CredentialVault,
        id: &str,
    ) -> (Result<(), EndpointError>, Vec<TestEvent>) {
        let keys = VaultKeys::new(vault);
        let mut events = Vec::new();
        let timing = Timing {
            backoff_base: std::time::Duration::from_millis(1),
            ..Timing::default()
        };
        let result = run_test(dir.path(), &keys, id, &timing, &mut |e| events.push(e)).await;
        (result, events)
    }

    fn text_of(events: &[TestEvent]) -> String {
        events
            .iter()
            .filter_map(|e| match e {
                TestEvent::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn an_anthropic_endpoint_streams_text_and_ends_with_a_done_event() {
        run(async {
            let fake = serve(vec![http(200, ANTHROPIC_TEXT)]).await;
            let dir = TempDir::new();
            write_home(&dir, &anthropic_endpoint(fake.port), None);
            let (result, events) = test(&dir, vault_with_key(), "t").await;
            assert_eq!(result, Ok(()));
            assert_eq!(text_of(&events), "The port is up.");
            assert!(matches!(events.last(), Some(TestEvent::Done { .. })));
            // How long the request took, as the search test reports it.
            let Some(TestEvent::Done { elapsed_ms, .. }) = events.last() else {
                unreachable!()
            };
            assert!(
                *elapsed_ms < 10_000,
                "a local fake answers at once: {elapsed_ms}"
            );
            let request = fake.seen.lock().unwrap()[0].to_ascii_lowercase();
            assert!(request.contains(&format!("x-api-key: {}", KEY.to_ascii_lowercase())));
            assert_eq!(
                fake.hits.load(Ordering::SeqCst),
                1,
                "an anthropic endpoint is not probed"
            );
        });
    }

    #[test]
    fn an_openai_endpoint_that_calls_the_test_tool_is_marked_as_supporting_tools() {
        run(async {
            let fake = serve(vec![
                http(200, &openai_ping_call()),
                http(200, &openai_text()),
            ])
            .await;
            let dir = TempDir::new();
            write_home(&dir, &openai_endpoint(fake.port), None);
            let (result, events) = test(&dir, vault_with_key(), "t").await;
            assert_eq!(result, Ok(()));
            assert!(events.contains(&TestEvent::ToolsProbed {
                tools: "yes".into()
            }));
            assert_eq!(text_of(&events), "pong");
            let stored = endpoints::load(dir.path())
                .unwrap()
                .endpoints
                .endpoints
                .remove(0);
            assert_eq!(stored.tools, endpoints::ToolSupport::Yes);
        });
    }

    #[test]
    fn an_openai_endpoint_that_only_answers_in_text_is_marked_analysis_only() {
        run(async {
            let fake = serve(vec![http(200, &openai_text())]).await;
            let dir = TempDir::new();
            write_home(&dir, &openai_endpoint(fake.port), None);
            let (result, events) = test(&dir, vault_with_key(), "t").await;
            assert_eq!(result, Ok(()));
            assert!(events.contains(&TestEvent::ToolsProbed { tools: "no".into() }));
            let stored = endpoints::load(dir.path())
                .unwrap()
                .endpoints
                .endpoints
                .remove(0);
            assert_eq!(stored.tools, endpoints::ToolSupport::No);
        });
    }

    #[test]
    fn a_probe_that_fails_for_another_reason_does_not_change_the_stored_tools() {
        run(async {
            let fake = serve(vec![http(503, b"{}")]).await;
            let dir = TempDir::new();
            write_home(&dir, &openai_endpoint(fake.port), None);
            let (result, _) = test(&dir, vault_with_key(), "t").await;
            assert_eq!(result.unwrap_err().code, "server");
            let stored = endpoints::load(dir.path())
                .unwrap()
                .endpoints
                .endpoints
                .remove(0);
            assert_eq!(stored.tools, endpoints::ToolSupport::Unknown);
        });
    }

    #[test]
    fn disabled_mode_refuses_a_remote_endpoint_without_connecting_and_says_why() {
        run(async {
            let dir = TempDir::new();
            let remote = "[[endpoint]]\nid = \"t\"\nname = \"T\"\nprotocol = \"anthropic\"\nbase_url = \"https://api.anthropic.com\"\nmodel = \"m\"\nlocation = \"cloud\"\n";
            write_home(&dir, remote, Some("disabled"));
            let (result, events) = test(&dir, mock_vault(), "t").await;
            assert_eq!(result.unwrap_err().code, "networkDisabled");
            assert!(events.is_empty());
        });
    }

    #[test]
    fn disabled_mode_still_lets_a_loopback_endpoint_be_tested() {
        run(async {
            let fake = serve(vec![http(200, ANTHROPIC_TEXT)]).await;
            let dir = TempDir::new();
            write_home(&dir, &anthropic_endpoint(fake.port), Some("disabled"));
            let (result, _) = test(&dir, vault_with_key(), "t").await;
            assert_eq!(result, Ok(()));
        });
    }

    #[test]
    fn a_deleted_endpoint_cannot_be_tested_and_nothing_is_requested() {
        run(async {
            let fake = serve(vec![http(200, ANTHROPIC_TEXT)]).await;
            let dir = TempDir::new();
            write_home(&dir, &anthropic_endpoint(fake.port), None);
            let vault = vault_with_key();
            endpoints::delete_endpoint(
                dir.path(),
                &vault,
                &serux_types::ids::EndpointId::new("t").unwrap(),
            )
            .unwrap();
            let (result, events) = test(&dir, vault, "t").await;
            assert_eq!(result.unwrap_err().code, "notFound");
            assert!(events.is_empty());
            assert_eq!(fake.hits.load(Ordering::SeqCst), 0);
        });
    }

    #[test]
    fn a_wrong_key_is_reported_as_an_auth_error_that_shows_neither_key_nor_body() {
        run(async {
            let body = format!("{{\"echo\":\"{KEY}\"}}");
            let fake = serve(vec![http(401, body.as_bytes())]).await;
            let dir = TempDir::new();
            write_home(&dir, &anthropic_endpoint(fake.port), None);
            let (result, _) = test(&dir, vault_with_key(), "t").await;
            let err = result.unwrap_err();
            assert_eq!(err.code, "auth");
            assert!(!format!("{err:?}").contains("CANARY"));
        });
    }

    #[test]
    fn a_missing_key_stops_the_test_before_any_connection() {
        run(async {
            let fake = serve(vec![http(200, ANTHROPIC_TEXT)]).await;
            let dir = TempDir::new();
            write_home(&dir, &anthropic_endpoint(fake.port), None);
            let (result, _) = test(&dir, mock_vault(), "t").await;
            assert_eq!(result.unwrap_err().code, "auth");
            assert_eq!(fake.hits.load(Ordering::SeqCst), 0);
        });
    }

    #[test]
    fn events_serialize_with_a_kind_tag_for_the_window() {
        let text = serde_json::to_string(&TestEvent::Text { text: "hi".into() }).unwrap();
        assert_eq!(text, r#"{"kind":"text","text":"hi"}"#);
        let done = serde_json::to_string(&TestEvent::Done {
            input_tokens: Some(3),
            output_tokens: Some(4),
            elapsed_ms: 120,
        })
        .unwrap();
        assert_eq!(
            done,
            r#"{"kind":"done","inputTokens":3,"outputTokens":4,"elapsedMs":120}"#
        );
        let probed = serde_json::to_string(&TestEvent::ToolsProbed { tools: "no".into() }).unwrap();
        assert_eq!(probed, r#"{"kind":"toolsProbed","tools":"no"}"#);
    }
}
