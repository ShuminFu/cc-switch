//! Routing feature combinations through a real proxy (CCS-1403): rules,
//! budgets, cooldowns, limits and splits on the same requests; limit
//! permits held by streams; accounting with logging off; the side effects
//! of `count_tokens`; and the cleanup of a deleted provider.

use super::*;
use crate::proxy::kinds::BreakerKey;
use crate::proxy::routing::budget::{self, BudgetAction, BudgetLimits, BudgetPeriod, BudgetScope};
use crate::proxy::routing::policy::ProviderBudget;
use crate::proxy::routing::rules::{RoutingRule, RuleMatch};
use std::sync::Mutex;

/// An upstream answering every request with a fixed status, headers and
/// body; it records the request paths.
struct Canned {
    url: String,
    paths: Arc<Mutex<Vec<String>>>,
}

async fn canned_upstream(status: u16, headers: &'static [(&'static str, &'static str)]) -> Canned {
    let paths = Arc::new(Mutex::new(Vec::new()));
    let p = paths.clone();
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri| {
        let paths = p.clone();
        async move {
            paths.lock().unwrap().push(uri.path().to_string());
            let body = if status == 200 {
                json!({"input_tokens": 42}).to_string()
            } else {
                json!({"type": "error", "error": {"type": "rate_limit_error", "message": "busy"}})
                    .to_string()
            };
            let mut builder = axum::response::Response::builder()
                .status(status)
                .header("content-type", "application/json");
            for (k, v) in headers {
                builder = builder.header(*k, *v);
            }
            builder.body(axum::body::Body::from(body)).unwrap()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Canned {
        url: format!("http://{addr}"),
        paths,
    }
}

impl Canned {
    /// Requests to `…/messages/count_tokens` and to `…/messages` (other
    /// paths, such as balance or quota polls, are not counted).
    fn message_calls(&self) -> (usize, usize) {
        let paths = self.paths.lock().unwrap();
        let count = paths
            .iter()
            .filter(|p| p.ends_with("/messages/count_tokens"))
            .count();
        let live = paths.iter().filter(|p| p.ends_with("/messages")).count();
        (count, live)
    }
}

/// Counts streams an SSE upstream opened and how many of them were dropped
/// (finished or abandoned by the proxy).
struct Trickle {
    url: String,
    opened: Arc<AtomicUsize>,
    closed: Arc<AtomicUsize>,
}

struct CloseCounter(Arc<AtomicUsize>);

impl Drop for CloseCounter {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// An SSE upstream that sends `message_start` at once and the rest of the
/// message after `hold`.
async fn trickle_upstream(hold: Duration) -> Trickle {
    let opened = Arc::new(AtomicUsize::new(0));
    let closed = Arc::new(AtomicUsize::new(0));
    let (o, c) = (opened.clone(), closed.clone());
    let app = axum::Router::new().fallback(move || {
        let (opened, closed) = (o.clone(), c.clone());
        async move {
            opened.fetch_add(1, Ordering::SeqCst);
            let event =
                |name: &str, data: serde_json::Value| format!("event: {name}\ndata: {data}\n\n");
            let stream = async_stream::stream! {
                let _counter = CloseCounter(closed);
                yield Ok::<_, std::io::Error>(bytes::Bytes::from(event(
                    "message_start",
                    json!({"type": "message_start", "message": {
                        "id": "msg_trickle", "type": "message", "role": "assistant",
                        "model": "model-a", "content": [],
                        "usage": {"input_tokens": 10, "output_tokens": 1}}}),
                )));
                tokio::time::sleep(hold).await;
                let rest = [
                    event("content_block_start", json!({"type": "content_block_start", "index": 0,
                        "content_block": {"type": "text", "text": ""}})),
                    event("content_block_delta", json!({"type": "content_block_delta", "index": 0,
                        "delta": {"type": "text_delta", "text": "done"}})),
                    event("content_block_stop", json!({"type": "content_block_stop", "index": 0})),
                    event("message_delta", json!({"type": "message_delta",
                        "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 5}})),
                    event("message_stop", json!({"type": "message_stop"})),
                ]
                .concat();
                yield Ok(bytes::Bytes::from(rest));
            };
            axum::response::Response::builder()
                .status(200)
                .header("content-type", "text/event-stream")
                .body(axum::body::Body::from_stream(stream))
                .unwrap()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Trickle {
        url: format!("http://{addr}"),
        opened,
        closed,
    }
}

impl Harness {
    fn router(&self) -> Arc<crate::proxy::provider_router::ProviderRouter> {
        self.server.provider_router()
    }

    /// A request for `model`, streaming or not; the response is returned
    /// unread.
    async fn send(&self, model: &str, stream: bool) -> reqwest::Response {
        self.client
            .post(format!("{}/v1/messages", self.base))
            .header("x-api-key", "client-key")
            .header("anthropic-version", "2023-06-01")
            .json(&json!({
                "model": model,
                "max_tokens": 16,
                "stream": stream,
                "messages": [{"role": "user", "content": "ping"}]
            }))
            .send()
            .await
            .expect("request to proxy")
    }

    /// A non-streaming request for `model`: status and body.
    async fn post_model(&self, model: &str) -> (u16, String) {
        let resp = self.send(model, false).await;
        let status = resp.status().as_u16();
        (status, resp.text().await.unwrap_or_default())
    }

    /// `POST /v1/messages/count_tokens` for `model`: status, the
    /// `x-cc-switch-token-count` source and the body.
    async fn count_tokens(&self, model: &str) -> (u16, String, String) {
        let resp = self
            .client
            .post(format!("{}/v1/messages/count_tokens", self.base))
            .header("x-api-key", "client-key")
            .header("anthropic-version", "2023-06-01")
            .json(&json!({
                "model": model,
                "messages": [{"role": "user", "content": "how many tokens is this?"}]
            }))
            .send()
            .await
            .expect("count request");
        let status = resp.status().as_u16();
        let source = resp
            .headers()
            .get(crate::proxy::token_estimate::SOURCE_HEADER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        (status, source, resp.text().await.unwrap_or_default())
    }

    fn in_flight(&self, provider_id: &str) -> u32 {
        self.router()
            .limits()
            .usage("claude")
            .iter()
            .find(|u| u.provider_id == provider_id)
            .map_or(0, |u| u.in_flight)
    }

    fn request_log_rows(&self) -> i64 {
        self.db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
            .unwrap()
    }

    /// Prices `model-a` at `per_million` USD for input and output tokens.
    fn price_model(&self, per_million: &str) {
        self.db
            .conn
            .lock()
            .unwrap()
            .execute(
                "INSERT OR REPLACE INTO model_pricing (model_id, display_name,
                     input_cost_per_million, output_cost_per_million,
                     cache_read_cost_per_million, cache_creation_cost_per_million)
                 VALUES ('model-a', 'A', ?1, ?1, '0', '0')",
                [per_million],
            )
            .unwrap();
    }
}

/// Polls `cond` every 20 ms for up to `within`.
async fn eventually(within: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + within;
    loop {
        if cond() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn spent_today(harness: &Harness, provider_id: &str) -> f64 {
    harness.router().spend_counters().await.spent(
        &BudgetScope::Provider {
            app: "claude".into(),
            provider_id: provider_id.into(),
        },
        BudgetPeriod::Daily,
        budget::today(),
    )
}

fn block_budget(daily_usd: f64) -> ProviderBudget {
    ProviderBudget {
        limits: BudgetLimits::new(Some(daily_usd), None),
        action: BudgetAction::Block,
    }
}

fn one_slot_failover() -> ProviderLimits {
    ProviderLimits {
        max_concurrency: Some(1),
        when_exhausted: LimitAction::Failover,
        ..Default::default()
    }
}

fn rule(name: &str, model: &str, providers: &[&str]) -> RoutingRule {
    RoutingRule {
        name: name.into(),
        enabled: true,
        when: RuleMatch {
            model: Some(model.into()),
            ..Default::default()
        },
        providers: providers.iter().map(|p| p.to_string()).collect(),
        model: None,
        api_format: None,
        strategy: None,
        priority: None,
    }
}

fn latest_explanation() -> String {
    crate::proxy::routing::decision::journal()
        .recent(Some("claude"), 1)
        .first()
        .map(|e| e.explanation.clone())
        .unwrap_or_default()
}

async fn stop(harness: Arc<Harness>) {
    match Arc::try_unwrap(harness) {
        Ok(h) => h.stop().await,
        Err(_) => panic!("harness still shared"),
    }
}

/// A split, a 429 cooldown, a blocking budget and a concurrency limit all
/// apply to one request; the explanation names each, and the provider left
/// standing answers. A rule-routed request on the same policy is not split
/// but meets the same cooldown, budget and limit.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn split_cooldown_budget_and_limit_apply_to_one_request() {
    let s = canned_upstream(429, &[("retry-after", "120")]).await;
    let a = slow_upstream(Duration::from_millis(1), "from a").await;
    let b = slow_upstream(Duration::from_millis(1), "from b").await;
    let c = slow_upstream(Duration::from_millis(1), "from c").await;
    let policy = AppPolicy {
        split: vec![share("s", 100.0)],
        provider_budgets: [("a".to_string(), block_budget(0.01))].into(),
        provider_limits: [("b".to_string(), one_slot_failover())].into(),
        rules: vec![rule("pinned", "model-r", &["s", "a", "b", "c"])],
        ..Default::default()
    };
    let harness = Harness::start(
        vec![
            provider("a", &a.url),
            provider("b", &b.url),
            provider("c", &c.url),
            provider("s", &s.url),
        ],
        true,
        policy,
    )
    .await;
    let router = harness.router();
    router
        .spend_counters()
        .await
        .add("claude", "a", 1.0, budget::today());
    let held = router
        .limits()
        .try_acquire(
            &BreakerKey::new("claude", "b"),
            &one_slot_failover(),
            1,
            None,
        )
        .expect("the test holds B's only slot");

    // 1st request: the split sends it to S first; S answers 429 and the
    // request fails over past A (budget) and B (limit) to C.
    let (status, body) = harness.post_model("model-a").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body_text(&body), "from c");
    let s_calls = s.message_calls().1;
    assert_eq!(s_calls, 1, "one request to S");
    let cooldowns = router.list_cooldowns("claude");
    let cooled = cooldowns.iter().find(|c| c.provider_id == "s");
    assert!(
        cooled.is_some_and(|c| c.remaining_secs > 60),
        "S cools down for its retry-after: {cooldowns:?}"
    );

    // 2nd request: the split still picks S, now skipped by its cooldown at
    // selection time; nothing reaches S, A or B.
    let (status, body) = harness.post_model("model-a").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body_text(&body), "from c");
    let explanation = latest_explanation();
    for part in [
        "live split 100% of traffic",
        "cooldown",
        "budget",
        "concurrency limit",
    ] {
        assert!(explanation.contains(part), "{part}: {explanation}");
    }
    assert_eq!(s.message_calls().1, s_calls, "S is skipped");
    assert_eq!(a.hits.load(Ordering::SeqCst), 0);
    assert_eq!(b.hits.load(Ordering::SeqCst), 0);

    // A rule-routed request is not split, and meets the same skips.
    let (status, body) = harness.post_model("model-r").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body_text(&body), "from c");
    let explanation = latest_explanation();
    assert!(explanation.contains("pinned"), "{explanation}");
    assert!(!explanation.contains("live split"), "{explanation}");
    assert_eq!(c.hits.load(Ordering::SeqCst), 3);

    // Releasing B's slot puts B back in front of C (A stays over budget).
    drop(held);
    let (status, body) = harness.post_model("model-r").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body_text(&body), "from b");
    harness.stop().await;
}

/// With every candidate removed by a different feature (cooldown, budget,
/// limit), the request is refused with a 429 that names the wait, and no
/// upstream is called.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn request_is_refused_when_each_candidate_is_excluded_differently() {
    let a = slow_upstream(Duration::from_millis(1), "from a").await;
    let b = slow_upstream(Duration::from_millis(1), "from b").await;
    let c = slow_upstream(Duration::from_millis(1), "from c").await;
    let policy = AppPolicy {
        provider_budgets: [("b".to_string(), block_budget(0.01))].into(),
        provider_limits: [("c".to_string(), one_slot_failover())].into(),
        rules: vec![rule("abc", "model-a", &["a", "b", "c"])],
        ..Default::default()
    };
    let harness = Harness::start(
        vec![
            provider("a", &a.url),
            provider("b", &b.url),
            provider("c", &c.url),
        ],
        false,
        policy,
    )
    .await;
    let router = harness.router();
    router
        .set_cooldown(
            "a",
            "claude",
            Duration::from_secs(90),
            crate::proxy::routing::cooldown::CooldownKind::RateLimited,
            "retry-after: 90".into(),
        )
        .await;
    router
        .spend_counters()
        .await
        .add("claude", "b", 1.0, budget::today());
    let _held = router
        .limits()
        .try_acquire(
            &BreakerKey::new("claude", "c"),
            &one_slot_failover(),
            1,
            None,
        )
        .unwrap();

    let resp = harness.send("model-a", false).await;
    assert_eq!(resp.status().as_u16(), 429);
    let body = resp.text().await.unwrap_or_default();
    assert!(!body.is_empty());
    let total_hits = a.hits.load(Ordering::SeqCst)
        + b.hits.load(Ordering::SeqCst)
        + c.hits.load(Ordering::SeqCst);
    assert_eq!(total_hits, 0, "no upstream is called: {body}");
    harness.stop().await;
}

/// A streaming response holds its provider's concurrency slot until the
/// client goes away: a second request meanwhile waits and gives up, and
/// once the client aborts the slot is released and served again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn limit_permit_is_held_across_a_stream_and_released_on_client_abort() {
    let upstream = trickle_upstream(Duration::from_secs(30)).await;
    let limits = ProviderLimits {
        max_concurrency: Some(1),
        when_exhausted: LimitAction::Queue,
        max_wait_ms: 150,
        ..Default::default()
    };
    let harness = Arc::new(
        Harness::start(
            vec![provider("a", &upstream.url)],
            false,
            limited("a", limits),
        )
        .await,
    );

    let mut stream = harness.send("model-a", true).await;
    assert_eq!(stream.status().as_u16(), 200);
    let first = stream.chunk().await.unwrap().expect("message_start");
    assert!(String::from_utf8_lossy(&first).contains("message_start"));
    assert_eq!(harness.in_flight("a"), 1, "the stream holds the slot");

    // The slot stays taken while the stream is open.
    let (status, body, latency) = harness.post().await;
    assert_eq!(status, 429, "{body}");
    assert!(latency >= Duration::from_millis(150), "{latency:?}");
    assert_eq!(
        upstream.opened.load(Ordering::SeqCst),
        1,
        "sent upstream once"
    );

    // The client aborts mid-stream.
    drop(stream);
    assert!(
        eventually(Duration::from_secs(5), || harness.in_flight("a") == 0).await,
        "slot released after the client abort"
    );
    assert!(
        eventually(Duration::from_secs(5), || upstream
            .closed
            .load(Ordering::SeqCst)
            == 1)
        .await,
        "the upstream stream is dropped too"
    );

    // The slot serves the next stream.
    let mut stream = harness.send("model-a", true).await;
    assert_eq!(stream.status().as_u16(), 200);
    stream.chunk().await.unwrap().expect("message_start");
    assert_eq!(upstream.opened.load(Ordering::SeqCst), 2);
    drop(stream);
    assert!(eventually(Duration::from_secs(5), || harness.in_flight("a") == 0).await);
    stop(harness).await;
}

/// A stream that completes releases its slot too, and its reported usage
/// corrects the TPM charge of the same provider.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn limit_permit_is_released_when_a_stream_completes() {
    let upstream = trickle_upstream(Duration::from_millis(200)).await;
    let limits = ProviderLimits {
        max_concurrency: Some(1),
        tpm: Some(1_000_000),
        when_exhausted: LimitAction::Queue,
        max_wait_ms: 5_000,
        ..Default::default()
    };
    let harness = Harness::start(
        vec![provider("a", &upstream.url)],
        false,
        limited("a", limits),
    )
    .await;
    for _ in 0..2 {
        let resp = harness.send("model-a", true).await;
        assert_eq!(resp.status().as_u16(), 200);
        let text = resp.text().await.unwrap();
        assert!(text.contains("message_stop"), "{text}");
        assert!(
            eventually(Duration::from_secs(5), || harness.in_flight("a") == 0).await,
            "slot released after the stream ends"
        );
    }
    let router = harness.router();
    let corrected = eventually(Duration::from_secs(5), || {
        router
            .limits()
            .usage("claude")
            .iter()
            .any(|u| u.provider_id == "a" && u.estimate_ratio != 1.0)
    })
    .await;
    assert!(corrected, "the stream's usage corrects the TPM estimate");
    assert_eq!(upstream.closed.load(Ordering::SeqCst), 2);
    harness.stop().await;
}

/// CCS-902 with streaming: logging off, a streamed answer is still priced
/// into its provider's budget, so the next request skips the provider; no
/// request-log row is stored.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn streamed_usage_is_accounted_with_logging_off() {
    let a = sse_upstream(Duration::from_millis(1), "streamed by a").await;
    let b = slow_upstream(Duration::from_millis(1), "from b").await;
    let policy = AppPolicy {
        provider_budgets: [("a".to_string(), block_budget(0.01))].into(),
        ..Default::default()
    };
    let harness = Harness::start_logging(
        vec![provider("a", &a.url), provider("b", &b.url)],
        true,
        policy,
        false,
    )
    .await;
    // 10 input + 5 output tokens at $1000 / M: $0.015.
    harness.price_model("1000");

    let resp = harness.send("model-a", true).await;
    assert_eq!(resp.status().as_u16(), 200);
    let text = resp.text().await.unwrap();
    assert!(text.contains("message_stop"), "{text}");
    let mut spent = 0.0;
    for _ in 0..250 {
        spent = spent_today(&harness, "a").await;
        if spent > 0.0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!((spent - 0.015).abs() < 1e-9, "spent {spent}");

    let (status, body) = harness.post_model("model-a").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body_text(&body), "from b", "A over budget is skipped");
    assert_eq!(a.hits.load(Ordering::SeqCst), 1);
    harness.router().writer().flush().await;
    assert_eq!(harness.request_log_rows(), 0);
    harness.stop().await;
}

/// CCS-902 with a split: logging off, the split candidate's spend and the
/// limit window are both charged, and the cost metric names the candidate.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn split_traffic_is_accounted_with_logging_off() {
    let a = slow_upstream(Duration::from_millis(1), "from a").await;
    let b = slow_upstream(Duration::from_millis(1), "from b").await;
    let policy = AppPolicy {
        split: vec![share("b", 100.0)],
        provider_limits: [(
            "b".to_string(),
            ProviderLimits {
                rpm: Some(100),
                ..Default::default()
            },
        )]
        .into(),
        // Spend is counted for providers with a budget.
        provider_budgets: [("b".to_string(), block_budget(100.0))].into(),
        ..Default::default()
    };
    let harness = Harness::start_logging(
        vec![provider("a", &a.url), provider("b", &b.url)],
        false,
        policy,
        false,
    )
    .await;
    harness.price_model("1000");
    let cost_before = exported_cost("b");
    for _ in 0..2 {
        let (status, body) = harness.post_model("model-a").await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body_text(&body), "from b");
    }
    let router = harness.router();
    let requests = router
        .limits()
        .usage("claude")
        .iter()
        .find(|u| u.provider_id == "b")
        .map_or(0, |u| u.requests_last_minute);
    assert_eq!(requests, 2, "the RPM window counts split traffic");
    let mut spent = 0.0;
    for _ in 0..250 {
        spent = spent_today(&harness, "b").await;
        if spent >= 0.03 - 1e-9 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!((spent - 0.03).abs() < 1e-9, "spent {spent}");
    assert!(
        eventually(Duration::from_secs(5), || exported_cost("b") - cost_before
            > 0.0)
        .await,
        "cost metric of the split candidate"
    );
    assert_eq!(spent_today(&harness, "a").await, 0.0);
    router.writer().flush().await;
    assert_eq!(harness.request_log_rows(), 0);
    harness.stop().await;
}

/// CCS-1001 in combination: with a split, a shadow mirror, a budget and
/// limits configured, `count_tokens` goes to the usual provider once and
/// moves nothing: no split, no mirror, no limit slot or window entry, no
/// spend, no request-log row.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn count_tokens_has_no_routing_side_effects() {
    let a = canned_upstream(200, &[]).await;
    let split = canned_upstream(200, &[]).await;
    let mirror = canned_upstream(200, &[]).await;
    let limits = ProviderLimits {
        max_concurrency: Some(1),
        rpm: Some(10),
        tpm: Some(100_000),
        ..Default::default()
    };
    let policy = AppPolicy {
        split: vec![share("split", 100.0)],
        shadow: vec![share("mirror", 100.0)],
        provider_budgets: [("a".to_string(), block_budget(5.0))].into(),
        provider_limits: [("a".to_string(), limits)].into(),
        ..Default::default()
    };
    let harness = Harness::start(
        vec![
            provider("a", &a.url),
            provider("split", &split.url),
            provider("mirror", &mirror.url),
        ],
        false,
        policy,
    )
    .await;
    harness.price_model("1000");
    for _ in 0..20 {
        let (status, source, body) = harness.count_tokens("model-a").await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(source, "upstream", "{body}");
        assert!(body.contains("42"), "{body}");
    }
    let (counted, live) = a.message_calls();
    assert!(counted == 20 && live == 0, "{:?}", a.paths.lock().unwrap());
    assert_eq!(split.message_calls(), (0, 0), "no split");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(mirror.message_calls(), (0, 0), "no mirror");
    let usage = harness.router().limits().usage("claude");
    let a_usage = usage.iter().find(|u| u.provider_id == "a");
    assert!(
        a_usage.is_none_or(|u| u.in_flight == 0
            && u.requests_last_minute == 0
            && u.tokens_last_minute == 0),
        "{usage:?}"
    );
    assert_eq!(spent_today(&harness, "a").await, 0.0);
    harness.router().writer().flush().await;
    assert_eq!(harness.request_log_rows(), 0);
    harness.stop().await;
}

