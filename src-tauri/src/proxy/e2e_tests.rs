//! End-to-end proxy tests (QA-04).
//!
//! Each test starts the real `ProxyService` on an ephemeral port, points one or
//! more providers at a scriptable mock upstream, and drives the proxy with a
//! plain HTTP client. Add new scenarios by scripting `MockResponse`s.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use bytes::Bytes;
use serde_json::{json, Value};
use serial_test::serial;

use crate::app_config::AppType;
use crate::database::Database;
use crate::provider::Provider;
use crate::services::ProxyService;

mod codex_body;
mod harness;
mod observability_ob;
mod otel;
mod passthrough;
mod remote;
mod routing_rt;
mod soak;
pub(crate) mod tls_fixture;
mod transport;

/// One scripted upstream reply.
#[derive(Clone)]
enum MockResponse {
    Json(u16, Value),
    /// JSON with extra response headers (e.g. `Retry-After`).
    JsonWithHeaders(u16, Value, Vec<(&'static str, &'static str)>),
    /// `200` JSON sent after a delay (keeps the request in flight).
    Slow(Duration, Value),
    /// SSE chunks sent with a delay between them; `stall` keeps the
    /// connection open (without sending) after the last chunk.
    Sse {
        chunks: Vec<&'static str>,
        delay: Duration,
        stall: bool,
    },
}

#[derive(Clone, Default)]
struct MockUpstream {
    script: Arc<Mutex<VecDeque<MockResponse>>>,
    hits: Arc<AtomicUsize>,
    last_headers: Arc<Mutex<Option<HeaderMap>>>,
    /// Path and query of the last request (RT-01 passthrough).
    last_path: Arc<Mutex<Option<String>>>,
    last_body: Arc<Mutex<Option<Value>>>,
    /// Raw bytes of every request body received, in order.
    raw_bodies: Arc<Mutex<Vec<Bytes>>>,
    /// Reply used once the script is empty.
    fallback: Arc<Mutex<Option<MockResponse>>>,
}

impl MockUpstream {
    fn push(&self, r: MockResponse) -> &Self {
        self.script.lock().unwrap().push_back(r);
        self
    }

    /// Answer every unscripted request with `r`.
    fn always(&self, r: MockResponse) -> &Self {
        *self.fallback.lock().unwrap() = Some(r);
        self
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    async fn serve(self) -> String {
        let state = self.clone();
        let app = axum::Router::new().fallback(
            move |method: axum::http::Method, uri: axum::http::Uri, headers: HeaderMap, body: Bytes| {
            let state = state.clone();
            async move {
                // Connection pre-warming (PX-13) probes with HEAD; it is not
                // an API call and must not consume the script.
                if method == axum::http::Method::HEAD {
                    return Response::builder()
                        .status(StatusCode::OK)
                        .body(Body::empty())
                        .unwrap();
                }
                state.hits.fetch_add(1, Ordering::SeqCst);
                *state.last_headers.lock().unwrap() = Some(headers);
                *state.last_path.lock().unwrap() =
                    uri.path_and_query().map(|pq| pq.to_string());
                *state.last_body.lock().unwrap() = serde_json::from_slice(&body).ok();
                state.raw_bodies.lock().unwrap().push(body);
                let next = state
                    .script
                    .lock()
                    .unwrap()
                    .pop_front()
                    .or_else(|| state.fallback.lock().unwrap().clone());
                match next {
                    Some(MockResponse::Json(status, value)) => Response::builder()
                        .status(status)
                        .header("content-type", "application/json")
                        .body(Body::from(value.to_string()))
                        .unwrap(),
                    Some(MockResponse::JsonWithHeaders(status, value, headers)) => {
                        let mut builder = Response::builder()
                            .status(status)
                            .header("content-type", "application/json");
                        for (k, v) in headers {
                            builder = builder.header(k, v);
                        }
                        builder.body(Body::from(value.to_string())).unwrap()
                    }
                    Some(MockResponse::Slow(delay, value)) => {
                        tokio::time::sleep(delay).await;
                        Response::builder()
                            .status(200)
                            .header("content-type", "application/json")
                            .body(Body::from(value.to_string()))
                            .unwrap()
                    }
                    Some(MockResponse::Sse {
                        chunks,
                        delay,
                        stall,
                    }) => {
                        let stream = async_stream::stream! {
                            for chunk in chunks {
                                tokio::time::sleep(delay).await;
                                yield Ok::<_, std::io::Error>(Bytes::from_static(chunk.as_bytes()));
                            }
                            if stall {
                                tokio::time::sleep(Duration::from_secs(3600)).await;
                            }
                        };
                        Response::builder()
                            .status(200)
                            .header("content-type", "text/event-stream")
                            .body(Body::from_stream(stream))
                            .unwrap()
                    }
                    None => Response::builder()
                        .status(StatusCode::INTERNAL_SERVER_ERROR)
                        .body(Body::from("no scripted response"))
                        .unwrap(),
                }
            }
        },
        )
        .layer(axum::extract::DefaultBodyLimit::disable());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{addr}")
    }
}

/// Isolated HOME so settings/live files never touch the real user profile.
struct TestHome {
    _dir: tempfile::TempDir,
    previous: Vec<(&'static str, Option<String>)>,
}

impl TestHome {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let keys = ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"];
        let previous = keys.iter().map(|k| (*k, std::env::var(k).ok())).collect();
        for k in keys {
            std::env::set_var(k, dir.path());
        }
        crate::settings::reload_settings().expect("reload settings");
        Self {
            _dir: dir,
            previous,
        }
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        for (k, v) in &self.previous {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
    }
}

struct Harness {
    _home: TestHome,
    db: Arc<Database>,
    service: ProxyService,
    base: String,
    client: reqwest::Client,
}

impl Harness {
    /// Start the proxy with Claude providers `(id, upstream_url)` in priority
    /// order. With `failover`, all providers join the failover queue.
    async fn claude(providers: &[(&str, &str)], failover: bool) -> Self {
        Self::claude_with_limits(providers, failover, &[]).await
    }

    /// Like [`Harness::claude`], with `(provider_id, daily_limit_usd)` limits.
    async fn claude_with_limits(
        providers: &[(&str, &str)],
        failover: bool,
        daily_limits: &[(&str, &str)],
    ) -> Self {
        Self::claude_custom(providers, failover, |id, provider| {
            if let Some((_, limit)) = daily_limits.iter().find(|(pid, _)| *pid == id) {
                provider.meta = Some(crate::provider::ProviderMeta {
                    limit_daily_usd: Some(limit.to_string()),
                    ..Default::default()
                });
            }
        })
        .await
    }

    /// Like [`Harness::claude`], letting the test adjust each provider.
    async fn claude_custom(
        providers: &[(&str, &str)],
        failover: bool,
        customize: impl Fn(&str, &mut Provider),
    ) -> Self {
        let home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for (id, url) in providers {
            let mut provider = Provider::with_id(
                id.to_string(),
                id.to_uppercase(),
                json!({ "env": {
                    "ANTHROPIC_AUTH_TOKEN": format!("key-{id}"),
                    "ANTHROPIC_BASE_URL": url,
                }}),
                None,
            );
            customize(id, &mut provider);
            db.save_provider("claude", &provider).unwrap();
            if failover {
                db.add_to_failover_queue("claude", id).unwrap();
            }
        }
        let first = providers[0].0;
        db.set_current_provider("claude", first).unwrap();
        crate::settings::set_current_provider(&AppType::Claude, Some(first)).unwrap();

        let mut app = db.get_proxy_config_for_app("claude").await.unwrap();
        app.enabled = true;
        app.auto_failover_enabled = failover;
        app.max_retries = providers.len() as u32;
        app.streaming_first_byte_timeout = 5;
        app.streaming_idle_timeout = 1;
        app.non_streaming_timeout = 10;
        db.update_proxy_config_for_app(app).await.unwrap();

        let mut cfg = db.get_proxy_config().await.unwrap();
        cfg.listen_port = 0;
        db.update_proxy_config(cfg).await.unwrap();

        let service = ProxyService::new(db.clone());
        let info = service.start().await.expect("start proxy");
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap();
        Self {
            _home: home,
            db,
            service,
            base: format!("http://127.0.0.1:{}", info.port),
            client,
        }
    }

    async fn post_messages(&self, body: &str) -> reqwest::Response {
        self.client
            .post(format!("{}/v1/messages", self.base))
            .header("content-type", "application/json")
            .header("x-api-key", "PROXY_MANAGED")
            .header("anthropic-version", "2023-06-01")
            .body(body.to_string())
            .send()
            .await
            .expect("request")
    }

    async fn post_messages_with_headers(
        &self,
        body: &str,
        headers: &[(&str, &str)],
    ) -> reqwest::Response {
        let mut req = self
            .client
            .post(format!("{}/v1/messages", self.base))
            .header("content-type", "application/json")
            .header("x-api-key", "PROXY_MANAGED")
            .header("anthropic-version", "2023-06-01");
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        req.body(body.to_string()).send().await.expect("request")
    }

    fn set_policy(&self, policy: &crate::proxy::types::FailoverPolicy) {
        self.db
            .set_setting(
                &crate::proxy::types::FailoverPolicy::setting_key("claude"),
                &serde_json::to_string(policy).unwrap(),
            )
            .unwrap();
    }

