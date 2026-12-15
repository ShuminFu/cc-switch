//! Codex takeover and hot switch.

use super::*;

#[test]
fn managed_account_claude_takeover_sources_codex_models_from_provider() {
    let mut provider = Provider::with_id(
        "codex".to_string(),
        "Codex".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex",
                "ANTHROPIC_MODEL": "gpt-5.4",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL": "gpt-5.4-mini",
                "ANTHROPIC_DEFAULT_SONNET_MODEL": "gpt-5.4",
                "ANTHROPIC_DEFAULT_OPUS_MODEL": "gpt-5.4"
            }
        }),
        None,
    );
    provider.meta = Some(ProviderMeta {
        provider_type: Some("codex_oauth".to_string()),
        ..Default::default()
    });

    let mut live_config = json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://stale.example.com",
            "ANTHROPIC_AUTH_TOKEN": "stale-token",
            "ANTHROPIC_MODEL": "stale-model",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL": "stale-haiku",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME": "Stale Haiku",
            "ANTHROPIC_DEFAULT_SONNET_MODEL": "stale-sonnet",
            "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME": "Stale Sonnet",
            "ANTHROPIC_DEFAULT_OPUS_MODEL": "stale-opus",
            "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME": "Stale Opus"
        }
    });
    ProxyService::apply_claude_takeover_fields_for_provider(
        &mut live_config,
        "http://127.0.0.1:15721",
        &provider,
    );

    let env = live_config
        .get("env")
        .and_then(|value| value.as_object())
        .expect("env should exist");
    assert_env_str(env, "ANTHROPIC_MODEL", None);
    assert_env_str(
        env,
        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        Some("claude-haiku-4-5"),
    );
    assert_env_str(
        env,
        "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
        Some("gpt-5.4-mini"),
    );
    assert_env_str(
        env,
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        Some("claude-sonnet-5"),
    );
    assert_env_str(env, "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME", Some("gpt-5.4"));
    assert_env_str(env, "ANTHROPIC_DEFAULT_OPUS_MODEL", Some("claude-opus-5"));
    assert_env_str(env, "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME", Some("gpt-5.4"));
    // Codex 系只保留 AUTH_TOKEN；双键会触发 Claude Code 告警（#4919）
    assert_env_str(env, "ANTHROPIC_API_KEY", None);
    assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
}

#[test]
fn managed_account_claude_takeover_codex_injects_auth_token_without_preexisting_key() {
    let mut provider = Provider::with_id(
        "codex".to_string(),
        "Codex".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex"
            }
        }),
        None,
    );
    provider.meta = Some(ProviderMeta {
        provider_type: Some("codex_oauth".to_string()),
        ..Default::default()
    });

    // 全新安装/热切换形态：传入的 env 没有任何 token 键。
    let mut live_config = provider.settings_config.clone();
    ProxyService::apply_claude_takeover_fields_for_provider(
        &mut live_config,
        "http://127.0.0.1:15721",
        &provider,
    );

    let env = live_config
        .get("env")
        .and_then(|value| value.as_object())
        .expect("env should exist");
    assert_env_str(env, "ANTHROPIC_API_KEY", None);
    assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
}

#[test]
fn managed_account_claude_takeover_codex_by_base_url_keeps_auth_token() {
    // 无 provider_type meta、仅凭 base_url 识别为受管 codex 的供应商，
    // 也必须保留 AUTH_TOKEN 占位符（与策略选择共用同一判定族）。
    let provider = Provider::with_id(
        "codex-url-only".to_string(),
        "Codex (URL only)".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex"
            }
        }),
        None,
    );
    assert!(provider.uses_managed_account_auth());
    assert!(!provider.is_codex_oauth());

    let mut live_config = provider.settings_config.clone();
    ProxyService::apply_claude_takeover_fields_for_provider(
        &mut live_config,
        "http://127.0.0.1:15721",
        &provider,
    );

    let env = live_config
        .get("env")
        .and_then(|value| value.as_object())
        .expect("env should exist");
    assert_env_str(env, "ANTHROPIC_API_KEY", None);
    assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
}

// #4919 复现场景：从第三方 Claude 供应商（live 已有 AUTH_TOKEN）切换到
// Codex 受管供应商时，只应保留 AUTH_TOKEN 占位符，不得同时写入 API_KEY。
#[test]
fn managed_account_claude_takeover_codex_from_third_party_keeps_single_auth_key() {
    let mut provider = Provider::with_id(
        "codex".to_string(),
        "Codex".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex"
            }
        }),
        None,
    );
    provider.meta = Some(ProviderMeta {
        provider_type: Some("codex_oauth".to_string()),
        ..Default::default()
    });

    let mut live_config = json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.deepseek.com/anthropic",
            "ANTHROPIC_AUTH_TOKEN": "sk-third-party"
        }
    });
    ProxyService::apply_claude_takeover_fields_for_provider(
        &mut live_config,
        "http://127.0.0.1:15721",
        &provider,
    );

    let env = live_config
        .get("env")
        .and_then(|value| value.as_object())
        .expect("env should exist");
    assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", Some(PROXY_TOKEN_PLACEHOLDER));
    assert_env_str(env, "ANTHROPIC_API_KEY", None);
}

#[tokio::test]
#[serial]
async fn codex_takeover_preserves_oauth_auth_json_when_preserve_enabled() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    crate::settings::update_settings(crate::settings::AppSettings {
        preserve_codex_official_auth_on_switch: true,
        ..Default::default()
    })
    .expect("enable Codex official auth preservation");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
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
    provider.category = Some("cn_official".to_string());
    db.save_provider("codex", &provider)
        .expect("save DeepSeek provider");
    db.set_current_provider("codex", "deepseek")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
        .expect("set local current provider");

    service
        .takeover_live_config_strict(&AppType::Codex)
        .await
        .expect("take over Codex live config");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read live auth");
    assert_eq!(
        live_auth, oauth_auth,
        "Codex takeover should not overwrite ChatGPT OAuth auth when preservation is enabled"
    );

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        live_config.contains(PROXY_TOKEN_PLACEHOLDER),
        "takeover placeholder should move into config.toml"
    );
    assert!(
        service.detect_takeover_in_live_config_for_app(&AppType::Codex),
        "Codex takeover detection should recognize config.toml placeholders"
    );

    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");
}