/// `count_tokens` follows rules and skips a cooled-down provider like live
/// traffic, but its own upstream errors neither extend that cooldown nor
/// open the breaker of the provider that answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn count_tokens_follows_rules_and_cooldowns_without_feeding_them() {
    let cooled = canned_upstream(200, &[]).await;
    let failing = canned_upstream(500, &[]).await;
    let policy = AppPolicy {
        rules: vec![rule("count", "model-a", &["cooled", "failing"])],
        ..Default::default()
    };
    let harness = Harness::start(
        vec![
            provider("cooled", &cooled.url),
            provider("failing", &failing.url),
        ],
        false,
        policy,
    )
    .await;
    let router = harness.router();
    router
        .set_cooldown(
            "cooled",
            "claude",
            Duration::from_secs(300),
            crate::proxy::routing::cooldown::CooldownKind::RateLimited,
            "retry-after: 300".into(),
        )
        .await;
    for _ in 0..10 {
        let (status, source, body) = harness.count_tokens("model-a").await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(source.split(';').next(), Some("estimated"), "{body}");
    }
    assert_eq!(cooled.message_calls(), (0, 0), "skipped by cooldown");
    let (counted, live) = failing.message_calls();
    assert!(
        counted == 10 && live == 0,
        "no live attempt: {counted} {live}"
    );
    let stats = router.get_circuit_breaker_stats("failing", "claude").await;
    assert!(
        stats.as_ref().is_none_or(|s| s.failed_requests == 0),
        "count errors do not count against the breaker: {stats:?}"
    );
    let cooldowns = router.list_cooldowns("claude");
    assert_eq!(cooldowns.len(), 1, "{cooldowns:?}");
    assert!(cooldowns[0].remaining_secs <= 300);
    harness.stop().await;
}