    async fn breaker(&self, id: &str) -> crate::proxy::CircuitBreakerStats {
        self.service
            .circuit_breaker_stats(id, "claude")
            .await
            .expect("breaker stats")
    }

    async fn shutdown(self) {
        let _ = self.service.stop().await;
    }
}

fn anthropic_message(text: &str) -> Value {
    json!({
        "id": "msg_1",
        "type": "message",
        "role": "assistant",
        "model": "claude-test",
        "content": [{"type": "text", "text": text}],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 3, "output_tokens": 2}
    })
}

const SIMPLE_REQUEST: &str =
    r#"{"model":"claude-test","max_tokens":16,"messages":[{"role":"user","content":"hi"}]}"#;
const STREAM_REQUEST: &str = r#"{"model":"claude-test","max_tokens":16,"stream":true,"messages":[{"role":"user","content":"hi"}]}"#;

#[tokio::test]
#[serial]
async fn non_streaming_request_is_forwarded_with_provider_credentials() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Json(200, anthropic_message("hello")));
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "hello");

    let headers = upstream.last_headers.lock().unwrap().clone().unwrap();
    let auth = headers
        .get("authorization")
        .or_else(|| headers.get("x-api-key"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(auth.contains("key-p1"), "provider key injected: {auth}");
    assert_eq!(upstream.hits(), 1);
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn malformed_client_json_returns_400_without_upstream_call() {
    let upstream = MockUpstream::default();
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;

    let resp = h.post_messages("{not json").await;
    assert_eq!(resp.status(), 400);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["error"]["type"], "invalid_request_error");
    assert_eq!(upstream.hits(), 0);
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn streaming_passthrough_delivers_final_event_without_trailing_blank_line() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Sse {
        chunks: vec![
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}",
        ],
        delay: Duration::from_millis(10),
        stall: false,
    });
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;

    let resp = h.post_messages(STREAM_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let text = resp.text().await.unwrap();
    assert!(text.contains("message_start"));
    assert!(text.contains("message_stop"), "{text}");
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn failover_moves_to_next_provider_on_5xx() {
    let bad = MockUpstream::default();
    bad.push(MockResponse::Json(
        503,
        json!({"error": {"message": "down"}}),
    ));
    let good = MockUpstream::default();
    good.push(MockResponse::Json(200, anthropic_message("from p2")));
    let bad_url = bad.clone().serve().await;
    let good_url = good.clone().serve().await;
    let h = Harness::claude(&[("p1", &bad_url), ("p2", &good_url)], true).await;

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "from p2");
    assert_eq!(bad.hits(), 1);
    assert_eq!(good.hits(), 1);

    let stats = h
        .service
        .circuit_breaker_stats("p1", "claude")
        .await
        .expect("breaker for p1");
    assert_eq!(stats.failed_requests, 1);
    h.shutdown().await;
}

/// UX-04: a 429 fails over, marks the provider rate limited in the status
/// view and signals `proxy-state-changed` when the request settles.
#[tokio::test]
#[serial]
async fn rate_limited_provider_status_is_reported_via_state_event() {
    let limited = MockUpstream::default();
    limited.push(MockResponse::Json(
        429,
        json!({"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}),
    ));
    let good = MockUpstream::default();
    good.push(MockResponse::Json(200, anthropic_message("from p2")));
    let limited_url = limited.clone().serve().await;
    let good_url = good.clone().serve().await;
    let h = Harness::claude(&[("p1", &limited_url), ("p2", &good_url)], true).await;

    let before = crate::usage_events::proxy_state_notification_count();
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let _ = resp.bytes().await;
    assert!(
        crate::usage_events::proxy_state_notification_count() >= before + 2,
        "state change signalled at start and at the end of the request"
    );

    // Health is recorded asynchronously; wait for it.
    let mut status = None;
    for _ in 0..50 {
        let all = crate::services::provider_status::statuses_for_app(&h.db, &h.service, "claude")
            .await
            .unwrap();
        let p1 = all.into_iter().find(|s| s.provider_id == "p1").unwrap();
        if p1.state != crate::services::provider_status::ProviderRuntimeState::Healthy
            && p1.state != crate::services::provider_status::ProviderRuntimeState::Unknown
        {
            status = Some(p1);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let status = status.expect("p1 status updated");
    assert_eq!(
        status.state,
        crate::services::provider_status::ProviderRuntimeState::RateLimited,
        "{status:?}"
    );
    assert!(status.rate_limited_until.is_some());
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn all_providers_failing_returns_error_after_trying_each_once() {
    let a = MockUpstream::default();
    a.push(MockResponse::Json(500, json!({"error": {"message": "a"}})));
    let b = MockUpstream::default();
    b.push(MockResponse::Json(502, json!({"error": {"message": "b"}})));
    let a_url = a.clone().serve().await;
    let b_url = b.clone().serve().await;
    let h = Harness::claude(&[("p1", &a_url), ("p2", &b_url)], true).await;

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert!(resp.status().is_server_error(), "{}", resp.status());
    assert_eq!(a.hits(), 1);
    assert_eq!(b.hits(), 1);
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn client_errors_do_not_fail_over() {
    let a = MockUpstream::default();
    a.push(MockResponse::Json(
        400,
        json!({"type":"error","error":{"type":"invalid_request_error","message":"bad"}}),
    ));
    let b = MockUpstream::default();
    let a_url = a.clone().serve().await;
    let b_url = b.clone().serve().await;
    let h = Harness::claude(&[("p1", &a_url), ("p2", &b_url)], true).await;

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 400);
    assert_eq!(b.hits(), 0, "a 4xx must not be retried on another provider");
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn stalled_stream_is_cut_by_idle_timeout() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Sse {
        chunks: vec![
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m\",\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\n\n",
        ],
        delay: Duration::from_millis(10),
        stall: true,
    });
    let url = upstream.clone().serve().await;
    // failover on => configured idle timeout (1s) applies
    let h = Harness::claude(&[("p1", &url)], true).await;

    let started = std::time::Instant::now();
    let resp = h.post_messages(STREAM_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let _ = resp.bytes().await; // ends with an error or EOF once the idle timeout fires
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "stream must not hang: {:?}",
        started.elapsed()
    );
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn usage_is_logged_for_successful_requests() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Json(200, anthropic_message("hello")));
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let _ = resp.bytes().await;

    // Usage is written asynchronously.
    let mut rows = 0i64;
    for _ in 0..50 {
        rows = {
            let conn = h.db.conn.lock().unwrap();
            conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
                .unwrap_or(0)
        };
        if rows > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(rows > 0, "usage row must be written");
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn spend_limit_skips_provider_when_failover_is_on() {
    let a = MockUpstream::default();
    let b = MockUpstream::default();
    b.push(MockResponse::Json(200, anthropic_message("from p2")));
    let a_url = a.clone().serve().await;
    let b_url = b.clone().serve().await;
    // A daily limit of 0 is reached immediately.
    let h =
        Harness::claude_with_limits(&[("p1", &a_url), ("p2", &b_url)], true, &[("p1", "0")]).await;

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(a.hits(), 0, "over-limit provider must not be called");
    assert_eq!(b.hits(), 1);
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn spend_limit_blocks_request_when_failover_is_off() {
    let a = MockUpstream::default();
    let a_url = a.clone().serve().await;
    let h = Harness::claude_with_limits(&[("p1", &a_url)], false, &[("p1", "0")]).await;

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 402);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["error"]["type"], "billing_error");
    assert_eq!(a.hits(), 0);
    h.shutdown().await;
}

/// CO-01: seed spend and a budget directly in the harness database.
fn seed_budget(h: &Harness, budget: crate::services::usage_controls::budget::Budget, spent: f64) {
    {
        let conn = h.db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                total_cost_usd, latency_ms, status_code, created_at)
             VALUES ('seed-spend', 'p1', 'claude', 'm', ?1, 1, 200, ?2)",
            rusqlite::params![spent.to_string(), chrono::Utc::now().timestamp()],
        )
        .unwrap();
    }
    crate::services::usage_controls::budget::save_budgets(&h.db, &[budget]).unwrap();
}

fn hard_budget(
    scope: crate::services::usage_controls::budget::BudgetScope,
) -> crate::services::usage_controls::budget::Budget {
    use crate::services::usage_controls::budget::*;
    Budget {
        id: "b1".into(),
        name: "Team cap".into(),
        scope,
        app: Some("claude".into()),
        provider_id: Some("p1".into()),
        period: BudgetPeriod::Monthly,
        amount_usd: 1.0,
        thresholds: vec![50, 80, 100],
        action: BudgetAction::Block,
        enabled: true,
        project_id: None,
        week_start: None,
        rolling_hours: None,
        unpriced_usd_per_mtok: None,
    }
}

#[tokio::test]
#[serial]
async fn hard_budget_blocks_with_provider_limit_exceeded() {
    let a = MockUpstream::default();
    let a_url = a.clone().serve().await;
    let h = Harness::claude(&[("p1", &a_url)], false).await;
    seed_budget(
        &h,
        hard_budget(crate::services::usage_controls::budget::BudgetScope::Global),
        2.0,
    );

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 402);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["error"]["type"], "billing_error");
    assert_eq!(a.hits(), 0, "blocked budget must not reach upstream");
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn provider_budget_block_fails_over_to_the_next_provider() {
    let a = MockUpstream::default();
    let a_url = a.clone().serve().await;
    let b = MockUpstream::default();
    b.push(MockResponse::Json(200, anthropic_message("from p2")));
    let b_url = b.clone().serve().await;
    let h = Harness::claude(&[("p1", &a_url), ("p2", &b_url)], true).await;
    seed_budget(
        &h,
        hard_budget(crate::services::usage_controls::budget::BudgetScope::Provider),
        2.0,
    );

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(a.hits(), 0);
    assert_eq!(b.hits(), 1);
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn notify_budget_never_blocks() {
    let a = MockUpstream::default();
    a.push(MockResponse::Json(200, anthropic_message("ok")));
    let a_url = a.clone().serve().await;
    let h = Harness::claude(&[("p1", &a_url)], false).await;
    let mut budget = hard_budget(crate::services::usage_controls::budget::BudgetScope::Global);
    budget.action = crate::services::usage_controls::budget::BudgetAction::Notify;
    seed_budget(&h, budget, 2.0);

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(a.hits(), 1);
    h.shutdown().await;
}

/// Raw upstream that records the exact request-head bytes it receives.
async fn raw_recording_upstream() -> (String, Arc<Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let heads = Arc::new(Mutex::new(Vec::new()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let heads_task = heads.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let heads = heads_task.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    // One request at a time: head + Content-Length body.
                    while let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..end]).to_string();
                        let len = head
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if buf.len() < end + 4 + len {
                            break;
                        }
                        buf.drain(..end + 4 + len);
                        heads.lock().unwrap().push(head);
                        let body = anthropic_message("ok").to_string();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        if sock.write_all(resp.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                }
            });
        }
    });
    (format!("http://{addr}"), heads)
}

