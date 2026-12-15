//! Behavioural tests of the proxy pipeline against scripted mock upstreams (CCS-086).
//!
//! These drive the real forwarder retry loop, header rebuilding, raw transport and
//! streaming passthrough end to end; the upstreams come from [`super::test_harness`].

use std::sync::Arc;
use std::time::Duration;

use axum::http::HeaderMap;
use futures::StreamExt;
use http::Extensions;
use serde_json::{json, Value};

use super::circuit_breaker::{CircuitBreakerConfig, CircuitState};
use super::failover_switch::FailoverSwitchManager;
use super::forwarder::{ForwardError, ForwardResult, RequestForwarder};
use super::provider_router::ProviderRouter;
use super::test_harness::{MockUpstream, Reply};
use crate::app_config::AppType;
use crate::database::Database;
use crate::provider::{Provider, ProviderMeta};

const OK_MESSAGE: &str = r#"{"id":"msg_1","type":"message","role":"assistant","model":"claude-test","content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn","usage":{"input_tokens":3,"output_tokens":2}}"#;
const SERVER_ERROR: &str =
    r#"{"type":"error","error":{"type":"api_error","message":"upstream exploded"}}"#;
const INVALID_REQUEST: &str =
    r#"{"type":"error","error":{"type":"invalid_request_error","message":"bad field"}}"#;
const SIGNATURE_ERROR: &str = r#"{"type":"error","error":{"type":"invalid_request_error","message":"messages.0.content.0: Invalid 'signature' in 'thinking' block"}}"#;
const BUDGET_ERROR: &str = r#"{"type":"error","error":{"type":"invalid_request_error","message":"thinking.budget_tokens: Input should be greater than or equal to 1024"}}"#;
const TEXT_ONLY_ERROR: &str = r#"{"type":"error","error":{"type":"invalid_request_error","message":"Model only support text input"}}"#;

fn claude_provider(id: &str, base_url: &str) -> Provider {
    Provider::with_id(
        id.to_string(),
        id.to_string(),
        json!({"env": {
            "ANTHROPIC_BASE_URL": base_url,
            "ANTHROPIC_API_KEY": format!("sk-upstream-{id}")
        }}),
        None,
    )
}

fn messages_body() -> Value {
    json!({
        "model": "claude-test",
        "max_tokens": 16,
        "messages": [{"role": "user", "content": "hi"}]
    })
}

struct Fixture {
    router: Arc<ProviderRouter>,
    forwarder: RequestForwarder,
}

async fn fixture(
    providers: &[Provider],
    max_retries: u32,
    breaker: Option<CircuitBreakerConfig>,
) -> Fixture {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let db = Arc::new(Database::memory().expect("memory db"));
    if let Some(config) = breaker {
        db.update_circuit_breaker_config(&config).await.unwrap();
    }
    for provider in providers {
        db.save_provider("claude", provider).unwrap();
    }
    let router = Arc::new(ProviderRouter::new(db.clone()));
    let forwarder = RequestForwarder::for_tests(
        router.clone(),
        db,
        max_retries,
        Duration::from_secs(30),
        Duration::from_secs(30),
    );
    Fixture { router, forwarder }
}

async fn forward(
    forwarder: &RequestForwarder,
    providers: Vec<Provider>,
    body: Value,
    headers: HeaderMap,
) -> Result<ForwardResult, ForwardError> {
    forwarder
        .forward_with_retry(
            &AppType::Claude,
            http::Method::POST,
            "/v1/messages",
            body,
            headers,
            Extensions::new(),
            providers,
        )
        .await
}

trait ForwardOutcome {
    fn served(self, context: &str) -> ForwardResult;
    fn failed(self, context: &str) -> ForwardError;
}

impl ForwardOutcome for Result<ForwardResult, ForwardError> {
    fn served(self, context: &str) -> ForwardResult {
        match self {
            Ok(result) => result,
            Err(error) => panic!("{context}: forward failed: {}", error.error),
        }
    }

    fn failed(self, context: &str) -> ForwardError {
        match self {
            Ok(result) => panic!("{context}: unexpectedly served by {}", result.provider.id),
            Err(error) => error,
        }
    }
}

fn upstream_status(error: ForwardError) -> u16 {
    axum::response::IntoResponse::into_response(error.error)
        .status()
        .as_u16()
}

