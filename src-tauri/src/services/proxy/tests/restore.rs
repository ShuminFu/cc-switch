use super::*;

#[tokio::test]
#[serial]
async fn provider_switch_with_restored_codex_backup_refreshes_catalog_and_common_config() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    seed_codex_model_template();

    let db = Arc::new(Database::memory().expect("init db"));
    let state = crate::store::AppState::new(db.clone());

    db.set_config_snippet(
        "codex",
        Some(
            r#"[mcp_servers.shared]
command = "shared-command"
"#
            .to_string(),
        ),
    )
    .expect("set common config snippet");

    let proxy_config = ProxyConfig {
        listen_port: 0,
        ..Default::default()
    };
    db.update_proxy_config(proxy_config)
        .await
        .expect("set test proxy config");
    state
        .proxy_service
        .start()
        .await
        .expect("start proxy server");

    let config_a = r#"model_provider = "provider-a"
model = "model-a"

[model_providers.provider-a]
name = "ProviderA"
base_url = "https://provider-a.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#;
    let config_b = r#"model_provider = "provider-b"
model = "model-b"

[model_providers.provider-b]
name = "ProviderB"
base_url = "https://provider-b.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#;

    let provider_a = Provider::with_id(
        "a".to_string(),
        "ProviderA".to_string(),
        serde_json::json!({
            "auth": { "OPENAI_API_KEY": "key-a" },
            "config": config_a,
            "modelCatalog": { "models": [{ "model": "model-a" }] }
        }),
        None,
    );
    let mut provider_b = Provider::with_id(
        "b".to_string(),
        "ProviderB".to_string(),
        serde_json::json!({
            "auth": { "OPENAI_API_KEY": "key-b" },
            "config": config_b,
            "modelCatalog": { "models": [{ "model": "model-b" }] }
        }),
        None,
    );
    provider_b.meta = Some(ProviderMeta {
        common_config_enabled: Some(true),
        ..Default::default()
    });

    db.save_provider("codex", &provider_a)
        .expect("save provider a");
    db.save_provider("codex", &provider_b)
        .expect("save provider b");
    db.set_current_provider("codex", "a")
        .expect("set current provider a");
    crate::settings::set_current_provider(&AppType::Codex, Some("a"))
        .expect("set local current provider a");

    state
        .proxy_service
        .write_codex_live_for_provider(&provider_a.settings_config, Some(&provider_a))
        .expect("seed live codex config");
    assert!(
        !state
            .proxy_service
            .detect_takeover_in_live_config_for_app(&AppType::Codex),
        "seeded live config should not be proxy-taken-over"
    );

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&provider_a.settings_config).expect("serialize backup"),
    )
    .await
    .expect("seed restored backup");

    crate::services::provider::ProviderService::switch(&state, AppType::Codex, "b")
        .expect("provider switch to provider b");
    state.proxy_service.stop().await.expect("stop proxy server");

    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    assert!(
        catalog_path.exists(),
        "cc-switch-model-catalog.json must be created on provider switch"
    );
    let catalog_text = std::fs::read_to_string(&catalog_path).expect("read catalog json");
    let catalog: serde_json::Value =
        serde_json::from_str(&catalog_text).expect("parse catalog json");
    let slugs: Vec<&str> = catalog
        .get("models")
        .and_then(|m| m.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|e| e.get("slug").and_then(|s| s.as_str()))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        slugs.contains(&"model-b"),
        "catalog must contain provider B's model after switch; got: {slugs:?}"
    );
    assert!(
        !slugs.contains(&"model-a"),
        "catalog must not contain stale provider A model after switch; got: {slugs:?}"
    );

    let config_path = crate::codex_config::get_codex_config_path();
    let config_text = std::fs::read_to_string(&config_path).expect("read config.toml");
    assert!(
        config_text.contains("model_catalog_json"),
        "config.toml must reference model_catalog_json after switch"
    );
    assert!(
        config_text.contains("[mcp_servers.shared]"),
        "config.toml must keep common config after switch"
    );
    assert!(
        config_text.contains(r#"command = "shared-command""#),
        "config.toml must include common config content after switch"
    );
}

#[tokio::test]
#[serial]
async fn provider_switch_with_restored_codex_backup_propagates_catalog_write_errors() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    seed_codex_model_template();

    let db = Arc::new(Database::memory().expect("init db"));
    let state = crate::store::AppState::new(db.clone());

    let proxy_config = ProxyConfig {
        listen_port: 0,
        ..Default::default()
    };
    db.update_proxy_config(proxy_config)
        .await
        .expect("set test proxy config");
    state
        .proxy_service
        .start()
        .await
        .expect("start proxy server");

    let config_a = r#"model_provider = "provider-a"
model = "model-a"

[model_providers.provider-a]
name = "ProviderA"
base_url = "https://provider-a.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#;
    let config_b = r#"model_provider = "provider-b"
model = "model-b"

