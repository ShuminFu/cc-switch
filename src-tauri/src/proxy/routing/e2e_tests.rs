//! End-to-end routing tests through a real proxy server: provider limits
//! (CCS-705) and shadow routing (CCS-712).

use crate::database::Database;
use crate::provider::Provider;
use crate::proxy::routing::limits::{LimitAction, ProviderLimits};
use crate::proxy::routing::policy::{AppPolicy, RoutingPolicy};
use crate::proxy::server::ProxyServer;
use crate::proxy::types::ProxyConfig;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod combinations;

/// A JSON upstream that answers after `delay`, counting requests and the
/// most requests it held at once.
struct SlowUpstream {
    url: String,
    hits: Arc<AtomicUsize>,
    peak: Arc<AtomicUsize>,
}

async fn slow_upstream(delay: Duration, text: &'static str) -> SlowUpstream {
    let hits = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let in_flight = Arc::new(AtomicUsize::new(0));
    let (h, p, f) = (hits.clone(), peak.clone(), in_flight.clone());
    let app = axum::Router::new().fallback(move || {
        let (hits, peak, in_flight) = (h.clone(), p.clone(), f.clone());
        async move {
            hits.fetch_add(1, Ordering::SeqCst);
            let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(delay).await;
            in_flight.fetch_sub(1, Ordering::SeqCst);
            axum::response::Response::builder()
                .status(200)
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    json!({
                        "id": "msg_shadow_test",
                        "type": "message",
                        "role": "assistant",
                        "model": "model-a",
                        "content": [{"type": "text", "text": text}],
                        "stop_reason": "end_turn",
                        "usage": {"input_tokens": 10, "output_tokens": 5}
                    })
                    .to_string(),
                ))
                .unwrap()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    SlowUpstream {
        url: format!("http://{addr}"),
        hits,
        peak,
    }
}

fn provider(id: &str, upstream: &str) -> Provider {
    Provider::with_id(
        id.to_string(),
        id.to_uppercase(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": upstream,
                "ANTHROPIC_AUTH_TOKEN": "upstream-key"
            }
        }),
        None,
    )
}

struct Harness {
    server: ProxyServer,
    db: Arc<Database>,
    base: String,
    client: reqwest::Client,
    _home: tempfile::TempDir,
}

impl Harness {
    /// The proxy in front of `providers` (failover queue in this order when
    /// `failover`), with `policy` as the Claude routing policy.
    async fn start(providers: Vec<Provider>, failover: bool, policy: AppPolicy) -> Self {
        Self::start_logging(providers, failover, policy, true).await
    }

    /// [`Self::start`] with usage logging on or off.
    async fn start_logging(
        providers: Vec<Provider>,
        failover: bool,
        policy: AppPolicy,
        enable_logging: bool,
    ) -> Self {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("no_proxy", "127.0.0.1,localhost");
        crate::settings::reload_settings().expect("reload settings");

        let db = Arc::new(Database::memory().unwrap());
        for (i, p) in providers.iter().enumerate() {
            let mut p = p.clone();
            p.sort_index = Some(i);
            db.save_provider("claude", &p).unwrap();
        }
        let first = providers[0].id.clone();
        db.set_current_provider("claude", &first).unwrap();
        crate::settings::set_current_provider(&crate::app_config::AppType::Claude, Some(&first))
            .unwrap();
        if failover {
            for p in &providers {
                db.add_to_failover_queue("claude", &p.id).unwrap();
            }
            let mut cfg = db.get_proxy_config_for_app("claude").await.unwrap();
            cfg.auto_failover_enabled = true;
            db.update_proxy_config_for_app(cfg).await.unwrap();
        }
        let mut routing = RoutingPolicy::default();
        routing.apps.insert("claude".into(), policy);
        routing.save(&db).unwrap();

        let server = ProxyServer::new(
            ProxyConfig {
                listen_address: "127.0.0.1".to_string(),
                listen_port: 0,
                enable_logging,
                ..ProxyConfig::default()
            },
            db.clone(),
            None,
        );
        let info = server.start().await.expect("start proxy");
        Harness {
            server,
            db,
            base: format!("http://127.0.0.1:{}", info.port),
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
            _home: home,
        }
    }