/// PRX-05: each request on a keep-alive connection keeps its own casing.
#[tokio::test]
#[serial]
async fn header_casing_is_tracked_per_request_on_keep_alive_connections() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (url, heads) = raw_recording_upstream().await;
    let h = Harness::claude(&[("p1", &url)], false).await;

    let addr = h.base.trim_start_matches("http://").to_string();
    let mut sock = tokio::net::TcpStream::connect(&addr).await.unwrap();
    for (i, custom) in ["X-Custom-First", "x-CUSTOM-second"].iter().enumerate() {
        let body = SIMPLE_REQUEST;
        let req = format!(
            "POST /v1/messages HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n\
             anthropic-version: 2023-06-01\r\n{custom}: {i}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        sock.write_all(req.as_bytes()).await.unwrap();
        // Read one response (headers + Content-Length body).
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = sock.read(&mut chunk).await.unwrap();
            assert!(n > 0, "proxy closed the connection");
            buf.extend_from_slice(&chunk[..n]);
            if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..end]).to_lowercase();
                let len = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if buf.len() >= end + 4 + len {
                    break;
                }
            }
        }
    }

    let heads = heads.lock().unwrap().clone();
    assert_eq!(heads.len(), 2);
    assert!(heads[0].contains("X-Custom-First: 0"), "{}", heads[0]);
    assert!(heads[1].contains("x-CUSTOM-second: 1"), "{}", heads[1]);
    assert!(!heads[1].contains("X-Custom-First"), "{}", heads[1]);
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn same_provider_retry_recovers_from_transient_error() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Json(
        503,
        json!({"error": {"message": "busy"}}),
    ));
    upstream.push(MockResponse::Json(200, anthropic_message("after retry")));
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], true).await;
    let policy = crate::proxy::types::FailoverPolicy {
        per_provider_retries: 1,
        retry_backoff_ms: 100,
        ..Default::default()
    };
    h.db.set_setting(
        &crate::proxy::types::FailoverPolicy::setting_key("claude"),
        &serde_json::to_string(&policy).unwrap(),
    )
    .unwrap();

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "after retry");
    assert_eq!(upstream.hits(), 2);
    h.shutdown().await;
}

/// Upstream that answers `status` (with an Anthropic body on 200) without
/// keeping the request body. Runs on its own OS thread/runtime so its
/// allocations are not attributed to the proxy by `test_alloc`.
fn plain_upstream(status: u16) -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let app = axum::Router::new()
                .fallback(move |body: Bytes| async move {
                    drop(body);
                    let payload = if status == 200 {
                        anthropic_message("ok").to_string()
                    } else {
                        json!({"error": {"message": "down"}}).to_string()
                    };
                    Response::builder()
                        .status(status)
                        .header("content-type", "application/json")
                        .body(Body::from(payload))
                        .unwrap()
                })
                .layer(axum::extract::DefaultBodyLimit::disable());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(format!("http://{}", listener.local_addr().unwrap()))
                .unwrap();
            axum::serve(listener, app).await.unwrap();
        });
    });
    rx.recv().unwrap()
}

fn big_request(bytes: usize) -> String {
    format!(
        r#"{{"model":"claude-test","max_tokens":16,"messages":[{{"role":"user","content":"{}"}}]}}"#,
        "x".repeat(bytes)
    )
}

/// Send `body` to the proxy from a separate OS thread and return the peak
/// heap allocated on *this* thread (the proxy's runtime) meanwhile.
async fn peak_for(h: &Harness, body: &str) -> (usize, u16) {
    let url = format!("{}/v1/messages", h.base);
    let body = Bytes::from(body.to_string());
    crate::test_alloc::start();
    let client = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let resp = reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .post(url)
                .header("content-type", "application/json")
                .header("x-api-key", "PROXY_MANAGED")
                .header("anthropic-version", "2023-06-01")
                .body(body)
                .send()
                .await
                .expect("request");
            let status = resp.status().as_u16();
            let _ = resp.bytes().await;
            status
        })
    });
    // Keep driving the proxy on this runtime until the client finishes.
    let status = loop {
        if client.is_finished() {
            break client.join().unwrap();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    (crate::test_alloc::stop(), status)
}

/// PRX-11 / NX-01: a 50 MB request stays under 2x the body in proxy heap, and
/// two extra failover attempts add no memory. The request frames are parsed
/// without a contiguous copy (`inbound_json`), the parsed request is borrowed
/// by every attempt (no model mapping or rewrite here, so no per-attempt
/// copy), and the outbound JSON is serialized in 256 KB chunks straight into
/// the upstream connection (`outbound_body`). Measured ~1.1x; it was ~3x
/// after PRX-11 and ~7x before it.
#[tokio::test]
#[serial]
async fn failover_attempts_do_not_copy_a_large_request_body() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    const BODY: usize = 50 * 1024 * 1024;
    let request = big_request(BODY);

    let ok = plain_upstream(200);
    let single = Harness::claude(&[("p1", &ok)], true).await;
    let (one_attempt, status) = peak_for(&single, &request).await;
    assert_eq!(status, 200);
    single.shutdown().await;

    let failover = Harness::claude(
        &[
            ("p1", &plain_upstream(503)),
            ("p2", &plain_upstream(502)),
            ("p3", &plain_upstream(200)),
        ],
        true,
    )
    .await;
    let (three_attempts, status) = peak_for(&failover, &request).await;
    assert_eq!(status, 200);
    failover.shutdown().await;

    let mb = |b: usize| b as f64 / (1024.0 * 1024.0);
    eprintln!(
        "NX-01 proxy peak heap: 1 attempt {:.1} MB, 3 attempts {:.1} MB (body {:.1} MB)",
        mb(one_attempt),
        mb(three_attempts),
        mb(BODY)
    );
    // NX-01 acceptance: peak < 2x the body for 1 and 3 attempts.
    for (attempts, peak) in [(1, one_attempt), (3, three_attempts)] {
        assert!(
            peak < 2 * BODY,
            "{attempts} attempt(s) peaked at {peak} bytes (>= 2x the body)"
        );
        // Regression guard with headroom over the measured ~1.1x.
        assert!(
            peak < BODY + BODY / 2,
            "{attempts} attempt(s) peaked at {peak} bytes (>= 1.5x the body)"
        );
    }
    assert!(
        three_attempts < one_attempt + BODY / 10,
        "extra attempts must not copy the body: {three_attempts} vs {one_attempt}"
    );
}

/// A multi-megabyte Claude request with escapes, non-ASCII text, nested
/// objects in non-canonical key order and a schema property named `_…`.
fn large_wire_request() -> Value {
    json!({
        "model": "claude-test",
        "max_tokens": 16,
        "stream": false,
        "system": [{"type": "text", "text": "sys"}],
        "messages": [{
            "role": "user",
            "content": [{
                "type": "text",
                "text": "line\n\t\"quoted\" \\ / é 中文 🎉 \u{1}\u{7f} ".repeat(100_000),
            }],
        }],
        "tools": [{
            "name": "t",
            "input_schema": {"type": "object", "properties": {"_name": {"type": "string"}}},
        }],
        "temperature": 0.25,
    })
}

/// What the forwarder sent before NX-01: the filtered, canonicalized body
/// serialized into one buffer.
fn buffered_wire_bytes(request: &Value) -> Vec<u8> {
    let prepared = crate::proxy::json_canonical::canonicalize_value(
        crate::proxy::body_filter::filter_private_params_with_whitelist(request.clone(), &[]),
    );
    serde_json::to_vec(&prepared).unwrap()
}