[model_providers.provider-b]
name = "ProviderB"
base_url = "https://provider-b.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#;

    let provider_a = Provider::with_id(
        "a".to_string(),
        "ProviderA".to_string(),
        serde_json::json!({
            "auth": { "OPENAI_API_KEY": "key-a" },
            "config": config_a,
            "modelCatalog": { "models": [{ "model": "model-a" }] }
        }),
        None,
    );
    let provider_b = Provider::with_id(
        "b".to_string(),
        "ProviderB".to_string(),
        serde_json::json!({
            "auth": { "OPENAI_API_KEY": "key-b" },
            "config": config_b,
            "modelCatalog": { "models": [{ "model": "model-b" }] }
        }),
        None,
    );

    db.save_provider("codex", &provider_a)
        .expect("save provider a");
    db.save_provider("codex", &provider_b)
        .expect("save provider b");
    db.set_current_provider("codex", "a")
        .expect("set current provider a");
    crate::settings::set_current_provider(&AppType::Codex, Some("a"))
        .expect("set local current provider a");

    state
        .proxy_service
        .write_codex_live_for_provider(&provider_a.settings_config, Some(&provider_a))
        .expect("seed live codex config");
    assert!(
        !state
            .proxy_service
            .detect_takeover_in_live_config_for_app(&AppType::Codex),
        "seeded live config should not be proxy-taken-over"
    );

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&provider_a.settings_config).expect("serialize backup"),
    )
    .await
    .expect("seed restored backup");

    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    if catalog_path.exists() {
        std::fs::remove_file(&catalog_path).expect("remove catalog file");
    }
    std::fs::create_dir_all(&catalog_path).expect("turn catalog path into directory");

    let err = crate::services::provider::ProviderService::switch(&state, AppType::Codex, "b")
        .expect_err("provider switch should fail when catalog cannot be written");
    state.proxy_service.stop().await.expect("stop proxy server");

    let message = err.to_string();
    assert!(
        message.contains("写入 Codex 配置失败") || message.contains("原子替换失败"),
        "switch should surface catalog write failure, got: {message}"
    );
}

#[tokio::test]
#[serial]
async fn codex_direct_live_write_rolls_back_when_provider_commit_fails() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = crate::store::AppState::new(db.clone());
    db.update_proxy_config(ProxyConfig {
        listen_port: 0,
        ..Default::default()
    })
    .await
    .expect("set test proxy config");
    state
        .proxy_service
        .start()
        .await
        .expect("start proxy server");

    let provider_a = Provider::with_id(
        "a".to_string(),
        "Provider A".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "key-a" },
            "config": "model_provider = \"provider-a\"\nmodel = \"model-a\"\n\n[model_providers.provider-a]\nname = \"Provider A\"\nbase_url = \"https://a.example/v1\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n"
        }),
        None,
    );
    let provider_b = Provider::with_id(
        "b".to_string(),
        "Provider B".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "key-b" },
            "config": "model_provider = \"provider-b\"\nmodel = \"model-b\"\n\n[model_providers.provider-b]\nname = \"Provider B\"\nbase_url = \"https://b.example/v1\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n"
        }),
        None,
    );
    db.save_provider("codex", &provider_a)
        .expect("save provider a");
    db.save_provider("codex", &provider_b)
        .expect("save provider b");
    db.set_current_provider("codex", "a")
        .expect("set current provider a");
    crate::settings::set_current_provider(&AppType::Codex, Some("a"))
        .expect("set local current provider a");
    state
        .proxy_service
        .write_codex_live_for_provider(&provider_a.settings_config, Some(&provider_a))
        .expect("seed direct live config");
    db.save_live_backup(
        "codex",
        &serde_json::to_string(&provider_a.settings_config).expect("serialize backup"),
    )
    .await
    .expect("seed restored backup");
    let original_live = state
        .proxy_service
        .read_codex_live()
        .expect("read original live config");

    {
        let conn = db.conn.lock().expect("lock database");
        conn.execute_batch(
            "CREATE TRIGGER reject_codex_current_update
             BEFORE UPDATE OF is_current ON providers
             WHEN NEW.app_type = 'codex'
             BEGIN
               SELECT RAISE(ABORT, 'forced current-provider commit failure');
             END;",
        )
        .expect("install failure trigger");
    }

    let error = crate::services::provider::ProviderService::switch(&state, AppType::Codex, "b")
        .expect_err("database commit should fail");
    state.proxy_service.stop().await.expect("stop proxy server");

    assert!(error
        .to_string()
        .contains("forced current-provider commit failure"));
    assert_eq!(
        state
            .proxy_service
            .read_codex_live()
            .expect("read rolled-back live config"),
        original_live,
        "commit failure must restore the exact direct Live snapshot"
    );
    assert_eq!(
        db.get_current_provider("codex")
            .expect("read current provider")
            .as_deref(),
        Some("a")
    );
    assert_eq!(
        crate::settings::get_current_provider(&AppType::Codex).as_deref(),
        Some("a")
    );
}

