use super::*;
use crate::database::Database;
use serde_json::json;
use serial_test::serial;
use std::env;
use tempfile::TempDir;

struct TempHome {
    _dir: TempDir,
    original_home: Option<String>,
    original_userprofile: Option<String>,
    original_test_home: Option<String>,
}

impl TempHome {
    fn new() -> Self {
        let dir = TempDir::new().expect("failed to create temp home");
        let original_home = env::var("HOME").ok();
        let original_userprofile = env::var("USERPROFILE").ok();
        let original_test_home = env::var("CC_SWITCH_TEST_HOME").ok();

        env::set_var("HOME", dir.path());
        env::set_var("USERPROFILE", dir.path());
        env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        crate::settings::reload_settings().expect("reload settings");

        Self {
            _dir: dir,
            original_home,
            original_userprofile,
            original_test_home,
        }
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        match &self.original_home {
            Some(value) => env::set_var("HOME", value),
            None => env::remove_var("HOME"),
        }

        match &self.original_userprofile {
            Some(value) => env::set_var("USERPROFILE", value),
            None => env::remove_var("USERPROFILE"),
        }

        match &self.original_test_home {
            Some(value) => env::set_var("CC_SWITCH_TEST_HOME", value),
            None => env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}

#[tokio::test]
#[serial]
async fn test_provider_router_creation() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().unwrap());
    let router = ProviderRouter::new(db);

    let breaker = router.get_or_create_circuit_breaker("claude:test").await;
    assert!(breaker.allow_request().await.allowed);
}

/// FIX-38: a deleted provider's breaker can be dropped.
#[tokio::test]
#[serial]
async fn fix38_remove_provider_breaker_drops_in_memory_state() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().unwrap());
    let router = ProviderRouter::new(db);
    router.get_or_create_circuit_breaker("claude:gone").await;
    router.get_or_create_circuit_breaker("claude:kept").await;
    assert!(router.has_provider_breaker("gone", "claude").await);

    assert!(router.remove_provider_breaker("gone", "claude").await);
    assert!(!router.has_provider_breaker("gone", "claude").await);
    assert!(router.has_provider_breaker("kept", "claude").await);
    assert!(!router.remove_provider_breaker("gone", "claude").await);
}

#[tokio::test]
#[serial]
async fn test_failover_disabled_uses_current_provider() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().unwrap());

    let provider_a = Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
    let provider_b = Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);

    db.save_provider("claude", &provider_a).unwrap();
    db.save_provider("claude", &provider_b).unwrap();
    db.set_current_provider("claude", "a").unwrap();
    db.add_to_failover_queue("claude", "b").unwrap();

    let router = ProviderRouter::new(db.clone());
    let providers = router.select_providers("claude").await.unwrap();

    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0].id, "a");
}

#[tokio::test]
#[serial]
async fn routing_cache_is_invalidated_by_queue_and_config_changes() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().unwrap());
    let a = Provider::with_id("a".into(), "A".into(), json!({}), None);
    let b = Provider::with_id("b".into(), "B".into(), json!({}), None);
    db.save_provider("claude", &a).unwrap();
    db.save_provider("claude", &b).unwrap();
    db.add_to_failover_queue("claude", "a").unwrap();
    let mut config = db.get_proxy_config_for_app("claude").unwrap();
    config.auto_failover_enabled = true;
    db.update_proxy_config_for_app(config.clone()).unwrap();

    let router = ProviderRouter::new(db.clone());
    let ids = |v: Arc<Vec<Provider>>| v.iter().map(|p| p.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(router.select_providers("claude").await.unwrap()), ["a"]);
    // Served from cache while nothing changes.
    assert_eq!(ids(router.select_providers("claude").await.unwrap()), ["a"]);

    db.add_to_failover_queue("claude", "b").unwrap();
    assert_eq!(
        ids(router.select_providers("claude").await.unwrap()),
        ["a", "b"]
    );

    config.auto_failover_enabled = false;
    db.update_proxy_config_for_app(config).unwrap();
    db.set_current_provider("claude", "b").unwrap();
    assert_eq!(ids(router.select_providers("claude").await.unwrap()), ["b"]);
}