/// NX-01: a large request is parsed from its frames, borrowed by each attempt
/// and serialized in chunks into the upstream socket, yet every upstream sees
/// exactly the bytes the buffered serializer produced (same canonical key
/// order, escapes and Content-Length), and failover still works. A body with
/// a private `_…` field takes the copy-and-filter path and matches too.
#[tokio::test]
#[serial]
async fn large_request_bytes_on_the_wire_are_unchanged_across_failover() {
    let failing = MockUpstream::default();
    failing.always(MockResponse::Json(
        503,
        json!({"error": {"message": "down"}}),
    ));
    let good = MockUpstream::default();
    good.always(MockResponse::Json(200, anthropic_message("ok")));
    let failing_url = failing.clone().serve().await;
    let good_url = good.clone().serve().await;
    let h = Harness::claude(&[("p1", &failing_url), ("p2", &good_url)], true).await;

    let request = large_wire_request();
    let client_bytes = serde_json::to_string(&request).unwrap();
    assert!(client_bytes.len() > 3 * 1024 * 1024);
    let expected = buffered_wire_bytes(&request);
    assert_ne!(
        client_bytes.as_bytes(),
        expected.as_slice(),
        "keys get reordered"
    );

    let resp = h.post_messages(&client_bytes).await;
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "ok");
    for upstream in [&failing, &good] {
        let bodies = upstream.raw_bodies.lock().unwrap();
        assert_eq!(bodies.len(), 1);
        assert!(
            bodies[0].as_ref() == expected.as_slice(),
            "wire bytes differ"
        );
    }
    let headers = good.last_headers.lock().unwrap().clone().unwrap();
    assert_eq!(
        headers["content-length"].to_str().unwrap(),
        expected.len().to_string()
    );

    let mut with_private = request.clone();
    with_private["_internal_trace"] = json!("not for upstream");
    let resp = h.post_messages(&with_private.to_string()).await;
    assert_eq!(resp.status(), 200);
    let last = good.raw_bodies.lock().unwrap().last().cloned().unwrap();
    assert!(
        last.as_ref() == expected.as_slice(),
        "private field filtered"
    );
    h.shutdown().await;
}

/// NX-01: a large request converted for an `openai_responses` provider goes
/// through the pooled reqwest client as a streamed body with an exact
/// Content-Length; the upstream receives complete, canonical JSON.
#[tokio::test]
#[serial]
async fn large_converted_request_streams_through_pooled_client() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Json(
        200,
        json!({
            "id": "resp_1",
            "object": "response",
            "status": "completed",
            "model": "gpt-test",
            "output": [{
                "type": "message",
                "id": "msg_1",
                "role": "assistant",
                "status": "completed",
                "content": [{"type": "output_text", "text": "big ok", "annotations": []}]
            }],
            "usage": {"input_tokens": 7, "output_tokens": 3, "total_tokens": 10}
        }),
    ));
    let url = upstream.clone().serve().await;
    let h = Harness::claude_custom(&[("p1", &url)], false, responses_provider).await;

    let request = large_wire_request();
    let resp = h.post_messages(&request.to_string()).await;
    let status = resp.status();
    let raw = resp.text().await.unwrap();
    assert_eq!(status, 200, "{raw}");

    let sent = upstream.raw_bodies.lock().unwrap()[0].clone();
    let headers = upstream.last_headers.lock().unwrap().clone().unwrap();
    assert_eq!(
        headers["content-length"].to_str().unwrap(),
        sent.len().to_string()
    );
    assert!(headers.get("transfer-encoding").is_none());
    let parsed: Value = serde_json::from_slice(&sent).unwrap();
    assert!(
        serde_json::to_vec(&parsed).unwrap() == sent.as_ref(),
        "the converted body is sent in canonical form"
    );
    let text = request["messages"][0]["content"][0]["text"]
        .as_str()
        .unwrap();
    assert!(parsed
        .to_string()
        .contains(&serde_json::to_string(text).unwrap()[1..100]));
    h.shutdown().await;
}

// ---------------------------------------------------------------------------
// N1 · Proxy intelligence (PX-01, PX-07, PX-08, PX-11, PX-13, PX-14)
// ---------------------------------------------------------------------------

/// PX-01: a 429 with `Retry-After: 30` parks the provider for 30 s without
/// counting a breaker failure; the next request skips it.
#[tokio::test]
#[serial]
async fn retry_after_parks_provider_without_tripping_breaker() {
    let limited = MockUpstream::default();
    limited.push(MockResponse::JsonWithHeaders(
        429,
        json!({"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}),
        vec![("retry-after", "30")],
    ));
    let good = MockUpstream::default();
    good.always(MockResponse::Json(200, anthropic_message("from p2")));
    let limited_url = limited.clone().serve().await;
    let good_url = good.clone().serve().await;
    let h = Harness::claude(&[("p1", &limited_url), ("p2", &good_url)], true).await;
    // Even a one-failure breaker must stay closed: parking is not a failure.
    let mut app = h.db.get_proxy_config_for_app("claude").await.unwrap();
    app.circuit_failure_threshold = 1;
    h.db.update_proxy_config_for_app(app).await.unwrap();

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "from p2");
    assert_eq!(limited.hits(), 1);

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(limited.hits(), 1, "parked provider must be skipped");
    assert_eq!(good.hits(), 2);

    let stats = h.breaker("p1").await;
    assert_eq!(stats.state, crate::proxy::CircuitState::Closed);
    assert_eq!(stats.failed_requests, 0, "a park is not a breaker failure");
    let until = stats.rate_limited_until.expect("rate-limit reset exposed");
    let remaining = until - chrono::Utc::now().timestamp_millis();
    assert!((25_000..=30_000).contains(&remaining), "{remaining}");
    h.shutdown().await;
}

/// PX-07: two requests of the same session stay on the provider that served
/// the first one while it is healthy, even when the queue's P1 recovers.
#[tokio::test]
#[serial]
async fn sticky_session_keeps_conversation_on_same_provider() {
    let p1 = MockUpstream::default();
    p1.push(MockResponse::Json(
        503,
        json!({"error": {"message": "blip"}}),
    ));
    p1.always(MockResponse::Json(200, anthropic_message("from p1")));
    let p2 = MockUpstream::default();
    p2.always(MockResponse::Json(200, anthropic_message("from p2")));
    let p1_url = p1.clone().serve().await;
    let p2_url = p2.clone().serve().await;
    let h = Harness::claude(&[("p1", &p1_url), ("p2", &p2_url)], true).await;
    h.set_policy(&crate::proxy::types::FailoverPolicy {
        sticky_sessions: true,
        ..Default::default()
    });
    let session = [("x-claude-code-session-id", "session-abc")];

    // P1 blips once: the conversation fails over to P2 and is pinned there.
    let resp = h.post_messages_with_headers(SIMPLE_REQUEST, &session).await;
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "from p2");

    // Same session: stays on P2 although P1 is healthy again.
    let resp = h.post_messages_with_headers(SIMPLE_REQUEST, &session).await;
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "from p2");
    assert_eq!(p2.hits(), 2);

    // A different session starts on P1 as usual.
    let other = [("x-claude-code-session-id", "session-xyz")];
    let resp = h.post_messages_with_headers(SIMPLE_REQUEST, &other).await;
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "from p1");
    h.shutdown().await;
}

/// PX-07 with weighted balancing: every turn of one session hits one provider.
#[tokio::test]
#[serial]
async fn sticky_session_overrides_weighted_balancing() {
    let p1 = MockUpstream::default();
    p1.always(MockResponse::Json(200, anthropic_message("from p1")));
    let p2 = MockUpstream::default();
    p2.always(MockResponse::Json(200, anthropic_message("from p2")));
    let p1_url = p1.clone().serve().await;
    let p2_url = p2.clone().serve().await;
    let h = Harness::claude(&[("p1", &p1_url), ("p2", &p2_url)], true).await;
    h.set_policy(&crate::proxy::types::FailoverPolicy {
        sticky_sessions: true,
        balancing: crate::proxy::types::BalancingStrategy::Weighted,
        ..Default::default()
    });
    let session = [("x-claude-code-session-id", "weighted-session")];
    for _ in 0..12 {
        let resp = h.post_messages_with_headers(SIMPLE_REQUEST, &session).await;
        assert_eq!(resp.status(), 200);
    }
    assert!(
        (p1.hits() == 12 && p2.hits() == 0) || (p1.hits() == 0 && p2.hits() == 12),
        "p1={} p2={}",
        p1.hits(),
        p2.hits()
    );
    h.shutdown().await;
}

/// PX-08: with a limit of 2 on P1, a third concurrent request spills to P2.
#[tokio::test]
#[serial]
async fn concurrency_limit_spills_third_request_to_next_provider() {
    let p1 = MockUpstream::default();
    p1.always(MockResponse::Slow(
        Duration::from_millis(800),
        anthropic_message("from p1"),
    ));
    let p2 = MockUpstream::default();
    p2.always(MockResponse::Json(200, anthropic_message("from p2")));
    let p1_url = p1.clone().serve().await;
    let p2_url = p2.clone().serve().await;
    let h = Harness::claude(&[("p1", &p1_url), ("p2", &p2_url)], true).await;
    h.set_policy(&crate::proxy::types::FailoverPolicy {
        max_concurrency: [("p1".to_string(), 2)].into_iter().collect(),
        ..Default::default()
    });

    let (a, b, c) = tokio::join!(
        h.post_messages(SIMPLE_REQUEST),
        h.post_messages(SIMPLE_REQUEST),
        async {
            // Start last so both P1 slots are taken.
            tokio::time::sleep(Duration::from_millis(200)).await;
            h.post_messages(SIMPLE_REQUEST).await
        }
    );
    let mut texts = Vec::new();
    for resp in [a, b, c] {
        assert_eq!(resp.status(), 200);
        let body: Value = resp.json().await.unwrap();
        texts.push(body["content"][0]["text"].as_str().unwrap().to_string());
    }
    assert_eq!(p1.hits(), 2, "{texts:?}");
    assert_eq!(p2.hits(), 1, "{texts:?}");
    assert_eq!(texts[2], "from p2");
    h.shutdown().await;
}