/// CCS-1003 after real traffic: deleting a provider that was split to,
/// rate limited, charged and metered clears all of it, leaves the other
/// provider's state alone, and traffic keeps flowing to the survivor even
/// though the policy still names the deleted provider.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn deleting_a_provider_clears_state_left_by_live_traffic() {
    let a = slow_upstream(Duration::from_millis(1), "from a").await;
    let gone = canned_upstream(
        429,
        &[
            ("retry-after", "600"),
            ("x-ratelimit-remaining-requests", "0"),
            ("x-ratelimit-reset-requests", "10m"),
        ],
    )
    .await;
    let rpm = ProviderLimits {
        rpm: Some(100),
        ..Default::default()
    };
    let policy = AppPolicy {
        split: vec![share("gone", 100.0)],
        provider_limits: [("gone".to_string(), rpm.clone()), ("a".to_string(), rpm)].into(),
        provider_budgets: [
            ("gone".to_string(), block_budget(10.0)),
            ("a".to_string(), block_budget(10.0)),
        ]
        .into(),
        ..Default::default()
    };
    let harness = Harness::start(
        vec![provider("a", &a.url), provider("gone", &gone.url)],
        true,
        policy,
    )
    .await;
    harness.price_model("1000");
    let router = harness.router();

    let (status, body) = harness.post_model("model-a").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body_text(&body), "from a", "failed over from the 429");
    let gone_calls = gone.message_calls().1;
    assert_eq!(gone_calls, 1);
    router.writer().flush().await;
    router
        .spend_counters()
        .await
        .add("claude", "gone", 0.5, budget::today());
    let mentions = |router: &crate::proxy::provider_router::ProviderRouter, id: &str| {
        (
            router
                .list_cooldowns("claude")
                .iter()
                .any(|c| c.provider_id == id),
            router
                .limits()
                .usage("claude")
                .iter()
                .any(|u| u.provider_id == id),
            router
                .rate_limit_headers("claude")
                .iter()
                .any(|s| s.provider_id == id),
        )
    };
    // Rate-limit headers are only recorded from answered requests.
    let (cooled, limited, _) = mentions(&router, "gone");
    assert!(cooled && limited);
    assert!(spent_today(&harness, "gone").await > 0.0);
    // A's spend is added by the writer callback once its row is stored.
    let mut a_spent = 0.0;
    for _ in 0..250 {
        a_spent = spent_today(&harness, "a").await;
        if a_spent > 0.0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(a_spent > 0.0);

    harness.db.delete_provider("claude", "gone").unwrap();
    harness.server.forget_provider("claude", "gone").await;

    assert_eq!(mentions(&router, "gone"), (false, false, false));
    assert_eq!(spent_today(&harness, "gone").await, 0.0);
    assert!(
        crate::proxy::metrics::global()
            .labelled_series()
            .iter()
            .all(|(k, _)| !(k.app == "claude" && k.provider == "gone")),
        "metric series dropped"
    );
    assert_eq!(spent_today(&harness, "a").await, a_spent, "A untouched");
    assert!(router
        .limits()
        .usage("claude")
        .iter()
        .any(|u| u.provider_id == "a"));

    for _ in 0..3 {
        let (status, body) = harness.post_model("model-a").await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body_text(&body), "from a");
    }
    assert_eq!(
        gone.message_calls().1,
        gone_calls,
        "no traffic after delete"
    );
    harness.stop().await;
}

