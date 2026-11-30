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
    }
}

/// Deep copies of a 5 MB body made by a failover run over `providers`.
async fn body_copies(providers: usize) -> usize {
    let _ = rustls::crypto::ring::default_provider().install_default();
    std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
    std::env::set_var("no_proxy", "127.0.0.1,localhost");
    let forwarder = forwarder(providers);
    let providers: Vec<Provider> = (0..providers)
        .map(|i| unreachable_provider(&format!("p{i}")))
        .collect();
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

/// CCS-513: the provider loop no longer clones the body per attempt — the only
/// copy left is the per-provider request mapping inside `forward` (model
/// mapping and format conversion are provider specific). Before CCS-513 the
/// loop added a second full copy per attempt.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial]
async fn five_mb_body_is_copied_once_per_provider_attempt() {
    let one = body_copies(1).await;
    let three = body_copies(3).await;
    assert_eq!(one, 1, "single attempt: one body copy");
    assert_eq!(
        three, 3,
        "three attempts: one body copy each, none in the loop"
    );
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