/// PX-08: on the last (here: only) provider an excess request waits for a
/// slot instead of failing.
#[tokio::test]
#[serial]
async fn concurrency_limit_queues_on_last_provider() {
    let p1 = MockUpstream::default();
    p1.always(MockResponse::Slow(
        Duration::from_millis(400),
        anthropic_message("from p1"),
    ));
    let p1_url = p1.clone().serve().await;
    let h = Harness::claude(&[("p1", &p1_url)], false).await;
    h.set_policy(&crate::proxy::types::FailoverPolicy {
        max_concurrency: [("p1".to_string(), 1)].into_iter().collect(),
        ..Default::default()
    });

    let started = std::time::Instant::now();
    let (a, b) = tokio::join!(
        h.post_messages(SIMPLE_REQUEST),
        h.post_messages(SIMPLE_REQUEST)
    );
    assert_eq!(a.status(), 200);
    assert_eq!(b.status(), 200);
    let _ = (a.bytes().await, b.bytes().await);
    assert_eq!(p1.hits(), 2);
    assert!(
        started.elapsed() >= Duration::from_millis(800),
        "requests must be serialized: {:?}",
        started.elapsed()
    );
    h.shutdown().await;
}

/// PX-14: when every provider's breaker is open, Claude clients get an
/// Anthropic-shaped error naming the providers and the next probe time.
#[tokio::test]
#[serial]
async fn all_providers_down_returns_protocol_error_with_next_probe() {
    let a = MockUpstream::default();
    a.always(MockResponse::Json(500, json!({"error": {"message": "a"}})));
    let b = MockUpstream::default();
    b.always(MockResponse::Json(502, json!({"error": {"message": "b"}})));
    let a_url = a.clone().serve().await;
    let b_url = b.clone().serve().await;
    let h = Harness::claude(&[("p1", &a_url), ("p2", &b_url)], true).await;
    let mut app = h.db.get_proxy_config_for_app("claude").await.unwrap();
    app.circuit_failure_threshold = 1;
    h.db.update_proxy_config_for_app(app).await.unwrap();

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert!(resp.status().is_server_error());

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 503);
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .expect("retry-after header");
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["type"], "overloaded_error");
    let msg = body["error"]["message"].as_str().unwrap();
    assert!(msg.contains("P1") && msg.contains("P2"), "{msg}");
    assert!(
        msg.contains(&format!("Next probe in {retry_after}s")),
        "{msg}"
    );
    assert_eq!(a.hits(), 1);
    assert_eq!(b.hits(), 1);
    h.shutdown().await;
}

/// PX-14: the opt-in emergency provider serves requests when every queue
/// provider is down, ignoring breakers.
#[tokio::test]
#[serial]
async fn emergency_provider_serves_when_all_providers_are_down() {
    let a = MockUpstream::default();
    a.always(MockResponse::Json(500, json!({"error": {"message": "a"}})));
    let e = MockUpstream::default();
    e.always(MockResponse::Json(200, anthropic_message("from emergency")));
    let a_url = a.clone().serve().await;
    let e_url = e.clone().serve().await;
    let h = Harness::claude(&[("p1", &a_url), ("em", &e_url)], true).await;
    h.db.remove_from_failover_queue("claude", "em").unwrap();
    let mut app = h.db.get_proxy_config_for_app("claude").await.unwrap();
    app.circuit_failure_threshold = 1;
    h.db.update_proxy_config_for_app(app).await.unwrap();

    // Without an emergency provider the request fails.
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert!(resp.status().is_server_error());
    assert_eq!(e.hits(), 0);

    h.set_policy(&crate::proxy::types::FailoverPolicy {
        emergency_provider_id: Some("em".into()),
        ..Default::default()
    });
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "from emergency");
    assert_eq!(a.hits(), 1, "open breaker keeps P1 out");
    h.shutdown().await;
}

/// PL-07: a one-click local-model provider (Ollama-style OpenAI Chat
/// upstream) serves a Claude client through the proxy's conversion, with the
/// mapped local model and zero cost.
#[tokio::test]
#[serial]
async fn local_model_provider_serves_claude_clients_via_chat_conversion() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Json(
        200,
        json!({
            "id": "chatcmpl-1",
            "object": "chat.completion",
            "model": "llama3.2",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "hi from ollama"},
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 5, "completion_tokens": 4, "total_tokens": 9}
        }),
    ));
    let url = upstream.clone().serve().await;
    let h = Harness::claude_custom(&[("p1", &url)], false, |id, provider| {
        let local = crate::services::local_models::build_provider(
            &AppType::Claude,
            crate::services::local_models::LocalRuntime::Ollama,
            &url,
            "llama3.2",
        )
        .unwrap();
        *provider = Provider {
            id: id.to_string(),
            ..local
        };
    })
    .await;

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    let status = resp.status();
    let raw = resp.text().await.unwrap();
    assert_eq!(status, 200, "{raw}");
    let body: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(body["type"], "message");
    assert_eq!(body["content"][0]["text"], "hi from ollama");

    let sent = upstream.last_body.lock().unwrap().clone().unwrap();
    assert_eq!(sent["model"], "llama3.2", "{sent}");
    assert!(
        sent.get("messages").is_some(),
        "upstream got Chat messages: {sent}"
    );

    let cost: String = wait_for(|| {
        h.db.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT total_cost_usd FROM proxy_request_logs LIMIT 1",
                [],
                |r| r.get(0),
            )
            .ok()
    })
    .await;
    assert_eq!(cost.parse::<f64>().unwrap(), 0.0, "local models are free");
    h.shutdown().await;
}

fn responses_provider(_id: &str, provider: &mut Provider) {
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_responses".to_string()),
        ..Default::default()
    });
}

/// PX-11: Claude-format client → `openai_responses` provider, plain text.
#[tokio::test]
#[serial]
async fn openai_responses_provider_text() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Json(
        200,
        json!({
            "id": "resp_1",
            "object": "response",
            "status": "completed",
            "model": "gpt-test",
            "output": [{
                "type": "message",
                "id": "msg_1",
                "role": "assistant",
                "status": "completed",
                "content": [{"type": "output_text", "text": "hello from responses", "annotations": []}]
            }],
            "usage": {"input_tokens": 7, "output_tokens": 3, "total_tokens": 10}
        }),
    ));
    let url = upstream.clone().serve().await;
    let h = Harness::claude_custom(&[("p1", &url)], false, responses_provider).await;

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    let status = resp.status();
    let raw = resp.text().await.unwrap();
    assert_eq!(status, 200, "{raw}");
    let body: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(body["type"], "message");
    assert_eq!(body["role"], "assistant");
    assert_eq!(body["content"][0]["type"], "text");
    assert_eq!(body["content"][0]["text"], "hello from responses");
    assert_eq!(body["stop_reason"], "end_turn");
    assert_eq!(body["usage"]["output_tokens"], 3);

    let sent = upstream.last_body.lock().unwrap().clone().unwrap();
    assert!(
        sent.get("input").is_some(),
        "upstream got Responses input: {sent}"
    );
    assert!(sent.get("messages").is_none(), "{sent}");
    h.shutdown().await;
}

/// PX-11: tool definitions go out as Responses tools and a `function_call`
/// comes back as an Anthropic `tool_use` block.
#[tokio::test]
#[serial]
async fn openai_responses_provider_tool_use() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Json(
        200,
        json!({
            "id": "resp_2",
            "object": "response",
            "status": "completed",
            "model": "gpt-test",
            "output": [{
                "type": "function_call",
                "id": "fc_1",
                "call_id": "call_weather",
                "name": "get_weather",
                "arguments": "{\"city\":\"Paris\"}",
                "status": "completed"
            }],
            "usage": {"input_tokens": 20, "output_tokens": 5, "total_tokens": 25}
        }),
    ));
    let url = upstream.clone().serve().await;
    let h = Harness::claude_custom(&[("p1", &url)], false, responses_provider).await;

    let request = json!({
        "model": "claude-test",
        "max_tokens": 64,
        "tools": [{
            "name": "get_weather",
            "description": "Weather for a city",
            "input_schema": {
                "type": "object",
                "properties": {"city": {"type": "string"}},
                "required": ["city"]
            }
        }],
        "messages": [{"role": "user", "content": "Weather in Paris?"}]
    })
    .to_string();
    let resp = h.post_messages(&request).await;
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    let tool = body["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["type"] == "tool_use")
        .unwrap_or_else(|| panic!("tool_use block: {body}"))
        .clone();
    assert_eq!(tool["id"], "call_weather");
    assert_eq!(tool["name"], "get_weather");
    assert_eq!(tool["input"]["city"], "Paris");
    assert_eq!(body["stop_reason"], "tool_use");

    let sent = upstream.last_body.lock().unwrap().clone().unwrap();
    let tools = sent["tools"].as_array().expect("tools forwarded");
    assert_eq!(tools[0]["type"], "function");
    assert_eq!(tools[0]["name"], "get_weather");
    h.shutdown().await;
}

