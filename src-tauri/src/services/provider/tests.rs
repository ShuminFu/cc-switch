use super::universal::universal_child_id;
use super::*;
#[cfg(any(target_os = "macos", windows))]
use crate::claude_desktop_config::PROFILE_ID;
use crate::config::{get_claude_settings_path, read_json_file, write_json_file};
use crate::database::Database;
#[cfg(any(target_os = "macos", windows))]
use crate::provider::{ClaudeDesktopMode, ClaudeDesktopModelRoute};
use crate::provider::{ProviderMeta, UniversalProvider, UsageScript};
use crate::proxy::types::ProxyConfig;
use crate::store::AppState;
use serde_json::json;
use serial_test::serial;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use tempfile::TempDir;

struct TempHome {
    #[allow(dead_code)]
    dir: TempDir,
    original_home: Option<String>,
    #[cfg(windows)]
    original_local_app_data: Option<String>,
    original_userprofile: Option<String>,
    original_test_home: Option<String>,
}

impl TempHome {
    fn new() -> Self {
        let dir = TempDir::new().expect("failed to create temp home");
        let original_home = env::var("HOME").ok();
        #[cfg(windows)]
        let original_local_app_data = env::var("LOCALAPPDATA").ok();
        let original_userprofile = env::var("USERPROFILE").ok();
        let original_test_home = env::var("CC_SWITCH_TEST_HOME").ok();

        env::set_var("HOME", dir.path());
        #[cfg(windows)]
        env::set_var("LOCALAPPDATA", dir.path().join("AppData").join("Local"));
        env::set_var("USERPROFILE", dir.path());
        env::set_var("CC_SWITCH_TEST_HOME", dir.path());

        Self {
            dir,
            original_home,
            #[cfg(windows)]
            original_local_app_data,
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

        #[cfg(windows)]
        {
            match &self.original_local_app_data {
                Some(value) => env::set_var("LOCALAPPDATA", value),
                None => env::remove_var("LOCALAPPDATA"),
            }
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

#[cfg(windows)]
fn claude_desktop_profile_path(home: &Path) -> PathBuf {
    home.join("AppData")
        .join("Local")
        .join("Claude-3p")
        .join("configLibrary")
        .join(format!("{PROFILE_ID}.json"))
}

#[cfg(target_os = "macos")]
fn claude_desktop_profile_path(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Application Support")
        .join("Claude-3p")
        .join("configLibrary")
        .join(format!("{PROFILE_ID}.json"))
}

fn test_guard() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|err| err.into_inner())
}

fn with_test_home<T>(test: impl FnOnce(&AppState, &Path) -> T) -> T {
    let _guard = test_guard();
    let temp = tempfile::tempdir().expect("tempdir");
    let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
    let old_home = std::env::var_os("HOME");
    std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());
    std::env::set_var("HOME", temp.path());

    let db = Arc::new(Database::memory().expect("in-memory database"));
    let state = AppState::new(db);
    let result = test(&state, temp.path());

    match old_test_home {
        Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    }
    match old_home {
        Some(value) => std::env::set_var("HOME", value),
        None => std::env::remove_var("HOME"),
    }

    result
}

fn codex_settings(base_url: &str, api_key: &str) -> Value {
    json!({
        "auth": {
            "OPENAI_API_KEY": api_key
        },
        "config": format!(
            "model_provider = \"custom\"\n\
             [model_providers.custom]\n\
             name = \"custom\"\n\
             base_url = \"{base_url}\"\n\
             wire_api = \"chat\"\n"
        )
    })
}

fn usage_script_with_credentials(
    api_key: Option<&str>,
    base_url: Option<&str>,
    template_type: Option<&str>,
) -> UsageScript {
    UsageScript {
        enabled: true,
        language: "javascript".to_string(),
        code: "return { remaining: 1, unit: 'USD' };".to_string(),
        timeout: Some(10),
        api_key: api_key.map(str::to_string),
        base_url: base_url.map(str::to_string),
        access_token: None,
        user_id: None,
        template_type: template_type.map(str::to_string),
        auto_query_interval: None,
        coding_plan_provider: None,
        access_key_id: Some("ak-test".to_string()),
        secret_access_key: Some("sk-test".to_string()),
        team_organization_id: None,
        team_project_id: None,
    }
}

fn codex_provider_with_usage(
    id: &str,
    base_url: &str,
    api_key: &str,
    usage_api_key: Option<&str>,
    usage_base_url: Option<&str>,
    template_type: Option<&str>,
) -> Provider {
    let mut provider = Provider::with_id(
        id.to_string(),
        format!("Provider {id}"),
        codex_settings(base_url, api_key),
        None,
    );
    provider.meta = Some(ProviderMeta {
        usage_script: Some(usage_script_with_credentials(
            usage_api_key,
            usage_base_url,
            template_type,
        )),
        ..Default::default()
    });
    provider
}

fn openclaw_provider(id: &str) -> Provider {
    Provider {
        id: id.to_string(),
        name: format!("Provider {id}"),
        settings_config: json!({
            "baseUrl": "https://api.deepseek.com",
            "apiKey": "test-key",
            "api": "openai-completions",
            "models": [],
        }),
        website_url: None,
        category: Some("custom".to_string()),
        created_at: Some(1),
        sort_index: Some(0),
        notes: None,
        meta: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

fn hermes_provider(id: &str) -> Provider {
    Provider {
        id: id.to_string(),
        name: format!("Provider {id}"),
        settings_config: json!({
            "api": "openai-chat",
            "base_url": "https://api.example.com/v1",
            "api_key": "test-key",
            "models": {
                "gpt-4o": {
                    "name": "GPT-4o"
                }
            }
        }),
        website_url: None,
        category: Some("custom".to_string()),
        created_at: Some(1),
        sort_index: Some(0),
        notes: None,
        meta: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

fn opencode_provider(id: &str) -> Provider {
    Provider {
        id: id.to_string(),
        name: format!("Provider {id}"),
        settings_config: json!({
            "npm": "@ai-sdk/openai-compatible",
            "name": format!("Provider {id}"),
            "options": {
                "baseURL": "https://api.example.com/v1",
                "apiKey": "test-key"
            },
            "models": {
                "gpt-4o": {
                    "name": "GPT-4o"
                }
            }
        }),
        website_url: None,
        category: Some("custom".to_string()),
        created_at: Some(1),
        sort_index: Some(0),
        notes: None,
        meta: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

fn opencode_omo_provider(id: &str, category: &str) -> Provider {
    let mut settings = serde_json::Map::new();
    settings.insert(
        "agents".to_string(),
        json!({
            "writer": {
                "model": "gpt-4o-mini"
            }
        }),
    );
    if category == "omo" {
        settings.insert(
            "categories".to_string(),
            json!({
                "default": ["writer"]
            }),
        );
    }
    settings.insert(
        "otherFields".to_string(),
        json!({
            "theme": "dark"
        }),
    );

    Provider {
        id: id.to_string(),
        name: format!("Provider {id}"),
        settings_config: Value::Object(settings),
        website_url: None,
        category: Some(category.to_string()),
        created_at: Some(1),
        sort_index: Some(0),
        notes: None,
        meta: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

fn omo_config_path(home: &Path, category: &str) -> PathBuf {
    home.join(".config").join("opencode").join(match category {
        "omo" => crate::services::omo::STANDARD.preferred_filename,
        "omo-slim" => crate::services::omo::SLIM.preferred_filename,
        other => panic!("unexpected OMO category in test: {other}"),
    })
}

#[test]
#[serial]
fn add_clears_usage_credentials_that_match_provider_config() {
    with_test_home(|state, _| {
        let provider = codex_provider_with_usage(
            "codex-a",
            "https://api.a.example/v1/",
            "sk-a",
            Some(" sk-a "),
            Some(" https://api.a.example/v1/ "),
            None,
        );

        ProviderService::add(state, AppType::Codex, provider, false).expect("add provider");

        let saved = state
            .db
            .get_provider_by_id("codex-a", AppType::Codex.as_str())
            .expect("query saved provider")
            .expect("saved provider should exist");
        let script = saved
            .meta
            .as_ref()
            .and_then(|meta| meta.usage_script.as_ref())
            .expect("usage script should remain");

        assert_eq!(script.api_key, None);
        assert_eq!(script.base_url, None);
    });
}

#[test]
#[serial]
fn update_preserves_usage_credentials_that_only_match_previous_config() {
    with_test_home(|state, _| {
        let provider = codex_provider_with_usage(
            "codex-usage-old",
            "https://api.a.example/v1/",
            "sk-a",
            Some("sk-a"),
            Some("https://api.a.example/v1/"),
            None,
        );
        state
            .db
            .save_provider(AppType::Codex.as_str(), &provider)
            .expect("seed provider with explicit usage credentials");

        let mut updated = provider.clone();
        updated.settings_config = codex_settings("https://api.b.example/v1/", "sk-b");

        ProviderService::update(state, AppType::Codex, None, updated)
            .expect("update provider main credentials");

        let saved = state
            .db
            .get_provider_by_id("codex-usage-old", AppType::Codex.as_str())
            .expect("query updated provider")
            .expect("updated provider should exist");
        let script = saved
            .meta
            .as_ref()
            .and_then(|meta| meta.usage_script.as_ref())
            .expect("usage script should remain");

        assert_eq!(script.api_key.as_deref(), Some("sk-a"));
        assert_eq!(
            script.base_url.as_deref(),
            Some("https://api.a.example/v1/")
        );
        assert_eq!(
            saved.resolve_usage_credentials(&AppType::Codex),
            ("https://api.b.example/v1".to_string(), "sk-b".to_string())
        );
    });
}

#[test]
#[serial]
fn copied_provider_uses_edited_credentials_after_add_clears_mirrored_usage_credentials() {
    with_test_home(|state, _| {
        let copied_provider = codex_provider_with_usage(
            "codex-copy",
            "https://api.a.example/v1/",
            "sk-a",
            Some("sk-a"),
            Some("https://api.a.example/v1/"),
            None,
        );

        ProviderService::add(state, AppType::Codex, copied_provider, false)
            .expect("add copied provider");

        let saved_after_add = state
            .db
            .get_provider_by_id("codex-copy", AppType::Codex.as_str())
            .expect("query copied provider")
            .expect("copied provider should exist");
        let script_after_add = saved_after_add
            .meta
            .as_ref()
            .and_then(|meta| meta.usage_script.as_ref())
            .expect("usage script should remain");
        assert_eq!(script_after_add.api_key, None);
        assert_eq!(script_after_add.base_url, None);

        let mut edited_provider = saved_after_add.clone();
        edited_provider.settings_config = codex_settings("https://api.b.example/v1/", "sk-b");

        ProviderService::update(state, AppType::Codex, None, edited_provider)
            .expect("edit copied provider credentials");

        let saved_after_update = state
            .db
            .get_provider_by_id("codex-copy", AppType::Codex.as_str())
            .expect("query edited provider")
            .expect("edited provider should exist");
        let script_after_update = saved_after_update
            .meta
            .as_ref()
            .and_then(|meta| meta.usage_script.as_ref())
            .expect("usage script should remain");

        assert_eq!(script_after_update.api_key, None);
        assert_eq!(script_after_update.base_url, None);
        assert_eq!(
            saved_after_update.resolve_usage_credentials(&AppType::Codex),
            ("https://api.b.example/v1".to_string(), "sk-b".to_string())
        );
    });
}

#[test]
#[serial]
fn update_clears_usage_credentials_that_match_current_config() {
    with_test_home(|state, _| {
        let provider = codex_provider_with_usage(
            "codex-current",
            "https://api.a.example/v1",
            "sk-a",
            Some("sk-usage"),
            Some("https://usage.example/api"),
            None,
        );
        state
            .db
            .save_provider(AppType::Codex.as_str(), &provider)
            .expect("seed provider with distinct usage credentials");

        let mut updated = provider.clone();
        updated.settings_config = codex_settings("https://api.b.example/v1/", "sk-b");
        updated.meta = Some(ProviderMeta {
            usage_script: Some(usage_script_with_credentials(
                Some(" sk-b "),
                Some(" https://api.b.example/v1/ "),
                None,
            )),
            ..Default::default()
        });

        ProviderService::update(state, AppType::Codex, None, updated)
            .expect("update provider with redundant usage credentials");

        let saved = state
            .db
            .get_provider_by_id("codex-current", AppType::Codex.as_str())
            .expect("query updated provider")
            .expect("updated provider should exist");
        let script = saved
            .meta
            .as_ref()
            .and_then(|meta| meta.usage_script.as_ref())
            .expect("usage script should remain");

        assert_eq!(script.api_key, None);
        assert_eq!(script.base_url, None);
    });
}

#[test]
#[serial]
fn add_preserves_distinct_usage_credentials() {
    with_test_home(|state, _| {
        let provider = codex_provider_with_usage(
            "codex-distinct",
            "https://api.main.example/v1",
            "sk-main",
            Some("sk-usage"),
            Some("https://usage.example/api"),
            None,
        );

        ProviderService::add(state, AppType::Codex, provider, false).expect("add provider");

        let saved = state
            .db
            .get_provider_by_id("codex-distinct", AppType::Codex.as_str())
            .expect("query saved provider")
            .expect("saved provider should exist");
        let script = saved
            .meta
            .as_ref()
            .and_then(|meta| meta.usage_script.as_ref())
            .expect("usage script should remain");

        assert_eq!(script.api_key.as_deref(), Some("sk-usage"));
        assert_eq!(
            script.base_url.as_deref(),
            Some("https://usage.example/api")
        );
    });
}

#[test]
#[serial]
fn add_does_not_clear_token_plan_credentials() {
    with_test_home(|state, _| {
        let provider = codex_provider_with_usage(
            "codex-token-plan",
            "https://api.plan.example/v1",
            "sk-plan",
            Some("sk-plan"),
            Some("https://api.plan.example/v1"),
            Some("token_plan"),
        );

        ProviderService::add(state, AppType::Codex, provider, false).expect("add provider");

        let saved = state
            .db
            .get_provider_by_id("codex-token-plan", AppType::Codex.as_str())
            .expect("query saved provider")
            .expect("saved provider should exist");
        let script = saved
            .meta
            .as_ref()
            .and_then(|meta| meta.usage_script.as_ref())
            .expect("usage script should remain");

        assert_eq!(script.api_key.as_deref(), Some("sk-plan"));
        assert_eq!(
            script.base_url.as_deref(),
            Some("https://api.plan.example/v1")
        );
        assert_eq!(script.access_key_id.as_deref(), Some("ak-test"));
        assert_eq!(script.secret_access_key.as_deref(), Some("sk-test"));
    });
}

#[test]
fn validate_provider_settings_rejects_missing_auth() {
    let provider = Provider::with_id(
        "codex".into(),
        "Codex".into(),
        json!({ "config": "base_url = \"https://example.com\"" }),
        None,
    );
    let err = ProviderService::validate_provider_settings(&AppType::Codex, &provider)
        .expect_err("missing auth should be rejected");
    assert!(
        err.to_string().contains("auth"),
        "expected auth error, got {err:?}"
    );
}

#[test]
fn extract_claude_common_config_strips_all_credentials_keeps_shareable() {
    // env 混入多种凭据（Anthropic/OpenRouter/Google/OpenAI/Gemini + AWS/Vertex）
    // 与可共享配置；顶层混入非标准的 apiKey/api_key 凭据与正常设置。
    let settings = json!({
        "env": {
            "ANTHROPIC_API_KEY": "sk-ant",
            "ANTHROPIC_AUTH_TOKEN": "tok-ant",
            "OPENROUTER_API_KEY": "sk-or",
            "GOOGLE_API_KEY": "g-key",
            "OPENAI_API_KEY": "sk-oai",
            "GEMINI_API_KEY": "g-gem",
            "AWS_ACCESS_KEY_ID": "AKIA",
            "AWS_SECRET_ACCESS_KEY": "secret",
            "AWS_SESSION_TOKEN": "sess",
            "GOOGLE_APPLICATION_CREDENTIALS": "/path/creds.json",
            "AWS_BEARER_TOKEN_BEDROCK": "bedrock-tok",
            "ANTHROPIC_BASE_URL": "https://example.com",
            "ANTHROPIC_MODEL": "claude-x",
            "CLAUDE_CODE_SUBAGENT_MODEL": "gpt-5.4-mini",
            "CLAUDE_CODE_MAX_CONTEXT_TOKENS": "400000",
            "CLAUDE_CODE_AUTO_COMPACT_WINDOW": "400000",
            // 可共享、非机密配置（复数 _TOKENS 不应被误剥）
            "ENABLE_TOOL_SEARCH": "true",
            "CLAUDE_CODE_MAX_OUTPUT_TOKENS": "8192"
        },
        "apiKey": "sk-top",
        "api_key": "sk-top2",
        "theme": "dark",
        "includeCoAuthoredBy": false
    });

    let snippet =
        ProviderService::extract_claude_common_config(&settings).expect("extract should succeed");
    let value: Value = serde_json::from_str(&snippet).expect("snippet is valid JSON");

    // 所有凭据都不得出现在共享片段里
    let env = value.get("env");
    for leaked in [
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "OPENROUTER_API_KEY",
        "GOOGLE_API_KEY",
        "OPENAI_API_KEY",
        "GEMINI_API_KEY",
        "AWS_ACCESS_KEY_ID",
        "AWS_SECRET_ACCESS_KEY",
        "AWS_SESSION_TOKEN",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "AWS_BEARER_TOKEN_BEDROCK",
    ] {
        assert!(
            env.and_then(|e| e.get(leaked)).is_none(),
            "credential {leaked} must not leak into common config"
        );
    }
    assert!(
        value.get("apiKey").is_none() && value.get("api_key").is_none(),
        "top-level credentials must be stripped"
    );

    // 端点/模型（provider-specific 非机密）也应剥掉
    assert!(env.and_then(|e| e.get("ANTHROPIC_BASE_URL")).is_none());
    assert!(env.and_then(|e| e.get("ANTHROPIC_MODEL")).is_none());
    assert!(env
        .and_then(|e| e.get("CLAUDE_CODE_SUBAGENT_MODEL"))
        .is_none());
    assert!(env
        .and_then(|e| e.get("CLAUDE_CODE_MAX_CONTEXT_TOKENS"))
        .is_none());
    assert!(env
        .and_then(|e| e.get("CLAUDE_CODE_AUTO_COMPACT_WINDOW"))
        .is_none());

    // 可共享的非机密配置必须保留（含复数 _TOKENS 不被误剥）
    assert_eq!(
        env.and_then(|e| e.get("ENABLE_TOOL_SEARCH"))
            .and_then(|v| v.as_str()),
        Some("true")
    );
    assert_eq!(
        env.and_then(|e| e.get("CLAUDE_CODE_MAX_OUTPUT_TOKENS"))
            .and_then(|v| v.as_str()),
        Some("8192")
    );
    assert_eq!(value.get("theme").and_then(|v| v.as_str()), Some("dark"));
    assert_eq!(value.get("includeCoAuthoredBy"), Some(&json!(false)));
}

/// Regression for issue #4272: Fable tier env keys must not enter the shared
/// Claude common-config snippet (same class as haiku/sonnet/opus model pins).
#[test]
fn extract_claude_common_config_strips_fable_model_env_keys() {
    let settings = json!({
        "env": {
            "ANTHROPIC_DEFAULT_HAIKU_MODEL": "haiku-mapped",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME": "Haiku Mapped",
            "ANTHROPIC_DEFAULT_SONNET_MODEL": "sonnet-mapped[1M]",
            "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME": "Sonnet Mapped",
            "ANTHROPIC_DEFAULT_OPUS_MODEL": "opus-mapped[1M]",
            "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME": "Opus Mapped",
            "ANTHROPIC_DEFAULT_FABLE_MODEL": "deepseek-v4-flash[1M]",
            "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME": "deepseek-v4-flash",
            "ANTHROPIC_MODEL": "default-mapped",
            "ENABLE_TOOL_SEARCH": "true"
        },
        "theme": "dark"
    });

    let snippet =
        ProviderService::extract_claude_common_config(&settings).expect("extract should succeed");
    let value: Value = serde_json::from_str(&snippet).expect("snippet is valid JSON");
    let env = value.get("env");

    for stripped in [
        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
        "ANTHROPIC_DEFAULT_OPUS_MODEL",
        "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
        "ANTHROPIC_DEFAULT_FABLE_MODEL",
        "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
        "ANTHROPIC_MODEL",
    ] {
        assert!(
            env.and_then(|e| e.get(stripped)).is_none(),
            "provider-specific model key {stripped} must not enter common config"
        );
    }

    assert_eq!(
        env.and_then(|e| e.get("ENABLE_TOOL_SEARCH"))
            .and_then(|v| v.as_str()),
        Some("true")
    );
    assert_eq!(value.get("theme").and_then(|v| v.as_str()), Some("dark"));
}

#[test]
fn validate_provider_settings_rejects_negative_cost_multiplier() {
    let mut provider = Provider::with_id(
        "claude".into(),
        "Claude".into(),
        json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "token",
                "ANTHROPIC_BASE_URL": "https://claude.example"
            }
        }),
        None,
    );
    provider.meta = Some(ProviderMeta {
        cost_multiplier: Some("-1".to_string()),
        ..ProviderMeta::default()
    });

    let err = ProviderService::validate_provider_settings(&AppType::Claude, &provider)
        .expect_err("negative multiplier should be rejected");
    assert!(matches!(
        err,
        AppError::Localized {
            key: "error.invalidMultiplier",
            ..
        }
    ));
}

#[test]
fn extract_codex_common_config_strips_provider_fields_and_injected_artifacts() {
    // 顶层 experimental_bearer_token 模拟无活跃路由时的 fallback 注入；
    // web_search = "disabled" 是 cc-switch 对黑名单网关注入的哨兵；
    // 顶层 wire_api 模拟无 model_provider 时的 fallback 写法；
    // [mcp.servers] 是历史错误格式，sync_all_enabled 清不掉它。
    let config_toml = r#"model_provider = "azure"
model = "gpt-4"
wire_api = "chat"
disable_response_storage = true
experimental_bearer_token = "sk-live-secret"
model_catalog_json = "cc-switch-model-catalog.json"
web_search = "disabled"

[model_providers.azure]
name = "Azure OpenAI"
base_url = "https://azure.example/v1"
wire_api = "responses"

[mcp_servers.my_server]
base_url = "http://localhost:8080"

[mcp.servers.legacy_server]
command = "legacy-cmd"
"#;

    let settings = json!({ "config": config_toml });
    let extracted = ProviderService::extract_codex_common_config(&settings)
        .expect("extract_codex_common_config should succeed");

    assert!(
        !extracted
            .lines()
            .any(|line| line.trim_start().starts_with("model_provider")),
        "should remove top-level model_provider"
    );
    assert!(
        !extracted
            .lines()
            .any(|line| line.trim_start().starts_with("model =")),
        "should remove top-level model"
    );
    assert!(
        !extracted.contains("[model_providers"),
        "should remove entire model_providers table"
    );
    // MCP 归 DB mcp_servers 表所有，不得进共享片段（含历史错误格式 [mcp.servers]）
    assert!(
        !extracted.contains("mcp_servers") && !extracted.contains("http://localhost:8080"),
        "should strip mcp_servers from the shared snippet, got: {extracted}"
    );
    assert!(
        !extracted.contains("[mcp") && !extracted.contains("legacy-cmd"),
        "should strip the legacy [mcp.servers] form from the shared snippet, got: {extracted}"
    );
    // 顶层 wire_api 是供应商路由语义（model_providers 整表已剥，
    // 剩余任何 wire_api 都意味着泄漏）
    assert!(
        !extracted.contains("wire_api"),
        "should strip top-level wire_api from the shared snippet, got: {extracted}"
    );
    // 注入产物不得进共享片段（bearer token 泄漏为密钥级问题）
    assert!(
        !extracted.contains("experimental_bearer_token") && !extracted.contains("sk-live-secret"),
        "should strip top-level fallback bearer token, got: {extracted}"
    );
    assert!(
        !extracted.contains("model_catalog_json"),
        "should strip catalog projection pointer, got: {extracted}"
    );
    assert!(
        !extracted.contains("web_search"),
        "should strip the cc-switch web_search disabled sentinel, got: {extracted}"
    );
    // 真正可共享的键保留
    assert!(
        extracted.contains("disable_response_storage = true"),
        "shareable keys must survive extraction, got: {extracted}"
    );
}

#[test]
fn extract_codex_common_config_keeps_user_set_web_search() {
    let config_toml = "web_search = \"enabled\"\ndisable_response_storage = true\n";
    let settings = json!({ "config": config_toml });
    let extracted =
        ProviderService::extract_codex_common_config(&settings).expect("extract should succeed");
    assert!(
        extracted.contains("web_search = \"enabled\""),
        "a user-set web_search value is a shareable preference, got: {extracted}"
    );
}

#[tokio::test]
#[serial]
async fn update_current_claude_provider_syncs_live_when_proxy_takeover_detected_without_backup() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = AppState::new(db.clone());

    let original = Provider::with_id(
        "p1".into(),
        "Claude A".into(),
        json!({
            "env": {
                "ANTHROPIC_API_KEY": "token-a",
                "ANTHROPIC_BASE_URL": "https://api.a.example",
                "ANTHROPIC_MODEL": "model-a"
            },
            "permissions": { "allow": ["Bash"] }
        }),
        None,
    );
    db.save_provider("claude", &original)
        .expect("save provider");
    db.set_current_provider("claude", "p1")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Claude, Some("p1"))
        .expect("set local current provider");

    db.update_proxy_config(ProxyConfig {
        live_takeover_active: true,
        listen_port: 0,
        ..Default::default()
    })
    .await
    .expect("update proxy config");
    {
        let mut config = db
            .get_proxy_config_for_app("claude")
            .await
            .expect("get app proxy config");
        config.enabled = true;
        db.update_proxy_config_for_app(config)
            .await
            .expect("update app proxy config");
    }

    write_json_file(
        &get_claude_settings_path(),
        &json!({
            "env": {
                "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721",
                "ANTHROPIC_API_KEY": "PROXY_MANAGED",
                "ANTHROPIC_MODEL": "stale-model"
            },
            "permissions": { "allow": ["Bash"] }
        }),
    )
    .expect("seed taken-over live file");

    let proxy_info = state
        .proxy_service
        .start()
        .await
        .expect("start proxy service");

    let updated = Provider::with_id(
        "p1".into(),
        "Claude A".into(),
        json!({
            "env": {
                "ANTHROPIC_API_KEY": "token-updated",
                "ANTHROPIC_BASE_URL": "https://api.updated.example",
                "ANTHROPIC_MODEL": "model-updated"
            },
            "permissions": { "allow": ["Read"] }
        }),
        None,
    );

    ProviderService::update(&state, AppType::Claude, None, updated.clone())
        .expect("update current provider");

    let backup = db
        .get_live_backup("claude")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let stored_provider = db
        .get_provider_by_id("p1", "claude")
        .expect("get stored provider")
        .expect("stored provider exists");
    let expected_backup =
        serde_json::to_string(&stored_provider.settings_config).expect("serialize");
    assert_eq!(backup.original_config, expected_backup);

    let live: Value = read_json_file(&get_claude_settings_path()).expect("read live");
    assert_eq!(
        live.get("permissions"),
        updated.settings_config.get("permissions"),
        "provider edits should propagate into Claude live config during takeover"
    );
    assert_eq!(
        live.get("env")
            .and_then(|env| env.get("ANTHROPIC_API_KEY"))
            .and_then(|v| v.as_str()),
        Some("PROXY_MANAGED"),
        "takeover placeholder should stay intact"
    );
    assert_eq!(
        live.get("env")
            .and_then(|env| env.get("ANTHROPIC_BASE_URL"))
            .and_then(|v| v.as_str()),
        Some(format!("http://127.0.0.1:{}", proxy_info.port).as_str()),
        "proxy base URL should stay intact"
    );
    assert!(
        live.get("env")
            .and_then(|env| env.get("ANTHROPIC_MODEL"))
            .is_none(),
        "model override should be removed in takeover live config"
    );
}

#[tokio::test]
#[serial]
async fn update_current_codex_provider_refreshes_and_clears_catalog_during_takeover() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = AppState::new(db.clone());

    let mut original = Provider::with_id(
        "p1".into(),
        "Codex A".into(),
        json!({
            "auth": { "OPENAI_API_KEY": "token-a" },
            "config": r#"model_provider = "custom"
model = "old-model"

[model_providers.custom]
name = "Codex A"
base_url = "https://api.a.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#,
            "modelCatalog": {
                "models": [{ "model": "old-model" }]
            }
        }),
        None,
    );
    original.meta = Some(ProviderMeta {
        api_format: Some("openai_responses".into()),
        ..Default::default()
    });
    db.save_provider("codex", &original).expect("save provider");
    db.set_current_provider("codex", "p1")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Codex, Some("p1"))
        .expect("set local current provider");

    db.update_proxy_config(ProxyConfig {
        live_takeover_active: true,
        listen_port: 0,
        ..Default::default()
    })
    .await
    .expect("update proxy config");
    {
        let mut config = db
            .get_proxy_config_for_app("codex")
            .await
            .expect("get app proxy config");
        config.enabled = true;
        db.update_proxy_config_for_app(config)
            .await
            .expect("enable Codex proxy config");
    }
    db.save_live_backup(
        "codex",
        &serde_json::to_string(&original.settings_config).expect("serialize backup"),
    )
    .await
    .expect("seed live backup");

    state
        .proxy_service
        .start()
        .await
        .expect("start proxy service");
    state
        .proxy_service
        .sync_codex_live_from_provider_while_proxy_active(&original)
        .await
        .expect("seed taken-over Codex live config");
    assert!(
        state
            .proxy_service
            .detect_takeover_in_live_config_for_app(&AppType::Codex),
        "seeded Codex live config should be recognized as takeover-owned"
    );

    let mut updated = original.clone();
    updated.settings_config["config"] = json!(
        r#"model_provider = "custom"
model = "gpt-5.4"

[model_providers.custom]
name = "Codex A"
base_url = "https://api.updated.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#
    );
    updated.settings_config["modelCatalog"] = json!({
        "models": [{ "model": "gpt-5.4", "displayName": "GPT 5.4" }]
    });

    ProviderService::update(&state, AppType::Codex, None, updated.clone())
        .expect("update current Codex provider mapping");

    let catalog_path = crate::codex_config::get_codex_model_catalog_path();
    let catalog: Value = read_json_file(&catalog_path).expect("read generated catalog");
    assert_eq!(catalog["models"][0]["slug"], "gpt-5.4");
    assert_eq!(
        catalog["models"][0]["input_modalities"],
        json!(["text", "image"]),
        "unknown/GPT models must fail open to image input"
    );
    let live_config = fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read Codex config.toml");
    assert!(live_config.contains("model_catalog_json"));

    updated.settings_config["modelCatalog"] = json!({ "models": [] });
    ProviderService::update(&state, AppType::Codex, None, updated)
        .expect("remove current Codex provider mapping");

    let live_config = fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read Codex config.toml after mapping removal");
    assert!(
        !live_config.contains("model_catalog_json"),
        "removing mappings during takeover must clear the stale catalog pointer"
    );

    state
        .proxy_service
        .stop()
        .await
        .expect("stop proxy service");
}

fn claude_provider(id: &str, token: &str, model: &str) -> Provider {
    Provider::with_id(
        id.into(),
        format!("Claude {id}"),
        json!({
            "env": {
                "ANTHROPIC_API_KEY": token,
                "ANTHROPIC_BASE_URL": format!("https://{id}.example"),
                "ANTHROPIC_MODEL": model
            }
        }),
        None,
    )
}

/// Seeds Claude providers with the first one current and a takeover backup
/// holding its settings.
async fn seed_claude_takeover_backup(state: &AppState, providers: &[&Provider]) -> String {
    for provider in providers {
        state
            .db
            .save_provider("claude", provider)
            .expect("save provider");
    }
    let current = providers[0];
    state
        .db
        .set_current_provider("claude", &current.id)
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::Claude, Some(&current.id))
        .expect("set local current provider");
    let backup = serde_json::to_string(&current.settings_config).expect("serialize backup");
    state
        .db
        .save_live_backup("claude", &backup)
        .await
        .expect("seed live backup");
    backup
}

async fn claude_backup(state: &AppState) -> String {
    state
        .db
        .get_live_backup("claude")
        .await
        .expect("get live backup")
        .expect("backup exists")
        .original_config
}

/// Runs `task` on the blocking pool and returns once it has started.
async fn spawn_blocking_started<T: Send + 'static>(
    task: impl FnOnce() -> T + Send + 'static,
) -> tokio::task::JoinHandle<T> {
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let handle = tokio::task::spawn_blocking(move || {
        let _ = started_tx.send(());
        task()
    });
    started_rx.await.expect("blocking task started");
    handle
}

