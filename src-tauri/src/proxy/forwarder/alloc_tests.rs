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
    let db = Arc::new(Database::memory().expect("memory db"));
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
