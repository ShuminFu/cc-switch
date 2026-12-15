//! CCS-076 / B1-09: a failover hot switch is re-validated under the app's
//! switch lock, so a late request cannot override a newer explicit choice.

use super::*;

/// Three Claude providers, `a` current, takeover flag and auto failover on,
/// proxy running on an ephemeral port (no live takeover file needed: without
/// a backup the hot switch only moves the current provider).
async fn seed(db: &Arc<Database>, service: &ProxyService, auto_failover: bool) {
    for id in ["a", "b", "c"] {
        let provider = Provider::with_id(
            id.to_string(),
            id.to_uppercase(),
            json!({"env": {"ANTHROPIC_BASE_URL": format!("https://{id}.example")}}),
            None,
        );
        db.save_provider("claude", &provider)
            .expect("save provider");
    }
    db.set_current_provider("claude", "a").expect("db current");
    crate::settings::set_current_provider(&AppType::Claude, Some("a")).expect("local current");
    let mut config = db.get_proxy_config_for_app("claude").await.expect("config");
    config.enabled = true;
    config.auto_failover_enabled = auto_failover;
    db.update_proxy_config_for_app(config)
        .await
        .expect("update config");
    use_ephemeral_proxy_port(db).await;
    service.start().await.expect("start proxy");
}

fn current(db: &Database) -> Option<String> {
    crate::settings::get_effective_current_provider(db, &AppType::Claude).expect("current")
}

#[tokio::test]
#[serial]
async fn ccs076_failover_after_a_user_switch_keeps_the_user_choice() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    seed(&db, &service, true).await;

    // The request started with A current; meanwhile the user picked C.
    service
        .hot_switch_provider("claude", "c")
        .await
        .expect("user switch");
    // The request completes on B.
    let outcome = service
        .failover_switch_provider("claude", Some("a"), "b")
        .await
        .expect("failover switch");
    assert!(outcome.is_none(), "stale failover switch is skipped");
    assert_eq!(current(&db).as_deref(), Some("c"));

    // Positive control: when the start provider is still current, it switches.
    let outcome = service
        .failover_switch_provider("claude", Some("c"), "b")
        .await
        .expect("failover switch");
    assert!(outcome.is_some_and(|o| o.logical_target_changed));
    assert_eq!(current(&db).as_deref(), Some("b"));
    service.stop().await.expect("stop");
}

#[tokio::test]
#[serial]
async fn ccs076_no_failover_switch_once_auto_failover_is_off() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    seed(&db, &service, false).await;

    let outcome = service
        .failover_switch_provider("claude", Some("a"), "b")
        .await
        .expect("failover switch");
    assert!(outcome.is_none());
    assert_eq!(current(&db).as_deref(), Some("a"));
    service.stop().await.expect("stop");
}

#[tokio::test]
#[serial]
async fn ccs076_no_failover_switch_while_the_proxy_is_stopped() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    seed(&db, &service, true).await;
    service.stop().await.expect("stop");

    // A request that completes after the proxy was stopped (teardown).
    let outcome = service
        .failover_switch_provider("claude", Some("a"), "b")
        .await
        .expect("failover switch");
    assert!(outcome.is_none());
    assert_eq!(current(&db).as_deref(), Some("a"));
}