async fn assert_still_blocked<T>(handle: &mut tokio::task::JoinHandle<T>, what: &str) {
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), handle)
            .await
            .is_err(),
        "{what} must wait for the per-app switch lock"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[serial]
async fn update_current_provider_waits_for_switch_lock_before_updating_backup() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let state = Arc::new(AppState::new(Arc::new(
        Database::memory().expect("init db"),
    )));
    let original = claude_provider("a", "token-a", "model-a");
    let original_backup = seed_claude_takeover_backup(&state, &[&original]).await;

    let guard = state.proxy_service.lock_switch_for_app("claude").await;
    let mut handle = spawn_blocking_started({
        let state = state.clone();
        let updated = claude_provider("a", "token-updated", "model-updated");
        move || ProviderService::update(&state, AppType::Claude, None, updated)
    })
    .await;

    assert_still_blocked(&mut handle, "ProviderService::update").await;
    assert_eq!(claude_backup(&state).await, original_backup);

    drop(guard);
    handle
        .await
        .expect("join update task")
        .expect("update current provider");

    let stored = state
        .db
        .get_provider_by_id("a", "claude")
        .expect("get stored provider")
        .expect("stored provider exists");
    assert_eq!(
        stored.settings_config["env"]["ANTHROPIC_API_KEY"],
        json!("token-updated")
    );
    assert_eq!(
        claude_backup(&state).await,
        serde_json::to_string(&stored.settings_config).expect("serialize"),
        "backup must reflect the edit once the lock is released"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[serial]
async fn update_does_not_overwrite_backup_after_failover_switched_current_provider() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let state = Arc::new(AppState::new(Arc::new(
        Database::memory().expect("init db"),
    )));
    let provider_a = claude_provider("a", "token-a", "model-a");
    let provider_b = claude_provider("b", "token-b", "model-b");
    seed_claude_takeover_backup(&state, &[&provider_a, &provider_b]).await;

    let guard = state.proxy_service.lock_switch_for_app("claude").await;
    let mut handle = spawn_blocking_started({
        let state = state.clone();
        let edited = claude_provider("a", "token-a-edited", "model-a-edited");
        move || ProviderService::update(&state, AppType::Claude, None, edited)
    })
    .await;
    assert_still_blocked(&mut handle, "ProviderService::update").await;

    // Failover hot switch to B while the edit of A is waiting for the lock.
    state
        .db
        .set_current_provider("claude", "b")
        .expect("switch db current provider");
    crate::settings::set_current_provider(&AppType::Claude, Some("b"))
        .expect("switch local current provider");
    state
        .proxy_service
        .update_live_backup_from_provider_inner("claude", &provider_b)
        .await
        .expect("write B backup");
    let failover_backup = claude_backup(&state).await;
    assert_eq!(
        failover_backup,
        serde_json::to_string(&provider_b.settings_config).expect("serialize")
    );
    drop(guard);

    handle
        .await
        .expect("join update task")
        .expect("update no longer current provider");

    assert_eq!(
        claude_backup(&state).await,
        failover_backup,
        "an edit of the provider failover switched away from must not replace the backup"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[serial]
async fn sync_current_provider_for_app_waits_for_switch_lock() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let state = Arc::new(AppState::new(Arc::new(
        Database::memory().expect("init db"),
    )));
    let original = claude_provider("a", "token-a", "model-a");
    let original_backup = seed_claude_takeover_backup(&state, &[&original]).await;

    let guard = state.proxy_service.lock_switch_for_app("claude").await;
    let mut handle = spawn_blocking_started({
        let state = state.clone();
        move || ProviderService::sync_current_provider_for_app(&state, AppType::Claude)
    })
    .await;
    assert_still_blocked(&mut handle, "sync_current_provider_for_app").await;

    // A save committed while the lock is held must be what the sync projects.
    let edited = claude_provider("a", "token-edited", "model-edited");
    state
        .db
        .save_provider("claude", &edited)
        .expect("save edited provider");
    assert_eq!(claude_backup(&state).await, original_backup);
    drop(guard);

    handle
        .await
        .expect("join sync task")
        .expect("sync current provider");
    assert_eq!(
        claude_backup(&state).await,
        serde_json::to_string(&edited.settings_config).expect("serialize")
    );
}

/// Makes `provider` the current one for `app`, enables its takeover with a
/// backup of the provider settings and starts the proxy on an ephemeral port.
async fn start_takeover_with_current_provider(
    state: &AppState,
    app_type: AppType,
    provider: &Provider,
    backup: &Value,
) -> u16 {
    let app = app_type.as_str();
    state
        .db
        .save_provider(app, provider)
        .expect("save provider");
    state
        .db
        .set_current_provider(app, &provider.id)
        .expect("set current provider");
    crate::settings::set_current_provider(&app_type, Some(&provider.id))
        .expect("set local current provider");

    state
        .db
        .update_proxy_config(ProxyConfig {
            live_takeover_active: true,
            listen_port: 0,
            ..Default::default()
        })
        .await
        .expect("update proxy config");
    let mut config = state
        .db
        .get_proxy_config_for_app(app)
        .await
        .expect("get app proxy config");
    config.enabled = true;
    state
        .db
        .update_proxy_config_for_app(config)
        .await
        .expect("enable app proxy config");
    state
        .db
        .save_live_backup(app, &serde_json::to_string(backup).expect("serialize"))
        .await
        .expect("seed live backup");

    state
        .proxy_service
        .start()
        .await
        .expect("start proxy service")
        .port
}

fn grok_settings(model: &str, context_window: u64) -> Value {
    json!({
        "config": format!(
            "[models]\ndefault = \"grok\"\n\n[model.grok]\nmodel = \"{model}\"\nbase_url = \"https://api.x.example/v1\"\nname = \"Grok\"\napi_key = \"xai-real-key\"\napi_backend = \"responses\"\ncontext_window = {context_window}\n"
        )
    })
}

#[tokio::test]
#[serial]
async fn update_current_grok_provider_refreshes_takeover_live() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let state = AppState::new(Arc::new(Database::memory().expect("init db")));
    let original = Provider::with_id(
        "g1".into(),
        "Grok".into(),
        grok_settings("grok-4.5", 500000),
        None,
    );
    let port = start_takeover_with_current_provider(
        &state,
        AppType::GrokBuild,
        &original,
        &original.settings_config,
    )
    .await;
    state
        .proxy_service
        .sync_grok_live_from_provider_while_proxy_active(&original)
        .await
        .expect("seed taken-over Grok Build live config");
    assert!(state
        .proxy_service
        .detect_takeover_in_live_config_for_app(&AppType::GrokBuild));

    let mut updated = original.clone();
    updated.settings_config = grok_settings("grok-5", 2000000);
    ProviderService::update(&state, AppType::GrokBuild, None, updated)
        .expect("update current Grok Build provider");

    let live = crate::grok_config::read_grok_live_settings().expect("read Grok Build live");
    let model = crate::grok_config::extract_model_config(
        live["config"].as_str().expect("live config.toml"),
    )
    .expect("parse live model config");
    assert_eq!(model.model, "grok-5");
    assert_eq!(model.context_window, 2000000);
    assert_eq!(
        model.base_url,
        format!("http://127.0.0.1:{port}/grokbuild/v1"),
        "proxy base_url must stay in the taken-over live config"
    );
    assert_eq!(model.api_key.as_deref(), Some("PROXY_MANAGED"));

    state
        .proxy_service
        .stop()
        .await
        .expect("stop proxy service");
}