#[tokio::test]
#[serial]
async fn codex_takeover_preserves_oauth_auth_json_even_when_provider_category_is_official() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    crate::settings::update_settings(crate::settings::AppSettings {
        preserve_codex_official_auth_on_switch: true,
        ..Default::default()
    })
    .expect("enable Codex official auth preservation");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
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

    service
        .takeover_live_config_strict(&AppType::Codex)
        .await
        .expect("take over Codex live config");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read live auth");
    assert_eq!(
        live_auth, oauth_auth,
        "Codex takeover must not rewrite auth.json when preservation is enabled, even if provider category is stale or misclassified"
    );

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        live_config.contains(PROXY_TOKEN_PLACEHOLDER),
        "takeover placeholder should move into config.toml"
    );

    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");
}

#[tokio::test]
#[serial]
async fn codex_takeover_hot_switches_between_builtin_official_and_third_party() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    // Exercise the default setting: takeover itself must now preserve native
    // auth regardless of the legacy compatibility toggle.
    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");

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
    crate::codex_config::write_codex_live_atomic(&oauth_auth, Some("model = \"gpt-5.4\"\n"))
        .expect("seed official live config");

    let mut official = Provider::with_id(
        "codex-official".to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
        None,
    );
    official.category = Some("official".to_string());
    db.save_provider("codex", &official)
        .expect("save official provider");

    let mut third_party = Provider::with_id(
        "rightcode".to_string(),
        "RightCode".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "rightcode-key" },
            "config": r#"model_provider = "rightcode"

[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
"#
        }),
        None,
    );
    third_party.category = Some("custom".to_string());
    db.save_provider("codex", &third_party)
        .expect("save third-party provider");
    db.set_current_provider("codex", "codex-official")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Codex, Some("codex-official"))
        .expect("set local current provider");

    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("enable official takeover");

    let read_auth = || -> Value {
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read live auth")
    };
    assert_eq!(read_auth(), oauth_auth);
    let official_live = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read official takeover config");
    assert!(crate::codex_config::codex_config_has_official_proxy_route(
        &official_live
    ));
    assert!(official_live.contains("requires_openai_auth = true"));
    assert!(!official_live.contains(PROXY_TOKEN_PLACEHOLDER));

    service
        .hot_switch_provider("codex", "rightcode")
        .await
        .expect("switch to third-party provider");
    assert_eq!(
        read_auth(),
        oauth_auth,
        "third-party route must preserve OAuth"
    );
    let third_party_live = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read third-party takeover config");
    assert!(third_party_live.contains(PROXY_TOKEN_PLACEHOLDER));
    assert!(!crate::codex_config::codex_config_has_official_proxy_route(
        &third_party_live
    ));

    service
        .hot_switch_provider("codex", "codex-official")
        .await
        .expect("switch back to official provider");
    assert_eq!(
        read_auth(),
        oauth_auth,
        "official switch must reuse native OAuth"
    );
    let official_live = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read restored official takeover config");
    assert!(crate::codex_config::codex_config_has_official_proxy_route(
        &official_live
    ));
    assert!(!official_live.contains(PROXY_TOKEN_PLACEHOLDER));

    service
        .set_takeover_for_app("codex", false)
        .await
        .expect("disable takeover");
    assert_eq!(read_auth(), oauth_auth);
}

#[allow(clippy::disallowed_methods)] // CCS-037: test fixture seeds a live file
#[tokio::test]
#[serial]
async fn codex_takeover_hot_switch_adopts_and_clears_outgoing_managed_auth() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");

    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    service
        .codex_oauth_manager
        .add_test_account_with_user_identity("acct-managed", "managed-access", "managed-user")
        .await
        .expect("seed managed account");

    let mut managed = Provider::with_id(
        "managed-official".to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
        None,
    );
    managed.meta = Some(ProviderMeta {
        auth_binding: Some(AuthBinding {
            source: AuthBindingSource::ManagedAccount,
            auth_provider: Some("codex_oauth".to_string()),
            account_id: Some("acct-managed".to_string()),
        }),
        ..Default::default()
    });
    let mut third_party = Provider::with_id(
        "rightcode".to_string(),
        "RightCode".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "rightcode-key" },
            "config": r#"model_provider = "rightcode"
[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
"#
        }),
        None,
    );
    third_party.category = Some("custom".to_string());
    db.save_provider("codex", &managed)
        .expect("save managed official");
    db.save_provider("codex", &third_party)
        .expect("save third party");
    db.set_current_provider("codex", &managed.id)
        .expect("set managed current");
    crate::settings::set_current_provider(&AppType::Codex, Some(&managed.id))
        .expect("set local current");
    crate::services::provider::write_live_with_common_config_for_codex_oauth_manager(
        db.as_ref(),
        &AppType::Codex,
        &managed,
        &service.codex_oauth_manager,
    )
    .expect("seed managed normal live config");

    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("enable managed takeover");
    let id_token = crate::codex_config::test_codex_id_token("managed-user");
    crate::config::write_json_file(
        &crate::codex_config::get_codex_auth_path(),
        &crate::codex_config::codex_managed_oauth_auth_value(
            "acct-managed",
            "cli-access-r1",
            Some(&id_token),
            "cli-refresh-r1",
            "2099-02-01T00:00:00Z",
        ),
    )
    .expect("simulate CLI refresh during takeover");

    service
        .hot_switch_provider("codex", &third_party.id)
        .await
        .expect("hot switch managed official to third party");

    assert!(
        !crate::codex_config::get_codex_auth_path().exists(),
        "managed auth must not remain live after takeover hot-switch"
    );
    assert!(!crate::codex_config::codex_managed_oauth_live_auth_marker_exists());
    assert_eq!(
        service
            .codex_oauth_manager
            .test_refresh_token_for_account("acct-managed")
            .await
            .as_deref(),
        Some("cli-refresh-r1")
    );
    let backup = db
        .get_live_backup("codex")
        .await
        .expect("read backup")
        .expect("backup exists");
    let backup: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
    assert_eq!(
        backup
            .pointer("/auth/OPENAI_API_KEY")
            .and_then(Value::as_str),
        Some("rightcode-key"),
        "stripping outgoing managed auth must preserve the target provider key"
    );
}