/// Regression: turning proxy takeover off restores Live from the backup. The
/// backup snapshot is `read_codex_live_settings()` output (`{auth, config}`,
/// never an inline `modelCatalog`). The restore must NOT route the config
/// through catalog projection, which would see no specs and strip the
/// `model_catalog_json` pointer — silently dropping the user's Codex model
/// mapping from Live even though the DB SSOT still holds it.
#[tokio::test]
#[serial]
async fn codex_restore_from_backup_preserves_model_catalog_pointer() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    // Pre-takeover Live state: config.toml points at the cc-switch generated
    // catalog file, and that file exists on disk (takeover never touches it).
    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    if let Some(parent) = catalog_path.parent() {
        std::fs::create_dir_all(parent).expect("create codex dir");
    }
    std::fs::write(
        &catalog_path,
        r#"{"models":[{"slug":"deepseek-v4-flash"}]}"#,
    )
    .expect("seed generated catalog file");

    let pointer = catalog_path.to_string_lossy().replace('\\', "/");
    let backup_config = format!(
        "model_provider = \"custom\"\n\
         model = \"deepseek-v4-flash\"\n\
         model_catalog_json = \"{pointer}\"\n\n\
         [model_providers.custom]\n\
         name = \"DeepSeek\"\n\
         base_url = \"https://api.deepseek.example/v1\"\n\
         wire_api = \"responses\"\n"
    );
    let backup_json = serde_json::to_string(&json!({
        "auth": { "OPENAI_API_KEY": "deepseek-key" },
        "config": backup_config,
    }))
    .expect("serialize backup");
    db.save_live_backup("codex", &backup_json)
        .await
        .expect("seed live backup");

    // Turning takeover off restores Live from this backup.
    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore codex live from backup");

    let restored = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read restored config.toml");
    assert!(
        restored.contains("model_catalog_json"),
        "restore must preserve the model_catalog_json pointer, got:\n{restored}"
    );
    assert!(
        restored.contains(pointer.as_str()),
        "restored pointer must still reference the cc-switch generated catalog file"
    );
}

/// Regression: a hot-switch during takeover rebuilds the backup from the DB
/// provider (`update_live_backup_from_provider`), so the backup carries an
/// inline `modelCatalog` (DB SSOT) but a `config.toml` text WITHOUT a
/// `model_catalog_json` pointer. Restoring that backup must project the
/// inline catalog — (re)generating both the catalog file and the pointer —
/// or the Codex model mapping vanishes from Live after takeover-off.
#[tokio::test]
#[serial]
async fn codex_restore_from_backup_projects_inline_model_catalog() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    // Catalog projection needs a model template; seed `models_cache.json`
    // with the template slug so we don't depend on the `codex` CLI.
    let codex_dir = crate::codex_config::get_codex_config_dir();
    std::fs::create_dir_all(&codex_dir).expect("create codex dir");
    std::fs::write(
        codex_dir.join("models_cache.json"),
        r#"{"models":[{"slug":"gpt-5.5"}]}"#,
    )
    .expect("seed models_cache template");

    // Provider-rebuilt backup shape: inline modelCatalog, pointer-less config.
    let backup_json = serde_json::to_string(&json!({
        "auth": { "OPENAI_API_KEY": "deepseek-key" },
        "config": "model_provider = \"custom\"\nmodel = \"deepseek-v4-flash\"\n\n[model_providers.custom]\nname = \"DeepSeek\"\nbase_url = \"https://api.deepseek.example/v1\"\nwire_api = \"responses\"\n",
        "modelCatalog": {
            "models": [
                { "model": "deepseek-v4-flash", "displayName": "DeepSeek V4 Flash", "contextWindow": 1_000_000 }
            ]
        }
    }))
    .expect("serialize backup");
    db.save_live_backup("codex", &backup_json)
        .await
        .expect("seed live backup");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore codex live from backup");

    let restored = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read restored config.toml");
    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    assert!(
        restored.contains("model_catalog_json"),
        "restore must (re)generate the model_catalog_json pointer from inline catalog, got:\n{restored}"
    );
    assert!(
        catalog_path.exists(),
        "restore must generate the cc-switch catalog file on disk"
    );
    let catalog: Value = serde_json::from_str(
        &std::fs::read_to_string(&catalog_path).expect("read generated catalog"),
    )
    .expect("parse generated catalog");
    let slugs: Vec<&str> = catalog
        .get("models")
        .and_then(|m| m.as_array())
        .expect("catalog models")
        .iter()
        .filter_map(|m| m.get("slug").and_then(|s| s.as_str()))
        .collect();
    assert!(
        slugs.contains(&"deepseek-v4-flash"),
        "generated catalog must contain the inline model, got slugs: {slugs:?}"
    );
}

/// Regression: a provider-rebuilt backup can pair an inline `modelCatalog`
/// with EMPTY `auth.json` (`{}`) — the bearer-token / Mobile-compat shape
/// where the API key lives in the config's `experimental_bearer_token`. The
/// empty-auth restore branch deletes `auth.json` and writes config raw; it
/// must still project the inline catalog (decision is orthogonal to auth), or
/// the model mapping vanishes on takeover-off for this provider shape.
#[tokio::test]
#[serial]
async fn codex_restore_empty_auth_backup_still_projects_inline_catalog() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    let codex_dir = crate::codex_config::get_codex_config_dir();
    std::fs::create_dir_all(&codex_dir).expect("create codex dir");
    std::fs::write(
        codex_dir.join("models_cache.json"),
        r#"{"models":[{"slug":"gpt-5.5"}]}"#,
    )
    .expect("seed models_cache template");

    // Empty auth.json + key carried in config.toml's experimental_bearer_token,
    // plus the inline modelCatalog (DB SSOT).
    let backup_json = serde_json::to_string(&json!({
        "auth": {},
        "config": "model_provider = \"custom\"\nmodel = \"deepseek-v4-flash\"\n\n[model_providers.custom]\nname = \"DeepSeek\"\nbase_url = \"https://api.deepseek.example/v1\"\nwire_api = \"responses\"\nexperimental_bearer_token = \"sk-deepseek\"\n",
        "modelCatalog": {
            "models": [ { "model": "deepseek-v4-flash", "displayName": "DeepSeek V4 Flash" } ]
        }
    }))
    .expect("serialize backup");
    db.save_live_backup("codex", &backup_json)
        .await
        .expect("seed live backup");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore codex live from backup");

    let restored = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read restored config.toml");
    assert!(
        restored.contains("model_catalog_json"),
        "empty-auth restore must still project the inline catalog pointer, got:\n{restored}"
    );
    assert!(
        crate::codex_config::get_codex_model_catalog_path().exists(),
        "empty-auth restore must generate the cc-switch catalog file"
    );
    assert!(
        !crate::codex_config::get_codex_auth_path().exists(),
        "empty-auth restore must delete auth.json rather than write an empty one"
    );
}

