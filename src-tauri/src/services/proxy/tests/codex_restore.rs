//! Codex backup, restore, cleanup and sync during takeover.

use super::*;

#[test]
fn codex_takeover_backup_preserves_api_key_login_material() {
    let mut target = json!({ "auth": {}, "config": "" });
    let existing = json!({
        "auth": { "OPENAI_API_KEY": "sk-real" },
        "config": "model = \"gpt-5.4\"\n"
    });

    ProxyService::preserve_codex_auth_in_backup(&mut target, &existing, true)
        .expect("preserve API-key auth");
    assert_eq!(target["auth"]["OPENAI_API_KEY"], "sk-real");
}

#[tokio::test]
#[serial]
async fn codex_official_backup_rebuild_keeps_live_auth_out_of_backup() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    crate::codex_config::write_codex_live_atomic(
        &json!({ "OPENAI_API_KEY": "sk-real" }),
        Some("model = \"gpt-5.4\"\n"),
    )
    .expect("seed live auth");
    let mut official = Provider::with_id(
        crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "" }),
        None,
    );
    official.category = Some("official".to_string());

    service
        .update_live_backup_from_provider_inner("codex", &official, None)
        .await
        .expect("rebuild backup");
    let backup = db
        .get_live_backup("codex")
        .await
        .expect("read backup")
        .expect("backup exists");
    let value: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
    assert!(
        value.get("auth").is_none(),
        "official login material must remain live-only"
    );
}

#[test]
#[serial]
fn codex_empty_restore_snapshot_does_not_delete_existing_auth_json() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    let auth = json!({ "OPENAI_API_KEY": "sk-real" });
    crate::codex_config::write_codex_live_atomic(&auth, Some("model = \"gpt-5.4\"\n"))
        .expect("seed auth");

    service
        .write_codex_live_verbatim(&json!({
            "auth": {},
            "config": "model = \"gpt-5.4-mini\"\n"
        }))
        .expect("restore empty snapshot");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read auth");
    assert_eq!(live_auth, auth);
}

#[tokio::test]
#[serial]
async fn codex_sync_live_does_not_store_credentials_in_builtin_official_row() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let mut official = Provider::with_id(
        crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "" }),
        None,
    );
    official.category = Some("official".to_string());
    db.save_provider("codex", &official).expect("save official");
    db.set_current_provider("codex", crate::database::CODEX_OFFICIAL_PROVIDER_ID)
        .expect("set current");
    crate::settings::set_current_provider(
        &AppType::Codex,
        Some(crate::database::CODEX_OFFICIAL_PROVIDER_ID),
    )
    .expect("set local current");
    crate::codex_config::write_codex_live_atomic(
        &json!({ "OPENAI_API_KEY": "sk-real" }),
        Some("model = \"gpt-5.4\"\n"),
    )
    .expect("seed live auth");

    service
        .sync_live_to_provider(&AppType::Codex)
        .await
        .expect("sync live");

    let stored = db
        .get_provider_by_id(crate::database::CODEX_OFFICIAL_PROVIDER_ID, "codex")
        .expect("read official")
        .expect("official exists");
    assert_eq!(stored.settings_config["auth"], json!({}));
}

#[tokio::test]
#[serial]
async fn codex_sync_current_to_live_during_takeover_preserves_oauth_auth_json() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    crate::settings::update_settings(crate::settings::AppSettings {
        preserve_codex_official_auth_on_switch: true,
        ..Default::default()
    })
    .expect("enable Codex official auth preservation");

    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let state = crate::store::AppState::new(db.clone());
    let oauth_auth = json!({
        "auth_mode": "chatgpt",
        "tokens": {
            "id_token": "oauth-id",
            "access_token": "oauth-access"
        }
    });
    let deepseek_live_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
experimental_bearer_token = "deepseek-key"
"#;
    crate::codex_config::write_codex_live_atomic(&oauth_auth, Some(deepseek_live_config))
        .expect("seed live OAuth auth with DeepSeek config");

    let mut provider = Provider::with_id(
        "deepseek".to_string(),
        "DeepSeek".to_string(),
        json!({
            "auth": {
                "OPENAI_API_KEY": "deepseek-key"
            },
            "config": r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#
        }),
        None,
    );
    provider.category = Some("official".to_string());
    db.save_provider("codex", &provider)
        .expect("save misclassified DeepSeek provider");
    db.set_current_provider("codex", "deepseek")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
        .expect("set local current provider");

    state
        .proxy_service
        .set_takeover_for_app("codex", true)
        .await
        .expect("enable Codex takeover");

    crate::services::provider::ProviderService::sync_current_to_live(&state)
        .expect("sync current providers while Codex is taken over");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read live auth");
    assert_eq!(
        live_auth, oauth_auth,
        "post-change provider sync must not rewrite Codex auth.json during takeover"
    );

    let backup = db
        .get_live_backup("codex")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let backup_value: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
    assert_eq!(
        backup_value.get("auth"),
        Some(&oauth_auth),
        "provider-derived takeover backup should preserve official OAuth auth"
    );
    assert!(
        backup_value
            .get("config")
            .and_then(|value| value.as_str())
            .is_some_and(|config| config.contains("deepseek-key")),
        "provider token should be carried by config.toml in the restore backup"
    );

    state
        .proxy_service
        .set_takeover_for_app("codex", false)
        .await
        .expect("disable Codex takeover");
    let restored_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read restored auth");
    assert_eq!(
        restored_auth, oauth_auth,
        "turning takeover off should restore the preserved official OAuth auth"
    );

    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");
}

#[tokio::test]
#[serial]
async fn codex_sync_current_to_live_during_takeover_activation_keeps_proxy_live_config() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    crate::settings::update_settings(crate::settings::AppSettings {
        preserve_codex_official_auth_on_switch: true,
        ..Default::default()
    })
    .expect("enable Codex official auth preservation");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = crate::store::AppState::new(db.clone());
    let oauth_auth = json!({
        "auth_mode": "chatgpt",
        "tokens": {
            "id_token": "oauth-id",
            "access_token": "oauth-access"
        }
    });
    let deepseek_live_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