#[allow(clippy::disallowed_methods)] // CCS-037: test fixture seeds a live file
#[tokio::test]
#[serial]
async fn codex_active_takeover_hot_switches_between_managed_accounts() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");

    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    service
        .codex_oauth_manager
        .add_test_account_with_user_identity("acct-managed-a", "managed-access-a", "user-a")
        .await
        .expect("seed managed account A");
    service
        .codex_oauth_manager
        .add_test_account_with_user_identity("acct-managed-b", "managed-access-b", "user-b")
        .await
        .expect("seed managed account B");

    let mut managed_a = Provider::with_id(
        "managed-a".to_string(),
        "OpenAI Official A".to_string(),
        json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
        None,
    );
    managed_a.category = Some("official".to_string());
    managed_a.meta = Some(ProviderMeta {
        auth_binding: Some(AuthBinding {
            source: AuthBindingSource::ManagedAccount,
            auth_provider: Some("codex_oauth".to_string()),
            account_id: Some("acct-managed-a".to_string()),
        }),
        ..Default::default()
    });
    let mut managed_b = Provider::with_id(
        "managed-official-b".to_string(),
        "OpenAI Official B".to_string(),
        json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
        None,
    );
    managed_b.category = Some("official".to_string());
    managed_b.meta = Some(ProviderMeta {
        auth_binding: Some(AuthBinding {
            source: AuthBindingSource::ManagedAccount,
            auth_provider: Some("codex_oauth".to_string()),
            account_id: Some("acct-managed-b".to_string()),
        }),
        ..Default::default()
    });
    db.save_provider("codex", &managed_a)
        .expect("save managed provider A");
    db.save_provider("codex", &managed_b)
        .expect("save managed provider B");
    db.set_current_provider("codex", &managed_a.id)
        .expect("set managed A current");
    crate::settings::set_current_provider(&AppType::Codex, Some(&managed_a.id))
        .expect("set local managed A current");
    crate::services::provider::write_live_with_common_config_for_codex_oauth_manager(
        db.as_ref(),
        &AppType::Codex,
        &managed_a,
        &service.codex_oauth_manager,
    )
    .expect("seed managed A normal live config");

    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("enable managed A takeover");
    let id_token_a = crate::codex_config::test_codex_id_token("user-a");
    crate::config::write_json_file(
        &crate::codex_config::get_codex_auth_path(),
        &crate::codex_config::codex_managed_oauth_auth_value(
            "acct-managed-a",
            "cli-access-a1",
            Some(&id_token_a),
            "cli-refresh-a1",
            "2099-02-01T00:00:00Z",
        ),
    )
    .expect("simulate account A CLI refresh during takeover");

    service
        .hot_switch_provider("codex", &managed_b.id)
        .await
        .expect("hot switch managed A to managed B");

    assert_eq!(
        service
            .codex_oauth_manager
            .test_refresh_token_for_account("acct-managed-a")
            .await
            .as_deref(),
        Some("cli-refresh-a1"),
        "A's CLI-rotated refresh token must be adopted before B overwrites live auth"
    );
    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read managed B live auth");
    assert_eq!(
        live_auth
            .pointer("/tokens/account_id")
            .and_then(Value::as_str),
        Some("acct-managed-b")
    );
    assert_eq!(
        live_auth
            .pointer("/tokens/access_token")
            .and_then(Value::as_str),
        Some("managed-access-b")
    );
    assert!(
        crate::codex_config::codex_auth_matches_recorded_managed_oauth(
            &live_auth,
            "acct-managed-b"
        )
        .expect("check managed B marker"),
        "the live ownership marker must move to account B"
    );

    let backup = db
        .get_live_backup("codex")
        .await
        .expect("read managed B backup")
        .expect("managed B backup exists");
    let backup_value: Value =
        serde_json::from_str(&backup.original_config).expect("parse managed B backup");
    assert!(
        backup_value.get("auth").is_none(),
        "managed official auth must remain live-only instead of freezing account A in backup"
    );
    assert!(
        !backup.original_config.contains("cli-access-a1")
            && !backup.original_config.contains("cli-refresh-a1")
            && !backup.original_config.contains("cli-id-a1"),
        "the restore backup must not contain account A's rotated auth generation"
    );
    assert_eq!(
        db.get_current_provider("codex")
            .expect("read DB current provider")
            .as_deref(),
        Some(managed_b.id.as_str())
    );
}

#[tokio::test]
#[serial]
async fn codex_half_takeover_hot_switch_to_managed_records_marker() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
    service
        .codex_oauth_manager
        .add_test_account_with_user_identity("acct-managed", "managed-access", "managed-user")
        .await
        .expect("seed managed account");

    let previous = Provider::with_id(
        "previous".to_string(),
        "Previous".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "previous-key" },
            "config": "model_provider = \"previous\"\n"
        }),
        None,
    );
    let mut managed = Provider::with_id(
        "managed-official".to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
        None,
    );
    managed.category = Some("official".to_string());
    managed.meta = Some(ProviderMeta {
        auth_binding: Some(AuthBinding {
            source: AuthBindingSource::ManagedAccount,
            auth_provider: Some("codex_oauth".to_string()),
            account_id: Some("acct-managed".to_string()),
        }),
        ..Default::default()
    });
    db.save_provider("codex", &previous)
        .expect("save previous provider");
    db.save_provider("codex", &managed)
        .expect("save managed provider");
    db.set_current_provider("codex", &previous.id)
        .expect("set previous current");
    crate::settings::set_current_provider(&AppType::Codex, Some(&previous.id))
        .expect("set local current");
    db.save_live_backup(
        "codex",
        &serde_json::to_string(&previous.settings_config).expect("serialize backup"),
    )
    .await
    .expect("seed backup without live takeover marker");

    service
        .hot_switch_provider("codex", &managed.id)
        .await
        .expect("hot switch half-takeover to managed official");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read managed auth");
    assert!(
        crate::codex_config::codex_auth_matches_recorded_managed_oauth(&live_auth, "acct-managed")
            .expect("check managed marker"),
        "semi-takeover managed write must record the ownership marker"
    );
}