/// Regression: when the backup row itself contains the proxy placeholder
/// (a corrupted state where previous start/stop cycles saved the proxy
/// config as the "original Live"), restore must NOT write it back to Live.
/// It should fall through to the SSOT (current provider) path and rebuild
/// Live from the provider DB instead.
#[tokio::test]
#[serial]
async fn restore_falls_through_to_ssot_when_backup_is_proxy_placeholder() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    // Seed DB with a current provider that has a real API key
    let provider = Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.minimaxi.com/anthropic",
                "ANTHROPIC_API_KEY": "real-key-from-db"
            }
        }),
        None,
    );
    db.save_provider("claude", &provider)
        .expect("save provider");
    db.set_current_provider("claude", "p1")
        .expect("set current provider");

    // Seed backup with proxy placeholder (the corrupted state)
    let corrupted_backup = serde_json::to_string(&json!({
        "env": {
            "ANTHROPIC_AUTH_TOKEN": PROXY_TOKEN_PLACEHOLDER,
            "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721"
        }
    }))
    .expect("serialize corrupted backup");
    db.save_live_backup("claude", &corrupted_backup)
        .await
        .expect("seed corrupted backup");

    // Seed Live with the same proxy placeholder (matches the corrupted state)
    service
        .write_claude_live(&json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": PROXY_TOKEN_PLACEHOLDER,
                "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721"
            }
        }))
        .expect("seed taken-over live file");

    // Restore: must NOT use the corrupted backup
    service
        .restore_live_config_for_app_with_fallback(&AppType::Claude)
        .await
        .expect("restore should succeed via SSOT");

    // The backup should still be the corrupted one (we didn't touch it on this path)
    let backup_after = db
        .get_live_backup("claude")
        .await
        .expect("get backup")
        .expect("backup still exists");
    assert_eq!(
        backup_after.original_config, corrupted_backup,
        "restore must NOT overwrite the corrupted backup"
    );

    // Live should now reflect the SSOT (provider DB), NOT the proxy URL
    let restored_live = service.read_claude_live().expect("read live");
    let restored_url = restored_live
        .get("env")
        .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
        .and_then(|v| v.as_str());
    assert_eq!(
        restored_url,
        Some("https://api.minimaxi.com/anthropic"),
        "Live must be rebuilt from SSOT, not from the corrupted backup"
    );
    let restored_key = restored_live
        .get("env")
        .and_then(|env| env.get("ANTHROPIC_API_KEY"))
        .and_then(|v| v.as_str());
    assert_eq!(
        restored_key,
        Some("real-key-from-db"),
        "Live must carry the real API key from the provider DB"
    );
    assert_ne!(
        restored_live
            .get("env")
            .and_then(|env| env.get("ANTHROPIC_AUTH_TOKEN"))
            .and_then(|v| v.as_str()),
        Some(PROXY_TOKEN_PLACEHOLDER),
        "Live must not still carry the proxy placeholder"
    );
}

/// Regression: when Live is already a proxy placeholder (a corrupted state
/// where previous stop failed to restore), backup must NOT overwrite a
/// previously-good backup with the proxy config. This prevents the bug
/// where stop-then-start cycles permanently corrupt the backup.
#[tokio::test]
#[serial]
async fn backup_skips_when_live_is_already_proxy_placeholder() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    // Seed a GOOD backup (the "real" original Live)
    let good_backup = serde_json::to_string(&json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.minimaxi.com/anthropic",
            "ANTHROPIC_AUTH_TOKEN": "real-token"
        }
    }))
    .expect("serialize good backup");
    db.save_live_backup("claude", &good_backup)
        .await
        .expect("seed good backup");

    // Seed Live with proxy placeholder (the corrupted state)
    service
        .write_claude_live(&json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": PROXY_TOKEN_PLACEHOLDER,
                "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721"
            }
        }))
        .expect("seed taken-over live file");

    // Call backup_live_config_strict: must skip
    service
        .backup_live_config_strict(&AppType::Claude)
        .await
        .expect("backup should succeed (no-op when live is placeholder)");

    // The good backup must still be intact
    let backup_after = db
        .get_live_backup("claude")
        .await
        .expect("get backup")
        .expect("backup still exists");
    assert_eq!(
        backup_after.original_config, good_backup,
        "must not overwrite a good backup with a proxy placeholder"
    );
}

pub(super) fn grok_provider_config(base_url: &str, api_key: &str) -> Value {
    json!({
        "config": format!(
            "[models]\ndefault = \"grok-4.5\"\n\n[model.\"grok-4.5\"]\nmodel = \"grok-4.5\"\nbase_url = \"{base_url}\"\nname = \"Grok\"\napi_key = \"{api_key}\"\napi_backend = \"responses\"\ncontext_window = 500000\n"
        )
    })
}