#[tokio::test]
#[serial]
async fn update_current_gemini_provider_refreshes_takeover_live() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let state = AppState::new(Arc::new(Database::memory().expect("init db")));
    let original = Provider::with_id(
        "g1".into(),
        "Gemini".into(),
        json!({
            "env": {
                "GEMINI_API_KEY": "key-a",
                "GOOGLE_GEMINI_BASE_URL": "https://gemini.example.com",
                "GEMINI_MODEL": "google/gemini-3.5-flash"
            }
        }),
        None,
    );
    let port = start_takeover_with_current_provider(
        &state,
        AppType::Gemini,
        &original,
        &json!({ "env": original.settings_config["env"] }),
    )
    .await;
    state
        .proxy_service
        .sync_gemini_live_from_provider_while_proxy_active(&original)
        .await
        .expect("seed taken-over Gemini .env");
    assert!(state
        .proxy_service
        .detect_takeover_in_live_config_for_app(&AppType::Gemini));

    let mut updated = original.clone();
    updated.settings_config["env"]["GEMINI_MODEL"] = json!("google/gemini-3.5-pro");
    updated.settings_config["env"]["GEMINI_API_KEY"] = json!("key-updated");
    ProviderService::update(&state, AppType::Gemini, None, updated)
        .expect("update current Gemini provider");

    let env = crate::gemini_config::read_gemini_env().expect("read Gemini .env");
    assert_eq!(
        env.get("GEMINI_MODEL").map(String::as_str),
        Some("google/gemini-3.5-pro")
    );
    assert_eq!(
        env.get("GEMINI_API_KEY").map(String::as_str),
        Some("PROXY_MANAGED")
    );
    let proxy_url = format!("http://127.0.0.1:{port}");
    assert_eq!(
        env.get("GOOGLE_GEMINI_BASE_URL").map(String::as_str),
        Some(proxy_url.as_str())
    );
    assert!(
        !crate::gemini_config::get_gemini_settings_path().exists(),
        "Gemini settings.json must not be written while refreshing takeover live"
    );

    let backup = state
        .db
        .get_live_backup("gemini")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let backup: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
    assert_eq!(backup["env"]["GEMINI_API_KEY"], json!("key-updated"));

    state
        .proxy_service
        .stop()
        .await
        .expect("stop proxy service");
}

