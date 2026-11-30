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
        let started = Instant::now();
        let resp = self
            .client
            .post(format!("{}/v1/messages", self.base))
            .header("x-api-key", "client-key")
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
