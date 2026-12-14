use super::*;

pub(super) fn assert_env_str(env: &Map<String, Value>, key: &str, expected: Option<&str>) {
    assert_eq!(env.get(key).and_then(|value| value.as_str()), expected);
}

pub(super) async fn use_ephemeral_proxy_port(db: &Arc<Database>) {
    let mut proxy_config = db.get_proxy_config().await.expect("get test proxy config");
    proxy_config.listen_port = 0;
    db.update_proxy_config(proxy_config)
        .await
        .expect("set test proxy config to an ephemeral port");
}

pub(super) async fn running_codex_base_url(service: &ProxyService) -> String {
    let status = service.get_status().await.expect("get proxy status");
    format!("http://127.0.0.1:{}/v1", status.port)
}

pub(super) fn seed_codex_model_template() {
    let codex_dir = crate::codex_config::get_codex_config_dir();
    std::fs::create_dir_all(&codex_dir).expect("create codex dir");
    std::fs::write(
        codex_dir.join("models_cache.json"),
        serde_json::to_string(&serde_json::json!({
            "models": [{
                "slug": "gpt-5.5",
                "display_name": "GPT-5.5",
                "model_messages": { "instructions_template": "t" },
                "additional_speed_tiers": [],
                "context_window": 128000
            }]
        }))
        .expect("serialize models_cache"),
    )
    .expect("write models_cache.json");
}

#[test]
fn managed_account_claude_takeover_uses_api_key_placeholder() {
    let mut provider = Provider::with_id(
        "copilot".to_string(),
        "GitHub Copilot".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com",
                "ANTHROPIC_MODEL": "claude-haiku-4.5"
            }
        }),
        None,
    );
    provider.meta = Some(ProviderMeta {
        provider_type: Some("github_copilot".to_string()),
        ..Default::default()
    });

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
    assert_eq!(
        env.get("ANTHROPIC_API_KEY")
            .and_then(|value| value.as_str()),
        Some(PROXY_TOKEN_PLACEHOLDER)
    );
    assert!(
        env.get("ANTHROPIC_AUTH_TOKEN").is_none(),
        "managed OAuth providers should avoid Claude Auth Token login semantics"
    );
}

#[test]
fn managed_account_claude_takeover_sources_copilot_models_from_provider() {
    let mut provider = Provider::with_id(
        "copilot".to_string(),
        "GitHub Copilot".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com",
                "ANTHROPIC_MODEL": "claude-sonnet-4.6",
                "ANTHROPIC_DEFAULT_HAIKU_MODEL": "claude-haiku-4.5",
                "ANTHROPIC_DEFAULT_SONNET_MODEL": "claude-sonnet-4.6",
                "ANTHROPIC_DEFAULT_OPUS_MODEL": "claude-sonnet-4.6",
                "CLAUDE_CODE_SUBAGENT_MODEL": "claude-sonnet-4.6[1M]"
            }
        }),
        None,
    );
    provider.meta = Some(ProviderMeta {
        provider_type: Some("github_copilot".to_string()),
        ..Default::default()
    });

    let mut live_config = json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://stale.example.com",
            "ANTHROPIC_API_KEY": "stale-key",
            "ANTHROPIC_MODEL": "stale-model",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL": "stale-haiku",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME": "Stale Haiku",
            "ANTHROPIC_DEFAULT_SONNET_MODEL": "stale-sonnet",
            "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME": "Stale Sonnet",
            "ANTHROPIC_DEFAULT_OPUS_MODEL": "stale-opus",
            "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME": "Stale Opus",
            "CLAUDE_CODE_SUBAGENT_MODEL": "stale-subagent"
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
        Some("claude-haiku-4.5"),
    );
    assert_env_str(
        env,
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        Some("claude-sonnet-4-6"),
    );
    assert_env_str(
        env,
        "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
        Some("claude-sonnet-4.6"),
    );
    assert_env_str(env, "ANTHROPIC_DEFAULT_OPUS_MODEL", Some("claude-opus-4-8"));
    assert_env_str(
        env,
        "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
        Some("claude-sonnet-4.6"),
    );
    assert_env_str(
        env,
        "CLAUDE_CODE_SUBAGENT_MODEL",
        Some("claude-sonnet-4.6[1M]"),
    );
    assert_env_str(env, "ANTHROPIC_API_KEY", Some(PROXY_TOKEN_PLACEHOLDER));
    assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", None);
}