experimental_bearer_token = "deepseek-key"
"#;
    crate::codex_config::write_codex_live_atomic(&oauth_auth, Some(deepseek_live_config))
        .expect("seed live OAuth auth with DeepSeek config");

    let mut provider = Provider::with_id(
        "deepseek".to_string(),
        "DeepSeek".to_string(),
        json!({
            "auth": {
                "OPENAI_API_KEY": "deepseek-key"
            },
            "config": r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#
        }),
        None,
    );
    provider.category = Some("official".to_string());
    db.save_provider("codex", &provider)
        .expect("save misclassified DeepSeek provider");
    db.set_current_provider("codex", "deepseek")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
        .expect("set local current provider");

    state
        .proxy_service
        .backup_live_config_strict(&AppType::Codex)
        .await
        .expect("backup Codex live config");
    state
        .proxy_service
        .takeover_live_config_strict(&AppType::Codex)
        .await
        .expect("take over Codex live config");
    assert!(
        !db.get_proxy_config_for_app("codex")
            .await
            .expect("get Codex proxy config")
            .enabled,
        "this reproduces the activation window before set_takeover_for_app marks enabled=true"
    );

    crate::services::provider::ProviderService::sync_current_to_live(&state)
        .expect("sync current providers during takeover activation");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read live auth");
    assert_eq!(
        live_auth, oauth_auth,
        "activation-time provider sync must not rewrite Codex OAuth auth.json"
    );

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        live_config.contains(PROXY_TOKEN_PLACEHOLDER),
        "activation-time provider sync must keep the proxy bearer placeholder"
    );
    assert!(
        live_config.contains("http://127.0.0.1"),
        "activation-time provider sync must keep the local proxy base_url"
    );
    assert!(
        state
            .proxy_service
            .detect_takeover_in_live_config_for_app(&AppType::Codex),
        "Codex live config should still be detected as taken over"
    );

    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");
}

#[tokio::test]
#[serial]
async fn codex_set_takeover_rebuilds_stale_enabled_state_without_overwriting_backup() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    crate::settings::update_settings(crate::settings::AppSettings {
        preserve_codex_official_auth_on_switch: true,
        ..Default::default()
    })
    .expect("enable Codex official auth preservation");

    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let oauth_auth = json!({
        "auth_mode": "chatgpt",
        "tokens": {
            "id_token": "oauth-id",
            "access_token": "oauth-access"
        }
    });
    let original_deepseek_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
experimental_bearer_token = "deepseek-key"
"#;
    let stale_live_config = r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
experimental_bearer_token = "PROXY_MANAGED"
"#;
    crate::codex_config::write_codex_live_atomic(&oauth_auth, Some(stale_live_config))
        .expect("seed stale Codex live config");

    let mut provider = Provider::with_id(
        "deepseek".to_string(),
        "DeepSeek".to_string(),
        json!({
            "auth": {
                "OPENAI_API_KEY": "deepseek-key"
            },
            "config": r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#
        }),
        None,
    );
    provider.category = Some("official".to_string());
    db.save_provider("codex", &provider)
        .expect("save misclassified DeepSeek provider");
    db.set_current_provider("codex", "deepseek")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
        .expect("set local current provider");
    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": oauth_auth,
            "config": original_deepseek_config
        }))
        .expect("serialize original backup"),
    )
    .await
    .expect("seed original live backup");
    let mut proxy_config = db
        .get_proxy_config_for_app("codex")
        .await
        .expect("get Codex proxy config");
    proxy_config.enabled = true;
    db.update_proxy_config_for_app(proxy_config)
        .await
        .expect("mark Codex takeover enabled");

    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("rebuild Codex takeover");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read live auth");
    assert_eq!(
        live_auth, oauth_auth,
        "repairing stale takeover must restore the preserved OAuth auth from backup"
    );

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    let expected_base_url = running_codex_base_url(&service).await;
    assert!(
        live_config.contains(&expected_base_url),
        "stale enabled takeover must be rebuilt to the current proxy base_url"
    );
    assert!(
        live_config.contains(PROXY_TOKEN_PLACEHOLDER),
        "rebuilt takeover should keep the proxy bearer placeholder"
    );
    assert!(
        service
            .live_takeover_matches_current_proxy(&AppType::Codex)
            .await
            .expect("detect rebuilt Codex takeover"),
        "rebuilt Codex live config should match the active proxy address"
    );

    let backup = db
        .get_live_backup("codex")
        .await
        .expect("get Codex live backup")
        .expect("backup exists");
    let backup_value: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
    assert_eq!(
        backup_value.get("auth"),
        Some(&oauth_auth),
        "rebuilding stale takeover must not overwrite the original OAuth backup"
    );
    assert!(
        backup_value
            .get("config")
            .and_then(|value| value.as_str())
            .is_some_and(
                |config| config.contains("deepseek-key") && !config.contains("http://127.0.0.1")
            ),
        "backup should remain the restorable DeepSeek config, not the proxy config"
    );

    service
        .set_takeover_for_app("codex", false)
        .await
        .expect("disable Codex takeover");
    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");
}

#[test]
#[serial]
fn codex_takeover_cleanup_removes_config_placeholder_without_touching_oauth_auth() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    let oauth_auth = json!({
        "auth_mode": "chatgpt",
        "tokens": {
            "id_token": "oauth-id",
            "access_token": "oauth-access"
        }
    });
    crate::codex_config::write_codex_live_atomic(
        &oauth_auth,
        Some(
            r#"model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "http://127.0.0.1:15721/v1"
wire_api = "responses"
experimental_bearer_token = "PROXY_MANAGED"
"#,
        ),
    )
    .expect("seed taken-over Codex live config");

    assert!(
        service.detect_takeover_in_live_config_for_app(&AppType::Codex),
        "config.toml placeholder should be detected before cleanup"
    );

    service
        .cleanup_codex_takeover_placeholders_in_live()
        .expect("cleanup Codex takeover placeholders");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read live auth");
    assert_eq!(
        live_auth, oauth_auth,
        "cleanup should preserve ChatGPT OAuth auth"
    );

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        !live_config.contains(PROXY_TOKEN_PLACEHOLDER),
        "cleanup should remove config.toml proxy bearer placeholder"
    );
    assert!(
        !live_config.contains("http://127.0.0.1:15721"),
        "cleanup should remove local proxy base_url"
    );
}