fn gemini_provider_with_model(model: &str) -> Provider {
    Provider::with_id(
        "g1".into(),
        "Gemini".into(),
        json!({
            "env": {
                "GEMINI_API_KEY": "key-a",
                "GOOGLE_GEMINI_BASE_URL": "https://gemini.example.com",
                "GEMINI_MODEL": model
            }
        }),
        None,
    )
}

/// Takes Gemini over with `provider` current and the proxy running, then
/// seeds the taken-over `.env`; returns the proxy port.
async fn start_gemini_takeover_with_live(state: &AppState, provider: &Provider) -> u16 {
    let port = start_takeover_with_current_provider(
        state,
        AppType::Gemini,
        provider,
        &json!({ "env": provider.settings_config["env"] }),
    )
    .await;
    state
        .proxy_service
        .sync_gemini_live_from_provider_while_proxy_active(provider)
        .await
        .expect("seed taken-over Gemini .env");
    assert!(state
        .proxy_service
        .detect_takeover_in_live_config_for_app(&AppType::Gemini));
    port
}

async fn gemini_backup_env(state: &AppState) -> Value {
    let backup = state
        .db
        .get_live_backup("gemini")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let backup: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
    backup["env"].clone()
}

#[tokio::test]
#[serial]
async fn sync_current_to_live_refreshes_taken_over_gemini_live() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let state = AppState::new(Arc::new(Database::memory().expect("init db")));
    let original = gemini_provider_with_model("google/gemini-3.5-flash");
    let port = start_gemini_takeover_with_live(&state, &original).await;

    // An import / cloud-sync download rewrites the current provider's row and
    // then runs sync_current_to_live.
    let imported = gemini_provider_with_model("google/gemini-3.5-pro");
    state
        .db
        .save_provider("gemini", &imported)
        .expect("save imported provider");
    ProviderService::sync_current_to_live(&state).expect("sync current providers to live");

    let env = crate::gemini_config::read_gemini_env().expect("read Gemini .env");
    assert_eq!(
        env.get("GEMINI_MODEL").map(String::as_str),
        Some("google/gemini-3.5-pro"),
        "the imported model must reach the taken-over live .env"
    );
    assert_eq!(
        env.get("GEMINI_API_KEY").map(String::as_str),
        Some("PROXY_MANAGED")
    );
    let proxy_url = format!("http://127.0.0.1:{port}");
    assert_eq!(
        env.get("GOOGLE_GEMINI_BASE_URL").map(String::as_str),
        Some(proxy_url.as_str())
    );

    let backup_env = gemini_backup_env(&state).await;
    assert_eq!(backup_env["GEMINI_MODEL"], json!("google/gemini-3.5-pro"));
    assert_eq!(backup_env["GEMINI_API_KEY"], json!("key-a"));

    state
        .proxy_service
        .stop()
        .await
        .expect("stop proxy service");
}