#[test]
fn managed_account_claude_takeover_removes_stale_subagent_model_when_provider_omits_it() {
    let mut provider = Provider::with_id(
        "codex".to_string(),
        "Codex".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://chatgpt.com/backend-api/codex",
                "ANTHROPIC_DEFAULT_SONNET_MODEL": "provider-sonnet"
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
            "ANTHROPIC_API_KEY": "stale-key",
            "CLAUDE_CODE_SUBAGENT_MODEL": "stale-subagent"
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
    assert_env_str(env, "CLAUDE_CODE_SUBAGENT_MODEL", None);
}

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
        Some("claude-sonnet-4-6"),
    );
    assert_env_str(env, "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME", Some("gpt-5.4"));
    assert_env_str(env, "ANTHROPIC_DEFAULT_OPUS_MODEL", Some("claude-opus-4-8"));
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

#[test]
fn managed_account_claude_takeover_copilot_removes_stale_auth_token() {
    let mut provider = Provider::with_id(
        "copilot".to_string(),
        "GitHub Copilot".to_string(),
        json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com"
            }
        }),
        None,
    );
    provider.meta = Some(ProviderMeta {
        provider_type: Some("github_copilot".to_string()),
        ..Default::default()
    });

    let mut live_config = json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://stale.example.com",
            "ANTHROPIC_AUTH_TOKEN": "stale-token"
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
    assert_env_str(env, "ANTHROPIC_API_KEY", Some(PROXY_TOKEN_PLACEHOLDER));
    assert_env_str(env, "ANTHROPIC_AUTH_TOKEN", None);
}

#[test]
fn normal_claude_takeover_without_token_keeps_auth_token_fallback() {
    let mut live_config = json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://api.example.com",
            "ANTHROPIC_MODEL": "claude-haiku-4.5"
        }
    });

    ProxyService::apply_claude_takeover_fields(&mut live_config, "http://127.0.0.1:15721");

    assert_eq!(
        live_config
            .get("env")
            .and_then(|env| env.get("ANTHROPIC_AUTH_TOKEN"))
            .and_then(|value| value.as_str()),
        Some(PROXY_TOKEN_PLACEHOLDER)
    );
    assert!(
        live_config
            .get("env")
            .and_then(|env| env.get("ANTHROPIC_API_KEY"))
            .is_none(),
        "non-managed providers should retain the legacy fallback behavior"
    );
}

#[tokio::test]
#[serial]
async fn takeover_with_ephemeral_port_writes_actual_live_url() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());

    let provider = Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        json!({
            "env": {
                "ANTHROPIC_API_KEY": "provider-key",
                "ANTHROPIC_BASE_URL": "https://api.anthropic.com"
            }
        }),
        None,
    );
    db.save_provider("claude", &provider)
        .expect("save provider");
    db.set_current_provider("claude", "p1")
        .expect("set db current provider");
    crate::settings::set_current_provider(&AppType::Claude, Some("p1"))
        .expect("set local current provider");
    service
        .write_claude_live(&json!({
            "env": {
                "ANTHROPIC_API_KEY": "live-key",
                "ANTHROPIC_BASE_URL": "https://api.anthropic.com"
            }
        }))
        .expect("seed claude live config");

    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("enable claude takeover");
    let port = service.get_status().await.expect("proxy status").port;
    assert_ne!(port, 0, "OS should assign a concrete port");

    let stored_config = db.get_proxy_config().await.expect("read proxy config");
    assert_eq!(
        stored_config.listen_port, port,
        "resolved dynamic port should be persisted for DB-only proxy URL paths"
    );

    let live = service.read_claude_live().expect("read taken-over live");
    let base_url = live
        .get("env")
        .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
        .and_then(|value| value.as_str())
        .expect("taken-over base url");
    assert_eq!(base_url, format!("http://127.0.0.1:{port}"));
    assert!(
        !base_url.contains(":0"),
        "takeover must never write an unresolved :0 port"
    );

    service
        .stop_with_restore()
        .await
        .expect("stop proxy and restore live config");
}

#[test]
#[serial]
fn codex_custom_provider_live_write_preserves_oauth_auth_json() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    crate::settings::update_settings(crate::settings::AppSettings {
        preserve_codex_official_auth_on_switch: true,
        ..Default::default()
    })
    .expect("enable Codex official auth preservation");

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
            r#"model_provider = "openai"
model = "gpt-5-codex"
"#,
        ),
    )
    .expect("seed live OAuth auth");

    let mut provider = Provider::with_id(
        "rightcode".to_string(),
        "RightCode".to_string(),
        json!({
            "auth": {
                "OPENAI_API_KEY": "rightcode-key"
            },
            "config": r#"model_provider = "rightcode"
model = "gpt-5-codex"

[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
"#
        }),
        None,
    );
    provider.category = Some("custom".to_string());
    let takeover_settings = json!({
        "auth": {
            "OPENAI_API_KEY": PROXY_TOKEN_PLACEHOLDER
        },
        "config": r#"model_provider = "rightcode"
model = "gpt-5-codex"

[model_providers.rightcode]
name = "RightCode"
base_url = "http://127.0.0.1:15721/v1"
wire_api = "responses"
"#
    });

    service
        .write_codex_live_for_provider(&takeover_settings, Some(&provider))
        .expect("write provider-driven Codex live config");

    let live_auth: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path())
            .expect("read live auth");
    assert_eq!(
        live_auth, oauth_auth,
        "third-party Codex proxy writes must not overwrite ChatGPT OAuth login state"
    );

    let live_config = std::fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read live config");
    assert!(
        live_config.contains("experimental_bearer_token"),
        "proxy placeholder should move into config.toml instead of auth.json"
    );
    assert!(
        live_config.contains(PROXY_TOKEN_PLACEHOLDER),
        "live config should carry the proxy placeholder token"
    );

    crate::settings::update_settings(crate::settings::AppSettings::default())
        .expect("reset settings");
}