#[test]
fn apply_codex_proxy_toml_config_restores_upstream_model_for_responses_provider() {
    let input = r#"
model_provider = "responses"
model = "gpt-5.4"

[model_providers.responses]
name = "Responses"
base_url = "http://127.0.0.1:5000/v1"
wire_api = "responses"
"#;
    let mut provider = Provider::with_id(
        "responses".to_string(),
        "Responses".to_string(),
        json!({
            "config": r#"model_provider = "responses"
model = "upstream-responses-model"

[model_providers.responses]
name = "Responses"
base_url = "https://responses.example/v1"
wire_api = "responses"
"#
        }),
        None,
    );
    provider.meta = Some(ProviderMeta {
        api_format: Some("openai_responses".to_string()),
        ..Default::default()
    });

    let output = ProxyService::apply_codex_proxy_toml_config_for_provider(
        input,
        "http://127.0.0.1:5000/v1",
        Some(&provider),
    )
    .expect("restore responses model");
    let parsed: toml::Value = toml::from_str(&output).expect("updated config should be valid TOML");

    assert_eq!(
        parsed.get("model").and_then(|v| v.as_str()),
        Some("upstream-responses-model")
    );
}

#[tokio::test]
#[serial]
async fn update_live_backup_from_provider_applies_codex_common_config() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    db.set_config_snippet(
        "codex",
        Some("disable_response_storage = true\n".to_string()),
    )
    .expect("set common config snippet");

    let service = ProxyService::new(db.clone());

    let mut provider = Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        json!({
            "auth": {
                "OPENAI_API_KEY": "token"
            },
            "config": r#"model_provider = "any"
model = "gpt-5"

[model_providers.any]
base_url = "https://codex.example/v1"
"#
        }),
        None,
    );
    provider.meta = Some(ProviderMeta {
        common_config_enabled: Some(true),
        ..Default::default()
    });

    service
        .update_live_backup_from_provider("codex", &provider)
        .await
        .expect("update live backup");

    let backup = db
        .get_live_backup("codex")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let stored: Value = serde_json::from_str(&backup.original_config).expect("parse backup json");
    let config = stored
        .get("config")
        .and_then(|v| v.as_str())
        .expect("config string");

    assert!(
        config.contains("disable_response_storage = true"),
        "common config should be applied into Codex restore backup"
    );
}

#[tokio::test]
#[serial]
async fn update_live_backup_from_managed_official_does_not_freeze_oauth_tokens() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    crate::settings::update_settings(crate::settings::AppSettings {
        preserve_codex_official_auth_on_switch: true,
        ..Default::default()
    })
    .expect("enable official auth preservation");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    service
        .codex_oauth_manager
        .add_test_account_with_user_identity("acct-managed", "managed-token", "managed-user")
        .await
        .expect("seed managed Codex OAuth account");

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": {
                "auth_mode": "chatgpt",
                "OPENAI_API_KEY": null,
                "tokens": {
                    "access_token": "old-native-token",
                    "account_id": "acct-native"
                }
            },
            "config": ""
        }))
        .expect("serialize seed backup"),
    )
    .await
    .expect("seed live backup");

    let mut provider = Provider::with_id(
        "managed-official".to_string(),
        "OpenAI Official".to_string(),
        json!({
            "auth": {},
            "config": ""
        }),
        None,
    );
    provider.category = Some("official".to_string());
    provider.meta = Some(ProviderMeta {
        auth_binding: Some(AuthBinding {
            source: AuthBindingSource::ManagedAccount,
            auth_provider: Some("codex_oauth".to_string()),
            account_id: Some("acct-managed".to_string()),
        }),
        ..Default::default()
    });

    service
        .update_live_backup_from_provider("codex", &provider)
        .await
        .expect("update live backup");

    let backup = db
        .get_live_backup("codex")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let stored: Value = serde_json::from_str(&backup.original_config).expect("parse backup json");

    assert!(
        stored.get("auth").is_none(),
        "official OAuth generations must remain live-only so restore cannot roll them back"
    );
}

#[tokio::test]
#[serial]
async fn restoring_official_codex_takeover_preserves_rotated_live_auth() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let mut provider = Provider::with_id(
        "managed-official".to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "" }),
        None,
    );
    provider.category = Some("official".to_string());
    provider.meta = Some(ProviderMeta {
        auth_binding: Some(AuthBinding {
            source: AuthBindingSource::ManagedAccount,
            auth_provider: Some("codex_oauth".to_string()),
            account_id: Some("acct-managed".to_string()),
        }),
        ..Default::default()
    });
    db.save_provider("codex", &provider)
        .expect("save official provider");
    db.set_current_provider("codex", &provider.id)
        .expect("set DB current");
    crate::settings::set_current_provider(&AppType::Codex, Some(&provider.id))
        .expect("set local current");

    let stale_backup_auth = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": "id-r0",
            "access_token": "access-r0",
            "refresh_token": "refresh-r0",
            "account_id": "acct-managed"
        },
        "last_refresh": "2026-01-01T00:00:00Z"
    });
    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": stale_backup_auth,
            "config": "model = \"gpt-5.4\"\n"
        }))
        .expect("serialize stale backup"),
    )
    .await
    .expect("save stale backup");

    let rotated_live_auth = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": "id-r1",
            "access_token": "access-r1",
            "refresh_token": "refresh-r1",
            "account_id": "acct-managed"
        },
        "last_refresh": "2026-01-02T00:00:00Z"
    });
    crate::codex_config::write_codex_live_atomic(
        &rotated_live_auth,
        Some(
            r#"model_provider = "cc-switch"
[model_providers.cc-switch]
base_url = "http://127.0.0.1:15721/v1"
wire_api = "responses"
"#,
        ),
    )
    .expect("seed rotated takeover live");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore official Codex config");

    let restored = service.read_codex_live().expect("read restored Codex live");
    assert_eq!(restored.get("auth"), Some(&rotated_live_auth));
    assert_eq!(
        restored.get("config").and_then(Value::as_str),
        Some("model = \"gpt-5.4\"\n")
    );
}