#[tokio::test]
#[serial]
async fn codex_set_takeover_for_app_preserves_oauth_auth_json_when_preserve_enabled() {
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

    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("enable Codex takeover");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read live auth");
    assert_eq!(
        live_auth, oauth_auth,
        "the public takeover command path must not rewrite auth.json when preservation is enabled"
    );

    service
        .set_takeover_for_app("codex", false)
        .await
        .expect("disable Codex takeover");
    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");
}

#[tokio::test]
#[serial]
async fn codex_takeover_enabled_commit_failure_restores_native_live_bundle() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    service
        .codex_oauth_manager
        .add_test_account_with_user_identity("acct-managed", "managed-access", "managed-user")
        .await
        .expect("seed managed account");

    let native_auth = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": "native-id",
            "access_token": "native-access",
            "refresh_token": "native-refresh",
            "account_id": "acct-native"
        },
        "last_refresh": "2026-01-01T00:00:00Z"
    });
    let native_config = "model = \"gpt-5.4\"\n";
    crate::codex_config::write_codex_live_atomic(&native_auth, Some(native_config))
        .expect("seed native live bundle");

    let mut provider = Provider::with_id(
        "managed-official".to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": native_config }),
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
        .expect("save managed official");
    db.set_current_provider("codex", &provider.id)
        .expect("set DB current");
    crate::settings::set_current_provider(&AppType::Codex, Some(&provider.id))
        .expect("set local current");

    {
        let conn = db.conn.lock().expect("lock database");
        conn.execute_batch(
            "CREATE TRIGGER reject_codex_takeover_enabled_commit
                 BEFORE UPDATE OF enabled ON proxy_config
                 WHEN NEW.app_type = 'codex' AND NEW.enabled = 1
                 BEGIN
                   SELECT RAISE(ABORT, 'forced Codex takeover enabled failure');
                 END;",
        )
        .expect("install enabled failure trigger");
    }

    let error = service
        .set_takeover_for_app("codex", true)
        .await
        .expect_err("enabled DB failure must abort takeover");
    service.stop().await.expect("stop test proxy");

    assert!(
        error
            .to_string()
            .contains("forced Codex takeover enabled failure"),
        "surface DB failure: {error}"
    );
    let restored = service
        .read_codex_live()
        .expect("read restored live bundle");
    assert_eq!(restored.get("auth"), Some(&native_auth));
    assert_eq!(
        restored.get("config").and_then(Value::as_str),
        Some(native_config)
    );
    assert!(
        db.get_live_backup("codex")
            .await
            .expect("read backup")
            .is_none(),
        "successful in-memory rollback should clean the takeover backup"
    );
    assert!(
        !db.get_proxy_config_for_app("codex")
            .await
            .expect("read Codex proxy config")
            .enabled
    );
}

#[tokio::test]
#[serial]
async fn codex_takeover_preserves_native_auth_even_when_legacy_toggle_is_disabled() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    crate::settings::update_settings(crate::settings::AppSettings {
        preserve_codex_official_auth_on_switch: false,
        ..Default::default()
    })
    .expect("disable Codex official auth preservation");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());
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
    provider.category = Some("cn_official".to_string());
    db.save_provider("codex", &provider)
        .expect("save DeepSeek provider");
    db.set_current_provider("codex", "deepseek")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Codex, Some("deepseek"))
        .expect("set local current provider");

    service
        .takeover_live_config_strict(&AppType::Codex)
        .await
        .expect("take over Codex live config");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read live auth");
    assert_eq!(
        live_auth, oauth_auth,
        "takeover must preserve native OAuth independently of the legacy toggle"
    );

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        live_config.contains(PROXY_TOKEN_PLACEHOLDER),
        "third-party takeover should carry its local placeholder in config.toml"
    );

    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");
}

#[test]
#[serial]
fn codex_takeover_stamps_requires_openai_auth_false_when_auth_json_absent() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    // Preservation off: the direct switch that preceded takeover already
    // deleted auth.json (see plan_codex_live_write).
    crate::settings::update_settings(crate::settings::AppSettings {
        preserve_codex_official_auth_on_switch: false,
        ..Default::default()
    })
    .expect("disable Codex official auth preservation");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    assert!(!crate::codex_config::get_codex_auth_path().exists());

    // Stored cards carry `requires_openai_auth = true` from the pre-0.149
    // presets; the takeover projection must not replay it onto a login-less
    // auth.json or Codex traps the TUI in the login screen.
    let mut provider = Provider::with_id(
        "kimi".to_string(),
        "Kimi".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "kimi-key" },
            "config": r#"model_provider = "kimi"
model = "kimi-k2"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
requires_openai_auth = true
"#
        }),
        None,
    );
    provider.category = Some("custom".to_string());

    let mut takeover_settings = provider.settings_config.clone();
    ProxyService::apply_codex_takeover_fields_for_provider(
        &mut takeover_settings,
        "http://127.0.0.1:15721/v1",
        &provider,
    )
    .expect("apply takeover fields");
    service
        .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
        .expect("write takeover live config");

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        live_config.contains("requires_openai_auth = false"),
        "no login on disk: the stored `true` must be stamped false; got:\n{live_config}"
    );
    assert!(
        live_config.contains(&format!(
            "experimental_bearer_token = \"{PROXY_TOKEN_PLACEHOLDER}\""
        )),
        "placeholder must still ride as the provider token; got:\n{live_config}"
    );
    assert!(live_config.contains("base_url = \"http://127.0.0.1:15721/v1\""));
    assert!(
        !crate::codex_config::get_codex_auth_path().exists(),
        "takeover must not create auth.json"
    );

    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");
}