#[tokio::test]
#[serial]
async fn hot_switch_grokbuild_updates_backup_and_current_provider() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let provider_a = Provider::with_id(
        "grok-a".to_string(),
        "Grok A".to_string(),
        grok_provider_config("https://a.example.com/v1", "a-key"),
        None,
    );
    let provider_b = Provider::with_id(
        "grok-b".to_string(),
        "Grok B".to_string(),
        grok_provider_config("https://b.example.com/v1", "b-key"),
        None,
    );
    db.save_provider("grokbuild", &provider_a)
        .expect("save provider a");
    db.save_provider("grokbuild", &provider_b)
        .expect("save provider b");
    db.set_current_provider("grokbuild", "grok-a")
        .expect("set db current");
    crate::settings::set_current_provider(&AppType::GrokBuild, Some("grok-a"))
        .expect("set local current");
    let mut original_settings = provider_a.settings_config.clone();
    original_settings["config"] = json!(format!(
        "{}\n[mcp_servers.demo]\ncommand = \"demo\"\n",
        original_settings["config"]
            .as_str()
            .expect("provider config")
    ));
    db.save_live_backup(
        "grokbuild",
        &serde_json::to_string(&original_settings).expect("serialize backup"),
    )
    .await
    .expect("seed backup");

    service
        .hot_switch_provider("grokbuild", "grok-b")
        .await
        .expect("hot switch Grok Build");

    assert_eq!(
        crate::settings::get_effective_current_provider(&db, &AppType::GrokBuild)
            .expect("read current")
            .as_deref(),
        Some("grok-b")
    );
    let backup = db
        .get_live_backup("grokbuild")
        .await
        .expect("read backup")
        .expect("backup exists");
    let backup: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
    assert!(backup["config"]
        .as_str()
        .is_some_and(|config| config.contains("https://b.example.com/v1")));
    assert!(backup["config"]
        .as_str()
        .is_some_and(|config| config.contains("[mcp_servers.demo]")));
}

#[tokio::test]
#[serial]
async fn failed_hot_switch_grokbuild_keeps_previous_current_and_backup() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let provider_a = Provider::with_id(
        "grok-a".to_string(),
        "Grok A".to_string(),
        grok_provider_config("https://a.example.com/v1", "a-key"),
        None,
    );
    let provider_b = Provider::with_id(
        "grok-b".to_string(),
        "Broken Grok".to_string(),
        json!({ "config": "not valid toml = [" }),
        None,
    );
    db.save_provider("grokbuild", &provider_a)
        .expect("save provider a");
    db.save_provider("grokbuild", &provider_b)
        .expect("save provider b");
    db.set_current_provider("grokbuild", "grok-a")
        .expect("set db current");
    crate::settings::set_current_provider(&AppType::GrokBuild, Some("grok-a"))
        .expect("set local current");

    let original_backup =
        serde_json::to_string(&provider_a.settings_config).expect("serialize backup");
    db.save_live_backup("grokbuild", &original_backup)
        .await
        .expect("seed backup");
    let takeover = crate::grok_config::apply_proxy_takeover(
        provider_a.settings_config["config"]
            .as_str()
            .expect("provider config"),
        "http://127.0.0.1:15721/grokbuild/v1",
        PROXY_TOKEN_PLACEHOLDER,
    )
    .expect("build takeover config");
    service
        .write_grok_live(&json!({ "config": takeover }))
        .expect("seed taken-over live");

    service
        .hot_switch_provider("grokbuild", "grok-b")
        .await
        .expect_err("invalid Grok config must fail");

    assert_eq!(
        crate::settings::get_effective_current_provider(&db, &AppType::GrokBuild)
            .expect("read current")
            .as_deref(),
        Some("grok-a")
    );
    assert_eq!(
        crate::settings::get_current_provider(&AppType::GrokBuild).as_deref(),
        Some("grok-a")
    );
    let backup = db
        .get_live_backup("grokbuild")
        .await
        .expect("read backup")
        .expect("backup exists");
    assert_eq!(backup.original_config, original_backup);
}

// ==================== CCS-021: in-app edits survive restore / hot switch ====================

pub(super) fn assert_no_takeover_artifacts(label: &str, text: &str) {
    assert!(
        !text.contains(PROXY_TOKEN_PLACEHOLDER),
        "{label} must not contain the proxy placeholder: {text}"
    );
    assert!(
        !text.contains("127.0.0.1"),
        "{label} must not contain the local proxy address: {text}"
    );
}

pub(super) fn claude_provider(
    id: &str,
    key: &str,
    base_url: &str,
    common_config: bool,
) -> Provider {
    let mut provider = Provider::with_id(
        id.to_string(),
        id.to_uppercase(),
        json!({
            "env": {
                "ANTHROPIC_API_KEY": key,
                "ANTHROPIC_BASE_URL": base_url
            }
        }),
        None,
    );
    if common_config {
        provider.meta = Some(ProviderMeta {
            common_config_enabled: Some(true),
            ..Default::default()
        });
    }
    provider
}

/// Simulate Claude Code writing plugin / hook state into its own settings.json.
pub(super) fn add_claude_in_app_edits(service: &ProxyService) {
    let mut live = service.read_claude_live().expect("read live");
    live["enabledPlugins"] = json!({ "formatter@market": true });
    live["hooks"] = json!({
        "PreToolUse": [{ "matcher": "Bash", "hooks": [{ "type": "command", "command": "echo hi" }] }]
    });
    service
        .write_claude_live(&live)
        .expect("write in-app edits");
}