#[test]
#[serial]
fn codex_snapshot_rollback_preserves_newer_native_login_without_marker() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let id_token = crate::codex_config::test_codex_id_token("native-user");

    let auth_r0 = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": id_token,
            "access_token": "access-r0",
            "refresh_token": "refresh-r0",
            "account_id": "acct-a"
        },
        "last_refresh": "2026-01-01T00:00:00Z"
    });
    crate::codex_config::write_codex_live_atomic(&auth_r0, Some("model = \"before\"\n"))
        .expect("seed R0 live");
    let snapshot = crate::codex_config::CodexLiveStateSnapshot::capture()
        .expect("capture transaction snapshot");

    let auth_r1 = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": crate::codex_config::test_codex_id_token("native-user"),
            "access_token": "access-r1",
            "refresh_token": "refresh-r1",
            "account_id": "acct-a"
        },
        "last_refresh": "2026-01-02T00:00:00Z"
    });
    crate::codex_config::write_codex_live_atomic(&auth_r1, Some("model = \"after\"\n"))
        .expect("write concurrent R1 live");

    snapshot
        .restore_preserving_newer_same_account_auth()
        .expect("selective rollback");

    let restored: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read restored auth");
    assert_eq!(restored, auth_r1, "newer same-account auth must survive");
    assert!(!crate::codex_config::codex_managed_oauth_live_auth_marker_exists());
    assert_eq!(
        std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read rolled-back config"),
        "model = \"before\"\n"
    );
}

#[test]
#[serial]
fn codex_snapshot_rollback_restores_previous_local_account_in_same_workspace() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let id_token_a = crate::codex_config::test_codex_id_token("user-a");

    let auth_a = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": id_token_a,
            "access_token": "access-a",
            "refresh_token": "refresh-a",
            "account_id": "workspace-shared"
        },
        "last_refresh": "2026-01-01T00:00:00Z"
    });
    crate::codex_config::write_codex_live_atomic(&auth_a, Some("model = \"before\"\n"))
        .expect("seed account A live");
    crate::codex_config::record_codex_managed_oauth_live_auth(&auth_a, "local-a")
        .expect("record A marker");
    let snapshot =
        crate::codex_config::CodexLiveStateSnapshot::capture().expect("capture account A snapshot");

    let auth_b = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": crate::codex_config::test_codex_id_token("user-b"),
            "access_token": "access-b",
            "refresh_token": "refresh-b",
            "account_id": "workspace-shared"
        },
        "last_refresh": "2026-01-02T00:00:00Z"
    });
    crate::codex_config::write_codex_live_atomic(&auth_b, Some("model = \"after\"\n"))
        .expect("write account B live");
    crate::codex_config::record_codex_managed_oauth_live_auth(&auth_b, "local-b")
        .expect("record B marker");

    snapshot
        .restore_preserving_newer_same_account_auth()
        .expect("cross-account rollback");

    let restored: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read restored auth");
    assert_eq!(restored, auth_a, "failed A to B change must restore A");
    assert!(
        crate::codex_config::codex_auth_matches_recorded_managed_oauth(&restored, "local-a")
            .expect("check restored A marker")
    );
    assert_eq!(
        std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read rolled-back config"),
        "model = \"before\"\n"
    );
}

#[tokio::test]
#[serial]
async fn update_live_backup_clearing_managed_codex_auth_keeps_official_auth_live_only() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    crate::settings::update_settings(crate::settings::AppSettings {
        preserve_codex_official_auth_on_switch: true,
        ..Default::default()
    })
    .expect("enable official auth preservation");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let native_auth = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "access_token": "native-token",
            "account_id": "acct-managed"
        }
    });

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": native_auth,
            "config": ""
        }))
        .expect("serialize seed backup"),
    )
    .await
    .expect("seed live backup");

    let mut provider = Provider::with_id(
        crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
        "OpenAI Official".to_string(),
        json!({
            "auth": {},
            "config": ""
        }),
        None,
    );
    provider.category = Some("official".to_string());

    service
        .update_live_backup_from_provider_inner("codex", &provider, Some("acct-managed"))
        .await
        .expect("update live backup");

    let backup = db
        .get_live_backup("codex")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let stored: Value = serde_json::from_str(&backup.original_config).expect("parse backup json");

    assert!(
        stored.get("auth").is_none(),
        "official native auth must not be frozen into the restore backup"
    );
}

#[tokio::test]
#[serial]
async fn update_live_backup_from_provider_preserves_codex_mcp_servers() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": {
                "OPENAI_API_KEY": "old-token"
            },
            "config": r#"model_provider = "any"
model = "gpt-4"

[model_providers.any]
base_url = "https://old.example/v1"

[mcp_servers.echo]
command = "npx"
args = ["echo-server"]
"#
        }))
        .expect("serialize seed backup"),
    )
    .await
    .expect("seed live backup");

    let provider = Provider::with_id(
        "p2".to_string(),
        "P2".to_string(),
        json!({
            "auth": {
                "OPENAI_API_KEY": "new-token"
            },
            "config": r#"model_provider = "any"
model = "gpt-5"

[model_providers.any]
base_url = "https://new.example/v1"
"#
        }),
        None,
    );

    service
        .update_live_backup_from_provider("codex", &provider)
        .await
        .expect("update live backup");

    let backup = db
        .get_live_backup("codex")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let stored: Value = serde_json::from_str(&backup.original_config).expect("parse backup json");
    let config = stored
        .get("config")
        .and_then(|v| v.as_str())
        .expect("config string");

    assert!(
        config.contains("[mcp_servers.echo]"),
        "existing Codex MCP section should survive proxy hot-switch backup update"
    );
    assert!(
        config.contains("https://new.example/v1"),
        "provider-specific base_url should still update to the new provider"
    );
}