// ==================== failover order, max_retries, NonRetryable ====================

#[tokio::test]
async fn failover_tries_providers_in_order_and_returns_first_success() {
    let first = MockUpstream::always(Reply::json(503, SERVER_ERROR)).await;
    let second = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let third = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let providers = vec![
        claude_provider("first", &first.url()),
        claude_provider("second", &second.url()),
        claude_provider("third", &third.url()),
    ];
    let fx = fixture(&providers, 3, None).await;

    let result = forward(&fx.forwarder, providers, messages_body(), HeaderMap::new())
        .await
        .served("second provider serves the request");

    assert_eq!(result.provider.id, "second");
    assert_eq!((first.hits(), second.hits(), third.hits()), (1, 1, 0));
    let body = result.response.bytes().await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["id"],
        "msg_1"
    );
    let status = fx.forwarder.status_handle().read().await.clone();
    assert_eq!(status.success_requests, 1);
    // Nothing takes the app over here, so no switch happens and none is counted.
    assert_eq!(status.failover_count, 0);
}

/// CCS-212: one failover followed by ten concurrent successes on the new
/// provider, all started while the old provider was current, switch once and
/// count one failover.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial]
async fn burst_after_a_failover_counts_one_switch() {
    let _home = crate::test_support::TestHome::new();
    crate::settings::reload_settings().unwrap();
    let _ = rustls::crypto::ring::default_provider().install_default();
    let failing = MockUpstream::always(Reply::json(503, SERVER_ERROR)).await;
    let healthy = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let old = claude_provider("old", &failing.url());
    let new = claude_provider("new", &healthy.url());
    let db = Arc::new(Database::memory().unwrap());
    db.save_provider("claude", &old).unwrap();
    db.save_provider("claude", &new).unwrap();
    db.set_current_provider("claude", "old").unwrap();
    crate::settings::set_current_provider(&AppType::Claude, Some("old")).unwrap();
    db.set_takeover_enabled("claude", true).unwrap();
    db.save_live_backup("claude", "{\"env\":{}}").await.unwrap();
    let manager = Arc::new(FailoverSwitchManager::with_proxy_service(
        db.clone(),
        crate::services::ProxyService::new(db.clone()),
    ));
    let forwarder = RequestForwarder::for_tests(
        Arc::new(ProviderRouter::new(db.clone())),
        db.clone(),
        1,
        Duration::from_secs(30),
        Duration::from_secs(30),
    )
    .with_failover_manager(manager.clone(), "old");

    let failover = forward(
        &forwarder,
        vec![old, new.clone()],
        messages_body(),
        HeaderMap::new(),
    )
    .await
    .served("the new provider serves the failover");
    assert_eq!(failover.provider.id, "new");
    let burst = (0..10).map(|_| {
        forward(
            &forwarder,
            vec![new.clone()],
            messages_body(),
            HeaderMap::new(),
        )
    });
    for result in futures::future::join_all(burst).await {
        assert_eq!(result.served("burst request").provider.id, "new");
    }

    // Each of the 11 requests served by the new provider spawned a switch
    // attempt: wait until all of them are handled, counting included. The
    // burst's attempts find the target already current.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while manager.settled_attempts() < 11 {
        assert!(
            tokio::time::Instant::now() < deadline,
            "switch attempts still pending: {} settled",
            manager.settled_attempts()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let status = forwarder.status_handle().read().await.clone();
    assert_eq!(status.success_requests, 11);
    assert_eq!(status.failover_count, 1);
    assert_eq!(
        crate::settings::get_effective_current_provider(&db, &AppType::Claude).unwrap(),
        Some("new".to_string())
    );
}

#[tokio::test]
async fn max_retries_caps_the_number_of_providers_tried() {
    let upstreams = [
        MockUpstream::always(Reply::json(500, SERVER_ERROR)).await,
        MockUpstream::always(Reply::json(500, SERVER_ERROR)).await,
        MockUpstream::always(Reply::json(200, OK_MESSAGE)).await,
    ];
    let providers: Vec<_> = upstreams
        .iter()
        .enumerate()
        .map(|(i, upstream)| claude_provider(&format!("p{i}"), &upstream.url()))
        .collect();
    let fx = fixture(&providers, 1, None).await;

    let error = forward(&fx.forwarder, providers, messages_body(), HeaderMap::new())
        .await
        .failed("both allowed attempts fail");

    let hits: Vec<_> = upstreams.iter().map(MockUpstream::hits).collect();
    assert_eq!(hits, [1, 1, 0], "max_retries=1 allows exactly two attempts");
    assert_eq!(error.provider.as_ref().map(|p| p.id.as_str()), Some("p1"));
    assert_eq!(upstream_status(error), 500);
}

#[tokio::test]
async fn non_retryable_400_stops_failover_and_keeps_breaker_clean() {
    let first = MockUpstream::always(Reply::json(400, INVALID_REQUEST)).await;
    let second = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let providers = vec![
        claude_provider("first", &first.url()),
        claude_provider("second", &second.url()),
    ];
    let fx = fixture(&providers, 3, None).await;

    let error = forward(&fx.forwarder, providers, messages_body(), HeaderMap::new())
        .await
        .failed("client error is returned");

    assert_eq!((first.hits(), second.hits()), (1, 0));
    assert_eq!(upstream_status(error), 400);
    let stats = fx
        .router
        .get_circuit_breaker_stats("first", "claude")
        .await
        .unwrap();
    assert_eq!(stats.consecutive_failures, 0, "client errors are neutral");
    assert_eq!(stats.state, CircuitState::Closed);
}

#[tokio::test]
async fn body_cut_mid_response_fails_over_to_the_next_provider() {
    let truncated = MockUpstream::always(Reply::close_mid_body(200, r#"{"id":"msg_"#)).await;
    let backup = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let providers = vec![
        claude_provider("truncated", &truncated.url()),
        claude_provider("backup", &backup.url()),
    ];
    let fx = fixture(&providers, 3, None).await;

    let result = forward(&fx.forwarder, providers, messages_body(), HeaderMap::new())
        .await
        .served("backup serves after the cut body");

    assert_eq!(result.provider.id, "backup");
    assert_eq!((truncated.hits(), backup.hits()), (1, 1));
}

/// CCS-226 follow-up: a non-stream Codex request answered with an Anthropic
/// SSE body (labelled JSON) that ends in an error event fails inside the retry
/// loop, so it fails over and the circuit breaker records the failure, as a
/// 2xx JSON error envelope does.
#[tokio::test]
async fn codex_anthropic_sse_body_ending_in_an_error_fails_over() {
    const FAILED_SSE: &str = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_f\",\"model\":\"claude\",\"usage\":{\"input_tokens\":3}}}\n\n",
        "event: error\n",
        "data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n",
    );
    let failing = MockUpstream::always(Reply::json(200, FAILED_SSE)).await;
    let backup = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let codex_provider = |id: &str, base_url: String| {
        Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({"base_url": base_url, "apiKey": format!("sk-upstream-{id}"), "apiFormat": "anthropic"}),
            None,
        )
    };
    let providers = vec![
        codex_provider("failing", failing.url()),
        codex_provider("backup", backup.url()),
    ];
    let fx = fixture(&providers, 3, None).await;

    let result = fx
        .forwarder
        .forward_with_retry(
            &AppType::Codex,
            http::Method::POST,
            "/v1/responses",
            json!({"model": "claude-test", "input": "hi", "stream": false}),
            HeaderMap::new(),
            Extensions::new(),
            providers,
        )
        .await
        .served("the backup serves after the failed SSE body");

    assert_eq!(result.provider.id, "backup");
    assert_eq!((failing.hits(), backup.hits()), (1, 1));
    let stats = fx
        .router
        .get_circuit_breaker_stats("failing", "codex")
        .await
        .unwrap();
    assert_eq!(stats.consecutive_failures, 1, "the breaker records it");
}

fn body_with_thinking_history() -> Value {
    json!({
        "model": "claude-test",
        "max_tokens": 16,
        "messages": [
            {"role": "user", "content": "hi"},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "hmm", "signature": "stale"},
                {"type": "text", "text": "hello"}
            ]},
            {"role": "user", "content": "again"}
        ]
    })
}