#[tokio::test]
#[serial]
async fn sync_current_to_live_only_updates_backup_when_proxy_stopped() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let state = AppState::new(Arc::new(Database::memory().expect("init db")));
    let original = gemini_provider_with_model("google/gemini-3.5-flash");
    start_gemini_takeover_with_live(&state, &original).await;
    // Stopping the server keeps the backup and the takeover flag.
    state
        .proxy_service
        .stop()
        .await
        .expect("stop proxy service");
    let env_path = crate::gemini_config::get_gemini_env_path();
    let live_before = fs::read(&env_path).expect("read taken-over .env");

    let imported = gemini_provider_with_model("google/gemini-3.5-pro");
    state
        .db
        .save_provider("gemini", &imported)
        .expect("save imported provider");
    ProviderService::sync_current_to_live(&state).expect("sync current providers to live");

    assert_eq!(
        fs::read(&env_path).expect("read .env after sync"),
        live_before,
        "without a running proxy the taken-over .env must stay untouched"
    );
    let backup_env = gemini_backup_env(&state).await;
    assert_eq!(backup_env["GEMINI_MODEL"], json!("google/gemini-3.5-pro"));
    assert_eq!(backup_env["GEMINI_API_KEY"], json!("key-a"));
}

fn universal_with_models(
    gemini_model: &str,
    codex_model: &str,
    codex_effort: &str,
) -> UniversalProvider {
    let mut universal = UniversalProvider::new(
        "u1".into(),
        "Universal".into(),
        "custom".into(),
        "https://universal.example.com".into(),
        "key-u".into(),
    );
    universal.apps.gemini = true;
    universal.apps.codex = true;
    universal.models.gemini = Some(crate::provider::GeminiModelConfig {
        model: Some(gemini_model.into()),
    });
    universal.models.codex = Some(crate::provider::CodexModelConfig {
        model: Some(codex_model.into()),
        reasoning_effort: Some(codex_effort.into()),
    });
    universal
}

/// Saves and syncs `universal`, then returns its child provider for `app_type`.
fn upsert_and_sync_universal_child(
    state: &AppState,
    universal: UniversalProvider,
    app_type: &AppType,
) -> Provider {
    let id = universal.id.clone();
    ProviderService::upsert_universal(state, universal).expect("upsert universal");
    ProviderService::sync_universal_to_apps(state, &id).expect("sync universal to apps");
    state
        .db
        .get_provider_by_id(&universal_child_id(app_type, &id), app_type.as_str())
        .expect("read universal child")
        .expect("universal child exists")
}

#[tokio::test]
#[serial]
async fn universal_sync_refreshes_taken_over_gemini_live_model() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let state = AppState::new(Arc::new(Database::memory().expect("init db")));
    let child = upsert_and_sync_universal_child(
        &state,
        universal_with_models("old-model", "gpt-old", "low"),
        &AppType::Gemini,
    );
    let port = start_takeover_with_current_provider(
        &state,
        AppType::Gemini,
        &child,
        &json!({ "env": child.settings_config["env"] }),
    )
    .await;
    state
        .proxy_service
        .sync_gemini_live_from_provider_while_proxy_active(&child)
        .await
        .expect("seed taken-over Gemini .env");
    assert!(state
        .proxy_service
        .detect_takeover_in_live_config_for_app(&AppType::Gemini));

    upsert_and_sync_universal_child(
        &state,
        universal_with_models("new-model", "gpt-old", "low"),
        &AppType::Gemini,
    );

    let env = crate::gemini_config::read_gemini_env().expect("read Gemini .env");
    assert_eq!(
        env.get("GEMINI_MODEL").map(String::as_str),
        Some("new-model"),
        "the edited universal model must reach the taken-over live .env"
    );
    assert_eq!(
        env.get("GEMINI_API_KEY").map(String::as_str),
        Some("PROXY_MANAGED")
    );
    let proxy_url = format!("http://127.0.0.1:{port}");
    assert_eq!(
        env.get("GOOGLE_GEMINI_BASE_URL").map(String::as_str),
        Some(proxy_url.as_str())
    );
    assert!(
        !crate::gemini_config::get_gemini_settings_path().exists(),
        "Gemini settings.json must not be written while refreshing takeover live"
    );

    let backup = state
        .db
        .get_live_backup("gemini")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let backup: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
    assert_eq!(backup["env"]["GEMINI_MODEL"], json!("new-model"));
    assert_eq!(backup["env"]["GEMINI_API_KEY"], json!("key-u"));

    state
        .proxy_service
        .stop()
        .await
        .expect("stop proxy service");
}