pub(super) fn assert_claude_in_app_edits(label: &str, value: &Value) {
    assert_eq!(
        value.get("enabledPlugins"),
        Some(&json!({ "formatter@market": true })),
        "{label} should keep enabledPlugins"
    );
    assert!(
        value.pointer("/hooks/PreToolUse/0/matcher").is_some(),
        "{label} should keep hooks: {value}"
    );
}

pub(super) async fn seed_claude_takeover(
    db: &Arc<Database>,
    service: &ProxyService,
    providers: &[&Provider],
) {
    for provider in providers {
        db.save_provider("claude", provider).expect("save provider");
    }
    let current = providers[0];
    db.set_current_provider("claude", &current.id)
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Claude, Some(&current.id))
        .expect("set local current provider");
    write_live_with_common_config(db.as_ref(), &AppType::Claude, current)
        .expect("seed live config");
    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("enable claude takeover");
    assert!(service.detect_takeover_in_live_config_for_app(&AppType::Claude));
}

#[test]
fn merge_claude_live_edits_keeps_user_keys_and_snapshot_managed_env() {
    let snapshot = json!({
        "env": { "ANTHROPIC_API_KEY": "real", "ANTHROPIC_BASE_URL": "https://up", "ANTHROPIC_MODEL": "m", "FOO": "old" },
        "permissions": { "allow": ["Bash"] },
        "theme": "dark"
    });
    let live = json!({
        "env": {
            "ANTHROPIC_API_KEY": PROXY_TOKEN_PLACEHOLDER,
            "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721",
            "ANTHROPIC_DEFAULT_SONNET_MODEL": "claude-sonnet-4-6",
            "FOO": "new"
        },
        "permissions": { "allow": ["Bash", "Read"] },
        "enabledPlugins": { "x@y": true }
    });
    let merged = merge_claude_live_edits(&snapshot, &live);
    assert_eq!(
        merged,
        json!({
            "env": { "FOO": "new", "ANTHROPIC_API_KEY": "real", "ANTHROPIC_BASE_URL": "https://up", "ANTHROPIC_MODEL": "m" },
            "permissions": { "allow": ["Bash", "Read"] },
            "enabledPlugins": { "x@y": true }
        }),
        "user-deleted keys (theme) stay deleted, managed env comes from the snapshot"
    );
}

#[test]
fn merge_codex_live_edits_keeps_projects_and_snapshot_routing() {
    let snapshot = json!({
        "auth": { "OPENAI_API_KEY": "sk-real" },
        "config": "model_provider = \"rc\"\nmodel = \"gpt-5\"\n\n[model_providers.rc]\nname = \"rc\"\nbase_url = \"https://rc.example/v1\"\nwire_api = \"responses\"\n"
    });
    let live = json!({
        "auth": { "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER },
        "config": "model_provider = \"rc\"\nmodel = \"gpt-5\"\nmodel_reasoning_effort = \"high\"\n\n[model_providers.rc]\nname = \"rc\"\nbase_url = \"http://127.0.0.1:15721/v1\"\nwire_api = \"responses\"\n\n[projects.\"/tmp/x\"]\ntrust_level = \"trusted\"\n"
    });
    let merged = merge_codex_live_edits(&snapshot, &live).expect("merge");
    assert_eq!(merged["auth"], snapshot["auth"]);
    let config = merged["config"].as_str().unwrap();
    let doc: toml::Value = toml::from_str(config).expect("valid toml");
    assert_eq!(
        doc["projects"]["/tmp/x"]["trust_level"].as_str(),
        Some("trusted")
    );
    assert_eq!(doc["model_reasoning_effort"].as_str(), Some("high"));
    assert_eq!(
        doc["model_providers"]["rc"]["base_url"].as_str(),
        Some("https://rc.example/v1")
    );
    assert_no_takeover_artifacts("merged codex snapshot", &merged.to_string());
}

#[tokio::test]
#[serial]
async fn claude_restore_keeps_in_app_edits_made_during_takeover() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let provider_a = claude_provider("a", "a-key", "https://api.a.example", false);
    seed_claude_takeover(&db, &service, &[&provider_a]).await;

    add_claude_in_app_edits(&service);
    service
        .stop_with_restore_keep_state()
        .await
        .expect("stop with restore");

    let live = service.read_claude_live().expect("read restored live");
    assert_claude_in_app_edits("restored settings.json", &live);
    assert_eq!(
        live.pointer("/env/ANTHROPIC_API_KEY")
            .and_then(Value::as_str),
        Some("a-key")
    );
    assert_eq!(
        live.pointer("/env/ANTHROPIC_BASE_URL")
            .and_then(Value::as_str),
        Some("https://api.a.example")
    );
    assert_no_takeover_artifacts("restored settings.json", &live.to_string());
}