    /// A non-streaming request; returns status, body and client latency.
    async fn post(&self) -> (u16, String, Duration) {
        self.post_as("client-key").await
    }

    /// [`Self::post`] with `api_key` as the client key.
    async fn post_as(&self, api_key: &str) -> (u16, String, Duration) {
        let started = Instant::now();
        let resp = self
            .client
            .post(format!("{}/v1/messages", self.base))
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&json!({
                "model": "model-a",
                "max_tokens": 16,
                "stream": false,
                "messages": [{"role": "user", "content": "ping"}]
            }))
            .send()
            .await
            .expect("request to proxy");
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        (status, text, started.elapsed())
    }

    /// `n` requests at once.
    async fn burst(self: &Arc<Self>, n: usize) -> Vec<(u16, String, Duration)> {
        let tasks: Vec<_> = (0..n)
            .map(|_| {
                let h = self.clone();
                tokio::spawn(async move { h.post().await })
            })
            .collect();
        let mut out = Vec::new();
        for t in tasks {
            out.push(t.await.unwrap());
        }
        out
    }

    async fn stop(self) {
        let _ = self.server.stop().await;
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }
}

fn limited(id: &str, limits: ProviderLimits) -> AppPolicy {
    AppPolicy {
        provider_limits: [(id.to_string(), limits)].into(),
        ..Default::default()
    }
}

/// CCS-705 AC (load test through the proxy): with `maxConcurrency: 2` the
/// upstream never sees more than two requests at once; queued requests are
/// served, and a request that cannot get a slot within `maxWaitMs` is
/// answered with a 429 within that bound — not after the upstream's delay.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn concurrency_limit_queues_with_a_bounded_wait() {
    let upstream = slow_upstream(Duration::from_millis(600), "pong").await;
    let limits = ProviderLimits {
        max_concurrency: Some(2),
        when_exhausted: LimitAction::Queue,
        max_wait_ms: 5_000,
        ..Default::default()
    };
    let harness = Arc::new(
        Harness::start(
            vec![provider("a", &upstream.url)],
            false,
            limited("a", limits.clone()),
        )
        .await,
    );

    // Six requests, two slots: all served in three waves.
    let results = harness.burst(6).await;
    assert!(results.iter().all(|(s, _, _)| *s == 200), "{results:?}");
    assert_eq!(upstream.hits.load(Ordering::SeqCst), 6);
    assert_eq!(upstream.peak.load(Ordering::SeqCst), 2, "limit respected");

    // A short queue: two are served, the others give up after ~100 ms.
    let mut routing = RoutingPolicy::load(&harness.db);
    routing.apps.insert(
        "claude".into(),
        limited(
            "a",
            ProviderLimits {
                max_wait_ms: 100,
                ..limits
            },
        ),
    );
    routing.save(&harness.db).unwrap();
    let results = harness.burst(4).await;
    let rejected: Vec<_> = results.iter().filter(|(s, _, _)| *s == 429).collect();
    assert_eq!(rejected.len(), 2, "{results:?}");
    for (_, body, latency) in &rejected {
        assert!(body.contains("limit"), "{body}");
        assert!(
            *latency >= Duration::from_millis(100) && *latency < Duration::from_millis(450),
            "queue wait bounded by maxWaitMs: {latency:?}"
        );
    }
    assert!(upstream.peak.load(Ordering::SeqCst) <= 2);
    let journal = crate::proxy::routing::decision::journal().recent(Some("claude"), 10);
    assert!(
        journal.iter().any(|e| e
            .explanation
            .contains("A at concurrency limit (concurrency 2/2)")),
        "explained: {:?}",
        journal.iter().map(|e| &e.explanation).collect::<Vec<_>>()
    );

    match Arc::try_unwrap(harness) {
        Ok(h) => h.stop().await,
        Err(_) => panic!("harness still shared"),
    }
}