/// PX-11: Responses SSE is converted into Anthropic SSE events.
#[tokio::test]
#[serial]
async fn openai_responses_provider_streaming() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Sse {
        chunks: vec![
            "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_3\",\"model\":\"gpt-test\",\"status\":\"in_progress\",\"output\":[]}}\n\n",
            "event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_3\",\"role\":\"assistant\",\"content\":[]}}\n\n",
            "event: response.content_part.added\ndata: {\"type\":\"response.content_part.added\",\"item_id\":\"msg_3\",\"output_index\":0,\"content_index\":0,\"part\":{\"type\":\"output_text\",\"text\":\"\"}}\n\n",
            "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_3\",\"output_index\":0,\"content_index\":0,\"delta\":\"Hel\"}\n\n",
            "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_3\",\"output_index\":0,\"content_index\":0,\"delta\":\"lo\"}\n\n",
            "event: response.output_text.done\ndata: {\"type\":\"response.output_text.done\",\"item_id\":\"msg_3\",\"output_index\":0,\"content_index\":0,\"text\":\"Hello\"}\n\n",
            "event: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":0,\"item\":{\"type\":\"message\",\"id\":\"msg_3\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"Hello\"}]}}\n\n",
            "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_3\",\"model\":\"gpt-test\",\"status\":\"completed\",\"output\":[{\"type\":\"message\",\"id\":\"msg_3\",\"role\":\"assistant\",\"content\":[{\"type\":\"output_text\",\"text\":\"Hello\"}]}],\"usage\":{\"input_tokens\":4,\"output_tokens\":2,\"total_tokens\":6}}}\n\n",
        ],
        delay: Duration::from_millis(5),
        stall: false,
    });
    let url = upstream.clone().serve().await;
    let h = Harness::claude_custom(&[("p1", &url)], false, responses_provider).await;

    let resp = h.post_messages(STREAM_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let text = resp.text().await.unwrap();
    for event in [
        "event: message_start",
        "event: content_block_start",
        "event: content_block_delta",
        "event: message_delta",
        "event: message_stop",
    ] {
        assert!(text.contains(event), "missing {event}: {text}");
    }
    let deltas: String = text
        .lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .filter_map(|d| serde_json::from_str::<Value>(d).ok())
        .filter(|v| v["type"] == "content_block_delta")
        .filter_map(|v| v["delta"]["text"].as_str().map(str::to_string))
        .collect();
    assert_eq!(deltas, "Hello");
    h.shutdown().await;
}

/// Upstream whose every new connection costs `setup` before it is served,
/// like a TCP + TLS handshake. Counts accepted connections.
async fn slow_handshake_upstream(setup: Duration) -> (String, Arc<AtomicUsize>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let accepted = Arc::new(AtomicUsize::new(0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let counter = accepted.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            counter.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                tokio::time::sleep(setup).await;
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = sock.read(&mut chunk).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    while let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..end]).to_string();
                        let len = head
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if buf.len() < end + 4 + len {
                            break;
                        }
                        buf.drain(..end + 4 + len);
                        let body = anthropic_message("ok").to_string();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        if sock.write_all(resp.as_bytes()).await.is_err() {
                            return;
                        }
                    }
                }
            });
        }
    });
    (format!("http://{addr}"), accepted)
}

/// Time to first byte of the first request after the proxy starts.
async fn first_request_ttfb(prewarm: bool) -> (Duration, usize) {
    const SETUP: Duration = Duration::from_millis(400);
    crate::proxy::prewarm::set_disabled_for_tests(!prewarm);
    let (url, accepted) = slow_handshake_upstream(SETUP).await;
    let h = Harness::claude(&[("p1", &url)], false).await;
    // Give the background pre-warm (if any) time to connect and finish the
    // simulated handshake, like a user who starts the CLI after the app.
    tokio::time::sleep(SETUP + Duration::from_millis(300)).await;

    let started = std::time::Instant::now();
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    let ttfb = started.elapsed();
    assert_eq!(resp.status(), 200);
    let _ = resp.bytes().await;
    let connections = accepted.load(Ordering::SeqCst);
    h.shutdown().await;
    crate::proxy::prewarm::set_disabled_for_tests(false);
    (ttfb, connections)
}

/// PX-13: pre-warming removes the connection setup from the first request.
#[tokio::test]
#[serial]
async fn prewarm_cuts_first_request_ttfb() {
    let (cold, cold_conns) = first_request_ttfb(false).await;
    let (warm, warm_conns) = first_request_ttfb(true).await;
    eprintln!("PX-13 first-request TTFB: cold {cold:?}, pre-warmed {warm:?}");
    assert!(cold >= Duration::from_millis(400), "cold {cold:?}");
    assert!(
        warm + Duration::from_millis(250) < cold,
        "pre-warmed {warm:?} vs cold {cold:?}"
    );
    assert_eq!(cold_conns, 1);
    assert_eq!(
        warm_conns, 1,
        "the request reused the pre-warmed connection"
    );
}

// ---------------------------------------------------------------------------
// PX-02/03/04/05/08/09/10/12: routing rules, inspector, replay, shadow,
// queue wait, response cache, hooks and metrics.
// ---------------------------------------------------------------------------

/// Poll `f` until it returns `Some` (async usage logging) or time out.
async fn wait_for<T>(mut f: impl FnMut() -> Option<T>) -> T {
    for _ in 0..100 {
        if let Some(v) = f() {
            return v;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    panic!("condition not met in time");
}

fn count_rows(db: &Database, sql: &str) -> i64 {
    let conn = db.conn.lock().unwrap();
    conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0)
}

fn routing_rule(
    name: &str,
    target: &str,
    conditions: crate::proxy::routing::RoutingConditions,
    rewrite: Option<&str>,
) -> crate::proxy::routing::RoutingRule {
    crate::proxy::routing::RoutingRule {
        id: String::new(),
        name: name.to_string(),
        enabled: true,
        conditions,
        target_provider_id: target.to_string(),
        model_rewrite: rewrite.map(str::to_string),
    }
}

/// PX-02: a model-glob rule sends matching requests to its target (with a
/// model rewrite); other requests keep the current provider. The log row
/// records the rule and the live config is never switched.
#[tokio::test]
#[serial]
async fn routing_rule_by_model_glob_targets_provider() {
    let p1 = MockUpstream::default();
    p1.always(MockResponse::Json(200, anthropic_message("from p1")));
    let p2 = MockUpstream::default();
    // A distinct message id: rows are keyed by it.
    let mut p2_message = anthropic_message("from p2");
    p2_message["id"] = json!("msg_p2");
    p2.always(MockResponse::Json(200, p2_message));
    let p1_url = p1.clone().serve().await;
    let p2_url = p2.clone().serve().await;
    let h = Harness::claude(&[("p1", &p1_url), ("p2", &p2_url)], false).await;
    crate::proxy::routing::save_rules(
        &h.db,
        "claude",
        &[routing_rule(
            "haiku to cheap",
            "p2",
            crate::proxy::routing::RoutingConditions {
                model_glob: Some("claude-*haiku*".into()),
                ..Default::default()
            },
            Some("cheap-model"),
        )],
    )
    .unwrap();

    let haiku = r#"{"model":"claude-3-5-haiku-latest","max_tokens":16,"messages":[{"role":"user","content":"hi"}]}"#;
    let resp = h.post_messages(haiku).await;
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "from p2");
    assert_eq!(
        p2.last_body.lock().unwrap().clone().unwrap()["model"],
        "cheap-model"
    );

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "from p1");
    assert_eq!((p1.hits(), p2.hits()), (1, 1));

    let rule = wait_for(|| {
        let conn = h.db.conn.lock().unwrap();
        conn.query_row(
            "SELECT routing_rule_name FROM proxy_request_logs WHERE provider_id = 'p2'",
            [],
            |r| r.get::<_, Option<String>>(0),
        )
        .ok()
    })
    .await;
    assert_eq!(rule.as_deref(), Some("haiku to cheap"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        crate::settings::get_current_provider(&AppType::Claude).as_deref(),
        Some("p1"),
        "routing never switches the live provider"
    );
    h.shutdown().await;
}

/// PX-02: a size rule routes large requests only.
#[tokio::test]
#[serial]
async fn routing_rule_by_request_size() {
    let p1 = MockUpstream::default();
    p1.always(MockResponse::Json(200, anthropic_message("from p1")));
    let p2 = MockUpstream::default();
    p2.always(MockResponse::Json(200, anthropic_message("from p2")));
    let p1_url = p1.clone().serve().await;
    let p2_url = p2.clone().serve().await;
    let h = Harness::claude(&[("p1", &p1_url), ("p2", &p2_url)], true).await;
    crate::proxy::routing::save_rules(
        &h.db,
        "claude",
        &[routing_rule(
            "big prompts",
            "p2",
            crate::proxy::routing::RoutingConditions {
                min_body_bytes: Some(2_000),
                ..Default::default()
            },
            None,
        )],
    )
    .unwrap();

    let resp = h.post_messages(SIMPLE_REQUEST).await;
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "from p1");

    let big = json!({
        "model": "claude-test",
        "max_tokens": 16,
        "messages": [{"role": "user", "content": "x".repeat(4_000)}]
    })
    .to_string();
    let resp = h.post_messages(&big).await;
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "from p2");
    assert_eq!(
        p2.last_body.lock().unwrap().clone().unwrap()["model"],
        "claude-test"
    );
    assert_eq!((p1.hits(), p2.hits()), (1, 1));
    h.shutdown().await;
}