#[tokio::test]
#[serial]
async fn claude_hot_switch_backfills_in_app_edits_into_outgoing_provider() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let provider_a = claude_provider("a", "a-key", "https://api.a.example", false);
    let provider_b = claude_provider("b", "b-key", "https://api.b.example", false);
    seed_claude_takeover(&db, &service, &[&provider_a, &provider_b]).await;

    add_claude_in_app_edits(&service);
    service
        .hot_switch_provider("claude", "b")
        .await
        .expect("hot switch to b");

    let stored_a = db
        .get_provider_by_id("a", "claude")
        .expect("read a")
        .expect("a exists");
    assert_claude_in_app_edits("provider A", &stored_a.settings_config);
    assert_eq!(
        stored_a
            .settings_config
            .pointer("/env/ANTHROPIC_API_KEY")
            .and_then(Value::as_str),
        Some("a-key")
    );
    assert_no_takeover_artifacts("provider A", &stored_a.settings_config.to_string());
    let backup = db
        .get_live_backup("claude")
        .await
        .expect("read backup")
        .expect("backup exists");
    assert_no_takeover_artifacts("backup", &backup.original_config);

    // Switching back brings A's captured edits back into the live config.
    service
        .hot_switch_provider("claude", "a")
        .await
        .expect("hot switch back to a");
    let live = service.read_claude_live().expect("read live");
    assert_claude_in_app_edits("live after switching back", &live);
    assert!(service.detect_takeover_in_live_config_for_app(&AppType::Claude));

    service
        .stop_with_restore_keep_state()
        .await
        .expect("stop with restore");
}

/// CCS-113: one app failing to restore must not leave the others flagged as taken
/// over; only the failed app keeps its backup and enabled flag.
#[tokio::test]
#[serial]
async fn stop_with_restore_continues_past_a_failed_app_and_names_it() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    db.save_live_backup("claude", r#"{"env":{"ANTHROPIC_API_KEY":"real"}}"#)
        .await
        .expect("seed claude backup");
    db.save_live_backup(
        "codex",
        r#"{"auth":{"OPENAI_API_KEY":"real"},"config":"model = \"gpt-5\"\n"}"#,
    )
    .await
    .expect("seed codex backup");
    // Corrupt Gemini backup: its restore fails.
    db.save_live_backup("gemini", "not json")
        .await
        .expect("seed gemini backup");
    for app in ["claude", "codex", "gemini"] {
        db.set_takeover_enabled(app, true).expect("enable takeover");
    }

    let error = service
        .stop_with_restore()
        .await
        .expect_err("gemini restore failure must be reported");
    assert!(error.contains("gemini"), "{error}");
    assert!(!error.contains("claude:"), "{error}");

    for app in ["claude", "codex"] {
        let config = db.get_proxy_config_for_app(app).await.unwrap();
        assert!(!config.enabled, "{app} takeover flag cleared");
        assert!(
            db.get_live_backup(app).await.unwrap().is_none(),
            "{app} backup deleted"
        );
    }
    let gemini = db.get_proxy_config_for_app("gemini").await.unwrap();
    assert!(gemini.enabled, "gemini keeps its takeover flag");
    assert!(
        db.get_live_backup("gemini").await.unwrap().is_some(),
        "gemini keeps its backup"
    );
    assert_eq!(
        service.read_claude_live().unwrap()["env"]["ANTHROPIC_API_KEY"],
        "real"
    );
}

/// CCS-113: teardown takes the app's switch lock, so a concurrent hot switch never
/// observes "proxy live config without a backup".
#[tokio::test]
#[serial]
async fn teardown_waits_for_the_app_switch_lock() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let provider_a = claude_provider("a", "a-key", "https://api.a.example", false);
    seed_claude_takeover(&db, &service, &[&provider_a]).await;

    // Simulate hot_switch_provider holding the Claude switch lock.
    let held = service.switch_locks.lock_for_app("claude").await;
    let teardown = {
        let service = service.clone();
        tokio::spawn(async move { service.stop_with_restore().await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!teardown.is_finished(), "teardown must wait for the lock");
    assert!(
        db.get_live_backup("claude").await.unwrap().is_some(),
        "backup kept while the switch holds the lock"
    );
    assert!(service.detect_takeover_in_live_config_for_app(&AppType::Claude));
    drop(held);

    teardown
        .await
        .expect("join")
        .expect("stop with restore succeeds");
    assert!(db.get_live_backup("claude").await.unwrap().is_none());
    assert!(!service.detect_takeover_in_live_config_for_app(&AppType::Claude));
}

// ==================== CCS-251: MCP toggles survive takeover start, cleanup and restore ====================

/// CCS-251 follow-up: run `rmw`, a read-modify-write of the config.toml at
/// `path`, on another thread while this thread holds that file's lock. It
/// must still be waiting after 300 ms; `toggle` then turns an MCP server on
/// (re-entering the lock) before the lock is released. A read-modify-write
/// that reads under the lock sees the toggle. One that reads first and locks
/// only around its write also waits, but then writes back the servers it read
/// and drops the toggled one.
fn rmw_with_an_mcp_toggle_while_the_file_is_locked(
    path: &std::path::Path,
    rmw: impl FnOnce() -> Result<(), String> + Send + 'static,
    toggle: impl FnOnce(),
) {
    let lock = crate::config::lock_config_file(path);
    let (done, finished) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _ = done.send(rmw());
    });
    let early = finished.recv_timeout(std::time::Duration::from_millis(300));
    assert!(
        matches!(early, Err(std::sync::mpsc::RecvTimeoutError::Timeout)),
        "the read-modify-write waits for the config.toml lock, got {early:?}"
    );
    toggle();
    drop(lock);
    finished
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("the read-modify-write finishes once the lock is released")
        .expect("read-modify-write");
    worker.join().expect("join the worker thread");
}

/// Runs `future` on a runtime of the calling thread's own.
fn block_on_own_runtime<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("worker runtime")
        .block_on(future)
}