/// CCS-705: `whenExhausted: failover` sends the overflow to the next
/// provider at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn concurrency_limit_fails_over_when_configured() {
    let a = slow_upstream(Duration::from_millis(300), "from a").await;
    let b = slow_upstream(Duration::from_millis(300), "from b").await;
    let harness = Arc::new(
        Harness::start(
            vec![provider("a", &a.url), provider("b", &b.url)],
            true,
            limited(
                "a",
                ProviderLimits {
                    max_concurrency: Some(1),
                    when_exhausted: LimitAction::Failover,
                    ..Default::default()
                },
            ),
        )
        .await,
    );
    let results = harness.burst(3).await;
    assert!(results.iter().all(|(s, _, _)| *s == 200), "{results:?}");
    assert_eq!(a.hits.load(Ordering::SeqCst), 1);
    assert_eq!(b.hits.load(Ordering::SeqCst), 2);
    for (_, _, latency) in &results {
        assert!(
            *latency < Duration::from_millis(900),
            "no queueing: {latency:?}"
        );
    }
    match Arc::try_unwrap(harness) {
        Ok(h) => h.stop().await,
        Err(_) => panic!("harness still shared"),
    }
}

fn body_text(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v["content"][0]["text"].as_str().map(str::to_string))
        .unwrap_or_default()
}

fn share(id: &str, percent: f64) -> crate::proxy::routing::shadow::TrafficShare {
    crate::proxy::routing::shadow::TrafficShare {
        provider_id: id.to_string(),
        percent,
    }
}

/// CCS-712 AC: shadow traffic never affects the client. Every request is
/// mirrored to a candidate that takes 1.5 s; the client still gets the
/// primary's answer in its own time, and the comparison report records
/// the candidate's latency, cost and similarity.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn shadow_traffic_does_not_affect_client_latency() {
    let primary = slow_upstream(Duration::from_millis(20), "the answer is four").await;
    let candidate = slow_upstream(Duration::from_millis(1_500), "the answer is 4").await;
    let store = crate::proxy::routing::shadow::store();
    store.clear("claude");
    let harness = Harness::start(
        vec![provider("a", &primary.url), provider("b", &candidate.url)],
        false,
        AppPolicy {
            shadow: vec![share("b", 100.0)],
            ..Default::default()
        },
    )
    .await;
    // The pricing table knows the model of both answers.
    {
        let conn = harness.db.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('model-a', 'model-a', '1', '2')",
            [],
        )
        .unwrap();
    }

    let completed_before = store.completed();
    for _ in 0..3 {
        let (status, body, latency) = harness.post().await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body_text(&body), "the answer is four", "primary's answer");
        assert!(
            latency < Duration::from_millis(700),
            "client latency unaffected by the 1.5 s shadow: {latency:?}"
        );
    }
    assert_eq!(primary.hits.load(Ordering::SeqCst), 3);

    // The mirrors finish in the background.
    let deadline = Instant::now() + Duration::from_secs(10);
    while store.completed() < completed_before + 3 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(candidate.hits.load(Ordering::SeqCst), 3);
    let report = store.report("claude");
    assert_eq!(report.len(), 1);
    let b = &report[0];
    assert_eq!(b.provider_id, "b");
    assert_eq!((b.samples, b.errors), (3, 0), "{b:?}");
    assert!(b.avg_shadow_latency_ms.unwrap() >= 1_500.0, "{b:?}");
    assert!(b.avg_primary_latency_ms.unwrap() < 700.0, "{b:?}");
    // "the answer is four" vs "the answer is 4": 3 shared of 5 words.
    let similarity = b.avg_similarity.unwrap();
    assert!((similarity - 0.6).abs() < 1e-9, "{similarity}");
    // 10 input + 5 output tokens at $1 / $2 per million.
    assert_eq!(b.costed_samples, 3);
    assert!((b.shadow_cost_usd - 3.0 * 20e-6).abs() < 1e-12, "{b:?}");
    assert!((b.primary_cost_usd - b.shadow_cost_usd).abs() < 1e-12);

    let journal = crate::proxy::routing::decision::journal().recent(Some("claude"), 1);
    assert!(
        journal[0].explanation.contains("note B: shadow copy"),
        "{}",
        journal[0].explanation
    );
    harness.stop().await;
}

