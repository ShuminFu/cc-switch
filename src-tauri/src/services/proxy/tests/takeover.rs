//! Bulk backup / takeover of every takeover-capable app (REF-01).
//!
//! Written as characterization tests before `backup_live_configs` and
//! `takeover_live_configs` were moved onto the app registry: they pin what
//! the hand-coded per-app blocks did, and assert the set of apps touched is
//! exactly the registry's takeover-capable set.

use super::*;

const CODEX_CONFIG: &str = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#;

fn grok_config(base_url: &str, api_key: &str) -> String {
    format!(
        "[models]\ndefault = \"grok-4.5\"\n\n[model.\"grok-4.5\"]\nmodel = \"grok-4.5\"\nbase_url = \"{base_url}\"\nname = \"Grok\"\napi_key = \"{api_key}\"\napi_backend = \"responses\"\ncontext_window = 500000\n"
    )
}

fn save_current(db: &Database, app: &AppType, provider: &Provider) {
    db.save_provider(app.as_str(), provider)
        .expect("save provider");
    db.set_current_provider(app.as_str(), &provider.id)
        .expect("set db current");
    crate::settings::set_current_provider(app, Some(&provider.id)).expect("set local current");
}

/// Seed a real (non-proxy) live config and a current provider for every
/// takeover-capable app.
fn seed_all_apps(service: &ProxyService, db: &Database) {
    let claude = Provider::with_id(
        "claude-a".to_string(),
        "Claude A".to_string(),
        json!({"env": {"ANTHROPIC_AUTH_TOKEN": "claude-real", "ANTHROPIC_BASE_URL": "https://api.example.com"}}),
        None,
    );
    save_current(db, &AppType::Claude, &claude);
    service
        .write_claude_live(&claude.settings_config)
        .expect("seed claude live");

    let codex = Provider::with_id(
        "deepseek".to_string(),
        "DeepSeek".to_string(),
        json!({"auth": {"OPENAI_API_KEY": "codex-real"}, "config": CODEX_CONFIG}),
        None,
    );
    save_current(db, &AppType::Codex, &codex);
    crate::codex_config::write_codex_live_atomic(
        &json!({"OPENAI_API_KEY": "codex-real"}),
        Some(CODEX_CONFIG),
    )
    .expect("seed codex live");

    service
        .write_gemini_live(&json!({"env": {"GEMINI_API_KEY": "gemini-real", "GOOGLE_GEMINI_BASE_URL": "https://g.example.com"}}))
        .expect("seed gemini live");

    let grok = Provider::with_id(
        "grok-a".to_string(),
        "Grok A".to_string(),
        json!({"config": grok_config("https://x.example.com/v1", "grok-real")}),
        None,
    );
    save_current(db, &AppType::GrokBuild, &grok);
    service
        .write_grok_live(&grok.settings_config)
        .expect("seed grok live");
}

fn takeover_apps() -> Vec<&'static dyn app_live::TakeoverLive> {
    crate::services::app_registry::all()
        .filter_map(|a| a.takeover())
        .collect()
}

#[tokio::test]
#[serial]
async fn bulk_backup_saves_every_takeover_app_live_config() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    seed_all_apps(&service, &db);

    service.backup_live_configs().await.expect("bulk backup");

    let apps = takeover_apps();
    assert_eq!(apps.len(), 4);
    for live in apps {
        let app = live.app();
        let backup = db
            .get_live_backup_sync(app.as_str())
            .expect("read backup")
            .unwrap_or_else(|| panic!("{app:?} must be backed up"));
        let saved: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
        assert_eq!(saved, live.read(&service).expect("read live"), "{app:?}");
    }
    // Apps without proxy takeover are never backed up.
    for app in [AppType::OpenCode, AppType::OpenClaw, AppType::Hermes] {
        assert!(db
            .get_live_backup_sync(app.as_str())
            .expect("read backup")
            .is_none());
    }
}

#[tokio::test]
#[serial]
async fn bulk_backup_skips_apps_without_live_config() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    service
        .write_gemini_live(&json!({"env": {"GEMINI_API_KEY": "gemini-real"}}))
        .expect("seed gemini live");

    service.backup_live_configs().await.expect("bulk backup");

    for live in takeover_apps() {
        let app = live.app();
        let has_backup = db
            .get_live_backup_sync(app.as_str())
            .expect("read backup")
            .is_some();
        assert_eq!(has_backup, app == AppType::Gemini, "{app:?}");
    }
}

#[tokio::test]
#[serial]
async fn bulk_takeover_rewrites_every_takeover_app_once() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    seed_codex_model_template();
    seed_all_apps(&service, &db);
    let port = db.get_proxy_config().expect("config").listen_port;
    assert_ne!(port, 0);
    let proxy_url = format!("http://127.0.0.1:{port}");

    service
        .takeover_live_configs()
        .await
        .expect("bulk takeover");

    for live in takeover_apps() {
        let config = live.read(&service).expect("read live");
        assert!(
            live.has_proxy_placeholder(&config),
            "{} must be taken over",
            live.label()
        );
    }

    let claude = service.read_claude_live().expect("claude live");
    assert_eq!(claude["env"]["ANTHROPIC_BASE_URL"], json!(proxy_url));

    // Gemini: exactly the two takeover fields change.
    let gemini = service.read_gemini_live().expect("gemini live");
    assert_eq!(
        gemini,
        json!({"env": {"GEMINI_API_KEY": LEGACY_TOKEN, "GOOGLE_GEMINI_BASE_URL": proxy_url}})
    );

    let codex = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("codex config");
    assert!(codex.contains(&format!("{proxy_url}/v1")), "{codex}");

    let grok = service.read_grok_live().expect("grok live");
    assert!(grok["config"]
        .as_str()
        .is_some_and(|c| c.contains(&format!("{proxy_url}/grokbuild/v1"))));
}

