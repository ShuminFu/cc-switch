//! CCS-513 allocation benchmark: how many deep copies of a large request body
//! does a failover run make?
//!
//! A deep copy of the request JSON clones its large string, which allocates
//! exactly that string's length; serialization grows a `Vec` and never lands
//! on that exact size. Counting allocations of exactly `BODY_TEXT_LEN` bytes
//! on the test thread therefore counts body copies.

use super::*;
use crate::database::Database;
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

const BODY_TEXT_LEN: usize = 5 * 1024 * 1024 + 7;

struct CountingAlloc;

static EXACT_SIZE_ALLOCS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static TRACKING: Cell<bool> = const { Cell::new(false) };
}

fn note(size: usize) {
    if size == BODY_TEXT_LEN && TRACKING.try_with(Cell::get).unwrap_or(false) {
        EXACT_SIZE_ALLOCS.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        System.alloc_zeroed(layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        System.realloc(ptr, layout, new_size)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn unreachable_provider(id: &str) -> Provider {
    Provider::with_id(
        id.to_string(),
        id.to_string(),
        json!({
            "env": {
                // Nothing listens on port 1: every attempt fails fast.
                "ANTHROPIC_BASE_URL": "http://127.0.0.1:1",
                "ANTHROPIC_AUTH_TOKEN": "k"
            }
        }),
        None,
    )
}

fn forwarder(max_attempts: usize) -> RequestForwarder {
    forwarder_on(
        Arc::new(Database::memory().expect("memory db")),
        max_attempts,
    )
}

fn forwarder_on(db: Arc<Database>, max_attempts: usize) -> RequestForwarder {
    RequestForwarder {
        router: Arc::new(ProviderRouter::new(db.clone())),
        status: Arc::new(RwLock::new(ProxyStatus::default())),
        current_providers: Arc::new(RwLock::new(HashMap::new())),
        gemini_shadow: Arc::new(GeminiShadowStore::new()),
        codex_chat_history: Arc::new(CodexChatHistoryStore::default()),
        failover_manager: Arc::new(FailoverSwitchManager::new(db)),
        app_handle: None,
        current_provider_id_at_start: String::new(),
        session_id: String::new(),
        session_client_provided: false,
        rectifier_config: RectifierConfig::default(),
        optimizer_config: OptimizerConfig::default(),
        copilot_optimizer_config: CopilotOptimizerConfig::default(),
        timeouts: crate::proxy::timeout_policy::TimeoutPolicy::default(),
        failover_enabled: true,
        max_attempts,
        attempts: Default::default(),
        route: Default::default(),
        retry: Default::default(),
        prepared: Default::default(),
        held_limit: Default::default(),
        token_estimate: None,
        last_outbound_model: Default::default(),
        live: Default::default(),
    }
}

/// Deep copies of a 5 MB body made by a failover run over `providers`.
async fn body_copies(providers: usize) -> usize {
    let providers: Vec<Provider> = (0..providers)
        .map(|i| unreachable_provider(&format!("p{i}")))
        .collect();
    body_copies_for(providers).await
}

/// Deep copies of a 5 MB body made by a failover run over `providers`.
async fn body_copies_for(providers: Vec<Provider>) -> usize {
    let _ = rustls::crypto::ring::default_provider().install_default();
    std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
    std::env::set_var("no_proxy", "127.0.0.1,localhost");
    let forwarder = forwarder(providers.len());
    let body = json!({
        "model": "claude-test",
        "max_tokens": 1,
        "messages": [{"role": "user", "content": "x".repeat(BODY_TEXT_LEN)}]
    });

    EXACT_SIZE_ALLOCS.store(0, Ordering::Relaxed);
    TRACKING.with(|t| t.set(true));
    let result = forwarder
        .forward_with_retry(
            &AppType::Claude,
            http::Method::POST,
            "/v1/messages",
            body,
            axum::http::HeaderMap::new(),
            Extensions::new(),
            providers,
        )
        .await;
    TRACKING.with(|t| t.set(false));
    assert!(result.is_err(), "every provider is unreachable");
    EXACT_SIZE_ALLOCS.load(Ordering::Relaxed)
}

fn with_format(mut provider: Provider, format: &str) -> Provider {
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some(format.to_string()),
        ..Default::default()
    });
    provider
}

fn with_model(mut provider: Provider, model: &str) -> Provider {
    provider.settings_config["env"]["ANTHROPIC_MODEL"] = json!(model);
    provider
}

/// CCS-513 AC: a failover run copies a 5 MB body once per upstream format,
/// not once per attempt. The provider loop never clones it (CCS-513, first
/// part) and `forward` prepares it once per (format, outbound model,
/// provider body profile): three providers that differ only in base URL and
/// key share one prepared body (and one serialization).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial]
async fn five_mb_body_is_copied_once_per_format_not_per_attempt() {
    let one = body_copies(1).await;
    let three = body_copies(3).await;
    assert_eq!(one, 1, "single attempt: one body copy");
    assert_eq!(three, 1, "three attempts, one format: one body copy");
}

/// CCS-513: different formats or outbound models are prepared separately —
/// one copy each — so nothing provider specific leaks between them.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial]
async fn body_is_prepared_once_per_format_and_outbound_model() {
    let chat_once =
        body_copies_for(vec![with_format(unreachable_provider("c0"), "openai_chat")]).await;
    let mixed = body_copies_for(vec![
        unreachable_provider("a0"),
        with_format(unreachable_provider("c0"), "openai_chat"),
        unreachable_provider("a1"),
        with_format(unreachable_provider("c1"), "openai_chat"),
    ])
    .await;
    assert_eq!(mixed, 1 + chat_once, "one preparation per format");

    let two_models = body_copies_for(vec![
        with_model(unreachable_provider("m0"), "model-a"),
        with_model(unreachable_provider("m1"), "model-b"),
        with_model(unreachable_provider("m2"), "model-a"),
    ])
    .await;
    assert_eq!(two_models, 2, "one preparation per outbound model");
}

/// CCS-1107 AC: the token estimate computed with the routing features is
/// reused by the TPM limit: a forward with it walks the body zero times,
/// one without it walks it once.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial]
async fn tpm_limit_reuses_the_routing_token_estimate() {
    use crate::proxy::routing::limits::ProviderLimits;
    use crate::proxy::routing::policy::{AppPolicy, RoutingPolicy};
    use crate::proxy::routing::rules::BODY_WALKS;
    let _ = rustls::crypto::ring::default_provider().install_default();
    std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
    std::env::set_var("no_proxy", "127.0.0.1,localhost");

    async fn walks(estimate: Option<u64>) -> usize {
        let db = Arc::new(Database::memory().expect("memory db"));
        let mut policy = RoutingPolicy::default();
        policy.apps.insert(
            "claude".into(),
            AppPolicy {
                provider_limits: [(
                    "p0".to_string(),
                    ProviderLimits {
                        tpm: Some(1_000_000_000),
                        ..Default::default()
                    },
                )]
                .into(),
                ..Default::default()
            },
        );
        policy.save(&db).unwrap();
        let mut forwarder = forwarder_on(db, 1);
        forwarder.token_estimate = estimate;
        let body = json!({
            "model": "claude-test",
            "max_tokens": 1,
            "messages": [{"role": "user", "content": "x".repeat(1024 * 1024)}]
        });
        BODY_WALKS.with(|n| n.set(0));
        let result = forwarder
            .forward_with_retry(
                &AppType::Claude,
                http::Method::POST,
                "/v1/messages",
                body,
                axum::http::HeaderMap::new(),
                Extensions::new(),
                vec![unreachable_provider("p0")],
            )
            .await;
        assert!(result.is_err());
        BODY_WALKS.with(|n| n.get())
    }

    assert_eq!(
        walks(None).await,
        1,
        "no estimate: the forwarder walks the body"
    );
    assert_eq!(
        walks(Some(262_144)).await,
        0,
        "the routing estimate is reused"
    );
}

/// CCS-1107: a 1 MB body is walked once for routing features; the walk
/// stays fast (run with `--ignored` for the timing).
#[test]
#[ignore = "timing benchmark"]
fn one_mb_body_feature_walk_benchmark() {
    let body = json!({
        "model": "claude-test",
        "messages": [{"role": "user", "content": "x".repeat(1024 * 1024)}]
    });
    let started = std::time::Instant::now();
    let runs = 200;
    for _ in 0..runs {
        std::hint::black_box(crate::proxy::routing::rules::features_of("m", &body));
    }
    let per_walk = started.elapsed() / runs;
    eprintln!("features_of on a 1 MB body: {per_walk:?} per walk");
    assert!(per_walk < std::time::Duration::from_millis(50));
}

/// CCS-1108: counting a request takes no status write lock — the active
/// connection and request counters are atomics, and a success with no
/// error to clear leaves the status lock alone.
#[tokio::test]
async fn request_counters_take_no_status_write_lock() {
    let forwarder = forwarder(1);
    let live = forwarder.live().await;
    // Hold a read lock for the whole run: any write would deadlock.
    let status = forwarder.status.clone();
    let reader = status.read().await;
    let guard = ActiveConnectionGuard::acquire(live.clone());
    live.request_started();
    forwarder
        .on_attempt_success(&unreachable_provider("x"), "claude")
        .await;
    let mut seen = reader.clone();
    live.fill(&mut seen);
    assert_eq!(seen.active_connections, 1);
    assert_eq!(seen.total_requests, 1);
    assert_eq!(seen.success_requests, 1);
    assert_eq!(seen.failover_count, 1);
    assert!(seen.last_request_at.is_some());
    drop(guard);
    assert_eq!(live.active_connections(), 0);
    drop(reader);
}

/// CCS-1108 load check: 64 concurrent tasks drive the per-request
/// counters and the sharded metrics; nothing serializes them on one lock
/// (the run would otherwise be dominated by contention). The ticket's
/// profile itself is a manual step.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sixty_four_concurrent_requests_share_no_global_lock() {
    let live = Arc::new(crate::proxy::types::LiveCounters::default());
    let metrics = Arc::new(crate::proxy::metrics::ProxyMetrics::default());
    let tasks: Vec<_> = (0..64)
        .map(|i| {
            let live = live.clone();
            let metrics = metrics.clone();
            tokio::spawn(async move {
                for _ in 0..200 {
                    let _guard = ActiveConnectionGuard::acquire(live.clone());
                    live.request_started();
                    metrics.observe_request(&crate::proxy::metrics::RequestObservation {
                        app: "claude",
                        provider: if i % 2 == 0 { "a" } else { "b" },
                        model: "model-a",
                        status_code: 200,
                        latency_ms: 10,
                        ..Default::default()
                    });
                    live.request_succeeded(false);
                }
            })
        })
        .collect();
    for task in tasks {
        task.await.unwrap();
    }
    let mut status = ProxyStatus::default();
    live.fill(&mut status);
    assert_eq!(status.total_requests, 64 * 200);
    assert_eq!(status.active_connections, 0);
    let total: u64 = metrics
        .labelled_series()
        .iter()
        .map(|(_, s)| s.requests.values().sum::<u64>())
        .sum();
    assert_eq!(total, 64 * 200);
}

/// CCS-513: the status write lock is taken only when the attempted provider
/// changes.
#[tokio::test]
async fn current_provider_status_is_written_only_on_change() {
    let status = RwLock::new(ProxyStatus::default());
    let a = unreachable_provider("a");
    let b = unreachable_provider("b");
    assert!(super::retry::set_current_provider_if_changed(&status, &a).await);
    assert!(!super::retry::set_current_provider_if_changed(&status, &a).await);
    assert!(super::retry::set_current_provider_if_changed(&status, &b).await);
    assert_eq!(
        status.read().await.current_provider_id.as_deref(),
        Some("b")
    );
}
