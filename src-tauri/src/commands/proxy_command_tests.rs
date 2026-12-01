//! QA-04: tests for the Tauri commands in `commands/proxy.rs` and
//! `commands/global_proxy.rs`, called with a real `State<AppState>` from
//! `tauri::test::mock_app()`.

use serial_test::serial;
use tauri::Manager;

use super::global_proxy::*;
use super::proxy::*;
use crate::proxy::test_upstream::{
    client, db_with_claude_providers, post_messages, response_text, MockUpstream, TestHome,
};
use crate::store::AppState;

fn app_with(db: std::sync::Arc<crate::database::Database>) -> tauri::App<tauri::test::MockRuntime> {
    let app = tauri::test::mock_app();
    app.manage(AppState::new(db));
    app
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn proxy_lifecycle_commands() {
    let _home = TestHome::new();
    let a = MockUpstream::spawn("a").await;
    let b = MockUpstream::spawn("b").await;
    let db = db_with_claude_providers(&[a.claude_provider("a"), b.claude_provider("b")]).await;
    let app = app_with(db.clone());

    assert!(!is_proxy_running(app.state()).await.unwrap());
    assert!(!is_live_takeover_active(app.state()).await.unwrap());
    let takeover = get_proxy_takeover_status(app.state()).await.unwrap();
    assert!(!takeover.claude && !takeover.codex);

    let info = start_proxy_server(app.state()).await.expect("start");
    assert!(is_proxy_running(app.state()).await.unwrap());
    let status = get_proxy_status(app.state()).await.unwrap();
    assert!(status.running);
    assert_eq!(status.port, info.port);

    // The access token command returns the token the proxy accepts.
    let token = get_proxy_access_token(app.state()).await.unwrap();
    let resp = post_messages(&client(), info.port, &token).await.unwrap();
    assert_eq!(response_text(resp).await, "hello from a");

    // Hot switch through the command.
    switch_proxy_provider(app.state(), "claude".into(), "b".into())
        .await
        .expect("switch");
    let resp = post_messages(&client(), info.port, &token).await.unwrap();
    assert_eq!(response_text(resp).await, "hello from b");
    let err = switch_proxy_provider(app.state(), "claude".into(), "missing".into())
        .await
        .unwrap_err();
    assert!(err.contains("missing"), "{err}");

    // Regenerating the token invalidates the old one.
    let new_token = regenerate_proxy_access_token(app.state()).await.unwrap();
    assert_ne!(new_token, token);
    let rejected = post_messages(&client(), info.port, &token).await.unwrap();
    assert_eq!(rejected.status().as_u16(), 401);
    let resp = post_messages(&client(), info.port, &new_token)
        .await
        .unwrap();
    assert_eq!(response_text(resp).await, "hello from b");

    stop_proxy_server(app.state()).await.expect("stop");
    assert!(!is_proxy_running(app.state()).await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn stop_is_refused_while_an_app_is_taken_over() {
    let _home = TestHome::new();
    let a = MockUpstream::spawn("a").await;
    let db = db_with_claude_providers(&[a.claude_provider("a")]).await;
    let settings_path = crate::config::get_claude_settings_path();
    std::fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
    std::fs::write(
        &settings_path,
        serde_json::to_string(&a.claude_provider("a").settings_config).unwrap(),
    )
    .unwrap();
    let app = app_with(db);

    set_proxy_takeover_for_app(app.state(), "claude".into(), true)
        .await
        .expect("takeover");
    assert!(get_proxy_takeover_status(app.state()).await.unwrap().claude);
    assert!(is_proxy_running(app.state()).await.unwrap());

    let err = stop_proxy_server(app.state()).await.unwrap_err();
    assert!(err.contains("接管"), "{err}");
    assert!(is_proxy_running(app.state()).await.unwrap());

    stop_proxy_with_restore(app.state())
        .await
        .expect("stop with restore");
    assert!(!is_proxy_running(app.state()).await.unwrap());
    assert!(!get_proxy_takeover_status(app.state()).await.unwrap().claude);
    let live: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], a.base_url);

    let err = set_proxy_takeover_for_app(app.state(), "not-an-app".into(), true)
        .await
        .unwrap_err();
    assert!(
        err.contains("无效") || err.to_lowercase().contains("invalid"),
        "{err}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn proxy_config_commands_round_trip() {
    let db = db_with_claude_providers(&[]).await;
    let app = app_with(db);

    let mut global = get_global_proxy_config(app.state()).await.unwrap();
    global.listen_port = 23456;
    global.enable_logging = false;
    update_global_proxy_config(app.state(), global.clone())
        .await
        .unwrap();
    let read = get_global_proxy_config(app.state()).await.unwrap();
    assert_eq!(read.listen_port, 23456);
    assert!(!read.enable_logging);
    assert_eq!(
        get_proxy_config(app.state()).await.unwrap().listen_port,
        23456
    );

    let mut claude = get_proxy_config_for_app(app.state(), "claude".into())
        .await
        .unwrap();
    claude.auto_failover_enabled = true;
    claude.max_retries = 2;
    update_proxy_config_for_app(app.state(), claude)
        .await
        .unwrap();
    let read = get_proxy_config_for_app(app.state(), "claude".into())
        .await
        .unwrap();
    assert!(read.auto_failover_enabled);
    assert_eq!(read.max_retries, 2);
    // Other apps are untouched.
    let codex = get_proxy_config_for_app(app.state(), "codex".into())
        .await
        .unwrap();
    assert!(!codex.auto_failover_enabled);

    let mut cb = get_circuit_breaker_config(app.state()).await.unwrap();
    cb.failure_threshold = 9;
    update_circuit_breaker_config(app.state(), cb)
        .await
        .unwrap();
    assert_eq!(
        get_circuit_breaker_config(app.state())
            .await
            .unwrap()
            .failure_threshold,
        9
    );
    assert!(
        get_circuit_breaker_stats(app.state(), "p".into(), "claude".into())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn access_token_and_lan_commands() {
    let db = db_with_claude_providers(&[]).await;
    let app = app_with(db);

    assert!(!get_proxy_lan_clients_enabled(app.state()).await.unwrap());
    set_proxy_lan_clients_enabled(app.state(), true)
        .await
        .unwrap();
    assert!(get_proxy_lan_clients_enabled(app.state()).await.unwrap());

    let created = create_proxy_client_token(app.state(), "Laptop".into())
        .await
        .unwrap();
    let listed = list_proxy_client_tokens(app.state()).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "Laptop");
    revoke_proxy_client_token(app.state(), created.id.clone())
        .await
        .unwrap();
    assert!(list_proxy_client_tokens(app.state())
        .await
        .unwrap()
        .iter()
        .all(|t| t.id != created.id));
}

// ─── commands/global_proxy.rs ────────────────────────────────

#[test]
#[serial]
fn global_proxy_url_commands_validate_persist_and_apply() {
    let db = std::sync::Arc::new(crate::database::Database::memory().unwrap());
    let app = app_with(db);

    assert_eq!(
        futures::executor::block_on(get_global_proxy_url(app.state())).unwrap(),
        None
    );
    assert!(!get_upstream_proxy_status().enabled);

    let err = futures::executor::block_on(set_global_proxy_url(
        app.state(),
        "ftp://127.0.0.1:21".into(),
    ))
    .unwrap_err();
    assert!(
        err.to_lowercase().contains("scheme") || err.contains("ftp"),
        "{err}"
    );
    assert_eq!(
        futures::executor::block_on(get_global_proxy_url(app.state())).unwrap(),
        None,
        "invalid URL not saved"
    );

    futures::executor::block_on(set_global_proxy_url(
        app.state(),
        "http://user:pw@127.0.0.1:18080".into(),
    ))
    .unwrap();
    let saved = futures::executor::block_on(get_global_proxy_url(app.state())).unwrap();
    // Restore direct connection before asserting, so a failure cannot leave
    // the process-wide client pointing at a dead proxy.
    futures::executor::block_on(set_global_proxy_url(app.state(), "  ".into())).unwrap();
    assert_eq!(saved.as_deref(), Some("http://user:pw@127.0.0.1:18080"));
    assert_eq!(
        futures::executor::block_on(get_global_proxy_url(app.state())).unwrap(),
        None
    );
    assert!(!get_upstream_proxy_status().enabled);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_proxy_url_reports_errors_without_network() {
    assert!(test_proxy_url("".into()).await.is_err());
    assert!(test_proxy_url("::not a url::".into()).await.is_err());
    // Nothing listens on this port: every probe fails fast.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let result = test_proxy_url(format!("http://127.0.0.1:{port}"))
        .await
        .expect("a result, not an error");
    assert!(!result.success);
    assert!(result.error.is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scan_local_proxies_finds_a_listening_port() {
    // Either we hold 10809 (V2Ray HTTP) or something else already does;
    // both ways the scan must report it.
    let _guard = std::net::TcpListener::bind("127.0.0.1:10809");
    let found = scan_local_proxies().await;
    assert!(
        found
            .iter()
            .any(|p| p.port == 10809 && p.url == "http://127.0.0.1:10809"),
        "{found:?}"
    );
}

// ─── reset_circuit_breaker ───────────────────────────────────

/// QA-04: `reset_circuit_breaker` resets the stored health and picks the
/// recovered provider to switch back to only when it outranks the current
/// one and the app is taken over with auto failover on and the proxy running.
/// (The Tauri command itself only adds the switch through the Wry handle.)
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn reset_circuit_breaker_resets_health_and_picks_a_higher_priority_recovery() {
    let _home = TestHome::new();
    let a = MockUpstream::spawn("a").await;
    let b = MockUpstream::spawn("b").await;
    let mut primary = a.claude_provider("a");
    primary.sort_index = Some(1);
    let mut backup = b.claude_provider("b");
    backup.sort_index = Some(2);
    // The backup is current: the primary failed over to it.
    let db = db_with_claude_providers(&[backup, primary.clone()]).await;
    db.add_to_failover_queue("claude", "a").unwrap();
    db.add_to_failover_queue("claude", "b").unwrap();
    for _ in 0..5 {
        db.update_provider_health("a", "claude", false, Some("boom".into()))
            .await
            .unwrap();
    }
    assert!(
        !db.get_provider_health("a", "claude")
            .await
            .unwrap()
            .is_healthy
    );
    let app = app_with(db.clone());
    let state = app.state::<AppState>();

    // Proxy stopped: the health is reset, nothing to switch.
    assert_eq!(
        reset_circuit_breaker_state(&state, "a", "claude")
            .await
            .unwrap(),
        None
    );
    let health = db.get_provider_health("a", "claude").await.unwrap();
    assert!(health.is_healthy);
    assert_eq!(health.consecutive_failures, 0);

    // Taken over, auto failover on, proxy running: switch back to the primary.
    let mut config = db.get_proxy_config_for_app("claude").await.unwrap();
    config.enabled = true;
    config.auto_failover_enabled = true;
    db.update_proxy_config_for_app(config.clone())
        .await
        .unwrap();
    start_proxy_server(app.state()).await.expect("start");
    assert_eq!(
        reset_circuit_breaker_state(&state, "a", "claude")
            .await
            .unwrap(),
        Some(RecoverySwitch {
            provider_id: "a".into(),
            provider_name: primary.name.clone(),
        })
    );
    // The current provider itself, or one outside the queue: no switch.
    assert_eq!(
        reset_circuit_breaker_state(&state, "b", "claude")
            .await
            .unwrap(),
        None
    );
    db.remove_from_failover_queue("claude", "a").unwrap();
    assert_eq!(
        reset_circuit_breaker_state(&state, "a", "claude")
            .await
            .unwrap(),
        None
    );
    db.add_to_failover_queue("claude", "a").unwrap();

    // Auto failover off: no switch.
    config.auto_failover_enabled = false;
    db.update_proxy_config_for_app(config.clone())
        .await
        .unwrap();
    assert_eq!(
        reset_circuit_breaker_state(&state, "a", "claude")
            .await
            .unwrap(),
        None
    );

    config.enabled = false;
    db.update_proxy_config_for_app(config).await.unwrap();
    stop_proxy_server(app.state()).await.expect("stop");
}