/// A JSON upstream whose answer reports `usage`.
async fn usage_upstream(usage: serde_json::Value) -> String {
    let app = axum::Router::new().fallback(move || {
        let usage = usage.clone();
        async move {
            axum::response::Response::builder()
                .status(200)
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    json!({
                        "id": "msg_cached_shadow",
                        "type": "message",
                        "role": "assistant",
                        "model": "model-a",
                        "content": [{"type": "text", "text": "cached"}],
                        "stop_reason": "end_turn",
                        "usage": usage
                    })
                    .to_string(),
                ))
                .unwrap()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// CCS-1010 AC: with shadow at 100 %, the mirror is written as a `shadow`
/// row priced by the usage calculator (cache tokens included), the global
/// spend counter includes its cost, the comparison report shows that
/// logged cost (CCS-1213), and the usage dashboards do not count it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn shadow_mirrors_are_billed_and_counted_in_budgets() {
    use crate::proxy::routing::budget::{self, BudgetPeriod, BudgetScope};
    use rust_decimal::prelude::ToPrimitive;
    let primary = slow_upstream(Duration::from_millis(1), "primary").await;
    let shadow_usage = json!({
        "input_tokens": 10,
        "output_tokens": 5,
        "cache_read_input_tokens": 1000,
        "cache_creation_input_tokens": 200
    });
    let candidate = usage_upstream(shadow_usage.clone()).await;
    let store = crate::proxy::routing::shadow::store();
    store.clear("claude");
    let harness = Harness::start(
        vec![provider("a", &primary.url), provider("b", &candidate)],
        false,
        AppPolicy {
            shadow: vec![share("b", 100.0)],
            ..Default::default()
        },
    )
    .await;
    harness
        .db
        .conn
        .lock()
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name,
                 input_cost_per_million, output_cost_per_million,
                 cache_read_cost_per_million, cache_creation_cost_per_million)
             VALUES ('model-a', 'A', '3', '15', '0.3', '3.75')",
            [],
        )
        .unwrap();
    let router = harness.server.provider_router();
    let spend = router.spend_counters().await;
    let today = budget::today();
    let global_before = spend.spent(&BudgetScope::Global, BudgetPeriod::Daily, today);

    let completed_before = store.completed();
    let (status, body, _) = harness.post().await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body_text(&body), "primary");
    let deadline = Instant::now() + Duration::from_secs(10);
    while store.completed() < completed_before + 1 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    router.writer().flush().await;

    // The calculator's price for the mirror's usage.
    let usage = crate::proxy::usage::parser::TokenUsage::from_claude_response(
        &json!({ "usage": shadow_usage }),
    )
    .unwrap();
    let pricing =
        crate::proxy::usage::calculator::ModelPricing::from_strings("3", "15", "0.3", "3.75")
            .unwrap();
    let expected = crate::proxy::usage::calculator::CostCalculator::calculate_for_app(
        "claude",
        &usage,
        &pricing,
        rust_decimal::Decimal::ONE,
    )
    .total_cost;
    // 10 x 3 + 5 x 15 + 1000 x 0.3 + 200 x 3.75 per million.
    assert_eq!(expected, rust_decimal::Decimal::new(1155, 6));

    let (logged, source, provider): (String, String, String) = harness
        .db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT total_cost_usd, data_source, provider_id FROM proxy_request_logs
             WHERE data_source = 'shadow'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!((source.as_str(), provider.as_str()), ("shadow", "b"));
    assert_eq!(logged.parse::<rust_decimal::Decimal>().unwrap(), expected);

    let report = store.report("claude");
    let b = report.iter().find(|r| r.provider_id == "b").unwrap();
    assert!(
        (b.shadow_cost_usd - expected.to_f64().unwrap()).abs() < 1e-12,
        "{b:?}"
    );

    // Primary (10 in + 5 out = $0.000105) and mirror both count.
    let global = spend.spent(&BudgetScope::Global, BudgetPeriod::Daily, today) - global_before;
    assert!((global - (0.000105 + 0.001155)).abs() < 1e-9, "{global}");
    assert!(
        (spend.spent(
            &BudgetScope::Provider {
                app: "claude".into(),
                provider_id: "b".into()
            },
            BudgetPeriod::Daily,
            today
        ) - 0.001155)
            .abs()
            < 1e-9
    );

    // The dashboards count the client request only.
    let filter = crate::services::usage_stats::effective_usage_log_filter("l");
    let visible: i64 = harness
        .db
        .conn
        .lock()
        .unwrap()
        .query_row(
            &format!("SELECT COUNT(*) FROM proxy_request_logs l WHERE {filter}"),
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(visible, 1);

    // A restart seeds the counters with the mirror's spend too.
    let (rows, _) = crate::proxy::provider_router::seed_rows(&harness.db, today);
    let seeded_b = rows
        .iter()
        .find(|(app, p, _, _)| app == "claude" && p == "b")
        .map(|(_, _, day, _)| *day)
        .unwrap_or(0.0);
    assert!((seeded_b - 0.001155).abs() < 1e-9, "{rows:?}");
    harness.stop().await;
}