/// Deleting a provider while one of its streams holds a limit slot: the
/// stream finishes (or is aborted) without corrupting state, and a provider
/// re-created under the same id starts with a free slot.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn deleting_a_provider_mid_stream_releases_into_nothing() {
    let upstream = trickle_upstream(Duration::from_secs(30)).await;
    let other = slow_upstream(Duration::from_millis(1), "from b").await;
    let limits = ProviderLimits {
        max_concurrency: Some(1),
        when_exhausted: LimitAction::Queue,
        max_wait_ms: 100,
        ..Default::default()
    };
    let harness = Arc::new(
        Harness::start(
            vec![provider("b", &other.url), provider("x", &upstream.url)],
            false,
            AppPolicy {
                rules: vec![rule("to-x", "model-x", &["x"])],
                ..limited("x", limits)
            },
        )
        .await,
    );
    let stream = harness.send("model-x", true).await;
    assert_eq!(stream.status().as_u16(), 200);
    assert!(eventually(Duration::from_secs(5), || harness.in_flight("x") == 1).await);

    harness.db.delete_provider("claude", "x").unwrap();
    harness.server.forget_provider("claude", "x").await;
    assert_eq!(harness.in_flight("x"), 0, "state dropped with the provider");

    drop(stream);
    assert!(
        eventually(Duration::from_secs(5), || upstream
            .closed
            .load(Ordering::SeqCst)
            == 1)
        .await
    );
    assert_eq!(harness.in_flight("x"), 0, "no negative or ghost slot");

    // Re-created under the same id: one free slot, as configured.
    let mut x = provider("x", &upstream.url);
    x.sort_index = Some(1);
    harness.db.save_provider("claude", &x).unwrap();
    let mut stream = harness.send("model-x", true).await;
    assert_eq!(stream.status().as_u16(), 200);
    stream.chunk().await.unwrap().expect("message_start");
    assert_eq!(harness.in_flight("x"), 1);
    let (status, body) = harness.post_model("model-x").await;
    assert_eq!(status, 429, "the single slot is taken again: {body}");
    drop(stream);
    assert!(eventually(Duration::from_secs(5), || harness.in_flight("x") == 0).await);

    // Unrelated traffic was never affected.
    let (status, body) = harness.post_model("model-a").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body_text(&body), "from b");
    stop(harness).await;
}