#[tokio::test]
#[serial]
async fn hot_switch_codex_provider_preserves_provider_model_provider_in_backup_and_restore() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    let provider_a = Provider::with_id(
        "a".to_string(),
        "RightCode".to_string(),
        json!({
            "auth": {
                "OPENAI_API_KEY": "rightcode-key"
            },
            "config": r#"model_provider = "rightcode"
model = "gpt-5.4"

[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#
        }),
        None,
    );
    let provider_b = Provider::with_id(
        "b".to_string(),
        "AiHubMix".to_string(),
        json!({
            "auth": {
                "OPENAI_API_KEY": "aihubmix-key"
            },
            "config": r#"model_provider = "aihubmix"
model = "gpt-5.4"

[model_providers.aihubmix]
name = "AiHubMix"
base_url = "https://aihubmix.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#
        }),
        None,
    );

    db.save_provider("codex", &provider_a)
        .expect("save provider a");
    db.save_provider("codex", &provider_b)
        .expect("save provider b");
    db.set_current_provider("codex", "a")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Codex, Some("a"))
        .expect("set local current provider");
    db.save_live_backup(
        "codex",
        &serde_json::to_string(&provider_a.settings_config).expect("serialize provider a"),
    )
    .await
    .expect("seed live backup");
    service
        .write_codex_live(&json!({
            "auth": {
                "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER
            },
            "config": r#"model_provider = "rightcode"
model = "gpt-5.4"

[model_providers.rightcode]
name = "RightCode"
base_url = "http://127.0.0.1:15721/v1"
wire_api = "responses"
requires_openai_auth = true
"#
        }))
        .expect("seed taken-over Codex live config");

    service
        .hot_switch_provider("codex", "b")
        .await
        .expect("hot switch Codex provider");

    let backup = db
        .get_live_backup("codex")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let stored: Value = serde_json::from_str(&backup.original_config).expect("parse backup json");
    let backup_config = stored
        .get("config")
        .and_then(|v| v.as_str())
        .expect("backup config string");
    let parsed_backup: toml::Value = toml::from_str(backup_config).expect("parse backup config");
    assert_eq!(
        parsed_backup.get("model_provider").and_then(|v| v.as_str()),
        Some("aihubmix"),
        "provider-derived restore backup should preserve the provider's model_provider"
    );
    let backup_model_providers = parsed_backup
        .get("model_providers")
        .and_then(|v| v.as_table())
        .expect("backup model_providers");
    assert!(backup_model_providers.get("custom").is_none());
    assert_eq!(
        backup_model_providers
            .get("aihubmix")
            .and_then(|v| v.get("base_url"))
            .and_then(|v| v.as_str()),
        Some("https://aihubmix.example/v1"),
        "provider id should point at the hot-switched provider endpoint"
    );

    let live = service.read_codex_live().expect("read Codex live config");
    let live_config = live
        .get("config")
        .and_then(|v| v.as_str())
        .expect("live config string");
    let parsed_live: toml::Value = toml::from_str(live_config).expect("parse live config");
    assert_eq!(
        parsed_live.get("model_provider").and_then(|v| v.as_str()),
        Some("aihubmix"),
        "hot-switched Codex live config should expose the selected provider"
    );
    assert_eq!(
        parsed_live
            .get("model_providers")
            .and_then(|v| v.get("aihubmix"))
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str()),
        Some("AiHubMix"),
        "Codex app provider label should follow the selected provider"
    );
    assert_eq!(
        parsed_live
            .get("model_providers")
            .and_then(|v| v.get("aihubmix"))
            .and_then(|v| v.get("base_url"))
            .and_then(|v| v.as_str()),
        Some("http://127.0.0.1:15721/v1"),
        "taken-over live config should stay pointed at the local proxy"
    );

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore Codex live config");

    let live = service.read_codex_live().expect("read Codex live config");
    let live_config = live
        .get("config")
        .and_then(|v| v.as_str())
        .expect("live config string");
    let parsed_live: toml::Value = toml::from_str(live_config).expect("parse live config");
    assert_eq!(
        parsed_live.get("model_provider").and_then(|v| v.as_str()),
        Some("aihubmix"),
        "restored Codex live config should preserve the provider's model_provider"
    );
    assert_eq!(
        live.get("auth")
            .and_then(|auth| auth.get("OPENAI_API_KEY"))
            .and_then(|v| v.as_str()),
        Some("aihubmix-key"),
        "restore should still use the hot-switched provider auth"
    );
}

#[tokio::test]
#[serial]
async fn update_live_backup_from_provider_keeps_new_codex_mcp_entries_on_conflict() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": {
                "OPENAI_API_KEY": "old-token"
            },
            "config": r#"[mcp_servers.shared]
command = "old-command"

[mcp_servers.legacy]
command = "legacy-command"
"#
        }))
        .expect("serialize seed backup"),
    )
    .await
    .expect("seed live backup");

    let provider = Provider::with_id(
        "p2".to_string(),
        "P2".to_string(),
        json!({
            "auth": {
                "OPENAI_API_KEY": "new-token"
            },
            "config": r#"[mcp_servers.shared]
command = "new-command"

[mcp_servers.latest]
command = "latest-command"
"#
        }),
        None,
    );

    service
        .update_live_backup_from_provider("codex", &provider)
        .await
        .expect("update live backup");

    let backup = db
        .get_live_backup("codex")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let stored: Value = serde_json::from_str(&backup.original_config).expect("parse backup json");
    let config = stored
        .get("config")
        .and_then(|v| v.as_str())
        .expect("config string");
    let parsed: toml::Value = toml::from_str(config).expect("parse merged codex config");

    let mcp_servers = parsed
        .get("mcp_servers")
        .expect("mcp_servers should be present");
    assert_eq!(
        mcp_servers
            .get("shared")
            .and_then(|v| v.get("command"))
            .and_then(|v| v.as_str()),
        Some("new-command"),
        "new provider/common-config MCP definition should win on conflict"
    );
    assert_eq!(
        mcp_servers
            .get("legacy")
            .and_then(|v| v.get("command"))
            .and_then(|v| v.as_str()),
        Some("legacy-command"),
        "backup-only MCP entries should still be preserved"
    );
    assert_eq!(
        mcp_servers
            .get("latest")
            .and_then(|v| v.get("command"))
            .and_then(|v| v.as_str()),
        Some("latest-command"),
        "new MCP entries should remain in the restore backup"
    );
}