/// CCS-712: a live split routes its share of traffic to the candidate
/// first.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn live_split_routes_its_share_to_the_candidate() {
    let a = slow_upstream(Duration::from_millis(1), "from a").await;
    let b = slow_upstream(Duration::from_millis(1), "from b").await;
    let harness = Harness::start(
        vec![provider("a", &a.url), provider("b", &b.url)],
        false,
        AppPolicy {
            split: vec![share("b", 100.0)],
            ..Default::default()
        },
    )
    .await;
    for _ in 0..3 {
        let (status, body, _) = harness.post().await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(body_text(&body), "from b");
    }
    assert_eq!(a.hits.load(Ordering::SeqCst), 0);
    assert_eq!(b.hits.load(Ordering::SeqCst), 3);
    harness.stop().await;
}

/// CCS-1006 AC (through the proxy): while snapshot rebuilds fail, requests
/// are served from the last good snapshot and one warning is logged.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn requests_are_served_from_the_last_snapshot_while_rebuilds_fail() {
    let a = slow_upstream(Duration::from_millis(1), "from a").await;
    let harness = Harness::start(vec![provider("a", &a.url)], false, AppPolicy::default()).await;
    let (status, body, _) = harness.post().await;
    assert_eq!(status, 200, "{body}");

    let router = harness.server.provider_router();
    router.snapshot_store().fail_next_builds(u64::MAX);
    // A settings write bumps the routing generation; the rebuild now fails.
    harness
        .db
        .save_provider("claude", &provider("late", &a.url))
        .unwrap();
    for _ in 0..5 {
        let (status, body, _) = harness.post().await;
        assert_eq!(status, 200, "served from the stale snapshot: {body}");
        assert_eq!(body_text(&body), "from a");
    }
    assert_eq!(router.snapshot_store().rebuild_warnings(), 1);
    router.snapshot_store().fail_next_builds(0);
    harness.stop().await;
}

/// Cost metric of `provider` (all models), as exported.
fn exported_cost(provider: &str) -> f64 {
    crate::proxy::metrics::global()
        .labelled_series()
        .iter()
        .filter(|(k, _)| k.app == "claude" && k.provider == provider)
        .map(|(_, s)| s.cost_usd)
        .sum()
}