#[test]
#[serial]
fn codex_takeover_stamps_requires_openai_auth_true_when_login_present() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    let oauth_auth = json!({
        "auth_mode": "chatgpt",
        "tokens": {
            "id_token": "oauth-id",
            "access_token": "oauth-access",
            "refresh_token": "oauth-refresh"
        }
    });
    crate::codex_config::write_codex_live_atomic(
        &oauth_auth,
        Some(
            r#"model_provider = "openai"
model = "gpt-5-codex"
"#,
        ),
    )
    .expect("seed live OAuth auth");

    // The card omits the flag: with a login on disk it is stamped true so
    // Codex keeps showing the account and refreshing the preserved tokens
    // (the placeholder bearer token still short-circuits request auth).
    let mut provider = Provider::with_id(
        "kimi".to_string(),
        "Kimi".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "kimi-key" },
            "config": r#"model_provider = "kimi"
model = "kimi-k2"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
"#
        }),
        None,
    );
    provider.category = Some("custom".to_string());

    let mut takeover_settings = provider.settings_config.clone();
    ProxyService::apply_codex_takeover_fields_for_provider(
        &mut takeover_settings,
        "http://127.0.0.1:15721/v1",
        &provider,
    )
    .expect("apply takeover fields");
    service
        .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
        .expect("write takeover live config");

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        live_config.contains("requires_openai_auth = true"),
        "login on disk: the flag must be stamped true; got:\n{live_config}"
    );
    assert!(live_config.contains(&format!(
        "experimental_bearer_token = \"{PROXY_TOKEN_PLACEHOLDER}\""
    )));

    let auth_after: Value = serde_json::from_str(
        &std::fs::read_to_string(crate::codex_config::get_codex_auth_path())
            .expect("read auth.json"),
    )
    .expect("parse auth.json");
    assert_eq!(
        auth_after, oauth_auth,
        "takeover must leave the OAuth login untouched"
    );
}

#[test]
#[serial]
fn codex_takeover_does_not_stamp_true_over_bedrock_only_auth_json() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    // Bedrock credentials are a login for the Bedrock provider only: on
    // any requires_openai_auth provider Codex's account probe returns
    // UnsupportedBedrockApiKeyAuth and the TUI fails to start.
    let bedrock_auth = json!({ "bedrock_api_key": "bedrock-key" });
    crate::codex_config::write_codex_live_atomic(
        &bedrock_auth,
        Some("model_provider = \"amazon-bedrock\"\nmodel = \"claude\"\n"),
    )
    .expect("seed bedrock auth");

    let mut provider = Provider::with_id(
        "kimi".to_string(),
        "Kimi".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "kimi-key" },
            "config": r#"model_provider = "kimi"
model = "kimi-k2"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
"#
        }),
        None,
    );
    provider.category = Some("custom".to_string());

    let mut takeover_settings = provider.settings_config.clone();
    ProxyService::apply_codex_takeover_fields_for_provider(
        &mut takeover_settings,
        "http://127.0.0.1:15721/v1",
        &provider,
    )
    .expect("apply takeover fields");
    service
        .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
        .expect("write takeover live config");

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        !live_config.contains("requires_openai_auth = true"),
        "bedrock-only auth.json must never be promoted to an OpenAI login; got:\n{live_config}"
    );
    assert!(live_config.contains("requires_openai_auth = false"));
    let auth_after: Value = serde_json::from_str(
        &std::fs::read_to_string(crate::codex_config::get_codex_auth_path())
            .expect("read auth.json"),
    )
    .expect("parse auth.json");
    assert_eq!(
        auth_after, bedrock_auth,
        "takeover must leave auth.json untouched"
    );
}

#[test]
#[serial]
fn codex_takeover_keeps_stored_flag_when_auth_store_is_keyring_backed() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    assert!(!crate::codex_config::get_codex_auth_path().exists());

    // Codex deletes auth.json after saving to the keyring, so an absent
    // file says nothing about login state under these store modes: the
    // stored `true` must survive instead of being rewritten to false
    // (which would hide a valid keyring login).
    for mode in ["keyring", "auto"] {
        let mut provider = Provider::with_id(
            "kimi".to_string(),
            "Kimi".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "kimi-key" },
                "config": format!(
                    r#"model_provider = "kimi"
model = "kimi-k2"
cli_auth_credentials_store = "{mode}"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
requires_openai_auth = true
"#
                )
            }),
            None,
        );
        provider.category = Some("custom".to_string());

        let mut takeover_settings = provider.settings_config.clone();
        ProxyService::apply_codex_takeover_fields_for_provider(
            &mut takeover_settings,
            "http://127.0.0.1:15721/v1",
            &provider,
        )
        .expect("apply takeover fields");
        service
            .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
            .expect("write takeover live config");

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains("requires_openai_auth = true"),
            "store mode {mode}: stored flag must be left alone; got:\n{live_config}"
        );
        assert!(
            live_config.contains(&format!("cli_auth_credentials_store = \"{mode}\"")),
            "store mode key must survive projection; got:\n{live_config}"
        );
        assert!(!crate::codex_config::get_codex_auth_path().exists());
    }
}

#[test]
#[serial]
fn codex_takeover_stamps_false_when_bedrock_outranks_stale_openai_key() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    // AuthDotJson::resolved_mode ranks bedrock_api_key above
    // OPENAI_API_KEY, so Codex loads this as Bedrock auth; a stamped
    // `true` would make account_state() fail with
    // UnsupportedBedrockApiKeyAuth.
    let mixed_auth = json!({
        "OPENAI_API_KEY": "sk-stale",
        "bedrock_api_key": "bedrock-key"
    });
    crate::codex_config::write_codex_live_atomic(
        &mixed_auth,
        Some("model_provider = \"amazon-bedrock\"\nmodel = \"claude\"\n"),
    )
    .expect("seed mixed auth");

    let mut provider = Provider::with_id(
        "kimi".to_string(),
        "Kimi".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "kimi-key" },
            "config": r#"model_provider = "kimi"