#[tokio::test]
#[serial]
async fn provider_switch_with_restored_codex_backup_refreshes_catalog_and_common_config() {
    let _home = TempHome::new();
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
    let _home = TempHome::new();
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
        message.contains("写入 Codex 配置失败")
            || message.contains("原子替换失败")
            || (message.contains("捕获 Codex 热切换前状态失败")
                && message.contains("cc-switch-model-catalog.json")),
        "switch should surface catalog write failure, got: {message}"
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
    let _home = TempHome::new();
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
#[allow(clippy::disallowed_methods)] // CCS-037: test fixture seeds a live file
#[tokio::test]
#[serial]
async fn codex_restore_from_backup_projects_inline_model_catalog() {
    let _home = TempHome::new();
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
    write_json_file(
        &crate::codex_config::get_codex_auth_path(),
        &json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
    )
    .expect("seed takeover placeholder auth");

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
    let _home = TempHome::new();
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

/// Regression for #6277: the restore backup is a snapshot taken when
/// takeover started. If the user logs into official ChatGPT DURING
/// takeover, live auth.json holds OAuth tokens the backup never saw;
/// restoring the backup verbatim on exit/crash-recovery would wipe the
/// login every restart. Restore must keep the live OAuth login and demote
/// the backup's API key into config.toml instead.
#[tokio::test]
#[serial]
async fn restore_keeps_codex_oauth_login_when_backup_has_api_key_only() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    // Backup snapshot: third-party API-key shape (pre-login state)
    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": { "OPENAI_API_KEY": "sk-third-party" },
            "config": r#"model_provider = "any"
model = "gpt-5"

[model_providers.any]
base_url = "https://third.example/v1"
"#
        }))
        .expect("serialize backup"),
    )
    .await
    .expect("seed live backup");

    // Live: user logged into official ChatGPT during takeover
    crate::codex_config::write_codex_live_atomic(
        &json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": {
                "id_token": "idt",
                "access_token": "at",
                "refresh_token": "rt",
                "account_id": "acc"
            },
            "last_refresh": "2026-08-10T00:00:00Z"
        }),
        Some("model_provider = \"any\"\n"),
    )
    .expect("seed live codex files");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore codex");

    let live = service.read_codex_live().expect("read live");
    let auth = live.get("auth").expect("auth present");
    assert_eq!(
        auth.get("tokens")
            .and_then(|t| t.get("refresh_token"))
            .and_then(|v| v.as_str()),
        Some("rt"),
        "official ChatGPT login must survive restore"
    );
    assert!(
        crate::codex_config::codex_auth_has_oauth_login_material(auth),
        "restored auth.json must keep OAuth login material"
    );

    let config_text = live
        .get("config")
        .and_then(|v| v.as_str())
        .expect("config text");
    assert!(
        config_text.contains("https://third.example/v1"),
        "backup config.toml must still be restored"
    );
    assert!(
        config_text.contains("sk-third-party"),
        "backup API key must be demoted into config.toml as experimental_bearer_token"
    );
}

/// The normal restore path (no login happened during takeover): live auth
/// only carries the takeover placeholder, so the backup must be restored
/// verbatim including its auth.json.
#[tokio::test]
#[serial]
async fn restore_writes_codex_backup_auth_verbatim_when_live_has_no_oauth_login() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": { "OPENAI_API_KEY": "sk-third-party" },
            "config": "model_provider = \"any\"\n"
        }))
        .expect("serialize backup"),
    )
    .await
    .expect("seed live backup");

    crate::codex_config::write_codex_live_atomic(
        &json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
        Some("model_provider = \"any\"\n"),
    )
    .expect("seed live codex files");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore codex");

    let live = service.read_codex_live().expect("read live");
    assert_eq!(
        live.get("auth")
            .and_then(|auth| auth.get("OPENAI_API_KEY"))
            .and_then(|v| v.as_str()),
        Some("sk-third-party"),
        "without a live OAuth login the backup auth must be restored verbatim"
    );
}

#[tokio::test]
#[serial]
async fn restore_preserves_logged_out_official_codex_state() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let mut official = Provider::with_id(
        crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
        None,
    );
    official.category = Some("official".to_string());
    db.save_provider("codex", &official)
        .expect("save official provider");
    db.set_current_provider("codex", &official.id)
        .expect("set DB current provider");
    crate::settings::set_current_provider(&AppType::Codex, Some(&official.id))
        .expect("set local current provider");

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": {
                "auth_mode": "chatgpt",
                "tokens": { "refresh_token": "stale-rt" }
            },
            "config": "model_provider = \"any\"\n"
        }))
        .expect("serialize backup"),
    )
    .await
    .expect("seed live backup");
    crate::codex_config::write_codex_live_config_atomic(Some("model_provider = \"any\"\n"))
        .expect("seed logged-out live config");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore codex");

    assert!(
        !crate::codex_config::get_codex_auth_path().exists(),
        "restore must not replay stale backup credentials after logout"
    );

    let auth_path = crate::codex_config::get_codex_auth_path();
    std::fs::write(&auth_path, b"{").expect("seed malformed live auth");
    let error = service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect_err("malformed live auth must stop restore");
    assert!(error.to_string().contains("读取 Codex auth 失败"));
    assert_eq!(
        std::fs::read(&auth_path).expect("read malformed auth"),
        b"{"
    );
}

#[tokio::test]
#[serial]
async fn restore_preserves_missing_codex_auth_when_current_provider_is_unknown() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": {
                "auth_mode": "chatgpt",
                "tokens": { "refresh_token": "stale-rt" }
            },
            "config": "model_provider = \"any\"\n"
        }))
        .expect("serialize backup"),
    )
    .await
    .expect("seed live backup");
    crate::codex_config::write_codex_live_config_atomic(Some("model = \"gpt-5.4\"\n"))
        .expect("seed config without auth");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore codex");

    assert!(
        !crate::codex_config::get_codex_auth_path().exists(),
        "an unclassified backup must not replay credentials over missing live auth"
    );
}