#[tokio::test]
#[serial]
async fn universal_sync_refreshes_taken_over_codex_live_model() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let state = AppState::new(Arc::new(Database::memory().expect("init db")));
    let child = upsert_and_sync_universal_child(
        &state,
        universal_with_models("gemini-2.5-pro", "gpt-old", "low"),
        &AppType::Codex,
    );
    let port = start_takeover_with_current_provider(
        &state,
        AppType::Codex,
        &child,
        &child.settings_config,
    )
    .await;
    state
        .proxy_service
        .sync_codex_live_from_provider_while_proxy_active(&child)
        .await
        .expect("seed taken-over Codex live config");
    assert!(state
        .proxy_service
        .detect_takeover_in_live_config_for_app(&AppType::Codex));

    upsert_and_sync_universal_child(
        &state,
        universal_with_models("gemini-2.5-pro", "gpt-new", "high"),
        &AppType::Codex,
    );

    let live_config = fs::read_to_string(crate::codex_config::get_codex_config_path())
        .expect("read Codex config.toml");
    let live: toml_edit::DocumentMut = live_config.parse().expect("parse Codex config.toml");
    assert_eq!(live["model"].as_str(), Some("gpt-new"), "{live_config}");
    assert_eq!(
        live["model_reasoning_effort"].as_str(),
        Some("high"),
        "{live_config}"
    );
    assert!(
        live_config.contains(&format!("http://127.0.0.1:{port}/v1")),
        "proxy base_url must stay in the taken-over live config: {live_config}"
    );
    assert!(
        !live_config.contains("universal.example.com"),
        "the real endpoint must stay in the backup only: {live_config}"
    );

    let backup = state
        .db
        .get_live_backup("codex")
        .await
        .expect("get live backup")
        .expect("backup exists");
    let backup: Value = serde_json::from_str(&backup.original_config).expect("parse backup");
    assert!(backup["config"]
        .as_str()
        .expect("backup config.toml")
        .contains("model = \"gpt-new\""));

    state
        .proxy_service
        .stop()
        .await
        .expect("stop proxy service");
}

#[cfg(any(target_os = "macos", windows))]
#[tokio::test]
#[serial]
async fn update_current_claude_desktop_provider_syncs_profile_when_proxy_takeover_is_active() {
    let home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");

    let db = Arc::new(Database::memory().expect("init db"));
    let state = AppState::new(db.clone());

    let mut original = Provider::with_id(
        "p1".into(),
        "Desktop A".into(),
        json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "token-a",
                "ANTHROPIC_BASE_URL": "https://opencode.ai/zen/go"
            }
        }),
        None,
    );
    original.meta = Some(ProviderMeta {
        api_format: Some("openai_chat".into()),
        claude_desktop_mode: Some(ClaudeDesktopMode::Proxy),
        claude_desktop_model_routes: std::collections::HashMap::from([(
            "claude-sonnet-4-6".into(),
            ClaudeDesktopModelRoute {
                model: "deepseek-v4-flash".into(),
                label_override: Some("DeepSeek V4 Flash".into()),
                supports_1m: None,
            },
        )]),
        ..Default::default()
    });
    db.save_provider("claude-desktop", &original)
        .expect("save provider");
    db.set_current_provider("claude-desktop", "p1")
        .expect("set current provider");
    crate::settings::set_current_provider(&AppType::ClaudeDesktop, Some("p1"))
        .expect("set local current provider");

    // Claude Desktop keeps backup state from takeover startup; this sentinel only
    // marks takeover as active so provider updates rewrite the 3P profile.
    db.save_live_backup("claude-desktop", "{}")
        .await
        .expect("seed live backup");
    {
        let mut config = db
            .get_proxy_config_for_app("claude-desktop")
            .await
            .expect("get app proxy config");
        config.enabled = true;
        db.update_proxy_config_for_app(config)
            .await
            .expect("update app proxy config");
    }

    state
        .proxy_service
        .start()
        .await
        .expect("start proxy service");

    let mut updated = Provider::with_id(
        "p1".into(),
        "Desktop A".into(),
        json!({
            "env": {
                "ANTHROPIC_AUTH_TOKEN": "token-updated",
                "ANTHROPIC_BASE_URL": "https://opencode.ai/zen/go"
            }
        }),
        None,
    );
    updated.meta = Some(ProviderMeta {
        api_format: Some("openai_chat".into()),
        claude_desktop_mode: Some(ClaudeDesktopMode::Proxy),
        claude_desktop_model_routes: std::collections::HashMap::from([(
            "claude-sonnet-4-6".into(),
            ClaudeDesktopModelRoute {
                model: "deepseek-v4-flash".into(),
                label_override: Some("DeepSeek V4 Flash Updated".into()),
                supports_1m: Some(true),
            },
        )]),
        ..Default::default()
    });

    ProviderService::update(&state, AppType::ClaudeDesktop, None, updated.clone())
        .expect("update current provider");

    let backup = db
        .get_live_backup("claude-desktop")
        .await
        .expect("get live backup")
        .expect("backup exists");
    assert_eq!(
        backup.original_config, "{}",
        "Claude Desktop provider edits should not rewrite takeover backup"
    );

    let profile_path = claude_desktop_profile_path(home.dir.path());
    let profile: Value = read_json_file(&profile_path).expect("read desktop profile");
    assert_eq!(
        profile["inferenceGatewayBaseUrl"],
        json!("http://127.0.0.1:15721/claude-desktop"),
        "desktop profile should stay pointed at the local gateway during takeover"
    );
    assert_eq!(profile["inferenceGatewayAuthScheme"], json!("bearer"));
    assert_eq!(
        profile["inferenceModels"],
        json!([{ "name": "claude-sonnet-4-6", "labelOverride": "DeepSeek V4 Flash Updated", "supports1m": true }]),
        "provider edits should propagate into the Claude Desktop 3P profile during takeover"
    );
}

#[test]
#[serial]
fn rename_rejects_missing_original_provider() {
    with_test_home(|state, _| {
        let original = openclaw_provider("deepseek");
        ProviderService::add(state, AppType::OpenClaw, original.clone(), false)
            .expect("seed db-only provider");

        let mut renamed = original.clone();
        renamed.id = "deepseek-copy".to_string();

        let err =
            ProviderService::update(state, AppType::OpenClaw, Some("missing-provider"), renamed)
                .expect_err("stale originalId should be rejected");

        assert!(
            err.to_string().contains("Original provider"),
            "expected missing original provider error, got {err:?}"
        );
        assert!(
            state
                .db
                .get_provider_by_id("deepseek-copy", AppType::OpenClaw.as_str())
                .expect("query renamed provider")
                .is_none(),
            "rename must not create a new row when originalId is stale"
        );
    });
}

#[test]
#[serial]
fn db_only_additive_update_survives_live_config_parse_errors() {
    with_test_home(|state, home| {
        let provider = openclaw_provider("deepseek");
        ProviderService::add(state, AppType::OpenClaw, provider.clone(), false)
            .expect("seed db-only provider");

        let stored = state
            .db
            .get_provider_by_id("deepseek", AppType::OpenClaw.as_str())
            .expect("query stored provider")
            .expect("provider should exist");
        assert_eq!(
            stored
                .meta
                .as_ref()
                .and_then(|meta| meta.live_config_managed),
            Some(false),
            "db-only provider should be marked as not live-managed"
        );

        let openclaw_dir = home.join(".openclaw");
        fs::create_dir_all(&openclaw_dir).expect("create openclaw dir");
        fs::write(openclaw_dir.join("openclaw.json"), "{ invalid json5")
            .expect("write malformed config");

        let mut updated = stored.clone();
        updated.name = "DeepSeek Edited".to_string();
        updated.meta.get_or_insert_with(ProviderMeta::default);

        ProviderService::update(state, AppType::OpenClaw, None, updated)
            .expect("db-only update should ignore live parse errors");

        let saved = state
            .db
            .get_provider_by_id("deepseek", AppType::OpenClaw.as_str())
            .expect("query updated provider")
            .expect("updated provider should exist");
        assert_eq!(saved.name, "DeepSeek Edited");
    });
}

#[test]
#[serial]
fn sync_current_provider_for_app_skips_db_only_opencode_provider() {
    with_test_home(|state, _| {
        let provider = opencode_provider("db-only-opencode");
        ProviderService::add(state, AppType::OpenCode, provider.clone(), false)
            .expect("seed db-only opencode provider");

        ProviderService::sync_current_provider_for_app(state, AppType::OpenCode)
            .expect("sync additive opencode providers");

        let live_providers =
            crate::opencode_config::get_providers().expect("read opencode providers after sync");
        assert!(
            !live_providers.contains_key(&provider.id),
            "db-only opencode provider should not be written to live during sync"
        );
    });
}

#[test]
#[serial]
fn sync_current_provider_for_app_skips_db_only_openclaw_provider() {
    with_test_home(|state, _| {
        let provider = openclaw_provider("db-only-openclaw");
        ProviderService::add(state, AppType::OpenClaw, provider.clone(), false)
            .expect("seed db-only openclaw provider");

        ProviderService::sync_current_provider_for_app(state, AppType::OpenClaw)
            .expect("sync additive openclaw providers");

        let live_providers =
            crate::openclaw_config::get_providers().expect("read openclaw providers after sync");
        assert!(
            !live_providers.contains_key(&provider.id),
            "db-only openclaw provider should not be written to live during sync"
        );
    });
}

