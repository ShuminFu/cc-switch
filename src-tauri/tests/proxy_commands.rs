use cc_switch_lib::{
    get_default_cost_multiplier_test_hook, get_pricing_model_source_test_hook,
    set_auto_failover_enabled_test_hook, set_default_cost_multiplier_test_hook,
    set_pricing_model_source_test_hook, update_proxy_config_for_app_test_hook, AppError, AppState,
    Provider,
};
use serde_json::json;

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

// 测试使用 Mutex 进行串行化，跨 await 持锁是预期行为
#[allow(clippy::await_holding_lock)]
#[tokio::test]
async fn default_cost_multiplier_commands_round_trip() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let state = create_test_state().expect("create test state");

    let default = get_default_cost_multiplier_test_hook(&state, "claude")
        .await
        .expect("read default multiplier");
    assert_eq!(default, "1");

    set_default_cost_multiplier_test_hook(&state, "claude", "1.5")
        .await
        .expect("set multiplier");
    let updated = get_default_cost_multiplier_test_hook(&state, "claude")
        .await
        .expect("read updated multiplier");
    assert_eq!(updated, "1.5");

    let err = set_default_cost_multiplier_test_hook(&state, "claude", "not-a-number")
        .await
        .expect_err("invalid multiplier should error");
    // 错误已改为 Localized 类型（支持 i18n）
    match err {
        AppError::Localized { key, .. } => {
            assert_eq!(key, "error.invalidMultiplier");
        }
        other => panic!("expected localized error, got {other:?}"),
    }
}

// 测试使用 Mutex 进行串行化，跨 await 持锁是预期行为
#[allow(clippy::await_holding_lock)]
#[tokio::test]
async fn pricing_model_source_commands_round_trip() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let state = create_test_state().expect("create test state");

    let default = get_pricing_model_source_test_hook(&state, "claude")
        .await
        .expect("read default pricing model source");
    assert_eq!(default, "response");

    set_pricing_model_source_test_hook(&state, "claude", "request")
        .await
        .expect("set pricing model source");
    let updated = get_pricing_model_source_test_hook(&state, "claude")
        .await
        .expect("read updated pricing model source");
    assert_eq!(updated, "request");

    let err = set_pricing_model_source_test_hook(&state, "claude", "invalid")
        .await
        .expect_err("invalid pricing model source should error");
    // 错误已改为 Localized 类型（支持 i18n）
    match err {
        AppError::Localized { key, .. } => {
            assert_eq!(key, "error.invalidPricingMode");
        }
        other => panic!("expected localized error, got {other:?}"),
    }
}

fn seed_current_claude_provider(state: &AppState, id: &str, category: Option<&str>) {
    let mut provider = Provider::with_id(
        id.to_string(),
        id.to_uppercase(),
        json!({
            "env": {
                "ANTHROPIC_API_KEY": "provider-key",
                "ANTHROPIC_BASE_URL": "https://api.example.com"
            }
        }),
        None,
    );
    provider.category = category.map(str::to_string);
    state
        .db
        .save_provider("claude", &provider)
        .expect("save claude provider");
    state
        .db
        .set_current_provider("claude", id)
        .expect("set current claude provider");
}

// 测试使用 Mutex 进行串行化，跨 await 持锁是预期行为
#[allow(clippy::await_holding_lock)]
#[tokio::test]
async fn update_app_proxy_config_preserves_flags() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let state = create_test_state().expect("create test state");

    // 前端缓存里的旧快照：接管/故障转移都还是关闭状态
    let mut stale = state
        .db
        .get_proxy_config_for_app("claude")
        .await
        .expect("read cached claude proxy config");
    assert!(!stale.enabled && !stale.auto_failover_enabled);

    state
        .db
        .set_proxy_flags_sync("claude", true, true)
        .expect("enable takeover and failover");

    stale.max_retries = 2;
    stale.streaming_first_byte_timeout = 45;
    stale.non_streaming_timeout = 321;
    stale.circuit_failure_threshold = 9;
    update_proxy_config_for_app_test_hook(&state, stale)
        .await
        .expect("save claude proxy tuning");

    let after = state
        .db
        .get_proxy_config_for_app("claude")
        .await
        .expect("read claude proxy config");
    assert!(after.enabled, "stale enabled=false must not clear takeover");
    assert!(
        after.auto_failover_enabled,
        "stale autoFailoverEnabled=false must not clear failover"
    );
    assert_eq!(after.max_retries, 2);
    assert_eq!(after.streaming_first_byte_timeout, 45);
    assert_eq!(after.non_streaming_timeout, 321);
    assert_eq!(after.circuit_failure_threshold, 9);
}