#[tokio::test]
#[serial]
async fn codex_takeover_preserves_oauth_auth_json_when_preserve_enabled() {
    let _home = TestHome::new();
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
    let _home = TestHome::new();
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
    let _home = TestHome::new();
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
    assert!(
        crate::codex_config::extract_codex_experimental_bearer_token(&official_live).is_none(),
        "official route must not carry a bearer placeholder"
    );
    let official_doc: toml::Value = toml::from_str(&official_live).expect("official toml");
    assert_eq!(
        official_doc["model_providers"]["cc-switch-official"]["http_headers"]["x-cc-switch-token"]
            .as_str(),
        Some(service.proxy_caller_token().as_str()),
        "official route must send the caller token in its own header"
    );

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
    assert!(crate::codex_config::extract_codex_experimental_bearer_token(&official_live).is_none());

    service
        .set_takeover_for_app("codex", false)
        .await
        .expect("disable takeover");
    assert_eq!(read_auth(), oauth_auth);
}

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
async fn codex_backup_rebuild_uses_live_auth_when_backup_is_missing() {
    let _home = TestHome::new();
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
        .update_live_backup_from_provider_inner("codex", &official)
        .await
        .expect("rebuild backup");
    let backup = db
        .get_live_backup("codex")
        .await
        .expect("read backup")
        .expect("backup exists");
    let value: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
    assert_eq!(value["auth"]["OPENAI_API_KEY"], "sk-real");
}

#[test]
#[serial]
fn codex_empty_restore_snapshot_does_not_delete_existing_auth_json() {
    let _home = TestHome::new();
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
    let _home = TestHome::new();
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

/// Per-app tuning plus the shared listen port, read straight from proxy_config.
pub(super) fn proxy_rows(db: &Database) -> Vec<(String, i64, i64, i64, i64, i64)> {
    let conn = db.conn.lock().expect("lock conn");
    let mut stmt = conn
        .prepare(
            "SELECT app_type, listen_port, max_retries, streaming_first_byte_timeout,
                    streaming_idle_timeout, non_streaming_timeout
             FROM proxy_config ORDER BY app_type",
        )
        .expect("prepare");
    stmt.query_map([], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
        ))
    })
    .expect("query")
    .collect::<Result<Vec<_>, _>>()
    .expect("rows")
}

#[tokio::test]
#[serial]
async fn quit_cleanup_and_ephemeral_port_keep_per_app_tuning() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    for (app, retries, first_byte, idle, non_streaming) in
        [("claude", 6, 90, 180, 600), ("codex", 2, 45, 100, 300)]
    {
        let mut config = db.get_proxy_config_for_app(app).await.expect("get config");
        config.max_retries = retries;
        config.streaming_first_byte_timeout = first_byte;
        config.streaming_idle_timeout = idle;
        config.non_streaming_timeout = non_streaming;
        db.update_proxy_config_for_app(config.into())
            .await
            .expect("save per-app tuning");
    }
    let tuning = |rows: &[(String, i64, i64, i64, i64, i64)]| {
        rows.iter()
            .map(|(app, _, a, b, c, d)| (app.clone(), *a, *b, *c, *d))
            .collect::<Vec<_>>()
    };
    let before = proxy_rows(&db);
    assert!(before.iter().all(|row| row.1 == 0));

    let provider = Provider::with_id(
        "relay".to_string(),
        "Relay".to_string(),
        json!({
            "auth": { "OPENAI_API_KEY": "sk-relay" },
            "config": "model_provider = \"relay\"\nmodel = \"gpt-5\"\n\n[model_providers.relay]\nname = \"relay\"\nbase_url = \"https://relay.example/v1\"\nwire_api = \"responses\"\n"
        }),
        None,
    );
    db.save_provider("codex", &provider).expect("save provider");
    db.set_current_provider("codex", "relay")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Codex, Some("relay"))
        .expect("set local current provider");
    crate::codex_config::write_codex_live_atomic(
        &provider.settings_config["auth"],
        provider.settings_config["config"].as_str(),
    )
    .expect("seed live Codex config");

    let service = ProxyService::new(db.clone());
    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("enable Codex takeover");

    // Starting with listen_port=0 only resolves the port, in every row.
    let started = proxy_rows(&db);
    let port = started[0].1;
    assert_ne!(port, 0, "ephemeral port must be persisted");
    assert!(started.iter().all(|row| row.1 == port));
    assert_eq!(tuning(&started), tuning(&before));

    service
        .stop_with_restore_keep_state()
        .await
        .expect("quit cleanup");

    let after = proxy_rows(&db);
    assert_eq!(
        tuning(&after),
        tuning(&before),
        "quit cleanup must not copy Claude's retries/timeouts onto other apps"
    );
}