#[tokio::test]
#[serial]
async fn test_failover_enabled_uses_queue_order_ignoring_current() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().unwrap());

    // 设置 sort_index 来控制顺序：b=1, a=2
    let mut provider_a =
        Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
    provider_a.sort_index = Some(2);
    let mut provider_b =
        Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);
    provider_b.sort_index = Some(1);

    db.save_provider("claude", &provider_a).unwrap();
    db.save_provider("claude", &provider_b).unwrap();
    db.set_current_provider("claude", "a").unwrap();

    db.add_to_failover_queue("claude", "b").unwrap();
    db.add_to_failover_queue("claude", "a").unwrap();

    // 启用自动故障转移（使用新的 proxy_config API）
    let mut config = db.get_proxy_config_for_app("claude").unwrap();
    config.auto_failover_enabled = true;
    db.update_proxy_config_for_app(config).unwrap();

    let router = ProviderRouter::new(db.clone());
    let providers = router.select_providers("claude").await.unwrap();

    assert_eq!(providers.len(), 2);
    // 故障转移开启时：仅按队列顺序选择（忽略当前供应商）
    assert_eq!(providers[0].id, "b");
    assert_eq!(providers[1].id, "a");
}

#[tokio::test]
#[serial]
async fn test_failover_enabled_uses_queue_only_even_if_current_not_in_queue() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().unwrap());

    let provider_a = Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
    let mut provider_b =
        Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);
    provider_b.sort_index = Some(1);

    db.save_provider("claude", &provider_a).unwrap();
    db.save_provider("claude", &provider_b).unwrap();
    db.set_current_provider("claude", "a").unwrap();

    // 只把 b 加入故障转移队列（模拟“当前供应商不在队列里”的常见配置）
    db.add_to_failover_queue("claude", "b").unwrap();

    let mut config = db.get_proxy_config_for_app("claude").unwrap();
    config.auto_failover_enabled = true;
    db.update_proxy_config_for_app(config).unwrap();

    let router = ProviderRouter::new(db.clone());
    let providers = router.select_providers("claude").await.unwrap();

    assert_eq!(providers.len(), 1);
    assert_eq!(providers[0].id, "b");
}

#[tokio::test]
#[serial]
async fn test_select_providers_does_not_consume_half_open_permit() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().unwrap());

    db.update_circuit_breaker_config(&CircuitBreakerConfig {
        failure_threshold: 1,
        timeout_seconds: 0,
        ..Default::default()
    })
    .unwrap();

    let provider_a = Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
    let provider_b = Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);

    db.save_provider("claude", &provider_a).unwrap();
    db.save_provider("claude", &provider_b).unwrap();

    db.add_to_failover_queue("claude", "a").unwrap();
    db.add_to_failover_queue("claude", "b").unwrap();

    // 启用自动故障转移（使用新的 proxy_config API）
    let mut config = db.get_proxy_config_for_app("claude").unwrap();
    config.auto_failover_enabled = true;
    db.update_proxy_config_for_app(config).unwrap();

    let router = ProviderRouter::new(db.clone());

    router
        .record_result("b", "claude", None, false, Some("fail".to_string()))
        .await
        .unwrap();

    let providers = router.select_providers("claude").await.unwrap();
    assert_eq!(providers.len(), 2);

    assert!(router.allow_provider_request("b", "claude").await.allowed);
}

#[tokio::test]
#[serial]
async fn test_release_permit_neutral_frees_half_open_slot() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().unwrap());

    // 配置熔断器：1 次失败即熔断，0 秒超时立即进入 HalfOpen
    db.update_circuit_breaker_config(&CircuitBreakerConfig {
        failure_threshold: 1,
        timeout_seconds: 0,
        ..Default::default()
    })
    .unwrap();

    let provider_a = Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
    db.save_provider("claude", &provider_a).unwrap();
    db.add_to_failover_queue("claude", "a").unwrap();

    // 启用自动故障转移
    let mut config = db.get_proxy_config_for_app("claude").unwrap();
    config.auto_failover_enabled = true;
    db.update_proxy_config_for_app(config).unwrap();

    let router = ProviderRouter::new(db.clone());

    // 触发熔断：1 次失败
    router
        .record_result("a", "claude", None, false, Some("fail".to_string()))
        .await
        .unwrap();

    // 第一次请求：获取 HalfOpen 探测名额
    let first = router.allow_provider_request("a", "claude").await;
    assert!(first.allowed);
    assert!(first.used_half_open_permit());

    // 第二次请求应被拒绝（名额已被占用）
    let second = router.allow_provider_request("a", "claude").await;
    assert!(!second.allowed);

    // 使用 release_permit_neutral 释放名额（不影响健康统计）
    router.release_permit_neutral(first.permit);

    // 第三次请求应被允许（名额已释放）
    let third = router.allow_provider_request("a", "claude").await;
    assert!(third.allowed);
    assert!(third.used_half_open_permit());
}