/// CCS-902 AC: with `enable_logging = false` a request is still priced and
/// accounted in memory: the provider over its daily budget is skipped, the
/// inbound key over budget is refused, the TPM estimate ratio moves off 1.0
/// and the cost metric grows, while no request-log row is stored.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn accounting_works_with_request_logging_off() {
    use crate::proxy::routing::budget::{BudgetAction, BudgetLimits};
    use crate::proxy::routing::policy::ProviderBudget;

    let a = slow_upstream(Duration::from_millis(1), "from a").await;
    let b = slow_upstream(Duration::from_millis(1), "from b").await;
    let policy = AppPolicy {
        provider_budgets: [(
            "a".to_string(),
            ProviderBudget {
                limits: BudgetLimits::new(Some(0.01), None),
                action: BudgetAction::Block,
            },
        )]
        .into(),
        provider_limits: [(
            "a".to_string(),
            ProviderLimits {
                tpm: Some(1_000_000),
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    };
    let harness = Harness::start_logging(
        vec![provider("a", &a.url), provider("b", &b.url)],
        true,
        policy,
        false,
    )
    .await;
    // 10 input + 5 output tokens at $1000 / M: $0.015 per request.
    harness
        .db
        .conn
        .lock()
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name,
                 input_cost_per_million, output_cost_per_million,
                 cache_read_cost_per_million, cache_creation_cost_per_million)
             VALUES ('model-a', 'A', '1000', '1000', '0', '0')",
            [],
        )
        .unwrap();
    let key = crate::proxy::inbound_keys::create(
        &harness.db,
        &crate::proxy::inbound_keys::InboundKeyInput {
            name: "Budgeted".into(),
            daily_budget_usd: Some(0.01),
            ..Default::default()
        },
    )
    .unwrap();
    let cost_before = exported_cost("a");

    let (status, body, _) = harness.post_as(&key.secret).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body_text(&body), "from a");

    // The accounting hooks run on the writer thread after the response.
    let router = harness.server.provider_router();
    let mut ratio = 1.0;
    for _ in 0..100 {
        ratio = router
            .limits()
            .usage("claude")
            .iter()
            .find(|u| u.provider_id == "a")
            .map(|u| u.estimate_ratio)
            .unwrap_or(1.0);
        if ratio != 1.0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_ne!(ratio, 1.0, "TPM charge corrected with the reported usage");
    // The cost counter is updated by the same writer callback; under load it
    // can land a moment after the limit correction, so poll for it too.
    let mut cost_delta = 0.0;
    for _ in 0..100 {
        cost_delta = exported_cost("a") - cost_before;
        if cost_delta > 0.0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        cost_delta > 0.0,
        "ccswitch_cost_usd_total grows with logging off"
    );

    let (status, body, _) = harness.post_as(&key.secret).await;
    assert_eq!(status, 429, "inbound key over budget is refused: {body}");
    assert!(body.contains("budget"), "{body}");

    let (status, body, _) = harness.post().await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body_text(&body),
        "from b",
        "provider A over budget is skipped"
    );
    assert_eq!(a.hits.load(Ordering::SeqCst), 1);

    router.writer().flush().await;
    let rows: i64 = harness
        .db
        .conn
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0, "logging off: nothing is persisted");
    crate::proxy::inbound_keys::delete(&harness.db, &key.key.id).unwrap();
    harness.stop().await;
}