fn live_caller_token(live: &Value) -> Option<String> {
    let env = live.get("env")?.as_object()?;
    env.values()
        .filter_map(Value::as_str)
        .find(|value| value.starts_with("PROXY_MANAGED_"))
        .map(str::to_string)
}

#[tokio::test]
#[serial]
async fn rotating_caller_token_rewrites_live_and_rejects_old_token() {
    use crate::proxy::test_harness::{MockUpstream, Reply};

    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let upstream = MockUpstream::always(Reply::json(
        200,
        r#"{"id":"msg_1","type":"message","role":"assistant","model":"claude-x","content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}"#,
    ))
    .await;

    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let provider = Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        json!({
            "env": {
                "ANTHROPIC_API_KEY": "provider-key",
                "ANTHROPIC_BASE_URL": upstream.url()
            }
        }),
        None,
    );
    db.save_provider("claude", &provider)
        .expect("save provider");
    db.set_current_provider("claude", "p1")
        .expect("set db current provider");
    crate::settings::set_current_provider(&AppType::Claude, Some("p1"))
        .expect("set local current provider");
    service
        .write_claude_live(&json!({
            "env": {
                "ANTHROPIC_API_KEY": "live-key",
                "ANTHROPIC_BASE_URL": "https://api.anthropic.com"
            }
        }))
        .expect("seed claude live config");
    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("enable claude takeover");
    let port = service.get_status().await.expect("proxy status").port;

    let old_token = service.caller_token().expect("caller token");
    let live = service.read_claude_live().expect("read live");
    assert_eq!(
        live_caller_token(&live).as_deref(),
        Some(old_token.as_str())
    );

    let new_token = service.rotate_caller_token().await.expect("rotate token");
    assert_ne!(new_token, old_token);
    let live = service.read_claude_live().expect("read rewritten live");
    assert_eq!(
        live_caller_token(&live).as_deref(),
        Some(new_token.as_str()),
        "the taken-over live file must carry the rotated token"
    );

    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("client");
    let send = |token: String| {
        client
            .post(format!("http://127.0.0.1:{port}/v1/messages"))
            .header("x-api-key", token)
            .header("anthropic-version", "2023-06-01")
            .json(&json!({
                "model": "claude-x",
                "max_tokens": 8,
                "messages": [{"role": "user", "content": "hi"}]
            }))
            .send()
    };
    let old = send(old_token).await.expect("request with old token");
    assert_eq!(old.status().as_u16(), 401);
    let new = send(new_token).await.expect("request with new token");
    assert_eq!(new.status().as_u16(), 200);

    service
        .stop_with_restore()
        .await
        .expect("stop proxy and restore live config");
}

#[tokio::test]
#[serial]
async fn circuit_breaker_stats_are_live_while_running_and_none_when_stopped() {
    use crate::proxy::test_harness::{MockUpstream, Reply};

    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let upstream = MockUpstream::always(Reply::json(
        200,
        r#"{"id":"msg_1","type":"message","role":"assistant","model":"claude-x","content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}"#,
    ))
    .await;
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let provider = Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        json!({ "env": { "ANTHROPIC_API_KEY": "k", "ANTHROPIC_BASE_URL": upstream.url() } }),
        None,
    );
    db.save_provider("claude", &provider)
        .expect("save provider");
    db.set_current_provider("claude", "p1")
        .expect("set current provider");

    assert!(service
        .get_circuit_breaker_stats("p1", "claude")
        .await
        .is_none());
    service.start().await.expect("start proxy");
    let port = service.get_status().await.expect("status").port;
    let token = service.caller_token().expect("token");
    let response = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!("http://127.0.0.1:{port}/v1/messages"))
        .header("x-api-key", token)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "claude-x",
            "max_tokens": 8,
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .expect("proxied request");
    assert_eq!(response.status().as_u16(), 200);

    let stats = service
        .get_circuit_breaker_stats("p1", "claude")
        .await
        .expect("stats for a provider that served traffic");
    assert_eq!(
        stats.state,
        crate::proxy::circuit_breaker::CircuitState::Closed
    );

    service.stop().await.expect("stop proxy");
    assert!(service
        .get_circuit_breaker_stats("p1", "claude")
        .await
        .is_none());
}