#[test]
#[serial]
fn sync_current_provider_for_app_preserves_legacy_live_opencode_provider() {
    with_test_home(|state, _| {
        let provider = opencode_provider("legacy-opencode");
        crate::opencode_config::set_provider(&provider.id, provider.settings_config.clone())
            .expect("seed opencode live provider");
        state
            .db
            .save_provider(AppType::OpenCode.as_str(), &provider)
            .expect("seed legacy opencode provider in db");

        let mut updated = provider.clone();
        updated.settings_config["options"]["apiKey"] = Value::String("updated-key".to_string());
        state
            .db
            .save_provider(AppType::OpenCode.as_str(), &updated)
            .expect("update legacy opencode provider in db");

        ProviderService::sync_current_provider_for_app(state, AppType::OpenCode)
            .expect("sync legacy opencode provider");

        let live_providers =
            crate::opencode_config::get_providers().expect("read opencode providers");
        assert_eq!(
            live_providers
                .get(&provider.id)
                .and_then(|config| config.get("options"))
                .and_then(|options| options.get("apiKey")),
            Some(&Value::String("updated-key".to_string())),
            "legacy provider that already exists in live should still be synced"
        );
    });
}

#[test]
#[serial]
fn sync_current_provider_for_app_restores_legacy_opencode_provider_after_live_reset() {
    with_test_home(|state, _| {
        let provider = opencode_provider("legacy-opencode-reset");
        state
            .db
            .save_provider(AppType::OpenCode.as_str(), &provider)
            .expect("seed legacy opencode provider in db");

        ProviderService::sync_current_provider_for_app(state, AppType::OpenCode)
            .expect("sync legacy opencode provider after reset");

        let live_providers =
            crate::opencode_config::get_providers().expect("read opencode providers");
        assert!(
            live_providers.contains_key(&provider.id),
            "legacy opencode provider should be restored when live config is reset"
        );
    });
}

#[test]
#[serial]
fn sync_current_provider_for_app_restores_legacy_openclaw_provider_after_live_reset() {
    with_test_home(|state, _| {
        let mut provider = openclaw_provider("legacy-openclaw-reset");
        provider.settings_config["models"] = json!([
            {
                "id": "claude-sonnet-4",
                "name": "Claude Sonnet 4"
            }
        ]);
        state
            .db
            .save_provider(AppType::OpenClaw.as_str(), &provider)
            .expect("seed legacy openclaw provider in db");

        ProviderService::sync_current_provider_for_app(state, AppType::OpenClaw)
            .expect("sync legacy openclaw provider after reset");

        let live_providers =
            crate::openclaw_config::get_providers().expect("read openclaw providers");
        assert!(
            live_providers.contains_key(&provider.id),
            "legacy openclaw provider should be restored when live config is reset"
        );
    });
}

#[test]
#[serial]
fn import_opencode_providers_from_live_marks_provider_as_live_managed() {
    with_test_home(|state, _| {
        let provider = opencode_provider("imported-opencode");
        crate::opencode_config::set_provider(&provider.id, provider.settings_config.clone())
            .expect("seed opencode live provider");

        let imported = import_opencode_providers_from_live(state)
            .expect("import opencode providers from live");
        assert_eq!(imported, 1);

        let saved = state
            .db
            .get_provider_by_id(&provider.id, AppType::OpenCode.as_str())
            .expect("query imported opencode provider")
            .expect("imported opencode provider should exist");
        assert_eq!(
            saved
                .meta
                .as_ref()
                .and_then(|meta| meta.live_config_managed),
            Some(true),
            "providers imported from live should be treated as live-managed"
        );
    });
}

#[test]
#[serial]
fn import_opencode_providers_from_live_updates_existing_provider_from_live() {
    with_test_home(|state, _| {
        let provider = opencode_provider("existing-opencode");
        state
            .db
            .save_provider(AppType::OpenCode.as_str(), &provider)
            .expect("seed existing opencode provider");

        let mut live_settings = provider.settings_config.clone();
        live_settings.as_object_mut().unwrap().remove("name");
        live_settings["npm"] = Value::String("@ai-sdk/anthropic".to_string());
        live_settings["models"]["gpt-4o"]["name"] = Value::String("Claude Sonnet".to_string());
        crate::opencode_config::set_provider(&provider.id, live_settings)
            .expect("seed edited live opencode provider");

        let updated = import_opencode_providers_from_live(state)
            .expect("import opencode providers from live");
        assert_eq!(updated, 1);

        let saved = state
            .db
            .get_provider_by_id(&provider.id, AppType::OpenCode.as_str())
            .expect("query updated opencode provider")
            .expect("opencode provider should exist");
        assert_eq!(saved.name, provider.name);
        assert_eq!(saved.settings_config["npm"], json!("@ai-sdk/anthropic"));
        assert_eq!(
            saved.settings_config["models"]["gpt-4o"]["name"],
            json!("Claude Sonnet")
        );
    });
}
#[test]
#[serial]
fn import_openclaw_providers_from_live_marks_provider_as_live_managed() {
    with_test_home(|state, _| {
        let mut provider = openclaw_provider("imported-openclaw");
        provider.settings_config["models"] = json!([
            {
                "id": "claude-sonnet-4",
                "name": "Claude Sonnet 4"
            }
        ]);
        crate::openclaw_config::set_provider(&provider.id, provider.settings_config.clone())
            .expect("seed openclaw live provider");

        let imported = import_openclaw_providers_from_live(state)
            .expect("import openclaw providers from live");
        assert_eq!(imported, 1);

        let saved = state
            .db
            .get_provider_by_id(&provider.id, AppType::OpenClaw.as_str())
            .expect("query imported openclaw provider")
            .expect("imported openclaw provider should exist");
        assert_eq!(
            saved
                .meta
                .as_ref()
                .and_then(|meta| meta.live_config_managed),
            Some(true),
            "providers imported from live should be treated as live-managed"
        );
    });
}

#[test]
#[serial]
fn import_openclaw_providers_from_live_updates_existing_provider_from_live() {
    with_test_home(|state, _| {
        let mut provider = openclaw_provider("existing-openclaw");
        provider.settings_config["models"] = json!([
            {
                "id": "claude-sonnet-4",
                "name": "Claude Sonnet 4"
            }
        ]);
        state
            .db
            .save_provider(AppType::OpenClaw.as_str(), &provider)
            .expect("seed existing openclaw provider");

        let mut live_settings = provider.settings_config.clone();
        live_settings["baseUrl"] = Value::String("https://api.example.com/v1".to_string());
        live_settings["models"][0]["name"] = Value::String("Claude Sonnet 4.1".to_string());
        crate::openclaw_config::set_provider(&provider.id, live_settings)
            .expect("seed edited live openclaw provider");

        let updated = import_openclaw_providers_from_live(state)
            .expect("import openclaw providers from live");
        assert_eq!(updated, 1);

        let saved = state
            .db
            .get_provider_by_id(&provider.id, AppType::OpenClaw.as_str())
            .expect("query updated openclaw provider")
            .expect("openclaw provider should exist");
        assert_eq!(saved.name, provider.name);
        assert_eq!(
            saved.settings_config["baseUrl"],
            json!("https://api.example.com/v1")
        );
        assert_eq!(
            saved.settings_config["models"][0]["name"],
            json!("Claude Sonnet 4.1")
        );
    });
}

#[test]
#[serial]
fn import_hermes_providers_from_live_updates_existing_provider_from_live() {
    with_test_home(|state, _| {
        let provider = hermes_provider("existing-hermes");
        state
            .db
            .save_provider(AppType::Hermes.as_str(), &provider)
            .expect("seed existing hermes provider");

        let mut live_settings = provider.settings_config.clone();
        live_settings["base_url"] = Value::String("https://api.hermes.example/v1".to_string());
        live_settings["models"]["gpt-4o"]["name"] = Value::String("GPT-4o Updated".to_string());
        crate::hermes_config::set_provider(&provider.id, live_settings)
            .expect("seed edited live hermes provider");

        let updated =
            import_hermes_providers_from_live(state).expect("import hermes providers from live");
        assert_eq!(updated, 1);

        let saved = state
            .db
            .get_provider_by_id(&provider.id, AppType::Hermes.as_str())
            .expect("query updated hermes provider")
            .expect("hermes provider should exist");
        assert_eq!(saved.name, provider.name);
        assert_eq!(
            saved.settings_config["base_url"],
            json!("https://api.hermes.example/v1")
        );
        // models are denormalized from YAML dict to UI-friendly array by
        // get_providers(), so access by index rather than dict key
        assert_eq!(
            saved.settings_config["models"][0]["name"],
            json!("GPT-4o Updated")
        );
        assert_eq!(saved.settings_config["models"][0]["id"], json!("gpt-4o"));
    });
}

#[test]
#[serial]
fn legacy_additive_provider_still_errors_on_live_config_parse_failure() {
    with_test_home(|state, home| {
        let provider = openclaw_provider("legacy-provider");
        state
            .db
            .save_provider(AppType::OpenClaw.as_str(), &provider)
            .expect("seed legacy provider without live_config_managed marker");

        let openclaw_dir = home.join(".openclaw");
        fs::create_dir_all(&openclaw_dir).expect("create openclaw dir");
        fs::write(openclaw_dir.join("openclaw.json"), "{ invalid json5")
            .expect("write malformed config");

        let mut updated = provider.clone();
        updated.name = "Legacy Edited".to_string();

        let err = ProviderService::update(state, AppType::OpenClaw, None, updated)
            .expect_err("legacy providers should still surface live parse errors");
        assert!(
            err.to_string().contains("Failed to parse OpenClaw config"),
            "expected parse error, got {err:?}"
        );
    });
}

