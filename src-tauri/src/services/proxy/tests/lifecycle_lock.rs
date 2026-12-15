//! CCS-053: one lifecycle lock serializes start/stop and whole takeover
//! toggles; per-app teardowns hold the app's switch lock throughout.

use super::*;
use tokio::time::{sleep, Duration};

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .expect("bind probe")
        .local_addr()
        .expect("probe addr")
        .port()
}

async fn use_fixed_proxy_port(db: &Arc<Database>) -> u16 {
    let port = free_port();
    let mut proxy_config = db.get_proxy_config().await.expect("get proxy config");
    proxy_config.listen_port = port;
    db.update_proxy_config(proxy_config)
        .await
        .expect("set proxy port");
    port
}

fn claude_provider(id: &str) -> Provider {
    Provider::with_id(
        id.to_string(),
        id.to_uppercase(),
        json!({ "env": {
            "ANTHROPIC_API_KEY": format!("{id}-key"),
            "ANTHROPIC_BASE_URL": format!("https://{id}.example.com")
        } }),
        None,
    )
}

fn seed_claude(db: &Database, service: &ProxyService) {
    for id in ["a", "b"] {
        db.save_provider("claude", &claude_provider(id))
            .expect("save claude provider");
    }
    db.set_current_provider("claude", "a").expect("set current");
    crate::settings::set_current_provider(&AppType::Claude, Some("a")).expect("set local");
    service
        .write_claude_live(&claude_provider("a").settings_config)
        .expect("seed claude live");
}

const CODEX_CONFIG: &str = r#"model_provider = "rightcode"

[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
"#;

fn seed_codex(db: &Database) {
    let mut provider = Provider::with_id(
        "rightcode".to_string(),
        "RightCode".to_string(),
        json!({ "auth": { "OPENAI_API_KEY": "rightcode-key" }, "config": CODEX_CONFIG }),
        None,
    );
    provider.category = Some("custom".to_string());
    db.save_provider("codex", &provider).expect("save codex");
    db.set_current_provider("codex", "rightcode")
        .expect("set codex current");
    crate::settings::set_current_provider(&AppType::Codex, Some("rightcode"))
        .expect("set codex local");
    crate::codex_config::write_codex_live_atomic(
        &json!({ "OPENAI_API_KEY": "rightcode-key" }),
        Some(CODEX_CONFIG),
    )
    .expect("seed codex live");
}

async fn enabled(db: &Database, app: &str) -> bool {
    db.get_proxy_config_for_app(app)
        .await
        .expect("read app config")
        .enabled
}

fn claude_live_text() -> String {
    std::fs::read_to_string(crate::config::get_claude_settings_path()).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn concurrent_starts_bind_one_server() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let port = use_fixed_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());

    let handles: Vec<_> = (0..20)
        .map(|_| {
            let service = service.clone();
            tokio::spawn(async move { service.start().await })
        })
        .collect();
    let mut ports = Vec::new();
    for handle in handles {
        let info = handle
            .await
            .expect("join start")
            .expect("every concurrent start succeeds (no AddrInUse)");
        ports.push(info.port);
    }
    assert!(ports.iter().all(|p| *p == port), "{ports:?}");
    assert!(service.is_running().await);

    service.stop().await.expect("stop");
    assert!(!service.is_running().await);
}

