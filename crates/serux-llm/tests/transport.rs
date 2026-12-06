//! `HttpTransport` behaviour against a local TCP fake (DESIGN.md section 4.10.3).
//! No real endpoint is contacted. Only the public API is used.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serux_llm::{
    Adapter, AnthropicAdapter, AnthropicConfig, Effort, Egress, Io, KeyProvider, LlmError,
    OpenAiAdapter, OpenAiConfig, SecretKey, StopReason, StreamEvent, ToolSupport, TurnRequest,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const SECRET: &str = "sk-test-SECRET-0123456789";
const TEXT_SSE: &[u8] = include_bytes!("../../../tests/fixtures/sse/anthropic-text.txt");

fn run<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
        .block_on(f)
}

/// A scripted HTTP server. Connection `n` gets `responses[min(n, last)]`.
struct Fake {
    addr: SocketAddr,
    hits: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<String>>>,
}

fn http(status: u16, headers: &[&str], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status} X\r\n").into_bytes();
    for h in headers {
        out.extend_from_slice(format!("{h}\r\n").as_bytes());
    }
    out.extend_from_slice(b"connection: close\r\n\r\n");
    out.extend_from_slice(body);
    out
}

fn sse_ok(body: &[u8]) -> Vec<u8> {
    http(200, &["content-type: text/event-stream"], body)
}

async fn read_request(sock: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = sock.read(&mut chunk).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buf).to_string();
        if let Some(split) = text.find("\r\n\r\n") {
            let head = text[..split].to_ascii_lowercase();
            let len = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if buf.len() >= split + 4 + len {
                break;
            }
        }
    }
    String::from_utf8_lossy(&buf).to_string()
}

async fn serve(responses: Vec<Vec<u8>>, stall_after_write: bool) -> Fake {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let hits = Arc::new(AtomicUsize::new(0));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let (h, r) = (hits.clone(), requests.clone());
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                return;
            };
            let n = h.fetch_add(1, Ordering::SeqCst);
            let reply = responses[n.min(responses.len() - 1)].clone();
            let seen = read_request(&mut sock).await;
            r.lock().expect("lock").push(seen);
            let _ = sock.write_all(&reply).await;
            if stall_after_write {
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
        }
    });
    Fake {
        addr,
        hits,
        requests,
    }
}

impl Fake {
    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
    fn first_request(&self) -> String {
        self.requests.lock().expect("lock")[0].clone()
    }
}

struct Policy {
    allow: bool,
    calls: Mutex<Vec<(String, u16)>>,
}

impl Policy {
    fn new(allow: bool) -> Self {
        Self {
            allow,
            calls: Mutex::new(Vec::new()),
        }
    }
    fn calls(&self) -> Vec<(String, u16)> {
        self.calls.lock().expect("lock").clone()
    }
}

impl Egress for Policy {
    fn allows(&self, host: &str, port: u16) -> bool {
        self.calls
            .lock()
            .expect("lock")
            .push((host.to_owned(), port));
        self.allow
    }
}