model = "kimi-k2"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
requires_openai_auth = true
"#
        }),
        None,
    );
    provider.category = Some("custom".to_string());

    let mut takeover_settings = provider.settings_config.clone();
    ProxyService::apply_codex_takeover_fields_for_provider(
        &mut takeover_settings,
        "http://127.0.0.1:15721/v1",
        &provider,
    )
    .expect("apply takeover fields");
    service
        .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
        .expect("write takeover live config");

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        live_config.contains("requires_openai_auth = false"),
        "bedrock outranks the stale key: the stored `true` must be stamped false; got:\n{live_config}"
    );
    let auth_after: Value = serde_json::from_str(
        &std::fs::read_to_string(crate::codex_config::get_codex_auth_path())
            .expect("read auth.json"),
    )
    .expect("parse auth.json");
    assert_eq!(
        auth_after, mixed_auth,
        "takeover must leave auth.json untouched"
    );
}

#[test]
#[serial]
fn codex_takeover_keeps_stored_flag_under_auto_even_when_file_holds_login() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    // Under `auto` the keyring is consulted first and the file is only a
    // fallback: a keyring entry (say Bedrock) would shadow this login, so
    // the file alone cannot justify forcing the flag to true.
    let file_login = json!({
        "auth_mode": "chatgpt",
        "tokens": {
            "id_token": "oauth-id",
            "access_token": "oauth-access",
            "refresh_token": "oauth-refresh"
        }
    });
    crate::codex_config::write_codex_live_atomic(
        &file_login,
        Some("model_provider = \"openai\"\nmodel = \"gpt-5-codex\"\n"),
    )
    .expect("seed file login");

    let mut provider = Provider::with_id(
        "kimi".to_string(),
        "Kimi".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "kimi-key" },
            "config": r#"model_provider = "kimi"
model = "kimi-k2"
cli_auth_credentials_store = "auto"

[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
requires_openai_auth = false
"#
        }),
        None,
    );
    provider.category = Some("custom".to_string());

    let mut takeover_settings = provider.settings_config.clone();
    ProxyService::apply_codex_takeover_fields_for_provider(
        &mut takeover_settings,
        "http://127.0.0.1:15721/v1",
        &provider,
    )
    .expect("apply takeover fields");
    service
        .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
        .expect("write takeover live config");

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        live_config.contains("requires_openai_auth = false"),
        "auto store: the stored flag must be left alone, not forced true by the fallback file; got:\n{live_config}"
    );
    assert!(!live_config.contains("requires_openai_auth = true"));
    let auth_after: Value = serde_json::from_str(
        &std::fs::read_to_string(crate::codex_config::get_codex_auth_path())
            .expect("read auth.json"),
    )
    .expect("parse auth.json");
    assert_eq!(
        auth_after, file_login,
        "takeover must leave auth.json untouched"
    );
}

#[test]
#[serial]
fn codex_takeover_tolerates_corrupt_auth_json_for_every_store_mode() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    let auth_path = crate::codex_config::get_codex_auth_path();
    std::fs::create_dir_all(auth_path.parent().expect("codex dir")).expect("mkdir");
    // A leftover file Codex itself cannot parse. Keyring/ephemeral stores
    // never open it, and the file store treats the failed load as "no
    // stored auth"; in no case may it fail the takeover write.
    std::fs::write(&auth_path, "{").expect("seed corrupt auth.json");

    // (store line, expected flag after projection)
    let cases = [
        (
            "cli_auth_credentials_store = \"keyring\"\n",
            "requires_openai_auth = true",
        ),
        (
            "cli_auth_credentials_store = \"auto\"\n",
            "requires_openai_auth = true",
        ),
        (
            "cli_auth_credentials_store = \"ephemeral\"\n",
            "requires_openai_auth = false",
        ),
        ("", "requires_openai_auth = false"),
    ];
    for (store_line, expected) in cases {
        let mut provider = Provider::with_id(
            "kimi".to_string(),
            "Kimi".to_string(),
            json!({
                "auth": { "OPENAI_API_KEY": "kimi-key" },
                "config": format!(
                    r#"model_provider = "kimi"
model = "kimi-k2"
{store_line}
[model_providers.kimi]
name = "Kimi"
base_url = "https://api.moonshot.cn/v1"
wire_api = "responses"
requires_openai_auth = true
"#
                )
            }),
            None,
        );
        provider.category = Some("custom".to_string());

        let mut takeover_settings = provider.settings_config.clone();
        ProxyService::apply_codex_takeover_fields_for_provider(
            &mut takeover_settings,
            "http://127.0.0.1:15721/v1",
            &provider,
        )
        .expect("apply takeover fields");
        service
            .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
            .unwrap_or_else(|error| {
                panic!("store {store_line:?}: corrupt auth.json must not fail the write: {error}")
            });

        let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
            .expect("read live config");
        assert!(
            live_config.contains(expected),
            "store {store_line:?}: expected `{expected}`; got:\n{live_config}"
        );
        assert_eq!(
            std::fs::read_to_string(&auth_path).expect("read auth.json"),
            "{",
            "takeover must leave the corrupt file untouched"
        );
    }
}