/// Startup restore (Claude) and a UI toggle (Codex) both start the proxy in
/// the first seconds; neither may fail with AddrInUse.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn concurrent_takeovers_of_two_apps_share_one_server() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_fixed_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    seed_claude(&db, &service);
    seed_codex(&db);

    let (claude, codex) = tokio::join!(
        service.set_takeover_for_app("claude", true),
        service.set_takeover_for_app("codex", true)
    );
    claude.expect("claude takeover");
    codex.expect("codex takeover");
    assert!(enabled(&db, "claude").await && enabled(&db, "codex").await);
    assert!(service.is_running().await);

    service
        .stop_with_restore()
        .await
        .expect("stop with restore");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn disabling_one_app_never_stops_the_server_under_another_apps_enable() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    seed_claude(&db, &service);
    seed_codex(&db);

    for iteration in 0..100 {
        service
            .set_takeover_for_app("claude", true)
            .await
            .expect("enable claude");
        let (disable_claude, enable_codex) = tokio::join!(
            {
                let service = service.clone();
                tokio::spawn(async move { service.set_takeover_for_app("claude", false).await })
            },
            {
                let service = service.clone();
                tokio::spawn(async move { service.set_takeover_for_app("codex", true).await })
            }
        );
        disable_claude.unwrap().expect("disable claude");
        enable_codex.unwrap().expect("enable codex");

        if enabled(&db, "codex").await {
            assert!(
                service.is_running().await,
                "iteration {iteration}: codex is taken over but the proxy was stopped"
            );
        }
        service
            .set_takeover_for_app("codex", false)
            .await
            .expect("disable codex");
    }
    assert!(!service.is_running().await);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn stop_with_restore_racing_a_hot_switch_never_leaves_placeholders() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    seed_claude(&db, &service);

    for iteration in 0..200 {
        service
            .set_takeover_for_app("claude", true)
            .await
            .expect("enable claude");
        let target = if iteration % 2 == 0 { "b" } else { "a" };
        let (stopped, switched) = tokio::join!(
            {
                let service = service.clone();
                tokio::spawn(async move { service.stop_with_restore().await })
            },
            {
                let service = service.clone();
                tokio::spawn(async move { service.hot_switch_provider("claude", target).await })
            }
        );
        stopped.unwrap().expect("stop with restore");
        let _ = switched.unwrap();

        if !enabled(&db, "claude").await {
            let live = claude_live_text();
            assert!(
                !live.contains(PROXY_TOKEN_PLACEHOLDER),
                "iteration {iteration}: takeover is off but live still holds the placeholder: {live}"
            );
            assert!(db.get_live_backup("claude").await.unwrap().is_none());
        }
    }
}

/// Enable racing a profile apply (which disables takeover through the sync
/// path) ends consistent: the flag is on exactly when a backup exists.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[serial]
async fn enable_racing_profile_disable_keeps_flag_and_backup_in_step() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    seed_claude(&db, &service);

    for iteration in 0..50 {
        let (enable, disable) = tokio::join!(
            {
                let service = service.clone();
                tokio::spawn(async move { service.set_takeover_for_app("claude", true).await })
            },
            {
                let service = service.clone();
                tokio::task::spawn_blocking(move || {
                    service.disable_takeover_for_app_sync(&AppType::Claude)
                })
            }
        );
        enable.unwrap().expect("enable claude");
        disable.unwrap().expect("profile-style disable");

        let has_backup = db.get_live_backup("claude").await.unwrap().is_some();
        assert_eq!(
            enabled(&db, "claude").await,
            has_backup,
            "iteration {iteration}: enabled flag and backup disagree"
        );
        if !has_backup {
            assert!(!claude_live_text().contains(PROXY_TOKEN_PLACEHOLDER));
        }
    }
    service
        .stop_with_restore()
        .await
        .expect("stop with restore");
}

/// P5-09 / X2-10: the sync disable path (profile apply) takes the per-app
/// switch lock, so it waits for an in-flight switch.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn sync_disable_waits_for_the_app_switch_lock() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    seed_claude(&db, &service);
    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("enable claude");

    let guard = service.lock_switch_for_test("claude").await;
    let disable = {
        let service = service.clone();
        tokio::spawn(async move {
            service
                .disable_takeover_for_app_sync_async(&AppType::Claude)
                .await
        })
    };
    sleep(Duration::from_millis(100)).await;
    assert!(
        !disable.is_finished(),
        "disable must wait for the switch lock"
    );
    assert!(enabled(&db, "claude").await);
    assert!(db.get_live_backup("claude").await.unwrap().is_some());

    drop(guard);
    disable.await.unwrap().expect("disable claude");
    assert!(!enabled(&db, "claude").await);
    assert!(db.get_live_backup("claude").await.unwrap().is_none());
    assert!(!claude_live_text().contains(PROXY_TOKEN_PLACEHOLDER));
    service.stop().await.expect("stop");
}