#[tokio::test]
async fn signature_rectifier_retries_the_same_provider_with_rectified_body() {
    let first = MockUpstream::start(vec![
        Reply::json(400, SIGNATURE_ERROR),
        Reply::json(200, OK_MESSAGE),
    ])
    .await;
    let second = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let providers = vec![
        claude_provider("first", &first.url()),
        claude_provider("second", &second.url()),
    ];
    let fx = fixture(&providers, 3, None).await;

    let result = forward(
        &fx.forwarder,
        providers,
        body_with_thinking_history(),
        HeaderMap::new(),
    )
    .await
    .served("rectified retry succeeds");

    assert_eq!(result.provider.id, "first");
    assert_eq!((first.hits(), second.hits()), (2, 0));
    let requests = first.requests();
    assert!(requests[0].body_json().to_string().contains("\"thinking\""));
    let retried = requests[1].body_json();
    assert!(
        !retried.to_string().contains("\"signature\""),
        "retry must drop thinking signatures: {retried}"
    );
}

/// A provider gets one rectified retry: a rectified body rejected again for the same
/// reason is a client error, not a second rectification or a failover (CCS-092).
#[tokio::test]
async fn rectified_retry_rejected_again_stops_without_a_second_rectification() {
    let first = MockUpstream::start(vec![
        Reply::json(400, SIGNATURE_ERROR),
        Reply::json(400, SIGNATURE_ERROR),
    ])
    .await;
    let second = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let providers = vec![
        claude_provider("first", &first.url()),
        claude_provider("second", &second.url()),
    ];
    let fx = fixture(&providers, 3, None).await;

    let error = forward(
        &fx.forwarder,
        providers,
        body_with_thinking_history(),
        HeaderMap::new(),
    )
    .await
    .failed("rectified body still rejected");

    assert_eq!(
        error.provider.as_ref().map(|p| p.id.as_str()),
        Some("first")
    );
    assert_eq!(upstream_status(error), 400);
    assert_eq!((first.hits(), second.hits()), (2, 0));
    let status = fx.forwarder.status_handle().read().await.clone();
    assert_eq!((status.success_requests, status.failed_requests), (0, 1));
}