fn toggle_codex_mcp_server() {
    crate::mcp::sync_single_server_to_codex(
        &Default::default(),
        "toggled",
        &json!({ "type": "stdio", "command": "toggled-cmd" }),
    )
    .expect("turn the MCP server on for Codex");
}

fn toggle_grok_mcp_server() {
    crate::mcp::sync_single_server_to_grokbuild(
        &Default::default(),
        "toggled",
        &json!({ "type": "stdio", "command": "toggled-cmd" }),
    )
    .expect("turn the MCP server on for Grok Build");
}

fn assert_toggled_mcp_server_kept(path: &std::path::Path) {
    let live = std::fs::read_to_string(path).expect("read config.toml");
    let doc: toml::Value = toml::from_str(&live).expect("parse config.toml");
    assert_eq!(
        doc.get("mcp_servers")
            .and_then(|servers| servers.get("toggled"))
            .and_then(|server| server.get("command"))
            .and_then(toml::Value::as_str),
        Some("toggled-cmd"),
        "the toggled MCP server must survive: {live}"
    );
}

/// A test home, database and service with the default proxy port kept: no
/// server runs in these tests, so the takeover address comes from that port.
fn fixed_port_fixture() -> (TestHome, Arc<Database>, ProxyService) {
    let home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    (home, db, service)
}

/// [`fixed_port_fixture`] with a Codex relay provider current and its config live.
fn codex_relay_fixture() -> (TestHome, Arc<Database>, ProxyService) {
    let (home, db, service) = fixed_port_fixture();
    let config = r#"model_provider = "relay"
model = "gpt-5.4"

[model_providers.relay]
name = "Relay"
base_url = "https://relay.example/v1"
wire_api = "responses"
"#;
    let provider = Provider::with_id(
        "relay".to_string(),
        "Relay".to_string(),
        json!({ "auth": { "OPENAI_API_KEY": "sk-relay" }, "config": config }),
        None,
    );
    save_current(&db, AppType::Codex, &provider);
    crate::codex_config::write_codex_live_atomic(
        &json!({ "OPENAI_API_KEY": "sk-relay" }),
        Some(config),
    )
    .expect("seed codex live");
    (home, db, service)
}

#[tokio::test]
#[serial]
async fn an_mcp_toggle_while_a_codex_takeover_start_waits_survives_it() {
    let (_home, _db, service) = codex_relay_fixture();
    let path = crate::codex_config::get_codex_config_path();

    let worker = service.clone();
    rmw_with_an_mcp_toggle_while_the_file_is_locked(
        &path,
        move || block_on_own_runtime(worker.takeover_live_config_strict(&AppType::Codex)),
        toggle_codex_mcp_server,
    );

    assert_toggled_mcp_server_kept(&path);
    assert!(service.detect_takeover_in_live_config_for_app(&AppType::Codex));
}

#[tokio::test]
#[serial]
async fn an_mcp_toggle_while_a_grok_takeover_start_waits_survives_it() {
    let (_home, _db, service) = fixed_port_fixture();
    let settings = grok_provider_config("https://grok.example.com/v1", "grok-real-key");
    let path = crate::grok_config::get_grok_config_path();
    std::fs::create_dir_all(path.parent().unwrap()).expect("grok dir");
    std::fs::write(&path, settings["config"].as_str().unwrap()).expect("seed grok config");

    let worker = service.clone();
    rmw_with_an_mcp_toggle_while_the_file_is_locked(
        &path,
        move || block_on_own_runtime(worker.takeover_live_config_strict(&AppType::GrokBuild)),
        toggle_grok_mcp_server,
    );

    assert_toggled_mcp_server_kept(&path);
    assert!(service.detect_takeover_in_live_config_for_app(&AppType::GrokBuild));
}

#[tokio::test]
#[serial]
async fn an_mcp_toggle_while_a_codex_placeholder_cleanup_waits_survives_it() {
    let (_home, _db, service) = codex_relay_fixture();
    let path = crate::codex_config::get_codex_config_path();
    service
        .takeover_live_config_strict(&AppType::Codex)
        .await
        .expect("take over codex live");
    assert!(service.detect_takeover_in_live_config_for_app(&AppType::Codex));

    let worker = service.clone();
    rmw_with_an_mcp_toggle_while_the_file_is_locked(
        &path,
        move || worker.cleanup_codex_takeover_placeholders_in_live(),
        toggle_codex_mcp_server,
    );

    assert_toggled_mcp_server_kept(&path);
    assert!(!service.detect_takeover_in_live_config_for_app(&AppType::Codex));
}

#[tokio::test]
#[serial]
async fn an_mcp_toggle_while_a_codex_restore_waits_survives_it() {
    let (_home, _db, service) = codex_relay_fixture();
    let path = crate::codex_config::get_codex_config_path();
    service
        .backup_live_config_strict(&AppType::Codex)
        .await
        .expect("back up codex live");
    service
        .takeover_live_config_strict(&AppType::Codex)
        .await
        .expect("take over codex live");

    let worker = service.clone();
    rmw_with_an_mcp_toggle_while_the_file_is_locked(
        &path,
        move || block_on_own_runtime(worker.restore_live_config_for_app_inner(&AppType::Codex)),
        toggle_codex_mcp_server,
    );

    assert_toggled_mcp_server_kept(&path);
    let live = std::fs::read_to_string(&path).expect("read codex live");
    assert!(live.contains("https://relay.example/v1"), "{live}");
    assert!(!service.detect_takeover_in_live_config_for_app(&AppType::Codex));
}