/// A profile apply that decided to stop the proxy must not stop it under a
/// takeover that was enabled in the meantime.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn stop_if_no_takeover_keeps_a_server_with_an_enabled_app() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    seed_claude(&db, &service);
    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("enable claude");

    service
        .stop_if_no_takeover()
        .await
        .expect("conditional stop");
    assert!(service.is_running().await);

    service
        .set_takeover_for_app("claude", false)
        .await
        .expect("disable claude");
    service.start().await.expect("restart");
    service
        .stop_if_no_takeover()
        .await
        .expect("conditional stop");
    assert!(!service.is_running().await);
}

/// CCS-072: one app's failing restore (an unreadable Codex backup) leaves the
/// other apps (Claude, Gemini, Grok) released; Codex keeps its backup and flag
/// and the error names it.
async fn seed_partial_restore_failure(db: &Arc<Database>, service: &ProxyService) -> Vec<u8> {
    seed_claude(db, service);
    let claude_path = crate::config::get_claude_settings_path();
    let original_claude = std::fs::read(&claude_path).unwrap();
    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("enable claude");
    assert!(claude_live_text().contains(PROXY_TOKEN_PLACEHOLDER));

    db.save_live_backup("codex", "}not json{")
        .await
        .expect("seed broken codex backup");
    db.set_app_takeover_flag("codex", true).await.unwrap();
    db.save_live_backup("gemini", r#"{"env":{"GEMINI_API_KEY":"g-key"}}"#)
        .await
        .expect("seed gemini backup");
    db.set_app_takeover_flag("gemini", true).await.unwrap();
    let grok_backup = serde_json::to_string(&grok_provider_config(
        "https://grok.example.com/v1",
        "grok-key",
    ))
    .expect("serialize grok backup");
    db.save_live_backup("grokbuild", &grok_backup)
        .await
        .expect("seed grok backup");
    db.set_app_takeover_flag("grokbuild", true).await.unwrap();
    original_claude
}

#[tokio::test]
#[serial]
async fn stop_with_restore_commits_each_app_and_names_the_failing_one() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let original_claude = seed_partial_restore_failure(&db, &service).await;

    let err = service
        .stop_with_restore()
        .await
        .expect_err("codex restore fails");
    assert_eq!(err.kind(), TakeoverErrorKind::PartialRestore);
    assert!(err.to_string().contains("codex"), "{err}");
    assert!(!err.to_string().contains("claude"), "{err}");

    for app in ["claude", "gemini", "grokbuild"] {
        assert!(!enabled(&db, app).await, "{app} flag cleared");
        assert!(db.get_live_backup(app).await.unwrap().is_none(), "{app}");
    }
    assert_eq!(
        std::fs::read(crate::config::get_claude_settings_path()).unwrap(),
        original_claude
    );
    let grok_live = std::fs::read_to_string(crate::grok_config::get_grok_config_path())
        .expect("grok live restored");
    assert!(grok_live.contains("grok-key"), "{grok_live}");
    assert!(enabled(&db, "codex").await);
    assert!(db.get_live_backup("codex").await.unwrap().is_some());
    assert!(!service.is_running().await);
}

#[tokio::test]
#[serial]
async fn recover_from_crash_commits_each_app_and_names_the_failing_one() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let original_claude = seed_partial_restore_failure(&db, &service).await;
    // A crash: the server is gone, flags and backups remain.
    service.stop().await.expect("stop server");

    let err = service
        .recover_from_crash()
        .await
        .expect_err("codex restore fails");
    assert_eq!(err.kind(), TakeoverErrorKind::PartialRestore);
    assert!(err.to_string().contains("codex"), "{err}");

    for app in ["claude", "gemini", "grokbuild"] {
        assert!(db.get_live_backup(app).await.unwrap().is_none(), "{app}");
        // Takeover intent is kept for the startup restore.
        assert!(enabled(&db, app).await, "{app}");
    }
    assert_eq!(
        std::fs::read(crate::config::get_claude_settings_path()).unwrap(),
        original_claude
    );
    assert!(db.get_live_backup("codex").await.unwrap().is_some());
    assert!(enabled(&db, "codex").await);
}