/// A rectified retry that hits a server error fails over, and the next provider starts
/// with a fresh rectifier budget; the request is counted once (CCS-092).
#[tokio::test]
async fn rectifier_budget_is_per_provider_and_stats_count_the_request_once() {
    let first = MockUpstream::start(vec![
        Reply::json(400, SIGNATURE_ERROR),
        Reply::json(500, SERVER_ERROR),
    ])
    .await;
    let second = MockUpstream::start(vec![
        Reply::json(400, SIGNATURE_ERROR),
        Reply::json(200, OK_MESSAGE),
    ])
    .await;
    let providers = vec![
        claude_provider("first", &first.url()),
        claude_provider("second", &second.url()),
    ];
    let fx = fixture(&providers, 3, None).await;

    let result = forward(
        &fx.forwarder,
        providers,
        body_with_thinking_history(),
        HeaderMap::new(),
    )
    .await
    .served("second provider's rectified retry succeeds");

    assert_eq!(result.provider.id, "second");
    assert_eq!((first.hits(), second.hits()), (2, 2));
    let status = fx.forwarder.status_handle().read().await.clone();
    assert_eq!(
        (
            status.total_requests,
            status.success_requests,
            status.failed_requests
        ),
        (1, 1, 0)
    );
    assert_eq!(status.success_rate, 100.0);
    assert_eq!(status.current_provider_id.as_deref(), Some("second"));
}

// ==================== permit accounting (HalfOpen probes) ====================

/// failure_threshold=1, success_threshold=1, timeout=0: one recorded failure opens the
/// breaker and the next request becomes the single HalfOpen probe.
fn probe_breaker() -> CircuitBreakerConfig {
    CircuitBreakerConfig {
        failure_threshold: 1,
        success_threshold: 1,
        timeout_seconds: 0,
        ..Default::default()
    }
}

struct ProbeOutcome {
    state: CircuitState,
    probe_hits: usize,
    backup_hits: usize,
    result: Result<ForwardResult, ForwardError>,
}