#[allow(clippy::disallowed_methods)] // CCS-037: test fixture seeds a live file
#[test]
#[serial]
fn guarded_codex_restore_rejects_a_changed_auth_file() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    let auth_path = crate::codex_config::get_codex_auth_path();
    write_json_file(
        &auth_path,
        &json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
    )
    .expect("seed observed auth");
    let observed = CodexAuthFileSnapshot::capture().expect("capture auth");
    write_json_file(
        &auth_path,
        &json!({
            "auth_mode": "chatgpt",
            "tokens": { "refresh_token": "new-rt" }
        }),
    )
    .expect("simulate concurrent login");

    let error = service
        .write_codex_live_verbatim_with_auth_guard(
            &json!({
                "auth": { "OPENAI_API_KEY": "stale-key" },
                "config": "model_provider = \"any\"\n"
            }),
            Some(&observed),
        )
        .expect_err("changed auth must cancel restore");

    assert!(error.to_string().contains("发生变化"));
    let current: Value = read_json_file(&auth_path).expect("read current auth");
    assert_eq!(
        current
            .pointer("/tokens/refresh_token")
            .and_then(Value::as_str),
        Some("new-rt")
    );
}

#[tokio::test]
#[serial]
async fn restore_empty_auth_without_config_keeps_auth_file_absent() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    let provider = Provider::with_id(
        "third-party".to_string(),
        "Third Party".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "sk-third-party" },
            "config": "model_provider = \"third-party\"\n"
        }),
        None,
    );
    db.save_provider("codex", &provider)
        .expect("save current provider");
    db.set_current_provider("codex", &provider.id)
        .expect("set current provider");
    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": {},
            "config": null
        }))
        .expect("serialize backup"),
    )
    .await
    .expect("seed live backup");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore empty auth backup");

    assert!(
        !crate::codex_config::get_codex_auth_path().exists(),
        "an empty backup must preserve the missing-file logout state"
    );
}

#[allow(clippy::disallowed_methods)] // CCS-037: test fixture seeds a live file
#[test]
#[serial]
fn changed_auth_after_catalog_prepare_rolls_catalog_back() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    seed_codex_model_template();

    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    write_json_file(&catalog_path, &json!({ "models": ["old"] })).expect("seed catalog");
    let auth_snapshot = CodexAuthFileSnapshot::capture().expect("capture missing auth");

    let auth_path = crate::codex_config::get_codex_auth_path();
    write_json_file(
        &auth_path,
        &json!({
            "auth_mode": "chatgpt",
            "tokens": { "refresh_token": "new-rt" }
        }),
    )
    .expect("simulate concurrent login");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    let error = service
        .write_codex_live_verbatim_with_auth_guard(
            &json!({
                "auth": { "OPENAI_API_KEY": "stale-key" },
                "config": "model = \"model-a\"\n",
                "modelCatalog": { "models": [{ "model": "model-a" }] }
            }),
            Some(&auth_snapshot),
        )
        .expect_err("changed auth must cancel the prepared restore");

    assert!(error.to_string().contains("发生变化"));
    let catalog: Value = read_json_file(&catalog_path).expect("read rolled-back catalog");
    assert_eq!(catalog, json!({ "models": ["old"] }));
    let auth: Value = read_json_file(&auth_path).expect("read concurrent auth");
    assert_eq!(
        auth.pointer("/tokens/refresh_token")
            .and_then(Value::as_str),
        Some("new-rt")
    );
}

#[allow(clippy::disallowed_methods)] // CCS-037: test fixture seeds a live file
#[test]
#[serial]
fn guarded_restore_delete_preserves_login_created_after_auth_claim() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let auth_path = crate::codex_config::get_codex_auth_path();
    write_json_file(
        &auth_path,
        &json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
    )
    .expect("seed takeover auth");
    let auth_snapshot = CodexAuthFileSnapshot::capture().expect("capture takeover auth");
    let mut transaction =
        CodexAuthFileTransaction::begin(&auth_snapshot).expect("claim takeover auth");

    write_json_file(
        &auth_path,
        &json!({
            "auth_mode": "chatgpt",
            "tokens": { "refresh_token": "new-rt" }
        }),
    )
    .expect("simulate login after claim");
    transaction.install(None).expect("stage auth deletion");
    transaction.commit().expect("commit auth deletion");

    let current: Value = read_json_file(&auth_path).expect("read newer auth");
    assert_eq!(
        current
            .pointer("/tokens/refresh_token")
            .and_then(Value::as_str),
        Some("new-rt")
    );
}

#[allow(clippy::disallowed_methods)] // CCS-037: test fixture seeds a live file
#[test]
#[serial]
fn guarded_restore_write_rejects_login_created_after_auth_claim() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let auth_path = crate::codex_config::get_codex_auth_path();
    write_json_file(
        &auth_path,
        &json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER }),
    )
    .expect("seed takeover auth");
    let auth_snapshot = CodexAuthFileSnapshot::capture().expect("capture takeover auth");
    let mut transaction =
        CodexAuthFileTransaction::begin(&auth_snapshot).expect("claim takeover auth");

    write_json_file(
        &auth_path,
        &json!({
            "auth_mode": "chatgpt",
            "tokens": { "refresh_token": "new-rt" }
        }),
    )
    .expect("simulate login after claim");
    transaction
        .install(Some(br#"{"OPENAI_API_KEY":"stale-key"}"#.to_vec()))
        .expect_err("newer login must win the no-clobber install");

    let current: Value = read_json_file(&auth_path).expect("read newer auth");
    assert_eq!(
        current
            .pointer("/tokens/refresh_token")
            .and_then(Value::as_str),
        Some("new-rt")
    );
}

#[allow(clippy::disallowed_methods)] // CCS-037: test fixture seeds a live file
#[test]
#[serial]
fn guarded_restore_final_config_failure_rolls_back_auth_and_catalog() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    seed_codex_model_template();

    let auth_path = crate::codex_config::get_codex_auth_path();
    let original_auth = json!({ "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER });
    write_json_file(&auth_path, &original_auth).expect("seed takeover auth");
    let auth_snapshot = CodexAuthFileSnapshot::capture().expect("capture takeover auth");

    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    let original_catalog = json!({ "models": ["old"] });
    write_json_file(&catalog_path, &original_catalog).expect("seed catalog");

    let config_path = crate::codex_config::get_codex_config_path();
    std::fs::create_dir(&config_path).expect("make config target unwritable as a file");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    let error = service
        .write_codex_live_verbatim_with_auth_guard(
            &json!({
                "auth": { "OPENAI_API_KEY": "restored-key" },
                "config": "model = \"model-a\"\n",
                "modelCatalog": { "models": [{ "model": "model-a" }] }
            }),
            Some(&auth_snapshot),
        )
        .expect_err("config write must fail");

    assert!(error.to_string().contains("config"));
    let auth: Value = read_json_file(&auth_path).expect("read rolled-back auth");
    assert_eq!(auth, original_auth);
    let catalog: Value = read_json_file(&catalog_path).expect("read rolled-back catalog");
    assert_eq!(catalog, original_catalog);
}

/// Live auth.json can advance through Codex login/token refresh or a managed
/// account switch. That state is newer than the takeover-start snapshot, so
/// even an official-shape backup must not roll live tokens back. The auth
/// check must not depend on config.toml parsing.
#[allow(clippy::disallowed_methods)] // CCS-037: test fixture seeds a live file
#[tokio::test]
#[serial]
async fn restore_prefers_live_codex_oauth_tokens_over_backup_snapshot() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": {
                "auth_mode": "chatgpt",
                "OPENAI_API_KEY": null,
                "tokens": { "refresh_token": "backup-rt" }
            },
            "config": "model_provider = \"any\"\n"
        }))
        .expect("serialize backup"),
    )
    .await
    .expect("seed live backup");

    crate::codex_config::write_codex_live_atomic(
        &json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": { "refresh_token": "live-rt" }
        }),
        Some("model_provider = \"any\"\n"),
    )
    .expect("seed live codex files");
    crate::config::write_text_file(
        &crate::codex_config::get_codex_config_path(),
        "model_provider = [",
    )
    .expect("corrupt live config after writing valid auth");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore codex");

    let live = service.read_codex_live().expect("read live");
    assert_eq!(
        live.get("auth")
            .and_then(|auth| auth.get("tokens"))
            .and_then(|t| t.get("refresh_token"))
            .and_then(|v| v.as_str()),
        Some("live-rt"),
        "restore must not roll live tokens back to the takeover-start snapshot"
    );
}