/// PX-03: with capture on, redacted bodies are stored and linked from the
/// live row; with capture off nothing is stored.
#[tokio::test]
#[serial]
async fn inspector_captures_redacted_bodies_only_when_enabled() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, anthropic_message("hello")));
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;
    let secret_request = r#"{"model":"claude-test","max_tokens":16,"metadata":{"api_key":"sk-leak-123"},"messages":[{"role":"user","content":"hi"}]}"#;

    let resp = h.post_messages(secret_request).await;
    let _ = resp.bytes().await;
    wait_for(|| (count_rows(&h.db, "SELECT COUNT(*) FROM proxy_request_logs") == 1).then_some(()))
        .await;
    assert_eq!(
        count_rows(&h.db, "SELECT COUNT(*) FROM proxy_request_bodies"),
        0,
        "capture is off by default"
    );

    crate::proxy::inspector::save_capture_settings(
        &h.db,
        &crate::proxy::inspector::CaptureSettings {
            enabled: true,
            max_body_kb: 64,
        },
    )
    .unwrap();
    let started = std::time::Instant::now();
    let resp = h.post_messages(secret_request).await;
    let _ = resp.bytes().await;
    let row = wait_for(|| {
        crate::proxy::inspector::list_live_logs(
            &h.db,
            Some("claude"),
            10,
            chrono::Utc::now().timestamp(),
        )
        .ok()
        .and_then(|rows| rows.into_iter().find(|r| r.capture_id.is_some()))
    })
    .await;
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "new rows are visible within 1 s"
    );
    let bodies = crate::proxy::inspector::get_capture(
        &h.db,
        row.capture_id.as_deref().unwrap(),
        chrono::Utc::now().timestamp(),
    )
    .unwrap()
    .unwrap();
    let request = bodies.request_body.unwrap();
    assert!(!request.contains("sk-leak-123"), "{request}");
    assert!(request.contains("\"max_tokens\": 16"));
    assert!(bodies.response_body.unwrap().contains("hello"));
    assert_eq!(bodies.endpoint, "/v1/messages");
    h.shutdown().await;
}

/// PX-08: queue wait is recorded on the request row.
#[tokio::test]
#[serial]
async fn queue_wait_is_recorded_in_request_logs() {
    let p1 = MockUpstream::default();
    p1.always(MockResponse::Slow(
        Duration::from_millis(300),
        anthropic_message("from p1"),
    ));
    let p1_url = p1.clone().serve().await;
    let h = Harness::claude(&[("p1", &p1_url)], false).await;
    h.set_policy(&crate::proxy::types::FailoverPolicy {
        max_concurrency: [("p1".to_string(), 1)].into_iter().collect(),
        ..Default::default()
    });
    let body_a =
        r#"{"model":"claude-test","max_tokens":16,"messages":[{"role":"user","content":"a"}]}"#;
    let body_b =
        r#"{"model":"claude-test","max_tokens":16,"messages":[{"role":"user","content":"b"}]}"#;
    let (a, b) = tokio::join!(h.post_messages(body_a), h.post_messages(body_b));
    let _ = (a.bytes().await, b.bytes().await);
    let waited: i64 = wait_for(|| {
        let conn = h.db.conn.lock().unwrap();
        conn.query_row(
            "SELECT MAX(queue_wait_ms) FROM proxy_request_logs",
            [],
            |r| r.get::<_, Option<i64>>(0),
        )
        .ok()
        .flatten()
    })
    .await;
    assert!(waited >= 200, "second request waited {waited} ms");
    let rows =
        crate::proxy::inspector::list_live_logs(&h.db, None, 10, chrono::Utc::now().timestamp())
            .unwrap();
    assert!(rows.iter().any(|r| r.queue_wait_ms.unwrap_or(0) >= 200));
    h.shutdown().await;
}

/// PX-04: replay sends the captured request to another provider without
/// streaming, returns both responses, logs it with the `replay` tag only and
/// never switches the live provider or touches its breaker.
#[tokio::test]
#[serial]
async fn replay_sends_captured_request_to_another_provider() {
    let p1 = MockUpstream::default();
    p1.always(MockResponse::Sse {
        chunks: vec![
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"model\":\"claude-test\",\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        ],
        delay: Duration::from_millis(5),
        stall: false,
    });
    let p2 = MockUpstream::default();
    p2.always(MockResponse::Json(200, anthropic_message("replayed on p2")));
    let p1_url = p1.clone().serve().await;
    let p2_url = p2.clone().serve().await;
    let h = Harness::claude(&[("p1", &p1_url), ("p2", &p2_url)], false).await;
    crate::proxy::inspector::save_capture_settings(
        &h.db,
        &crate::proxy::inspector::CaptureSettings {
            enabled: true,
            max_body_kb: 64,
        },
    )
    .unwrap();

    let resp = h.post_messages(STREAM_REQUEST).await;
    let _ = resp.text().await;
    let capture_id = wait_for(|| {
        crate::proxy::inspector::list_live_logs(&h.db, None, 10, chrono::Utc::now().timestamp())
            .ok()
            .and_then(|rows| rows.into_iter().find_map(|r| r.capture_id))
    })
    .await;

    let result = h.service.replay_request(&capture_id, "p2").await.unwrap();
    assert_eq!(result.replay.status_code, 200);
    assert!(result.replay.body.unwrap().contains("replayed on p2"));
    assert_eq!(result.replay.provider_id, "p2");
    assert_eq!(result.original.provider_id, "p1");
    assert!(result.original.body.unwrap().contains("message_start"));
    assert_eq!(
        p2.last_body.lock().unwrap().clone().unwrap()["stream"],
        false,
        "replay is non-streaming"
    );

    assert_eq!(
        count_rows(
            &h.db,
            "SELECT COUNT(*) FROM proxy_tagged_logs WHERE tag = 'replay' AND provider_id = 'p2'"
        ),
        1
    );
    assert_eq!(
        count_rows(
            &h.db,
            "SELECT COUNT(*) FROM proxy_request_logs WHERE provider_id = 'p2'"
        ),
        0,
        "replays never count toward usage limits"
    );
    assert_eq!(
        crate::settings::get_current_provider(&AppType::Claude).as_deref(),
        Some("p1")
    );
    assert!(
        h.service
            .circuit_breaker_stats("p2", "claude")
            .await
            .is_none(),
        "replay does not touch the shared breakers"
    );
    h.shutdown().await;
}

/// PX-05: sampled requests are duplicated to the shadow provider in the
/// background; the client response and latency do not depend on it.
#[tokio::test]
#[serial]
async fn shadow_traffic_is_duplicated_without_affecting_the_client() {
    let p1 = MockUpstream::default();
    p1.always(MockResponse::Sse {
        chunks: vec![
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m2\",\"model\":\"claude-test\",\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
        ],
        delay: Duration::from_millis(5),
        stall: false,
    });
    let shadow = MockUpstream::default();
    shadow.always(MockResponse::Slow(
        Duration::from_millis(1_500),
        anthropic_message("shadow"),
    ));
    let p1_url = p1.clone().serve().await;
    let shadow_url = shadow.clone().serve().await;
    let h = Harness::claude(&[("p1", &p1_url), ("s1", &shadow_url)], false).await;
    crate::proxy::side_request::save_shadow_settings(
        &h.db,
        "claude",
        &crate::proxy::side_request::ShadowSettings {
            enabled: true,
            provider_id: Some("s1".into()),
            sample_percent: 100,
        },
    )
    .unwrap();

    let started = std::time::Instant::now();
    let resp = h.post_messages(STREAM_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let text = resp.text().await.unwrap();
    assert!(text.contains("message_stop"), "{text}");
    assert!(
        started.elapsed() < Duration::from_millis(1_000),
        "client latency independent of the slow shadow: {:?}",
        started.elapsed()
    );

    wait_for(|| {
        (count_rows(
            &h.db,
            "SELECT COUNT(*) FROM proxy_tagged_logs WHERE tag = 'shadow'",
        ) == 1)
            .then_some(())
    })
    .await;
    assert_eq!(shadow.hits(), 1);
    assert_eq!(
        shadow.last_body.lock().unwrap().clone().unwrap()["stream"],
        false,
        "shadow duplicates are non-streaming"
    );
    assert_eq!(
        count_rows(
            &h.db,
            "SELECT COUNT(*) FROM proxy_request_logs WHERE provider_id = 's1'"
        ),
        0
    );
    let rows = crate::proxy::side_request::shadow_comparison(&h.db, "claude", 0).unwrap();
    assert!(rows
        .iter()
        .any(|r| r.role == "primary" && r.provider_id == "p1"));
    assert!(rows
        .iter()
        .any(|r| r.role == "shadow" && r.provider_id == "s1"));
    h.shutdown().await;
}

/// PX-09: identical non-streaming requests are answered from the cache
/// (opt-in); hits are tagged in the log and cost 0.
#[tokio::test]
#[serial]
async fn response_cache_serves_identical_requests() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, anthropic_message("cached answer")));
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;
    h.service.clear_response_cache();
    let request = r#"{"model":"claude-test","max_tokens":16,"temperature":0,"messages":[{"role":"user","content":"title?"}]}"#;

    // Disabled by default.
    let _ = h.post_messages(request).await.bytes().await;
    let _ = h.post_messages(request).await.bytes().await;
    assert_eq!(upstream.hits(), 2);

    crate::proxy::response_cache::save_settings(
        &h.db,
        "claude",
        &crate::proxy::response_cache::ResponseCacheSettings {
            enabled: true,
            ..Default::default()
        },
    )
    .unwrap();
    let first = h.post_messages(request).await;
    assert!(first.headers().get("x-cc-switch-cache").is_none());
    let _ = first.bytes().await;
    let second = h.post_messages(request).await;
    assert_eq!(second.headers().get("x-cc-switch-cache").unwrap(), "hit");
    let body: Value = second.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "cached answer");
    assert_eq!(upstream.hits(), 3, "the hit made no upstream call");

    let (tag, cost): (String, String) = wait_for(|| {
        let conn = h.db.conn.lock().unwrap();
        conn.query_row(
            "SELECT request_tag, total_cost_usd FROM proxy_request_logs WHERE request_tag IS NOT NULL",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()
    })
    .await;
    assert_eq!(tag, "cache_hit");
    assert_eq!(cost, "0");

    // Warm temperature is never cached.
    let warm = request.replace("\"temperature\":0", "\"temperature\":0.8");
    let _ = h.post_messages(&warm).await.bytes().await;
    let _ = h.post_messages(&warm).await.bytes().await;
    assert_eq!(upstream.hits(), 5);
    h.service.clear_response_cache();
    h.shutdown().await;
}