/// Put provider "probe" into HalfOpen, send `body` with "backup" as the failover target,
/// and report probe's breaker state afterwards.
async fn run_half_open_probe(script: Vec<Reply>, body: Value) -> ProbeOutcome {
    let probe = MockUpstream::start(script).await;
    let backup = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let providers = vec![
        claude_provider("probe", &probe.url()),
        claude_provider("backup", &backup.url()),
    ];
    let fx = fixture(&providers, 3, Some(probe_breaker())).await;
    fx.router
        .record_result("probe", "claude", false, false, Some("outage".into()))
        .await
        .unwrap();
    assert_eq!(
        fx.router
            .get_circuit_breaker_stats("probe", "claude")
            .await
            .unwrap()
            .state,
        CircuitState::Open
    );

    let result = forward(&fx.forwarder, providers, body, HeaderMap::new()).await;
    let state = fx
        .router
        .get_circuit_breaker_stats("probe", "claude")
        .await
        .unwrap()
        .state;
    ProbeOutcome {
        state,
        probe_hits: probe.hits(),
        backup_hits: backup.hits(),
        result,
    }
}

#[tokio::test]
async fn half_open_probe_success_closes_the_breaker() {
    let outcome = run_half_open_probe(vec![Reply::json(200, OK_MESSAGE)], messages_body()).await;
    assert_eq!(
        outcome.result.served("forward succeeds").provider.id,
        "probe"
    );
    assert_eq!(outcome.state, CircuitState::Closed);
}

#[tokio::test]
async fn half_open_probe_retryable_failure_reopens_the_breaker() {
    let outcome = run_half_open_probe(vec![Reply::json(500, SERVER_ERROR)], messages_body()).await;
    assert_eq!(
        outcome.result.served("forward succeeds").provider.id,
        "backup"
    );
    assert_eq!((outcome.probe_hits, outcome.backup_hits), (1, 1));
    assert_eq!(outcome.state, CircuitState::Open);
}

#[tokio::test]
async fn half_open_probe_client_error_is_released_neutrally() {
    let outcome =
        run_half_open_probe(vec![Reply::json(400, INVALID_REQUEST)], messages_body()).await;
    assert!(outcome.result.is_err());
    assert_eq!(outcome.backup_hits, 0);
    assert_eq!(
        outcome.state,
        CircuitState::HalfOpen,
        "a client error neither closes nor reopens the breaker"
    );
}

#[tokio::test]
async fn half_open_signature_rectifier_success_closes_the_breaker() {
    let outcome = run_half_open_probe(
        vec![
            Reply::json(400, SIGNATURE_ERROR),
            Reply::json(200, OK_MESSAGE),
        ],
        body_with_thinking_history(),
    )
    .await;
    assert_eq!(
        outcome.result.served("forward succeeds").provider.id,
        "probe"
    );
    assert_eq!(outcome.probe_hits, 2);
    assert_eq!(outcome.state, CircuitState::Closed);
}

#[tokio::test]
async fn half_open_budget_rectifier_success_closes_the_breaker() {
    let mut body = messages_body();
    body["thinking"] = json!({"type": "enabled", "budget_tokens": 512});
    let outcome = run_half_open_probe(
        vec![Reply::json(400, BUDGET_ERROR), Reply::json(200, OK_MESSAGE)],
        body,
    )
    .await;
    assert_eq!(
        outcome.result.served("forward succeeds").provider.id,
        "probe"
    );
    assert_eq!(outcome.probe_hits, 2);
    assert_eq!(outcome.state, CircuitState::Closed);
}