#[tokio::test]
#[serial]
async fn bulk_takeover_creates_gemini_env_when_missing_and_skips_absent_apps() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    // An existing but empty .env: the takeover block builds the env object.
    service
        .write_gemini_live(&json!({"env": {}}))
        .expect("seed gemini live");

    service
        .takeover_live_configs()
        .await
        .expect("bulk takeover");

    let gemini = service.read_gemini_live().expect("gemini live");
    assert_eq!(gemini["env"]["GEMINI_API_KEY"], json!(LEGACY_TOKEN));
    assert!(!crate::config::get_claude_settings_path().exists());
    assert!(!crate::codex_config::get_codex_config_path().exists());
    assert!(!crate::grok_config::get_grok_config_path().exists());
}

#[tokio::test]
#[serial]
async fn bulk_takeover_requires_a_current_provider_when_live_exists() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    service
        .write_claude_live(&json!({"env": {"ANTHROPIC_AUTH_TOKEN": "claude-real"}}))
        .expect("seed claude live");

    let err = service
        .takeover_live_configs()
        .await
        .expect_err("Claude live without a current provider must fail");
    // REF-22: the error kind, not its (localized) text.
    assert_eq!(err.key(), Some("takeover.currentProviderMissing"), "{err}");
    // Nothing was rewritten.
    let claude = service.read_claude_live().expect("claude live");
    assert_eq!(claude["env"]["ANTHROPIC_AUTH_TOKEN"], json!("claude-real"));
}

#[tokio::test]
#[serial]
async fn takeover_status_reports_enabled_registry_apps_only() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    for app in ["codex", "grokbuild"] {
        let mut config = db.get_proxy_config_for_app(app).expect("config");
        config.enabled = true;
        db.update_proxy_config_for_app(config).expect("enable");
    }

    let status = service.get_takeover_status().await.expect("status");
    assert_eq!(
        serde_json::to_value(status).unwrap(),
        json!({"claude": false, "codex": true, "gemini": false, "grokbuild": true, "opencode": false, "openclaw": false})
    );
}

// ─── QA-10: takeover.rs error paths ──────────────────────────

async fn service_on_free_port() -> (Arc<Database>, ProxyService) {
    let db = Arc::new(Database::memory().expect("init db"));
    let mut config = db.get_proxy_config().expect("config");
    config.listen_port = 0;
    db.update_proxy_config(config).expect("save config");
    let service = ProxyService::new(db.clone());
    (db, service)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn takeover_rejects_an_unknown_app() {
    let _home = TempHome::new();
    let (_db, service) = service_on_free_port().await;
    assert!(service
        .set_takeover_for_app("not-an-app", true)
        .await
        .is_err());
    assert!(!service.is_running().await, "nothing starts for a bad app");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn takeover_without_a_live_config_fails_and_leaves_no_state() {
    let _home = TempHome::new();
    let (db, service) = service_on_free_port().await;
    assert!(service.set_takeover_for_app("claude", true).await.is_err());
    let config = db.get_proxy_config_for_app("claude").unwrap();
    assert!(!config.enabled, "a failed takeover is not marked enabled");
    assert!(db.get_live_backup_sync("claude").unwrap().is_none());
    let _ = service.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn takeover_urls_need_a_running_server_when_the_port_is_ephemeral() {
    let _home = TempHome::new();
    let (_db, service) = service_on_free_port().await;
    assert!(service.takeover_urls().await.is_err());
    service.start().await.expect("start");
    let urls = service.takeover_urls().await.expect("urls once running");
    assert!(!urls.proxy_url.ends_with(":0"), "{}", urls.proxy_url);
    service.stop().await.expect("stop");
}

/// PERF-07: turning takeover off resets the running router's in-memory
/// provider health, not only the database rows.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial]
async fn takeover_off_clears_in_memory_provider_health() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let (db, service) = service_on_free_port().await;
    seed_all_apps(&service, &db);
    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("takeover on");
    let router = service.current_router().await.expect("running");
    for _ in 0..3 {
        router
            .record_result("claude-a", "claude", None, false, Some("boom".into()))
            .await
            .expect("record");
    }
    assert_eq!(
        router
            .health_of("claude-a", "claude")
            .expect("in-memory health")
            .consecutive_failures,
        3
    );

    service
        .set_takeover_for_app("claude", false)
        .await
        .expect("takeover off");
    assert!(router.health_of("claude-a", "claude").is_none());
    assert_eq!(
        db.get_provider_health("claude-a", "claude")
            .expect("health row")
            .consecutive_failures,
        0
    );
    let _ = service.stop().await;
}

/// REF-22: service errors are typed; callers match the catalog key.
#[tokio::test]
#[serial]
async fn takeover_errors_carry_their_kind() {
    let _home = TempHome::new();
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);

    let err = service
        .set_takeover_for_app("not-an-app", true)
        .await
        .expect_err("unknown app id");
    assert_eq!(err.key(), Some("common.invalidAppType"), "{err}");

    let err = service
        .write_live_config_for_app(&AppType::OpenCode, &json!({}))
        .expect_err("OpenCode has no takeover");
    assert_eq!(err.key(), Some("proxy.appNotSupported"), "{err}");

    // The command boundary keeps the rendered text.
    let text: String = err.into();
    assert_eq!(text, crate::tr!("proxy.appNotSupported"));
}