/// An Anthropic SSE upstream: waits `delay`, then streams `text` in two
/// deltas with usage (10 input, 5 output tokens).
async fn sse_upstream(delay: Duration, text: &'static str) -> SlowUpstream {
    let hits = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    let app = axum::Router::new().fallback(move || {
        let hits = h.clone();
        async move {
            hits.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(delay).await;
            let (first, second) = text.split_at(text.len() / 2);
            let event =
                |name: &str, data: serde_json::Value| format!("event: {name}\ndata: {data}\n\n");
            let body = [
                event(
                    "message_start",
                    json!({"type": "message_start", "message": {
                        "id": "msg_sse", "type": "message", "role": "assistant",
                        "model": "model-a", "content": [],
                        "usage": {"input_tokens": 10, "output_tokens": 1}}}),
                ),
                event(
                    "content_block_start",
                    json!({"type": "content_block_start", "index": 0,
                        "content_block": {"type": "text", "text": ""}}),
                ),
                event(
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": 0,
                        "delta": {"type": "text_delta", "text": first}}),
                ),
                event(
                    "content_block_delta",
                    json!({"type": "content_block_delta", "index": 0,
                        "delta": {"type": "text_delta", "text": second}}),
                ),
                event(
                    "content_block_stop",
                    json!({"type": "content_block_stop", "index": 0}),
                ),
                event(
                    "message_delta",
                    json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"},
                        "usage": {"output_tokens": 5}}),
                ),
                event("message_stop", json!({"type": "message_stop"})),
            ]
            .concat();
            axum::response::Response::builder()
                .status(200)
                .header("content-type", "text/event-stream")
                .body(axum::body::Body::from(body))
                .unwrap()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    SlowUpstream {
        url: format!("http://{addr}"),
        hits,
        peak,
    }
}

/// CCS-1311 AC: a streaming request is mirrored too. The client's stream
/// starts as fast as without the mirror (the candidate takes 1.5 s), and the
/// sample compares the text and usage gathered from both streams; it is
/// stored, so the report survives a restart (CCS-1310).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn streaming_requests_are_mirrored_without_delaying_the_client() {
    let primary = sse_upstream(Duration::from_millis(20), "the answer is four").await;
    let candidate = sse_upstream(Duration::from_millis(1_500), "the answer is 4").await;
    let store = crate::proxy::routing::shadow::store();
    store.clear("claude");
    let harness = Harness::start(
        vec![provider("a", &primary.url), provider("b", &candidate.url)],
        false,
        AppPolicy {
            shadow: vec![share("b", 100.0)],
            ..Default::default()
        },
    )
    .await;
    harness
        .db
        .conn
        .lock()
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('model-a', 'model-a', '1', '2')",
            [],
        )
        .unwrap();

    let completed_before = store.completed();
    let started = Instant::now();
    let mut resp = harness
        .client
        .post(format!("{}/v1/messages", harness.base))
        .header("x-api-key", "client-key")
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "model-a",
            "max_tokens": 16,
            "stream": true,
            "messages": [{"role": "user", "content": "ping"}]
        }))
        .send()
        .await
        .expect("request to proxy");
    assert_eq!(resp.status().as_u16(), 200);
    let first = resp.chunk().await.unwrap().expect("a first chunk");
    let ttft = started.elapsed();
    assert!(!first.is_empty());
    assert!(
        ttft < Duration::from_millis(700),
        "client TTFT unaffected by the 1.5 s mirror: {ttft:?}"
    );
    let mut body = String::from_utf8_lossy(&first).to_string();
    while let Some(chunk) = resp.chunk().await.unwrap() {
        body.push_str(&String::from_utf8_lossy(&chunk));
    }
    assert!(body.contains("r is four"), "the primary's stream: {body}");
    assert!(
        started.elapsed() < Duration::from_millis(1_200),
        "the client stream ends before the mirror: {:?}",
        started.elapsed()
    );

    let deadline = Instant::now() + Duration::from_secs(10);
    while store.completed() < completed_before + 1 && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(candidate.hits.load(Ordering::SeqCst), 1);
    let report = store.report("claude");
    let b = report.iter().find(|r| r.provider_id == "b").unwrap();
    assert_eq!((b.samples, b.errors), (1, 0), "{b:?}");
    assert!(b.recent[0].streaming);
    assert!(b.avg_shadow_latency_ms.unwrap() >= 1_500.0, "{b:?}");
    // "the answer is four" vs "the answer is 4": 3 shared of 5 words.
    assert!((b.avg_similarity.unwrap() - 0.6).abs() < 1e-9, "{b:?}");
    // Usage from both streams, priced alike: 10 in + 5 out at $1 / $2.
    assert_eq!(b.costed_samples, 1, "{b:?}");
    assert!((b.shadow_cost_usd - 20e-6).abs() < 1e-12, "{b:?}");
    assert!((b.primary_cost_usd - 20e-6).abs() < 1e-12, "{b:?}");

    // CCS-1310: the sample is stored; the report no longer needs memory.
    let router = harness.server.provider_router();
    router.writer().flush().await;
    store.clear("claude");
    let stored = harness.db.shadow_report("claude").unwrap();
    let b = stored.iter().find(|r| r.provider_id == "b").unwrap();
    assert_eq!(b.samples, 1);
    assert!(b.recent[0].streaming);
    harness.stop().await;
}