async fn failover_db(apps: &[&str]) -> Arc<Database> {
    let db = Arc::new(Database::memory().unwrap());
    for app in apps {
        for id in ["a", "b"] {
            let p = Provider::with_id(id.into(), id.into(), json!({}), None);
            db.save_provider(app, &p).unwrap();
            db.add_to_failover_queue(app, id).unwrap();
        }
        let mut config = db.get_proxy_config_for_app(app).unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();
    }
    db
}

/// Wait (bounded) until `provider`'s stored health shows `failures`.
async fn stored_failures(db: &Database, provider: &str, failures: u32) -> u32 {
    let mut stored = 0;
    for _ in 0..250 {
        stored = db
            .get_provider_health(provider, "claude")
            .unwrap()
            .consecutive_failures;
        if stored == failures {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    stored
}

/// FIX-38: deleting a provider while the router runs drops its in-memory
/// health too, so the next batched flush writes the other providers'
/// health instead of failing on the deleted one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
#[allow(clippy::await_holding_lock)] // holds the flush back on purpose
async fn fix38_deleted_provider_does_not_fail_the_health_flush() {
    let _home = TempHome::new();
    let db = failover_db(&["claude"]).await;
    let router = ProviderRouter::new(db.clone());
    {
        // Hold the flush until the provider is gone (as when a delete lands
        // between a result and its flush).
        let _flush = router.health.lock_flush();
        for id in ["a", "b"] {
            router
                .record_result(id, "claude", None, false, Some("boom".into()))
                .await
                .unwrap();
        }
        db.delete_provider("claude", "a").unwrap();
        router.remove_provider_breaker("a", "claude").await;
        assert!(router.health_of("a", "claude").is_none());
        assert!(router.health_of("b", "claude").is_some());
    }
    assert_eq!(
        stored_failures(&db, "b", 1).await,
        1,
        "b's health persisted"
    );
    assert_eq!(
        db.get_provider_health("a", "claude")
            .unwrap()
            .consecutive_failures,
        0
    );
}

/// FIX-38: even when the flush already holds a row of a provider deleted
/// meanwhile (the router heard of the delete too late), the batch skips that
/// row and still writes the others.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
#[allow(clippy::await_holding_lock)] // holds the flush back on purpose
async fn fix38_health_batch_skips_rows_of_deleted_providers() {
    let _home = TempHome::new();
    let db = failover_db(&["claude"]).await;
    let router = ProviderRouter::new(db.clone());
    {
        let _flush = router.health.lock_flush();
        for id in ["a", "b"] {
            router
                .record_result(id, "claude", None, false, Some("boom".into()))
                .await
                .unwrap();
        }
        db.delete_provider("claude", "a").unwrap();
    }
    assert_eq!(
        stored_failures(&db, "b", 1).await,
        1,
        "b's health persisted"
    );
    assert_eq!(
        db.get_provider_health("a", "claude")
            .unwrap()
            .consecutive_failures,
        0
    );
}

// FIX-30: creating app A's breaker reads A's config without holding the
// breaker map's write lock, so routing for app B is not blocked by it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn creating_one_apps_breaker_does_not_block_another_app() {
    let _home = TempHome::new();
    let db = failover_db(&["claude", "codex"]).await;
    let router = Arc::new(ProviderRouter::new(db.clone()));
    // App B (codex) is warm: snapshot and breakers exist.
    router.select_providers("codex").await.unwrap();

    // Stall every database access while A's breaker is created.
    let (locked_tx, locked_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let holder = {
        let db = db.clone();
        std::thread::spawn(move || {
            let _conn = db.conn.lock().unwrap();
            locked_tx.send(()).unwrap();
            // Hold the connection until app B has been served (QA-12:
            // wait on a condition, not a fixed sleep).
            let _ = release_rx.recv();
        })
    };
    locked_rx.recv().unwrap();
    let creating_a = {
        let router = router.clone();
        tokio::spawn(async move { router.allow_provider_request("a", "claude").await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let started = std::time::Instant::now();
    let b = router.allow_provider_request("a", "codex").await;
    assert!(b.allowed);
    assert!(
        started.elapsed() < std::time::Duration::from_millis(300),
        "app B waited {:?} for app A's breaker",
        started.elapsed()
    );
    release_tx.send(()).unwrap();
    assert!(creating_a.await.unwrap().allowed);
    holder.join().unwrap();
}

// PERF-04: at steady state routing needs no database access at all.
#[tokio::test]
#[serial]
async fn steady_state_routing_does_not_touch_the_database() {
    let _home = TempHome::new();
    let db = failover_db(&["claude"]).await;
    let router = ProviderRouter::new(db.clone());
    router.select_providers("claude").await.unwrap();
    let before = db.access_count();
    for _ in 0..50 {
        router.select_providers("claude").await.unwrap();
        router.snapshot("claude").await.unwrap();
        router.resolve_pricing("a", "claude").await;
        let permit = router.allow_provider_request("a", "claude").await.permit;
        router
            .record_result("a", "claude", permit, true, None)
            .await
            .unwrap();
    }
    // The only accesses are the batched health flushes (writes).
    assert!(db.access_count() - before <= router.health_writes());
}

// PERF-07: health counters are exact under concurrency and written in
// batches, at most once per second.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn concurrent_results_give_exact_health_and_batched_writes() {
    let _home = TempHome::new();
    let db = failover_db(&["claude"]).await;
    let mut config = db.get_proxy_config_for_app("claude").unwrap();
    config.circuit_failure_threshold = 1000;
    db.update_proxy_config_for_app(config).unwrap();
    let router = Arc::new(ProviderRouter::new(db.clone()));

    let started = std::time::Instant::now();
    let mut tasks = Vec::new();
    for i in 0..100 {
        let router = router.clone();
        tasks.push(tokio::spawn(async move {
            router
                .record_result("a", "claude", None, false, Some(format!("e{i}")))
                .await
                .unwrap();
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    let health = router.health_of("a", "claude").unwrap();
    assert_eq!(health.consecutive_failures, 100);
    assert!(health.is_healthy, "threshold 1000 not reached");

    // Wait (bounded) for the last batch to land, then compare.
    let deadline = std::time::Instant::now() + HEALTH_FLUSH_INTERVAL * 4;
    let stored = loop {
        let stored = db.get_provider_health("a", "claude").unwrap();
        if stored.consecutive_failures == 100 || std::time::Instant::now() > deadline {
            break stored;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    assert_eq!(stored.consecutive_failures, 100);
    let elapsed = started.elapsed().as_secs_f64();
    let writes = router.health_writes();
    assert!(
        writes as f64 <= elapsed.ceil() + 1.0,
        "{writes} health writes in {elapsed:.1}s"
    );
    assert!(writes >= 1);

    // A success resets the counter.
    router
        .record_result("a", "claude", None, true, None)
        .await
        .unwrap();
    assert_eq!(
        router
            .health_of("a", "claude")
            .unwrap()
            .consecutive_failures,
        0
    );
}

/// PERF-07: clearing an app's health (takeover off) forgets the
/// in-memory counters and breaker state as well as the rows, so the next
/// failure counts from one and no pending flush brings old rows back.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn clear_health_resets_memory_breakers_and_rows() {
    let _home = TempHome::new();
    let db = failover_db(&["claude", "codex"]).await;
    let mut config = db.get_proxy_config_for_app("claude").unwrap();
    config.circuit_failure_threshold = 2;
    config.circuit_min_requests = 2;
    db.update_proxy_config_for_app(config).unwrap();
    let router = Arc::new(ProviderRouter::new(db.clone()));
    for _ in 0..3 {
        router
            .record_result("a", "claude", None, false, Some("boom".into()))
            .await
            .unwrap();
    }
    router
        .record_result("a", "codex", None, false, None)
        .await
        .unwrap();
    assert!(!router.breaker_for("claude", "a").await.is_available().await);

    // Clear while a flush may still be pending.
    router.clear_health(Some("claude")).await.unwrap();
    assert!(router.health_of("a", "claude").is_none());
    assert!(router.health_of("a", "codex").is_some(), "other apps kept");
    assert!(router.breaker_for("claude", "a").await.is_available().await);

    // Let any flush scheduled before the clear run: no stale row returns.
    let deadline = std::time::Instant::now() + HEALTH_FLUSH_INTERVAL * 3;
    while std::time::Instant::now() < deadline {
        assert_eq!(
            db.get_provider_health("a", "claude")
                .unwrap()
                .consecutive_failures,
            0
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    router
        .record_result("a", "claude", None, false, None)
        .await
        .unwrap();
    assert_eq!(
        router
            .health_of("a", "claude")
            .unwrap()
            .consecutive_failures,
        1
    );

    router.clear_health(None).await.unwrap();
    assert!(router.health_of("a", "codex").is_none());
}