#[test]
#[serial]
fn codex_takeover_never_raises_flag_on_proxy_injected_oauth_card_with_login_on_disk() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db);
    // A preserved ChatGPT login is on disk (file store), which would
    // stamp an ordinary third-party card to `true`.
    let oauth_auth = json!({
        "auth_mode": "chatgpt",
        "tokens": {
            "id_token": "oauth-id",
            "access_token": "oauth-access",
            "refresh_token": "oauth-refresh"
        }
    });
    crate::codex_config::write_codex_live_atomic(
        &oauth_auth,
        Some("model_provider = \"openai\"\nmodel = \"gpt-5-codex\"\n"),
    )
    .expect("seed live OAuth auth");

    // Preset snapshot of a proxy-injected OAuth card still carrying the
    // pre-0.149 `true`; the effective builder neutralizes it to `false`
    // before the takeover writer ever sees it.
    let stored = r#"model_provider = "xai"
model = "grok-4"

[model_providers.xai]
name = "xAI"
base_url = "https://api.x.ai/v1"
wire_api = "responses"
requires_openai_auth = true
"#;
    let neutralized =
        crate::codex_config::neutralize_codex_official_auth_fallback_for_proxy_oauth(stored)
            .expect("legacy true is neutralized");
    let mut provider = Provider::with_id(
        "xai".to_string(),
        "xAI".to_string(),
        json!({ "auth": {}, "config": neutralized }),
        None,
    );
    provider.category = Some("custom".to_string());
    provider.meta = Some(ProviderMeta {
        provider_type: Some("xai_oauth".to_string()),
        ..Default::default()
    });
    assert!(provider.uses_proxy_injected_oauth());

    let mut takeover_settings = provider.settings_config.clone();
    ProxyService::apply_codex_takeover_fields_for_provider(
        &mut takeover_settings,
        "http://127.0.0.1:15721/v1",
        &provider,
    )
    .expect("apply takeover fields");
    service
        .write_codex_takeover_live_for_provider(&takeover_settings, Some(&provider))
        .expect("write takeover live config");

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        live_config.contains("requires_openai_auth = false"),
        "proxy-injected OAuth card must keep its neutralized flag; got:\n{live_config}"
    );
    assert!(
        !live_config.contains("requires_openai_auth = true"),
        "a login on disk must not raise the flag on a keyless OAuth card; got:\n{live_config}"
    );
    assert!(
        live_config.contains(&format!(
            "experimental_bearer_token = \"{PROXY_TOKEN_PLACEHOLDER}\""
        )),
        "placeholder must still ride as the provider token; got:\n{live_config}"
    );
    let auth_after: Value = serde_json::from_str(
        &std::fs::read_to_string(crate::codex_config::get_codex_auth_path())
            .expect("read auth.json"),
    )
    .expect("parse auth.json");
    assert_eq!(
        auth_after, oauth_auth,
        "takeover must leave the login untouched"
    );
}

#[test]
fn codex_takeover_without_provider_selects_a_local_authenticated_route() {
    for input in [
        "",
        "model = \"gpt-5\"\nbase_url = \"https://old.example/v1\"\n",
        "model_providers = { cc-switch = { name = \"Existing\", base_url = \"https://keep.example/v1\" } }\n",
    ] {
        let url = "http://127.0.0.1:15721/v1";
        let projected = ProxyService::apply_codex_proxy_toml_config_for_provider(input, url, None).unwrap();
        let auth = json!({"OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER});
        let live = crate::codex_config::prepare_codex_provider_live_config(&auth, &projected).unwrap();
        println!("takeover_fixture={}", serde_json::to_string(&live).unwrap());
        let doc: toml::Value = toml::from_str(&live).unwrap();
        let id = doc["model_provider"].as_str().expect("explicit provider");
        assert_ne!(id, "openai");
        let table = &doc["model_providers"][id];
        assert_eq!(table["base_url"].as_str(), Some(url));
        assert_eq!(table["wire_api"].as_str(), Some("responses"));
        assert_eq!(table["experimental_bearer_token"].as_str(), Some(PROXY_TOKEN_PLACEHOLDER));
        if input.contains("Existing") {
            assert_eq!(doc["model_providers"]["cc-switch"]["base_url"].as_str(), Some("https://keep.example/v1"));
        }
        let repeated = ProxyService::apply_codex_proxy_toml_config_for_provider(&live, url, None).unwrap();
        let repeated = crate::codex_config::prepare_codex_provider_live_config(&auth, &repeated).unwrap();
        assert_eq!(toml::from_str::<toml::Value>(&repeated).unwrap(), doc);
    }
}

#[tokio::test]
#[serial]
async fn codex_takeover_switch_to_managed_official_replaces_native_account() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    db.update_proxy_config(ProxyConfig {
        listen_port: 15_721,
        ..Default::default()
    })
    .await
    .expect("set proxy port");
    let service = ProxyService::new(db);
    service
        .codex_oauth_manager
        .add_test_account_with_user_identity("acct-managed", "managed-access", "managed-user")
        .await
        .expect("seed managed account");

    let native_auth = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": "native-id",
            "access_token": "native-access",
            "refresh_token": "native-refresh",
            "account_id": "acct-native"
        },
        "last_refresh": "2026-01-01T00:00:00Z"
    });
    crate::codex_config::write_codex_live_atomic(&native_auth, Some("model = \"gpt-5.4\"\n"))
        .expect("seed native auth");

    let mut provider = Provider::with_id(
        "managed-official".to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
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
        .sync_codex_live_from_provider_while_proxy_active(&provider)
        .await
        .expect("sync managed official takeover");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read managed live auth");
    assert_eq!(
        live_auth
            .pointer("/tokens/account_id")
            .and_then(Value::as_str),
        Some("acct-managed")
    );
    assert_eq!(
        live_auth
            .pointer("/tokens/access_token")
            .and_then(Value::as_str),
        Some("managed-access")
    );
    assert!(
        crate::codex_config::codex_auth_matches_recorded_managed_oauth(&live_auth, "acct-managed")
            .expect("read managed marker"),
        "takeover write must record ownership of the managed auth"
    );
}