#[tokio::test]
async fn half_open_media_retry_success_closes_the_breaker() {
    let body = json!({
        "model": "claude-test",
        "max_tokens": 16,
        "messages": [{"role": "user", "content": [
            {"type": "text", "text": "what is this"},
            {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw0KGgo="}}
        ]}]
    });
    let outcome = run_half_open_probe(
        vec![
            Reply::json(400, TEXT_ONLY_ERROR),
            Reply::json(200, OK_MESSAGE),
        ],
        body,
    )
    .await;
    assert_eq!(
        outcome.result.served("forward succeeds").provider.id,
        "probe"
    );
    assert_eq!(outcome.probe_hits, 2);
    assert_eq!(outcome.state, CircuitState::Closed);
}

#[tokio::test]
async fn half_open_rectifier_retry_server_error_reopens_the_breaker() {
    let outcome = run_half_open_probe(
        vec![
            Reply::json(400, SIGNATURE_ERROR),
            Reply::json(500, SERVER_ERROR),
        ],
        body_with_thinking_history(),
    )
    .await;
    assert_eq!(
        outcome.result.served("forward succeeds").provider.id,
        "backup"
    );
    assert_eq!(outcome.probe_hits, 2);
    assert_eq!(outcome.state, CircuitState::Open);
}

/// A forward cancelled while waiting on the probe (client disconnect) must hand the
/// HalfOpen probe slot back, otherwise the provider is skipped forever.
#[tokio::test]
async fn cancelled_half_open_probe_releases_the_permit() {
    let probe = MockUpstream::always(Reply::Hang).await;
    let providers = vec![
        claude_provider("probe", &probe.url()),
        claude_provider("backup", "http://127.0.0.1:9"),
    ];
    let fx = fixture(&providers, 1, Some(probe_breaker())).await;
    fx.router
        .record_result("probe", "claude", false, false, Some("outage".into()))
        .await
        .unwrap();
    let router = fx.router.clone();
    let forwarder = Arc::new(fx.forwarder);

    let task = {
        let forwarder = forwarder.clone();
        tokio::spawn(async move {
            forward(&forwarder, providers, messages_body(), HeaderMap::new()).await
        })
    };
    probe.wait_for_hits(1, Duration::from_secs(30)).await;
    task.abort();
    match task.await {
        Err(join_error) => assert!(join_error.is_cancelled()),
        Ok(_) => panic!("the forward should have been cancelled"),
    }

    let next = router
        .allow_provider_request("probe", "claude")
        .await
        .expect("the probe slot was returned");
    assert!(next.used_half_open_permit());
    next.release_neutral();
    let stats = router
        .get_circuit_breaker_stats("probe", "claude")
        .await
        .unwrap();
    assert_eq!(stats.state, CircuitState::HalfOpen);
}

// ==================== header policy ====================

fn client_headers(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in pairs {
        headers.append(
            http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
            http::HeaderValue::from_str(value).unwrap(),
        );
    }
    headers
}

#[tokio::test]
async fn claude_passthrough_rewrites_auth_and_host_and_strips_tracing_headers() {
    let upstream = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let providers = vec![claude_provider("p", &upstream.url())];
    let fx = fixture(&providers, 0, None).await;
    let headers = client_headers(&[
        ("host", "127.0.0.1:15721"),
        ("authorization", "Bearer client-token"),
        ("x-api-key", "client-key"),
        ("traceparent", "00-abc-def-01"),
        ("x-request-id", "req-client"),
        ("x-forwarded-host", "evil.example"),
        ("cf-ray", "ray"),
        ("anthropic-beta", "tools-2024-04-04"),
        ("accept-encoding", "gzip"),
        ("x-custom", "kept"),
    ]);

    forward(&fx.forwarder, providers, messages_body(), headers)
        .await
        .served("request succeeds");

    let request = upstream.last_request();
    assert_eq!(request.request_line(), "POST /v1/messages HTTP/1.1");
    assert_eq!(
        request.header("host"),
        Some(upstream.addr().to_string().as_str())
    );
    assert_eq!(request.header("x-api-key"), Some("sk-upstream-p"));
    assert_eq!(
        request.header("authorization"),
        None,
        "client auth is replaced"
    );
    for stripped in ["traceparent", "x-request-id", "x-forwarded-host", "cf-ray"] {
        assert_eq!(request.header(stripped), None, "{stripped} must not leak");
    }
    assert_eq!(
        request.header("anthropic-beta"),
        Some("claude-code-20250219,tools-2024-04-04"),
        "client betas are merged with the Claude Code marker"
    );
    assert_eq!(request.header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(
        request.header("accept-encoding"),
        Some("gzip"),
        "plain passthrough keeps the client's encoding"
    );
    assert_eq!(request.header("x-custom"), Some("kept"));
}

#[tokio::test]
async fn transform_and_streaming_paths_force_identity_accept_encoding() {
    let chat_completion = r#"{"id":"chatcmpl-1","object":"chat.completion","model":"gpt-test","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}"#;
    let upstream = MockUpstream::always(Reply::json(200, chat_completion)).await;
    let mut provider = claude_provider("chat", &upstream.url());
    provider.meta = Some(ProviderMeta {
        api_format: Some("openai_chat".to_string()),
        ..Default::default()
    });
    let fx = fixture(std::slice::from_ref(&provider), 0, None).await;

    forward(
        &fx.forwarder,
        vec![provider],
        messages_body(),
        client_headers(&[("accept-encoding", "gzip, br")]),
    )
    .await
    .served("transform request succeeds");
    let request = upstream.last_request();
    assert_eq!(request.request_line(), "POST /v1/chat/completions HTTP/1.1");
    assert_eq!(request.header("accept-encoding"), Some("identity"));

    // Streaming passthrough: identity is added even when the client sent none.
    let sse = MockUpstream::always(Reply::sse(&[
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
    ]))
    .await;
    let provider = claude_provider("stream", &sse.url());
    let fx = fixture(std::slice::from_ref(&provider), 0, None).await;
    let mut body = messages_body();
    body["stream"] = json!(true);
    forward(&fx.forwarder, vec![provider], body, HeaderMap::new())
        .await
        .served("stream starts");
    assert_eq!(
        sse.last_request().header("accept-encoding"),
        Some("identity")
    );
}

// ==================== raw transport through the real server ====================

/// Client header case and order survive the raw path; auth is replaced in place and
/// Content-Length is recomputed for the rebuilt body.
#[tokio::test]
#[serial_test::serial]
async fn raw_path_keeps_client_header_case_and_order_end_to_end() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let _home = crate::test_support::TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let _ = rustls::crypto::ring::default_provider().install_default();
    let upstream = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let db = Arc::new(Database::memory().expect("memory db"));
    let provider = claude_provider("raw", &upstream.url());
    db.save_provider("claude", &provider).unwrap();
    db.set_current_provider("claude", "raw").unwrap();
    let token = super::caller_auth::get_or_create_token(&db).unwrap();
    let server = super::server::ProxyServer::new(
        super::types::ProxyConfig {
            listen_address: "127.0.0.1".to_string(),
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    );
    let info = server.start().await.expect("proxy starts");

    let body = messages_body().to_string();
    let request = format!(
        "POST /v1/messages HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUser-Agent: claude-cli/2.0 (external, cli)\r\nX-Api-Key: {token}\r\nAnthropic-Version: 2023-06-01\r\nX-Request-Id: client-req\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {len}\r\n\r\n{body}",
        port = info.port,
        len = body.len()
    );
    let mut client = tokio::net::TcpStream::connect(("127.0.0.1", info.port))
        .await
        .unwrap();
    client.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), client.read_to_end(&mut response))
        .await
        .expect("proxy answers")
        .unwrap();
    assert!(
        String::from_utf8_lossy(&response).starts_with("HTTP/1.1 200"),
        "{}",
        String::from_utf8_lossy(&response)
    );

    let received = upstream.last_request();
    assert_eq!(received.request_line(), "POST /v1/messages HTTP/1.1");
    let names = received.header_names();
    assert_eq!(
        names[..4],
        ["Host", "User-Agent", "X-Api-Key", "Anthropic-Version"],
        "original case and order are kept: {names:?}"
    );
    assert!(names.contains(&"Content-Type"));
    assert_eq!(received.header("x-request-id"), None);
    let lines = received.header_lines();
    assert!(lines.contains(&format!("Host: {}", upstream.addr()).as_str()));
    assert!(lines.contains(&"X-Api-Key: sk-upstream-raw"));
    assert_eq!(
        lines.last().copied(),
        Some(format!("Content-Length: {}", received.body.len()).as_str()),
        "Content-Length is recomputed and appended last"
    );

    server.stop().await.unwrap();
}