struct Keys(Option<&'static str>);

impl KeyProvider for Keys {
    fn key(&self, _key_ref: &str) -> Option<SecretKey> {
        self.0.map(|k| SecretKey::new(k.as_bytes().to_vec()))
    }
}

fn config(base_url: String) -> AnthropicConfig {
    AnthropicConfig {
        base_url,
        model: "claude-opus-5-5".into(),
        key_ref: Some("cred://endpoint/main".into()),
        effort: Effort::High,
        proxy: None,
        loopback_only: false,
        max_retries: 2,
        backoff_base: Duration::from_millis(1),
    }
}

/// Runs one turn and collects everything the stream yields.
async fn turn(
    cfg: AnthropicConfig,
    policy: &Policy,
    idle: Duration,
) -> Result<Vec<Result<StreamEvent, LlmError>>, LlmError> {
    let adapter = Adapter::Anthropic(AnthropicAdapter::new(cfg)?);
    let keys = Keys(Some(SECRET));
    let io = Io {
        egress: policy,
        keys: &keys,
        idle_timeout: idle,
    };
    let mut stream = adapter.start(TurnRequest::empty(), &io).await?;
    let mut out = Vec::new();
    while let Some(item) = stream.next().await {
        out.push(item);
    }
    Ok(out)
}

fn url(fake: &Fake) -> String {
    // The adapter no longer appends a path; test URLs include the full path.
    format!("http://{}/v1/messages", fake.addr)
}

fn openai_url(fake: &Fake) -> String {
    format!("http://{}/v1/chat/completions", fake.addr)
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn a_turn_streams_events_and_sends_the_expected_request() {
    run(async {
        let fake = serve(vec![sse_ok(TEXT_SSE)], false).await;
        let policy = Policy::new(true);
        let out = turn(config(url(&fake)), &policy, secs(5))
            .await
            .expect("turn");
        let events: Vec<_> = out.into_iter().map(|e| e.expect("event")).collect();
        assert!(matches!(
            events.last(),
            Some(StreamEvent::Stop {
                reason: StopReason::EndTurn,
                ..
            })
        ));
        let req = fake.first_request().to_ascii_lowercase();
        assert!(req.starts_with("post /v1/messages "), "{req}");
        assert!(req.contains(&format!("x-api-key: {}", SECRET.to_ascii_lowercase())));
        assert!(req.contains("anthropic-version: "));
        assert!(
            req.contains("anthropic-beta: compact-2026-01-12\r\n"),
            "{req}"
        );
        assert!(!req.contains("server-side-fallback"), "{req}");
        assert!(req.contains("\"stream\":true"));
        // The key goes in a header only, never in the body.
        let body = req.split("\r\n\r\n").nth(1).unwrap_or("");
        assert!(!body.contains(&SECRET.to_ascii_lowercase()));
    });
}

#[test]
fn a_denied_egress_check_opens_no_connection() {
    run(async {
        let fake = serve(vec![sse_ok(TEXT_SSE)], false).await;
        let policy = Policy::new(false);
        let err = turn(config(url(&fake)), &policy, secs(5))
            .await
            .expect_err("denied");
        assert_eq!(err, LlmError::EgressDenied);
        assert_eq!(fake.hits(), 0, "the server must see no connection");
        assert_eq!(
            policy.calls(),
            vec![("127.0.0.1".to_owned(), fake.addr.port())]
        );
    });
}

#[test]
fn a_proxy_is_checked_as_well_as_the_target_and_gets_a_connect() {
    run(async {
        let proxy = serve(vec![http(200, &[], b"")], false).await;
        let policy = Policy::new(true);
        let mut cfg = config("https://llm.example.invalid:8443".into());
        cfg.proxy = Some(url(&proxy));
        cfg.max_retries = 0;
        let _ = turn(cfg, &policy, secs(5)).await;
        assert_eq!(
            policy.calls(),
            vec![
                ("llm.example.invalid".to_owned(), 8443),
                ("127.0.0.1".to_owned(), proxy.addr.port()),
            ]
        );
        assert_eq!(proxy.hits(), 1);
        assert!(proxy
            .first_request()
            .starts_with("CONNECT llm.example.invalid:8443"));
    });
}

#[test]
fn a_redirect_is_an_error_and_the_new_location_is_never_requested() {
    run(async {
        let target = serve(vec![sse_ok(TEXT_SSE)], false).await;
        let redirect = http(
            302,
            &[&format!("location: http://{}/v1/messages", target.addr)],
            b"",
        );
        let first = serve(vec![redirect], false).await;
        let policy = Policy::new(true);
        let err = turn(config(url(&first)), &policy, secs(5))
            .await
            .expect_err("redirect");
        assert!(matches!(err, LlmError::Protocol(_)), "{err:?}");
        assert_eq!(first.hits(), 1);
        assert_eq!(target.hits(), 0);
    });
}

#[test]
fn a_key_that_cannot_be_read_stops_the_request_before_any_connection() {
    run(async {
        let fake = serve(vec![sse_ok(TEXT_SSE)], false).await;
        let policy = Policy::new(true);
        let adapter = Adapter::Anthropic(AnthropicAdapter::new(config(url(&fake))).expect("new"));
        let keys = Keys(None);
        let io = Io {
            egress: &policy,
            keys: &keys,
            idle_timeout: secs(5),
        };
        let err = adapter
            .start(TurnRequest::empty(), &io)
            .await
            .err()
            .expect("no key");
        assert_eq!(err, LlmError::Auth);
        assert_eq!(fake.hits(), 0);
    });
}

#[test]
fn an_endpoint_without_a_key_ref_sends_no_key_header() {
    run(async {
        let fake = serve(vec![sse_ok(TEXT_SSE)], false).await;
        let mut cfg = config(url(&fake));
        cfg.key_ref = None;
        turn(cfg, &Policy::new(true), secs(5)).await.expect("turn");
        assert!(!fake
            .first_request()
            .to_ascii_lowercase()
            .contains("x-api-key"));
    });
}

#[test]
fn retryable_failures_are_retried_with_the_server_delay_respected() {
    run(async {
        let fake = serve(
            vec![
                http(429, &["retry-after: 0"], b"{}"),
                http(503, &[], b"{}"),
                sse_ok(TEXT_SSE),
            ],
            false,
        )
        .await;
        let out = turn(config(url(&fake)), &Policy::new(true), secs(5))
            .await
            .expect("turn");
        assert!(out.iter().all(Result::is_ok));
        assert_eq!(fake.hits(), 3);
    });
}

#[test]
fn retries_stop_at_the_limit_and_report_the_last_failure() {
    run(async {
        let fake = serve(vec![http(503, &[], b"{}")], false).await;
        let err = turn(config(url(&fake)), &Policy::new(true), secs(5))
            .await
            .expect_err("fails");
        assert_eq!(err, LlmError::Server(503));
        assert_eq!(fake.hits(), 3, "one try plus max_retries");
    });
}

#[test]
fn client_errors_are_not_retried_and_map_to_distinct_errors() {
    let cases = [
        (400, LlmError::InvalidRequest),
        (401, LlmError::Auth),
        (403, LlmError::Auth),
        (404, LlmError::NotFound),
    ];
    for (status, expected) in cases {
        run(async move {
            let fake = serve(vec![http(status, &[], b"{}")], false).await;
            let err = turn(config(url(&fake)), &Policy::new(true), secs(5))
                .await
                .expect_err("fails");
            assert_eq!(err, expected, "status {status}");
            assert_eq!(fake.hits(), 1, "status {status} must not be retried");
        });
    }
}

#[test]
fn an_error_never_shows_the_response_body_or_the_key() {
    run(async {
        let body = format!("{{\"echo\":\"{SECRET}\",\"detail\":\"device-line-secret\"}}");
        let fake = serve(vec![http(401, &[], body.as_bytes())], false).await;
        let err = turn(config(url(&fake)), &Policy::new(true), secs(5))
            .await
            .expect_err("fails");
        let text = format!("{err} {err:?}");
        assert!(
            !text.contains(SECRET) && !text.contains("device-line-secret"),
            "{text}"
        );
        let cfg_debug = format!(
            "{:?}",
            AnthropicAdapter::new(config(url(&fake))).expect("new")
        );
        assert!(!cfg_debug.contains(SECRET));
    });
}

#[test]
fn a_stream_that_goes_quiet_ends_with_a_timeout() {
    run(async {
        let partial = b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":1}}}\n\n";
        let fake = serve(vec![sse_ok(partial)], true).await;
        let out = turn(
            config(url(&fake)),
            &Policy::new(true),
            Duration::from_millis(300),
        )
        .await
        .expect("turn starts");
        assert_eq!(out.last(), Some(&Err(LlmError::Timeout)));
    });
}

#[test]
fn a_cut_connection_mid_stream_is_a_network_error() {
    run(async {
        let cut = &TEXT_SSE[..TEXT_SSE.len() / 2];
        let fake = serve(vec![sse_ok(cut)], false).await;
        let out = turn(config(url(&fake)), &Policy::new(true), secs(5))
            .await
            .expect("turn starts");
        assert_eq!(out.last(), Some(&Err(LlmError::Network)));
    });
}

#[test]
fn loopback_only_pins_localhost_to_127_0_0_1() {
    run(async {
        let fake = serve(vec![sse_ok(TEXT_SSE)], false).await;
        let mut cfg = config(format!("http://localhost:{}", fake.addr.port()));
        cfg.loopback_only = true;
        turn(cfg, &Policy::new(true), secs(5)).await.expect("turn");
        assert_eq!(fake.hits(), 1);
    });
}

#[test]
fn unsafe_endpoint_settings_are_refused_when_the_adapter_is_built() {
    let mut plain_http = config("http://example.com".into());
    plain_http.proxy = None;
    assert!(
        AnthropicAdapter::new(plain_http).is_err(),
        "http is for loopback only"
    );

    let mut remote_proxy = config("http://127.0.0.1:1".into());
    remote_proxy.loopback_only = true;
    remote_proxy.proxy = Some("http://proxy.example.com:3128".into());
    assert!(
        AnthropicAdapter::new(remote_proxy).is_err(),
        "proxy must be loopback when disabled"
    );

    let with_query = config("https://api.anthropic.com/?x=1".into());
    assert!(AnthropicAdapter::new(with_query).is_err());
    let with_user = config("https://user:pw@api.anthropic.com".into());
    assert!(AnthropicAdapter::new(with_user).is_err());
}

#[test]
fn the_raw_response_is_returned_byte_for_byte_for_recording() {
    run(async {
        let fake = serve(vec![sse_ok(TEXT_SSE)], false).await;
        let adapter = AnthropicAdapter::new(config(url(&fake))).expect("new");
        let policy = Policy::new(true);
        let keys = Keys(Some(SECRET));
        let io = Io {
            egress: &policy,
            keys: &keys,
            idle_timeout: secs(5),
        };
        let raw = adapter
            .fetch_raw_sse(TurnRequest::empty(), &io)
            .await
            .expect("raw");
        assert_eq!(raw, TEXT_SSE);
    });
}

// ---- OpenAI-compatible adapter ------------------------------------------------

const VLLM_SSE: &[u8] = include_bytes!("../../../tests/fixtures/sse/openai-vllm.txt");

fn openai_config(base: String) -> OpenAiConfig {
    OpenAiConfig {
        base_url: base,
        model: "qwen3".into(),
        key_ref: Some("cred://endpoint/local".into()),
        context_tokens: Some(32768),
        effort: None,
        proxy: None,
        loopback_only: false,
        max_retries: 0,
        backoff_base: Duration::from_millis(1),
    }
}

fn openai_io<'a>(policy: &'a Policy, keys: &'a Keys) -> Io<'a> {
    Io {
        egress: policy,
        keys,
        idle_timeout: secs(5),
    }
}

fn chunk(delta: &str, finish: &str) -> String {
    format!(
        "data: {{\"choices\":[{{\"index\":0,\"delta\":{delta},\"finish_reason\":{finish}}}]}}\n\n"
    )
}

fn ping_call_sse() -> Vec<u8> {
    let call = "{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"serux_ping\",\"arguments\":\"{}\"}}]}";
    format!(
        "{}{}data: [DONE]\n\n",
        chunk(call, "null"),
        chunk("{}", "\"tool_calls\"")
    )
    .into_bytes()
}

fn text_only_sse() -> Vec<u8> {
    format!(
        "{}{}data: [DONE]\n\n",
        chunk("{\"content\":\"pong\"}", "null"),
        chunk("{}", "\"stop\"")
    )
    .into_bytes()
}

#[test]
fn an_openai_turn_sends_a_bearer_key_to_chat_completions_and_streams_events() {
    run(async {
        let fake = serve(vec![sse_ok(VLLM_SSE)], false).await;
        let adapter =
            Adapter::OpenAi(OpenAiAdapter::new(openai_config(openai_url(&fake))).expect("new"));
        let (policy, keys) = (Policy::new(true), Keys(Some(SECRET)));
        let io = openai_io(&policy, &keys);
        let mut stream = adapter
            .start(TurnRequest::empty(), &io)
            .await
            .expect("start");
        let mut last = None;
        while let Some(item) = stream.next().await {
            last = Some(item.expect("event"));
        }
        assert!(matches!(
            last,
            Some(StreamEvent::ContextNearLimit { .. })
                | Some(StreamEvent::Stop {
                    reason: StopReason::ToolUse,
                    ..
                })
        ));
        let req = fake.first_request().to_ascii_lowercase();
        assert!(req.starts_with("post /v1/chat/completions "), "{req}");
        assert!(req.contains(&format!(
            "authorization: bearer {}",
            SECRET.to_ascii_lowercase()
        )));
        assert!(!req.contains("x-api-key"));
        let body = req.split("\r\n\r\n").nth(1).unwrap_or("");
        assert!(body.contains("\"stream_options\""));
        assert!(!body.contains(&SECRET.to_ascii_lowercase()));
    });
}

#[test]
fn an_openai_endpoint_without_a_key_ref_sends_no_authorization_header() {
    run(async {
        let fake = serve(vec![sse_ok(VLLM_SSE)], false).await;
        let mut cfg = openai_config(openai_url(&fake));
        cfg.key_ref = None;
        let adapter = Adapter::OpenAi(OpenAiAdapter::new(cfg).expect("new"));
        let (policy, keys) = (Policy::new(true), Keys(None));
        let io = openai_io(&policy, &keys);
        let mut stream = adapter
            .start(TurnRequest::empty(), &io)
            .await
            .expect("start");
        while stream.next().await.is_some() {}
        assert!(!fake
            .first_request()
            .to_ascii_lowercase()
            .contains("authorization"));
    });
}

async fn probe(responses: Vec<Vec<u8>>) -> (Result<ToolSupport, LlmError>, Fake) {
    let fake = serve(responses, false).await;
    let adapter = OpenAiAdapter::new(openai_config(openai_url(&fake))).expect("new");
    let (policy, keys) = (Policy::new(true), Keys(Some(SECRET)));
    let result = adapter.probe_tools(&openai_io(&policy, &keys)).await;
    (result, fake)
}

#[test]
fn the_probe_says_yes_when_the_model_calls_the_test_tool() {
    run(async {
        let (result, fake) = probe(vec![sse_ok(&ping_call_sse())]).await;
        assert_eq!(result, Ok(ToolSupport::Yes));
        let body = fake.first_request();
        assert!(body.contains("serux_ping") && body.contains("\"tool_choice\":\"auto\""));
    });
}

#[test]
fn the_probe_says_no_when_the_model_answers_in_text() {
    run(async {
        let (result, _) = probe(vec![sse_ok(&text_only_sse())]).await;
        assert_eq!(result, Ok(ToolSupport::No));
    });
}

#[test]
fn the_probe_says_no_when_the_endpoint_rejects_the_request() {
    run(async {
        let (result, fake) =
            probe(vec![http(400, &[], b"{\"error\":\"tools unsupported\"}")]).await;
        assert_eq!(result, Ok(ToolSupport::No));
        assert_eq!(fake.hits(), 1);
    });
}

#[test]
fn the_probe_reports_an_error_not_no_when_the_key_is_wrong_or_the_server_is_down() {
    run(async {
        assert_eq!(
            probe(vec![http(401, &[], b"{}")]).await.0,
            Err(LlmError::Auth)
        );
        assert_eq!(
            probe(vec![http(503, &[], b"{}")]).await.0,
            Err(LlmError::Server(503))
        );
    });
}