#[test]
#[serial]
fn update_persists_non_current_omo_variants_in_database() {
    with_test_home(|state, _| {
        for category in ["omo", "omo-slim"] {
            let provider = opencode_omo_provider(&format!("{category}-provider"), category);
            state
                .db
                .save_provider(AppType::OpenCode.as_str(), &provider)
                .unwrap_or_else(|err| panic!("seed {category} provider: {err}"));

            let mut updated = provider.clone();
            updated.name = format!("Updated {category}");
            updated.settings_config["agents"]["writer"]["model"] =
                Value::String(format!("{category}-next-model"));

            ProviderService::update(state, AppType::OpenCode, None, updated)
                .unwrap_or_else(|err| panic!("update {category} provider: {err}"));

            let saved = state
                .db
                .get_provider_by_id(&provider.id, AppType::OpenCode.as_str())
                .unwrap_or_else(|err| panic!("query updated {category} provider: {err}"))
                .unwrap_or_else(|| panic!("{category} provider should exist"));

            assert_eq!(saved.name, format!("Updated {category}"));
            assert_eq!(
                saved.settings_config["agents"]["writer"]["model"],
                Value::String(format!("{category}-next-model")),
                "{category} updates should persist in the database"
            );
        }
    });
}

#[test]
#[serial]
fn update_current_omo_variant_rewrites_config_from_saved_provider() {
    with_test_home(|state, home| {
        for category in ["omo", "omo-slim"] {
            let provider = opencode_omo_provider(&format!("{category}-current"), category);
            state
                .db
                .save_provider(AppType::OpenCode.as_str(), &provider)
                .unwrap_or_else(|err| panic!("seed current {category} provider: {err}"));
            state
                .db
                .set_omo_provider_current(AppType::OpenCode.as_str(), &provider.id, category)
                .unwrap_or_else(|err| panic!("set current {category} provider: {err}"));

            let mut updated = provider.clone();
            updated.name = format!("Current {category} updated");
            updated.settings_config["agents"]["writer"]["model"] =
                Value::String(format!("{category}-saved-model"));
            updated.settings_config["otherFields"]["theme"] =
                Value::String(format!("{category}-light"));

            ProviderService::update(state, AppType::OpenCode, None, updated)
                .unwrap_or_else(|err| panic!("update current {category} provider: {err}"));

            let saved = state
                .db
                .get_provider_by_id(&provider.id, AppType::OpenCode.as_str())
                .unwrap_or_else(|err| panic!("query current {category} provider: {err}"))
                .unwrap_or_else(|| panic!("current {category} provider should exist"));
            assert_eq!(saved.name, format!("Current {category} updated"));

            let written = fs::read_to_string(omo_config_path(home, category))
                .unwrap_or_else(|err| panic!("read written {category} config: {err}"));
            let written_json: Value = serde_json::from_str(&written)
                .unwrap_or_else(|err| panic!("parse written {category} config: {err}"));

            assert_eq!(
                written_json["agents"]["writer"]["model"],
                Value::String(format!("{category}-saved-model")),
                "{category} config should be written from the saved provider state"
            );
            assert_eq!(
                written_json["theme"],
                Value::String(format!("{category}-light")),
                "{category} top-level config should reflect updated otherFields"
            );
        }
    });
}

#[test]
#[serial]
fn update_current_omo_variant_does_not_persist_database_when_file_write_fails() {
    with_test_home(|state, home| {
        let provider = opencode_omo_provider("omo-current", "omo");
        state
            .db
            .save_provider(AppType::OpenCode.as_str(), &provider)
            .unwrap_or_else(|err| panic!("seed current omo provider: {err}"));
        state
            .db
            .set_omo_provider_current(AppType::OpenCode.as_str(), &provider.id, "omo")
            .unwrap_or_else(|err| panic!("set current omo provider: {err}"));

        let config_dir = home.join(".config").join("opencode");
        fs::create_dir_all(config_dir.parent().expect("config dir parent"))
            .expect("create .config dir");
        fs::write(&config_dir, "not a directory").expect("block opencode config dir");

        let mut updated = provider.clone();
        updated.name = "Current omo updated".to_string();
        updated.settings_config["agents"]["writer"]["model"] =
            Value::String("omo-saved-model".to_string());

        ProviderService::update(state, AppType::OpenCode, None, updated)
            .expect_err("update should fail when current omo file write fails");

        let saved = state
            .db
            .get_provider_by_id(&provider.id, AppType::OpenCode.as_str())
            .unwrap_or_else(|err| panic!("query current omo provider: {err}"))
            .unwrap_or_else(|| panic!("current omo provider should exist"));

        assert_eq!(saved.name, provider.name);
        assert_eq!(
            saved.settings_config["agents"]["writer"]["model"],
            provider.settings_config["agents"]["writer"]["model"],
            "database should remain unchanged when file write fails"
        );
    });
}

#[test]
#[serial]
fn update_current_omo_variant_rolls_back_file_when_plugin_sync_fails() {
    with_test_home(|state, home| {
        let provider = opencode_omo_provider("omo-current", "omo");
        state
            .db
            .save_provider(AppType::OpenCode.as_str(), &provider)
            .unwrap_or_else(|err| panic!("seed current omo provider: {err}"));
        state
            .db
            .set_omo_provider_current(AppType::OpenCode.as_str(), &provider.id, "omo")
            .unwrap_or_else(|err| panic!("set current omo provider: {err}"));

        let config_path = omo_config_path(home, "omo");
        fs::create_dir_all(config_path.parent().expect("omo config parent"))
            .expect("create omo config dir");
        let previous_content = serde_json::to_string_pretty(&json!({
            "theme": "legacy-live-theme",
            "agents": {
                "writer": {
                    "model": "legacy-live-model"
                }
            },
            "categories": {
                "default": ["writer"]
            }
        }))
        .expect("serialize previous config");
        fs::write(&config_path, &previous_content).expect("seed previous omo config");

        let opencode_config_path = home.join(".config").join("opencode").join("opencode.json");
        fs::write(&opencode_config_path, "{ invalid json").expect("seed malformed opencode");

        let mut updated = provider.clone();
        updated.name = "Current omo updated".to_string();
        updated.settings_config["agents"]["writer"]["model"] =
            Value::String("omo-saved-model".to_string());
        updated.settings_config["otherFields"]["theme"] = Value::String("omo-light".to_string());

        ProviderService::update(state, AppType::OpenCode, None, updated)
            .expect_err("update should fail when plugin sync fails");

        let saved = state
            .db
            .get_provider_by_id(&provider.id, AppType::OpenCode.as_str())
            .unwrap_or_else(|err| panic!("query current omo provider: {err}"))
            .unwrap_or_else(|| panic!("current omo provider should exist"));

        assert_eq!(saved.name, provider.name);
        assert_eq!(
            saved.settings_config["agents"]["writer"]["model"],
            provider.settings_config["agents"]["writer"]["model"],
            "database should remain unchanged when plugin sync fails"
        );

        let written =
            fs::read_to_string(&config_path).expect("read rolled back omo config content");
        assert_eq!(
            written, previous_content,
            "OMO config should roll back to its previous on-disk contents"
        );
    });
}

#[test]
fn merge_universal_child_meta_handles_missing_sides() {
    assert!(ProviderService::merge_universal_child_meta(None, None).is_none());

    let existing = ProviderMeta {
        api_format: Some("openai_chat".to_string()),
        ..ProviderMeta::default()
    };
    let kept = ProviderService::merge_universal_child_meta(Some(existing), None)
        .expect("existing meta kept");
    assert_eq!(kept.api_format.as_deref(), Some("openai_chat"));

    let universal = ProviderMeta {
        cost_multiplier: Some("2".to_string()),
        ..ProviderMeta::default()
    };
    let taken = ProviderService::merge_universal_child_meta(None, Some(universal))
        .expect("universal meta used");
    assert_eq!(taken.cost_multiplier.as_deref(), Some("2"));
    assert!(taken.api_format.is_none());
}

#[test]
fn merge_universal_child_meta_merges_field_wise() {
    let existing = ProviderMeta {
        api_format: Some("openai_chat".to_string()),
        cost_multiplier: Some("1.5".to_string()),
        limit_daily_usd: Some("10".to_string()),
        limit_monthly_usd: Some("200".to_string()),
        usage_script: Some(usage_script_with_credentials(
            Some("usage-key"),
            Some("https://usage.example"),
            Some("custom"),
        )),
        ..ProviderMeta::default()
    };
    let universal = ProviderMeta {
        cost_multiplier: Some("3".to_string()),
        ..ProviderMeta::default()
    };

    let merged = ProviderService::merge_universal_child_meta(Some(existing), Some(universal))
        .expect("merged meta");

    assert_eq!(merged.cost_multiplier.as_deref(), Some("3"));
    assert_eq!(merged.api_format.as_deref(), Some("openai_chat"));
    assert_eq!(merged.limit_daily_usd.as_deref(), Some("10"));
    assert_eq!(merged.limit_monthly_usd.as_deref(), Some("200"));
    let script = merged.usage_script.expect("usage script kept");
    assert_eq!(script.api_key.as_deref(), Some("usage-key"));
    assert_eq!(script.base_url.as_deref(), Some("https://usage.example"));
}

#[test]
fn update_sort_order_applies_new_order() {
    let state = AppState::new(Arc::new(Database::memory().expect("in-memory database")));
    for id in ["first", "second", "third"] {
        let provider = Provider::with_id(
            id.to_string(),
            id.to_string(),
            json!({ "env": { "ANTHROPIC_AUTH_TOKEN": format!("key-{id}") } }),
            None,
        );
        state
            .db
            .save_provider(AppType::Claude.as_str(), &provider)
            .expect("save provider");
    }

    let updates = [("third", 0), ("first", 1), ("second", 2), ("unknown", 3)]
        .into_iter()
        .map(|(id, sort_index)| ProviderSortUpdate {
            id: id.to_string(),
            sort_index,
        })
        .collect();
    let result = ProviderService::update_sort_order(&state, AppType::Claude, updates)
        .expect("update sort order");
    assert!(result);

    let providers = ProviderService::list(&state, AppType::Claude).expect("list providers");
    let order: Vec<&str> = providers.keys().map(String::as_str).collect();
    assert_eq!(order, vec!["third", "first", "second"]);
    assert_eq!(
        providers["first"].settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
        json!("key-first")
    );
}