/// Hop-by-hop headers from the client (RFC 9110 §7.6.1) never reach the upstream on the
/// raw path, including extension headers the client named in `Connection`.
#[tokio::test]
#[serial_test::serial]
async fn raw_path_strips_hop_by_hop_request_headers() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let _home = crate::test_support::TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let _ = rustls::crypto::ring::default_provider().install_default();
    let upstream = MockUpstream::always(Reply::json(200, OK_MESSAGE)).await;
    let db = Arc::new(Database::memory().expect("memory db"));
    let provider = claude_provider("raw", &upstream.url());
    db.save_provider("claude", &provider).unwrap();
    db.set_current_provider("claude", "raw").unwrap();
    let token = super::caller_auth::get_or_create_token(&db).unwrap();
    let server = super::server::ProxyServer::new(
        super::types::ProxyConfig {
            listen_address: "127.0.0.1".to_string(),
            listen_port: 0,
            ..Default::default()
        },
        db,
        None,
    );
    let info = server.start().await.expect("proxy starts");

    let body = messages_body().to_string();
    let request = format!(
        "POST /v1/messages HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUser-Agent: claude-cli/2.0 (external, cli)\r\nX-Api-Key: {token}\r\nConnection: close, X-Hop-Ext\r\nKeep-Alive: timeout=5\r\nProxy-Connection: keep-alive\r\nTE: trailers\r\nTrailer: X-Checksum\r\nX-Hop-Ext: secret\r\nAnthropic-Version: 2023-06-01\r\nContent-Type: application/json\r\nX-Custom: kept\r\nContent-Length: {len}\r\n\r\n{body}",
        port = info.port,
        len = body.len()
    );
    let mut client = tokio::net::TcpStream::connect(("127.0.0.1", info.port))
        .await
        .unwrap();
    client.write_all(request.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), client.read_to_end(&mut response))
        .await
        .expect("proxy answers")
        .unwrap();
    assert!(
        String::from_utf8_lossy(&response).starts_with("HTTP/1.1 200"),
        "{}",
        String::from_utf8_lossy(&response)
    );

    let received = upstream.last_request();
    for hop in [
        "connection",
        "keep-alive",
        "proxy-connection",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "x-hop-ext",
    ] {
        assert_eq!(
            received.header(hop),
            None,
            "{hop} must not be forwarded: {:?}",
            received.header_names()
        );
    }
    assert_eq!(received.header("x-custom"), Some("kept"));
    assert_eq!(received.header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(
        received.header("content-length"),
        Some(received.body.len().to_string().as_str()),
        "the body is re-framed with Content-Length"
    );

    server.stop().await.unwrap();
}