#[tokio::test]
#[serial]
async fn codex_takeover_unbound_official_preserves_native_account() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    db.update_proxy_config(ProxyConfig {
        listen_port: 15_721,
        ..Default::default()
    })
    .await
    .expect("set proxy port");
    let service = ProxyService::new(db);
    let native_auth = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": "native-id",
            "access_token": "native-access",
            "refresh_token": "native-refresh",
            "account_id": "acct-native"
        },
        "last_refresh": "2026-01-01T00:00:00Z"
    });
    crate::codex_config::write_codex_live_atomic(&native_auth, Some("model = \"gpt-5.4\"\n"))
        .expect("seed native auth");

    let mut provider = Provider::with_id(
        crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
        None,
    );
    provider.category = Some("official".to_string());

    service
        .sync_codex_live_from_provider_while_proxy_active(&provider)
        .await
        .expect("sync unbound official takeover");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read native live auth");
    assert_eq!(live_auth, native_auth);
}

#[tokio::test]
#[serial]
async fn hot_switch_codex_chat_provider_updates_live_provider_display() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let service = ProxyService::new(db.clone());

    let provider_a = Provider::with_id(
        "a".to_string(),
        "Responses".to_string(),
        json!({
            "auth": {
                "OPENAI_API_KEY": "responses-key"
            },
            "config": r#"model_provider = "stable"
model = "responses-model"

[model_providers.stable]
name = "Stable"
base_url = "https://responses.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#
        }),
        None,
    );
    let mut provider_b = Provider::with_id(
        "b".to_string(),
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
requires_openai_auth = true
"#
        }),
        None,
    );
    provider_b.meta = Some(ProviderMeta {
        api_format: Some("openai_chat".to_string()),
        ..Default::default()
    });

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
            "config": r#"model_provider = "stable"
model = "responses-model"

[model_providers.stable]
name = "Stable"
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

    let live = service.read_codex_live().expect("read Codex live config");
    let live_config = live
        .get("config")
        .and_then(|v| v.as_str())
        .expect("live config string");
    let parsed_live: toml::Value = toml::from_str(live_config).expect("parse live config");

    assert_eq!(
        parsed_live.get("model_provider").and_then(|v| v.as_str()),
        Some("deepseek")
    );
    assert_eq!(
        parsed_live
            .get("model_providers")
            .and_then(|v| v.get("deepseek"))
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str()),
        Some("DeepSeek")
    );
    assert_eq!(
        parsed_live
            .get("model_providers")
            .and_then(|v| v.get("deepseek"))
            .and_then(|v| v.get("base_url"))
            .and_then(|v| v.as_str()),
        Some("http://127.0.0.1:15721/v1")
    );
    assert_eq!(
        parsed_live.get("model").and_then(|v| v.as_str()),
        Some("deepseek-v4-flash")
    );
    assert_eq!(
        live.get("auth")
            .and_then(|auth| auth.get("OPENAI_API_KEY"))
            .and_then(|v| v.as_str()),
        Some(PROXY_TOKEN_PLACEHOLDER)
    );
}

#[tokio::test]
#[serial]
async fn codex_active_takeover_hot_switch_failure_restores_native_official_auth() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    service
        .codex_oauth_manager
        .add_test_account_with_user_identity("acct-managed-b", "managed-access-b", "user-b")
        .await
        .expect("seed managed account B");

    let native_auth = json!({
        "auth_mode": "chatgpt",
        "OPENAI_API_KEY": null,
        "tokens": {
            "id_token": "native-id",
            "access_token": "native-access",
            "refresh_token": "native-refresh",
            "account_id": "acct-native"
        },
        "last_refresh": "2026-01-01T00:00:00Z"
    });
    crate::codex_config::write_codex_live_atomic(&native_auth, Some("model = \"gpt-5.4\"\n"))
        .expect("seed native official live");

    let mut official = Provider::with_id(
        crate::database::CODEX_OFFICIAL_PROVIDER_ID.to_string(),
        "OpenAI Official".to_string(),
        json!({ "auth": {}, "config": "model = \"gpt-5.4\"\n" }),
        None,
    );
    official.category = Some("official".to_string());
    db.save_provider("codex", &official)
        .expect("save unbound official");
    db.set_current_provider("codex", &official.id)
        .expect("set DB current");
    crate::settings::set_current_provider(&AppType::Codex, Some(&official.id))
        .expect("set local current");

    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("enable unbound official takeover");
    let backup_before = db
        .get_live_backup("codex")
        .await
        .expect("read original backup")
        .expect("backup exists");
    let live_before = crate::codex_config::CodexLiveStateSnapshot::capture()
        .expect("capture native takeover live");

    official.meta = Some(ProviderMeta {
        auth_binding: Some(AuthBinding {
            source: AuthBindingSource::ManagedAccount,
            auth_provider: Some("codex_oauth".to_string()),
            account_id: Some("acct-managed-b".to_string()),
        }),
        ..Default::default()
    });
    db.save_provider("codex", &official)
        .expect("persist managed target before hot-switch projection");
    {
        let conn = db.conn.lock().expect("lock database");
        conn.execute_batch(
            "CREATE TRIGGER reject_managed_official_current_commit
                 BEFORE UPDATE OF is_current ON providers
                 WHEN NEW.app_type = 'codex'
                 BEGIN
                   SELECT RAISE(ABORT, 'forced managed official current failure');
                 END;",
        )
        .expect("install current failure trigger");
    }

    let error = service
        .hot_switch_provider("codex", &official.id)
        .await
        .expect_err("current commit failure should abort hot-switch");
    service.stop().await.expect("stop test proxy");

    assert!(error
        .to_string()
        .contains("forced managed official current failure"));
    assert_eq!(
        db.get_live_backup("codex")
            .await
            .expect("read rolled-back backup")
            .expect("backup remains")
            .original_config,
        backup_before.original_config
    );
    assert_eq!(
        crate::codex_config::CodexLiveStateSnapshot::capture()
            .expect("capture rolled-back takeover live"),
        live_before,
        "failed projection must restore native auth/config/catalog/marker exactly"
    );
    assert_eq!(
        db.get_current_provider("codex")
            .expect("read DB current")
            .as_deref(),
        Some(official.id.as_str())
    );
}