/// Regression for #6277 with the metadata-residue backup shape: an
/// `OPENAI_API_KEY` accompanied by `last_refresh` / `tokens.account_id`
/// is NOT a login and must not be restored over a real live login.
#[tokio::test]
#[serial]
async fn restore_keeps_codex_oauth_login_when_backup_key_carries_metadata_residue() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": {
                "OPENAI_API_KEY": "sk-third-party",
                "last_refresh": "2026-08-01T00:00:00Z",
                "tokens": { "account_id": "acc" }
            },
            "config": "model_provider = \"any\"\n"
        }))
        .expect("serialize backup"),
    )
    .await
    .expect("seed live backup");

    crate::codex_config::write_codex_live_atomic(
        &json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": { "refresh_token": "rt" }
        }),
        Some("model_provider = \"any\"\n"),
    )
    .expect("seed live codex files");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore codex");

    let live = service.read_codex_live().expect("read live");
    assert_eq!(
        live.get("auth")
            .and_then(|auth| auth.get("tokens"))
            .and_then(|t| t.get("refresh_token"))
            .and_then(|v| v.as_str()),
        Some("rt"),
        "metadata residue must not shield the backup API key from demotion"
    );
    assert!(
        live.get("config")
            .and_then(|v| v.as_str())
            .is_some_and(|cfg| cfg.contains("sk-third-party")),
        "backup API key must still be demoted into config.toml"
    );
}

/// Metadata residue on the LIVE side is not a login either: restore must
/// still write the backup auth verbatim instead of protecting stale
/// `last_refresh` / `tokens.account_id` leftovers.
#[tokio::test]
#[serial]
async fn restore_writes_codex_backup_auth_when_live_has_only_metadata_residue() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": { "OPENAI_API_KEY": "sk-restored" },
            "config": "model_provider = \"any\"\n"
        }))
        .expect("serialize backup"),
    )
    .await
    .expect("seed live backup");

    crate::codex_config::write_codex_live_atomic(
        &json!({
            "OPENAI_API_KEY": "sk-stale",
            "last_refresh": "2026-08-01T00:00:00Z",
            "tokens": { "account_id": "acc" }
        }),
        Some("model_provider = \"any\"\n"),
    )
    .expect("seed live codex files");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Codex)
        .await
        .expect("restore codex");

    let live = service.read_codex_live().expect("read live");
    assert_eq!(
        live.get("auth")
            .and_then(|auth| auth.get("OPENAI_API_KEY"))
            .and_then(|v| v.as_str()),
        Some("sk-restored"),
        "live metadata residue is not a login and must not block the restore"
    );
}

/// The simple restore path (`restore_live_config_for_app_inner`, used by
/// takeover rebuild and takeover-failure rollback) must apply the same
/// OAuth-login protection as the with_fallback path.
#[tokio::test]
#[serial]
async fn simple_restore_path_keeps_codex_oauth_login() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    db.save_live_backup(
        "codex",
        &serde_json::to_string(&json!({
            "auth": { "OPENAI_API_KEY": "sk-third-party" },
            "config": "model_provider = \"any\"\n"
        }))
        .expect("serialize backup"),
    )
    .await
    .expect("seed live backup");

    crate::codex_config::write_codex_live_atomic(
        &json!({
            "auth_mode": "chatgpt",
            "OPENAI_API_KEY": null,
            "tokens": { "refresh_token": "rt" }
        }),
        Some("model_provider = \"any\"\n"),
    )
    .expect("seed live codex files");

    service
        .restore_live_config_for_app_inner(&AppType::Codex)
        .await
        .expect("restore codex via simple path");

    let live = service.read_codex_live().expect("read live");
    assert_eq!(
        live.get("auth")
            .and_then(|auth| auth.get("tokens"))
            .and_then(|t| t.get("refresh_token"))
            .and_then(|v| v.as_str()),
        Some("rt"),
        "takeover rebuild / rollback restore must not wipe the ChatGPT login"
    );
    assert!(
        live.get("config")
            .and_then(|v| v.as_str())
            .is_some_and(|cfg| cfg.contains("sk-third-party")),
        "backup API key must be demoted into config.toml on the simple path too"
    );
}