// ==================== streaming passthrough timeouts and usage ====================

fn passthrough(
    stream: impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static,
    first_byte_timeout: u64,
    idle_timeout: u64,
    collector: Option<super::response_processor::SseUsageCollector>,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send {
    super::response_processor::create_logged_passthrough_stream(
        stream,
        "Test",
        collector,
        super::handler_context::StreamingTimeoutConfig {
            first_byte_timeout,
            idle_timeout,
        },
        None,
    )
}

#[tokio::test]
async fn passthrough_first_byte_timeout_ends_a_silent_stream() {
    let started = std::time::Instant::now();
    let stream = passthrough(futures::stream::pending(), 1, 0, None);
    futures::pin_mut!(stream);
    let first = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("first-byte timeout fires")
        .expect("an error item is yielded");
    assert!(first.unwrap_err().to_string().contains("首字节"));
    assert!(stream.next().await.is_none());
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[tokio::test]
async fn passthrough_idle_timeout_ends_a_stalled_stream() {
    let upstream = futures::stream::iter([Ok(bytes::Bytes::from_static(b"data: {}\n\n"))])
        .chain(futures::stream::pending());
    let stream = passthrough(upstream, 0, 1, None);
    futures::pin_mut!(stream);
    assert!(stream.next().await.unwrap().is_ok());
    let next = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("idle timeout fires")
        .expect("an error item is yielded");
    assert!(next.unwrap_err().to_string().contains("静默期"));
}

#[tokio::test]
async fn passthrough_records_usage_when_the_client_disconnects() {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let collector = super::response_processor::SseUsageCollector::new(
        std::time::Instant::now(),
        None,
        move |events, _first_token_ms| {
            let _ = tx.send(events);
        },
    );
    let event = r#"data: {"type":"message_start","message":{"model":"claude-test","usage":{"input_tokens":7,"output_tokens":1}}}"#;
    let upstream = futures::stream::iter([Ok(bytes::Bytes::from(format!("{event}\n\n")))])
        .chain(futures::stream::pending());
    let mut stream = Box::pin(passthrough(upstream, 0, 0, Some(collector)));
    assert!(stream.next().await.unwrap().is_ok());
    drop(stream); // the client went away mid-stream

    let events = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("usage callback runs after disconnect")
        .unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["message"]["usage"]["input_tokens"], 7);
}