// 测试使用 Mutex 进行串行化，跨 await 持锁是预期行为
#[allow(clippy::await_holding_lock)]
#[tokio::test]
async fn set_auto_failover_does_not_touch_enabled() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let state = create_test_state().expect("create test state");
    seed_current_claude_provider(&state, "p1", None);

    let err = set_auto_failover_enabled_test_hook(&state, "claude", true)
        .await
        .expect_err("enabling failover without takeover should error");
    assert!(err.contains("代理接管"), "unexpected error: {err}");
    assert!(
        !state
            .db
            .get_proxy_config_for_app("claude")
            .await
            .expect("read claude proxy config")
            .auto_failover_enabled
    );

    state
        .db
        .set_proxy_flags_sync("claude", true, false)
        .expect("mark claude as taken over");
    let p1 = set_auto_failover_enabled_test_hook(&state, "claude", true)
        .await
        .expect("enable failover");
    assert_eq!(p1.as_deref(), Some("p1"));
    let queue = state
        .db
        .get_failover_queue("claude")
        .expect("read failover queue");
    assert_eq!(
        queue.len(),
        1,
        "current provider should be auto-added as P1"
    );
    let enabled = state
        .db
        .get_proxy_config_for_app("claude")
        .await
        .expect("read claude proxy config");
    assert!(enabled.enabled);
    assert!(enabled.auto_failover_enabled);

    // 接管在别处被关闭后，再关闭故障转移不能把 enabled 写回 true
    state
        .db
        .set_proxy_flags_sync("claude", false, true)
        .expect("disable takeover elsewhere");
    let p1 = set_auto_failover_enabled_test_hook(&state, "claude", false)
        .await
        .expect("disable failover");
    assert_eq!(p1, None);
    let disabled = state
        .db
        .get_proxy_config_for_app("claude")
        .await
        .expect("read claude proxy config");
    assert!(!disabled.enabled, "takeover flag must not be resurrected");
    assert!(!disabled.auto_failover_enabled);
    assert_eq!(
        state
            .db
            .get_failover_queue("claude")
            .expect("read failover queue")
            .len(),
        1,
        "disabling failover keeps the queue"
    );
}

// 测试使用 Mutex 进行串行化，跨 await 持锁是预期行为
#[allow(clippy::await_holding_lock)]
#[tokio::test]
async fn set_auto_failover_rolls_back_auto_added_queue_item_on_official_p1() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let state = create_test_state().expect("create test state");
    seed_current_claude_provider(&state, "official", Some("official"));
    state
        .db
        .set_proxy_flags_sync("claude", true, false)
        .expect("mark claude as taken over");

    let err = set_auto_failover_enabled_test_hook(&state, "claude", true)
        .await
        .expect_err("switching to an official P1 should fail");
    assert!(err.contains("official"), "unexpected error: {err}");

    assert!(
        state
            .db
            .get_failover_queue("claude")
            .expect("read failover queue")
            .is_empty(),
        "the auto-added current provider must be removed again"
    );
    let config = state
        .db
        .get_proxy_config_for_app("claude")
        .await
        .expect("read claude proxy config");
    assert!(config.enabled, "takeover flag must stay untouched");
    assert!(!config.auto_failover_enabled);
}