/// PX-10: a provider hook edits the outbound request; a failing hook falls
/// back to the unmodified request and records an activity event.
#[tokio::test]
#[serial]
async fn provider_hook_modifies_request_and_failures_fall_back() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, anthropic_message("ok")));
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;
    crate::proxy::hooks::save_hook(
        &h.db,
        &crate::proxy::hooks::ProviderHook {
            app_type: "claude".into(),
            provider_id: "p1".into(),
            enabled: true,
            script: r#"function onRequest(r) {
                r.headers["x-hooked"] = "yes";
                r.body.metadata = { user_id: "hook" };
                return r;
            }"#
            .into(),
            updated_at: 0,
        },
    )
    .unwrap();
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let headers = upstream.last_headers.lock().unwrap().clone().unwrap();
    assert_eq!(headers.get("x-hooked").unwrap(), "yes");
    let sent = upstream.last_body.lock().unwrap().clone().unwrap();
    assert_eq!(sent["metadata"]["user_id"], "hook");
    let auth = headers
        .get("authorization")
        .or_else(|| headers.get("x-api-key"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(auth.contains("key-p1"), "credentials survive the hook");

    crate::proxy::hooks::save_hook(
        &h.db,
        &crate::proxy::hooks::ProviderHook {
            app_type: "claude".into(),
            provider_id: "p1".into(),
            enabled: true,
            script: "function onRequest(r) { throw new Error('hook boom'); }".into(),
            updated_at: 0,
        },
    )
    .unwrap();
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200, "a failing hook never fails the request");
    let sent = upstream.last_body.lock().unwrap().clone().unwrap();
    assert!(sent.get("metadata").is_none(), "unmodified request sent");
    let events = h.db.list_activity(50).unwrap();
    assert!(
        events.iter().any(|e| e.kind == "hook_failed"),
        "hook failure recorded as an activity event"
    );
    h.shutdown().await;
}

/// PX-12: `/metrics` is off by default and valid Prometheus text when on.
#[tokio::test]
#[serial]
async fn metrics_endpoint_is_opt_in_and_valid() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, anthropic_message("ok")));
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;
    let metrics_url = format!("{}/metrics", h.base);
    let resp = h.client.get(&metrics_url).send().await.unwrap();
    assert_eq!(resp.status(), 404, "off by default");

    crate::proxy::metrics::save_settings(
        &h.db,
        &crate::proxy::metrics::MetricsSettings { enabled: true },
    )
    .unwrap();
    let _ = h.post_messages(SIMPLE_REQUEST).await.bytes().await;
    wait_for(|| (count_rows(&h.db, "SELECT COUNT(*) FROM proxy_request_logs") == 1).then_some(()))
        .await;
    let resp = h.client.get(&metrics_url).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert!(resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("text/plain; version=0.0.4"));
    let text = resp.text().await.unwrap();
    crate::proxy::metrics::check_exposition(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert!(
        text.contains("cc_switch_requests_total{app=\"claude\",provider=\"p1\",status=\"200\"}")
    );
    h.shutdown().await;
}

/// UX-13: usage rows record whether the client sent its own session id and
/// the working directory named in its prompt, for cost-per-session.
#[tokio::test]
#[serial]
async fn usage_rows_carry_session_attribution_hints() {
    let upstream = MockUpstream::default();
    // Distinct message ids: usage rows are keyed by the response id.
    for id in ["msg_a", "msg_b"] {
        let mut message = anthropic_message("ok");
        message["id"] = json!(id);
        upstream.push(MockResponse::Json(200, message));
    }
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;

    let with_cwd = r#"{"model":"claude-test","max_tokens":16,
        "system":[{"type":"text","text":"<env>\nWorking directory: /work/e2e\n</env>"}],
        "messages":[{"role":"user","content":"hi"}]}"#;
    let resp = h
        .post_messages_with_headers(with_cwd, &[("x-claude-code-session-id", "sess-e2e")])
        .await;
    assert_eq!(resp.status(), 200);
    let _ = resp.bytes().await;
    let resp = h.post_messages(with_cwd).await;
    assert_eq!(resp.status(), 200);
    let _ = resp.bytes().await;

    let mut rows: Vec<(Option<String>, Option<i64>, Option<String>)> = Vec::new();
    for _ in 0..50 {
        rows = {
            let conn = h.db.conn.lock().unwrap();
            let mut stmt = conn
                .prepare(
                    "SELECT session_id, client_session, client_cwd FROM proxy_request_logs
                     ORDER BY client_session DESC",
                )
                .unwrap();
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        if rows.len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows[0].0.as_deref(), Some("sess-e2e"));
    assert_eq!(rows[0].1, Some(1));
    assert_eq!(rows[0].2.as_deref(), Some("/work/e2e"));
    // No client session id: the proxy generated one; the cwd still links it.
    assert_eq!(rows[1].1, Some(0));
    assert_eq!(rows[1].2.as_deref(), Some("/work/e2e"));
    h.shutdown().await;
}

/// NX-01: a streamed OpenAI Chat answer converted for a Claude client still
/// logs its usage although the converter now hands the usage events to the
/// collector itself (the logged passthrough no longer re-parses them).
#[tokio::test]
#[serial]
async fn converted_chat_stream_logs_usage_from_the_converter() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Sse {
        chunks: vec![
            "data: {\"id\":\"chatcmpl-nx01\",\"model\":\"llama3.2\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\n",
            "data: {\"id\":\"chatcmpl-nx01\",\"model\":\"llama3.2\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hello \\\"message_delta\\\" \"},\"finish_reason\":null}]}\n\ndata: {\"id\":\"chatcmpl-nx01\",\"model\":\"llama3.2\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"world\"},\"finish_reason\":null}]}\n\n",
            "data: {\"id\":\"chatcmpl-nx01\",\"model\":\"llama3.2\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":11,\"completion_tokens\":7,\"total_tokens\":18}}\n\n",
            "data: [DONE]\n\n",
        ],
        delay: Duration::from_millis(5),
        stall: false,
    });
    let url = upstream.clone().serve().await;
    let h = Harness::claude_custom(&[("p1", &url)], false, |id, provider| {
        let local = crate::services::local_models::build_provider(
            &AppType::Claude,
            crate::services::local_models::LocalRuntime::Ollama,
            &url,
            "llama3.2",
        )
        .unwrap();
        *provider = Provider {
            id: id.to_string(),
            ..local
        };
    })
    .await;

    let resp = h.post_messages(STREAM_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let text = resp.text().await.unwrap();
    let events: Vec<Value> = text
        .split("\n\n")
        .filter_map(|block| {
            let data = block
                .lines()
                .find_map(|l| crate::proxy::sse::strip_sse_field(l, "data"))?;
            serde_json::from_str(data).ok()
        })
        .collect();
    let types: Vec<&str> = events.iter().filter_map(|e| e["type"].as_str()).collect();
    assert_eq!(
        types,
        [
            "message_start",
            "content_block_start",
            "content_block_delta",
            "content_block_delta",
            "content_block_stop",
            "message_delta",
            "message_stop"
        ],
        "{text}"
    );
    let streamed: String = events
        .iter()
        .filter_map(|e| e["delta"]["text"].as_str())
        .collect();
    assert_eq!(streamed, "hello \"message_delta\" world");

    let (input, output): (i64, i64) = wait_for(|| {
        h.db.conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT input_tokens, output_tokens FROM proxy_request_logs LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok()
    })
    .await;
    assert_eq!((input, output), (11, 7));
    assert_eq!(
        count_rows(&h.db, "SELECT COUNT(*) FROM proxy_request_logs"),
        1
    );
    h.shutdown().await;
}