/// CCS-1306 AC: the routing explanation of a request is stored with it
/// and shown by the request-log detail after a restart (a new process
/// opening the same database file, with an empty routing journal).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn routing_explanation_survives_a_restart() {
    let a = slow_upstream(Duration::from_millis(1), "from a").await;
    let harness = Harness::start(vec![provider("a", &a.url)], false, AppPolicy::default()).await;
    let (status, body, _) = harness.post().await;
    assert_eq!(status, 200, "{body}");
    let router = harness.server.provider_router();
    // The usage row is queued by a background task after the response is
    // sent, so a single flush can run before it is enqueued: flush and poll.
    let mut stored = false;
    for _ in 0..250 {
        router.writer().flush().await;
        let count: i64 = harness
            .db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM proxy_request_logs WHERE data_source = 'proxy'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        if count > 0 {
            stored = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(stored, "the request row is written");

    let path = crate::config::get_app_config_dir().join("cc-switch.db");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let _ = std::fs::remove_file(&path);
    let request_id: String = {
        let conn = harness.db.conn.lock().unwrap();
        conn.execute("VACUUM INTO ?1", [path.to_string_lossy()])
            .unwrap();
        conn.query_row(
            "SELECT request_id FROM proxy_request_logs WHERE data_source = 'proxy'",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };

    let reopened = Database::init().expect("reopen the database file");
    let detail = reopened
        .get_request_detail(&request_id)
        .unwrap()
        .expect("the request row");
    let explanation = detail.routing_explanation.expect("stored explanation");
    assert!(explanation.starts_with("routed to A"), "{explanation}");
    assert!(explanation.len() <= crate::proxy::usage::writer::MAX_EXPLANATION_BYTES);
    drop(reopened);
    let _ = std::fs::remove_file(&path);
    harness.stop().await;
}

/// CCS-1314: a rule's `priority` reaches the limit queue of its requests.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial_test::serial]
async fn rule_priority_reaches_the_selection() {
    use crate::proxy::routing::limits::RequestPriority;
    use crate::proxy::routing::rules::{RoutingRule, RuleMatch};
    let a = slow_upstream(Duration::from_millis(1), "from a").await;
    let policy = AppPolicy {
        rules: vec![RoutingRule {
            name: "background".into(),
            enabled: true,
            when: RuleMatch {
                model: Some("model-a".into()),
                ..Default::default()
            },
            providers: vec![],
            model: None,
            api_format: None,
            strategy: None,
            priority: Some(RequestPriority::Low),
        }],
        ..Default::default()
    };
    let harness = Harness::start(vec![provider("a", &a.url)], false, policy).await;
    let router = harness.server.provider_router();
    let selection = router
        .select(
            "claude",
            &crate::proxy::provider_router::RouteRequest {
                model: "model-a".into(),
                dry_run: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(selection.priority, RequestPriority::Low);
    assert!(
        selection
            .decision
            .rule
            .as_deref()
            .unwrap_or("")
            .contains("low priority"),
        "{:?}",
        selection.decision.rule
    );
    let (status, body, _) = harness.post().await;
    assert_eq!(status, 200, "{body}");
    harness.stop().await;
}
