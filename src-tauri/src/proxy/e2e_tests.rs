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

/// One scripted upstream reply.
#[derive(Clone)]
enum MockResponse {
    Json(u16, Value),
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
    last_body: Arc<Mutex<Option<Value>>>,
}

impl MockUpstream {
    fn push(&self, r: MockResponse) -> &Self {
        self.script.lock().unwrap().push_back(r);
        self
    }

    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    async fn serve(self) -> String {
        let state = self.clone();
        let app = axum::Router::new().fallback(move |headers: HeaderMap, body: Bytes| {
            let state = state.clone();
            async move {
                state.hits.fetch_add(1, Ordering::SeqCst);
                *state.last_headers.lock().unwrap() = Some(headers);
                *state.last_body.lock().unwrap() = serde_json::from_slice(&body).ok();
                let next = state.script.lock().unwrap().pop_front();
                match next {
                    Some(MockResponse::Json(status, value)) => Response::builder()
                        .status(status)
                        .header("content-type", "application/json")
                        .body(Body::from(value.to_string()))
                        .unwrap(),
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
        });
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
        let home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for (id, url) in providers {
            let provider = Provider::with_id(
                id.to_string(),
                id.to_uppercase(),
                json!({ "env": {
                    "ANTHROPIC_AUTH_TOKEN": format!("key-{id}"),
                    "ANTHROPIC_BASE_URL": url,
                }}),
                None,
            );
            let mut provider = provider;
            if let Some((_, limit)) = daily_limits.iter().find(|(pid, _)| pid == id) {
                provider.meta = Some(crate::provider::ProviderMeta {
                    limit_daily_usd: Some(limit.to_string()),
                    ..Default::default()
                });
            }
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

/// PRX-11: two extra failover attempts on a 50 MB request add no memory (the
/// body is borrowed across attempts, the outbound JSON is freed before the
/// write and serialized into an exactly-sized buffer, and the request head and
/// body are written separately). The proxy's own peak is ~3x the body: the
/// parsed request kept for retries, the per-attempt transformed copy and the
/// serialized bytes. Getting under 2x needs streaming serialization into the
/// socket (tracked in docs/roadmap/STATUS.md). Before this work it was ~7x.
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
        "PRX-11 proxy peak heap: 1 attempt {:.1} MB, 3 attempts {:.1} MB (body {:.1} MB)",
        mb(one_attempt),
        mb(three_attempts),
        mb(BODY)
    );
    assert!(
        three_attempts < 3 * BODY + BODY / 5,
        "3 attempts peaked at {three_attempts} bytes"
    );
    assert!(
        three_attempts < one_attempt + BODY / 10,
        "extra attempts must not copy the body: {three_attempts} vs {one_attempt}"
    );
}
