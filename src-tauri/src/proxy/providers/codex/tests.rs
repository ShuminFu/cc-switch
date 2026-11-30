//! Tests of `codex.rs` (moved from the inline module, CCS-607).

use super::*;
use serde_json::json;

fn create_provider(config: serde_json::Value) -> Provider {
    Provider {
        id: "test".to_string(),
        name: "Test Codex".to_string(),
        settings_config: config,
        website_url: None,
        category: Some("codex".to_string()),
        created_at: None,
        sort_index: None,
        notes: None,
        meta: None,
        icon: None,
        icon_color: None,
        in_failover_queue: false,
    }
}

#[test]
fn grok_build_toml_exposes_upstream_credentials_and_model() {
    let adapter = CodexAdapter::new();
    let provider = create_provider(json!({
        "config": r#"
[models]
default = "grok-4.5"

[model."grok-4.5"]
model = "upstream-grok-model"
base_url = "https://relay.example.com/v1/"
name = "Example Relay"
api_key = "grok-secret"
api_backend = "responses"
context_window = 500000
"#
    }));

    assert_eq!(
        adapter.extract_base_url(&provider).unwrap(),
        "https://relay.example.com/v1"
    );
    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "grok-secret");
    assert_eq!(auth.strategy, AuthStrategy::Bearer);
    assert_eq!(
        codex_provider_upstream_model(&provider).as_deref(),
        Some("upstream-grok-model")
    );
}

#[test]
fn official_provider_uses_fixed_chatgpt_backend_without_stored_key() {
    let mut provider = create_provider(json!({ "auth": {}, "config": "" }));
    provider.id = "codex-official".to_string();
    provider.category = Some("official".to_string());
    let adapter = CodexAdapter::new();

    assert!(is_codex_official_provider(&provider));
    assert_eq!(
        adapter
            .extract_base_url(&provider)
            .expect("official base url"),
        "https://chatgpt.com/backend-api/codex"
    );
    assert!(adapter.extract_auth(&provider).is_none());
    assert_eq!(
        adapter.build_url(
            "https://chatgpt.com/backend-api/codex",
            "/responses/compact"
        ),
        "https://chatgpt.com/backend-api/codex/responses/compact"
    );
}

#[test]
fn prompt_cache_routing_auto_enables_known_upstreams_only() {
    let kimi = create_provider(json!({
        "config": r#"
model_provider = "custom"
[model_providers.custom]
base_url = "https://api.kimi.com/coding/v1"
wire_api = "responses"
"#
    }));
    let openai = create_provider(json!({
        "base_url": "https://api.openai.com/v1"
    }));
    let unknown = create_provider(json!({
        "base_url": "https://strict.example.com/v1"
    }));

    assert!(should_send_codex_chat_prompt_cache_key(&kimi));
    assert!(should_send_codex_chat_prompt_cache_key(&openai));
    assert!(!should_send_codex_chat_prompt_cache_key(&unknown));
}

#[test]
fn prompt_cache_routing_user_override_wins_over_auto_detection() {
    let mut kimi = create_provider(json!({
        "base_url": "https://api.kimi.com/coding/v1"
    }));
    kimi.meta = Some(crate::provider::ProviderMeta {
        prompt_cache_routing: Some("disabled".to_string()),
        ..Default::default()
    });
    assert!(!should_send_codex_chat_prompt_cache_key(&kimi));

    let mut unknown = create_provider(json!({
        "base_url": "https://strict.example.com/v1"
    }));
    unknown.meta = Some(crate::provider::ProviderMeta {
        prompt_cache_routing: Some("enabled".to_string()),
        ..Default::default()
    });
    assert!(should_send_codex_chat_prompt_cache_key(&unknown));
}

#[test]
fn prompt_cache_key_prefers_explicit_key_then_real_session() {
    let provider = create_provider(json!({
        "base_url": "https://api.kimi.com/coding/v1"
    }));
    let mut explicit_body = json!({ "model": "kimi-for-coding" });
    assert!(inject_codex_chat_prompt_cache_key(
        &provider,
        &mut explicit_body,
        Some("request-key"),
        Some("session-key"),
    ));
    assert_eq!(explicit_body["prompt_cache_key"], "request-key");

    let mut session_body = json!({ "model": "kimi-for-coding" });
    assert!(inject_codex_chat_prompt_cache_key(
        &provider,
        &mut session_body,
        None,
        Some("session-key"),
    ));
    assert_eq!(session_body["prompt_cache_key"], "session-key");
}

#[test]
fn prompt_cache_key_is_not_injected_without_real_session_or_support() {
    let kimi = create_provider(json!({
        "base_url": "https://api.kimi.com/coding/v1"
    }));
    let mut no_session_body = json!({ "model": "kimi-for-coding" });
    assert!(!inject_codex_chat_prompt_cache_key(
        &kimi,
        &mut no_session_body,
        None,
        None,
    ));
    assert!(no_session_body.get("prompt_cache_key").is_none());

    let unknown = create_provider(json!({
        "base_url": "https://strict.example.com/v1"
    }));
    let mut unsupported_body = json!({ "model": "other" });
    assert!(!inject_codex_chat_prompt_cache_key(
        &unknown,
        &mut unsupported_body,
        Some("request-key"),
        Some("session-key"),
    ));
    assert!(unsupported_body.get("prompt_cache_key").is_none());
}

#[test]
fn test_extract_base_url_direct() {
    let adapter = CodexAdapter::new();
    let provider = create_provider(json!({
        "base_url": "https://api.openai.com/v1"
    }));

    let url = adapter.extract_base_url(&provider).unwrap();
    assert_eq!(url, "https://api.openai.com/v1");
}

#[test]
fn test_extract_auth_from_auth_field() {
    let adapter = CodexAdapter::new();
    let provider = create_provider(json!({
        "auth": {
            "OPENAI_API_KEY": "sk-test-key-12345678"
        }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-test-key-12345678");
    assert_eq!(auth.strategy, AuthStrategy::Bearer);
}

#[test]
fn test_extract_auth_falls_back_to_config_bearer_when_auth_key_empty() {
    let adapter = CodexAdapter::new();
    let provider = create_provider(json!({
        "auth": {
            "OPENAI_API_KEY": ""
        },
        "config": r#"model_provider = "custom"

[model_providers.custom]
experimental_bearer_token = "sk-config-key"
"#
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-config-key");
    assert_eq!(auth.strategy, AuthStrategy::Bearer);
}

#[test]
fn test_extract_auth_from_env() {
    let adapter = CodexAdapter::new();
    let provider = create_provider(json!({
        "env": {
            "OPENAI_API_KEY": "sk-env-key-12345678"
        }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.api_key, "sk-env-key-12345678");
}

#[test]
fn test_build_url() {
    let adapter = CodexAdapter::new();
    let url = adapter.build_url("https://api.openai.com/v1", "/responses");
    assert_eq!(url, "https://api.openai.com/v1/responses");
}

// ==================== anthropic upstream detection ====================

#[test]
fn test_uses_anthropic_from_settings_api_format() {
    let provider = create_provider(json!({ "apiFormat": "anthropic" }));
    assert!(codex_provider_uses_anthropic(&provider));

    let provider = create_provider(json!({ "api_format": "anthropic_messages" }));
    assert!(codex_provider_uses_anthropic(&provider));
}

#[test]
fn test_uses_anthropic_from_meta_api_format() {
    let mut provider = create_provider(json!({}));
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("anthropic".to_string()),
        ..Default::default()
    });
    assert!(codex_provider_uses_anthropic(&provider));
}

#[test]
fn test_uses_anthropic_from_toml_wire_api() {
    let provider = create_provider(json!({
        "config": r#"model_provider = "custom"

[model_providers.custom]
wire_api = "anthropic"
"#
    }));
    assert!(codex_provider_uses_anthropic(&provider));
}

#[test]
fn test_anthropic_false_for_chat_and_responses() {
    let chat = create_provider(json!({ "apiFormat": "openai_chat" }));
    assert!(!codex_provider_uses_anthropic(&chat));
    let responses = create_provider(json!({ "apiFormat": "openai_responses" }));
    assert!(!codex_provider_uses_anthropic(&responses));
}

#[test]
fn test_anthropic_and_chat_are_mutually_exclusive() {
    let anth = create_provider(json!({ "apiFormat": "anthropic" }));
    assert!(codex_provider_uses_anthropic(&anth));
    assert!(!codex_provider_uses_chat_completions(&anth));

    let chat = create_provider(json!({ "apiFormat": "openai_chat" }));
    assert!(codex_provider_uses_chat_completions(&chat));
    assert!(!codex_provider_uses_anthropic(&chat));
}

#[test]
fn test_should_convert_responses_to_anthropic_path_guard() {
    let provider = create_provider(json!({ "apiFormat": "anthropic" }));
    assert!(should_convert_codex_responses_to_anthropic(
        &provider,
        "/responses"
    ));
    assert!(should_convert_codex_responses_to_anthropic(
        &provider,
        "/v1/responses/compact"
    ));
    assert!(should_convert_codex_responses_to_anthropic(
        &provider,
        "/responses?x=1"
    ));
    assert!(!should_convert_codex_responses_to_anthropic(
        &provider,
        "/chat/completions"
    ));
}

#[test]
fn test_resolve_catalog_profile_matches_router() {
    use crate::codex_config::CodexCatalogToolProfile;

    // Anthropic declared only via TOML wire_api (no meta.api_format) must still
    // resolve to the Anthropic catalog profile — this is the routing/catalog
    // divergence that let apply_patch leak through.
    let toml_anthropic = create_provider(json!({
        "config": r#"model_provider = "custom"

[model_providers.custom]
wire_api = "anthropic"
"#
    }));
    assert_eq!(
        resolve_codex_catalog_tool_profile(&toml_anthropic),
        CodexCatalogToolProfile::Anthropic
    );

    // Anthropic via settings apiFormat.
    let settings_anthropic = create_provider(json!({ "apiFormat": "anthropic" }));
    assert_eq!(
        resolve_codex_catalog_tool_profile(&settings_anthropic),
        CodexCatalogToolProfile::Anthropic
    );

    // Native openai_responses (meta) → NativeResponses; chat → ProxyChat.
    let mut native = create_provider(json!({}));
    native.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_responses".to_string()),
        ..Default::default()
    });
    assert_eq!(
        resolve_codex_catalog_tool_profile(&native),
        CodexCatalogToolProfile::NativeResponses
    );

    let chat = create_provider(json!({ "apiFormat": "openai_chat" }));
    assert_eq!(
        resolve_codex_catalog_tool_profile(&chat),
        CodexCatalogToolProfile::ProxyChat
    );
}

#[test]
fn test_apply_codex_upstream_model_preserves_one_m_catalog_model() {
    // Regression for the [1m] path: a request model carrying the [1m] marker must
    // match its catalog entry and be preserved (not overridden by the provider
    // default) so the transform can later strip [1m] and emit the context-1m beta.
    // This only works because the forwarder no longer strips [1m] before this call
    // on the Anthropic path.
    let provider = create_provider(json!({
        "config": r#"model_provider = "custom"
model = "claude-opus-4-1"

[model_providers.custom]
wire_api = "anthropic"
"#,
        "modelCatalog": {
            "models": [
                { "model": "claude-opus-4-1[1m]" }
            ]
        }
    }));
    let mut body = json!({ "model": "claude-opus-4-1[1m]", "input": "hi" });
    let result = apply_codex_upstream_model(&provider, &mut body);
    assert_eq!(result.as_deref(), Some("claude-opus-4-1[1m]"));
    assert_eq!(
        body.get("model").and_then(|v| v.as_str()),
        Some("claude-opus-4-1[1m]")
    );
}

#[test]
fn test_anthropic_auth_defaults_to_bearer() {
    // No meta.apiKeyField (defaults to ANTHROPIC_AUTH_TOKEN) → Authorization: Bearer only
    let adapter = CodexAdapter::new();
    let provider = create_provider(json!({
        "apiFormat": "anthropic",
        "auth": { "OPENAI_API_KEY": "sk-anthropic-key-123" }
    }));

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.strategy, AuthStrategy::Bearer);

    let headers = adapter.get_auth_headers(&auth).unwrap();
    let names: Vec<String> = headers
        .iter()
        .map(|(name, _)| name.as_str().to_string())
        .collect();
    assert_eq!(names, vec!["authorization".to_string()]);
}

#[test]
fn test_anthropic_auth_x_api_key_when_selected() {
    // meta.apiKeyField = ANTHROPIC_API_KEY → x-api-key only
    let adapter = CodexAdapter::new();
    let mut provider = create_provider(json!({
        "apiFormat": "anthropic",
        "auth": { "OPENAI_API_KEY": "sk-anthropic-key-123" }
    }));
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("anthropic".to_string()),
        api_key_field: Some("ANTHROPIC_API_KEY".to_string()),
        ..Default::default()
    });

    let auth = adapter.extract_auth(&provider).unwrap();
    assert_eq!(auth.strategy, AuthStrategy::Anthropic);

    let headers = adapter.get_auth_headers(&auth).unwrap();
    let names: Vec<String> = headers
        .iter()
        .map(|(name, _)| name.as_str().to_string())
        .collect();
    assert_eq!(names, vec!["x-api-key".to_string()]);
}

#[test]
fn test_build_url_origin_adds_v1() {
    let adapter = CodexAdapter::new();
    let url = adapter.build_url("https://api.openai.com", "/responses");
    assert_eq!(url, "https://api.openai.com/v1/responses");
}

#[test]
fn test_build_url_custom_prefix_no_v1() {
    let adapter = CodexAdapter::new();
    let url = adapter.build_url("https://example.com/openai", "/responses");
    assert_eq!(url, "https://example.com/openai/responses");
}

#[test]
fn test_build_url_dedup_v1() {
    let adapter = CodexAdapter::new();
    // base_url 已包含 /v1，endpoint 也包含 /v1
    let url = adapter.build_url("https://www.packyapi.com/v1", "/v1/responses");
    assert_eq!(url, "https://www.packyapi.com/v1/responses");
}

// 官方客户端检测测试
#[test]
fn test_is_official_client_vscode() {
    assert!(CodexAdapter::is_official_client("codex_vscode/1.0.0"));
    assert!(CodexAdapter::is_official_client("codex_vscode/2.3.4"));
    assert!(CodexAdapter::is_official_client("codex_vscode/0.1"));
}

#[test]
fn test_is_official_client_cli() {
    assert!(CodexAdapter::is_official_client("codex_cli_rs/1.0.0"));
    assert!(CodexAdapter::is_official_client("codex_cli_rs/0.5.2"));
}

#[test]
fn test_is_not_official_client() {
    assert!(!CodexAdapter::is_official_client("Mozilla/5.0"));
    assert!(!CodexAdapter::is_official_client("curl/7.68.0"));
    assert!(!CodexAdapter::is_official_client("python-requests/2.25.1"));
    assert!(!CodexAdapter::is_official_client("codex_other/1.0.0"));
    assert!(!CodexAdapter::is_official_client(""));
}

#[test]
fn test_is_official_client_partial_match() {
    // 必须从开头匹配
    assert!(!CodexAdapter::is_official_client("some codex_vscode/1.0.0"));
    assert!(!CodexAdapter::is_official_client(
        "prefix_codex_cli_rs/1.0.0"
    ));
}

#[test]
fn test_codex_provider_uses_chat_completions_from_active_wire_api() {
    let provider = create_provider(json!({
        "config": r#"
model_provider = "chat_only"
model = "gpt-5"

[model_providers.chat_only]
name = "Chat Only"
base_url = "https://example.com/v1"
wire_api = "chat"
"#
    }));

    assert!(codex_provider_uses_chat_completions(&provider));
    assert!(should_convert_codex_responses_to_chat(
        &provider,
        "/responses?stream=true"
    ));
    assert!(!should_convert_codex_responses_to_chat(
        &provider,
        "/chat/completions"
    ));
}

#[test]
fn test_codex_provider_uses_chat_completions_from_full_chat_url() {
    let provider = create_provider(json!({
        "base_url": "https://example.com/v1/chat/completions"
    }));

    assert!(codex_provider_uses_chat_completions(&provider));
    assert!(should_convert_codex_responses_to_chat(
        &provider,
        "/v1/responses/compact"
    ));
}

#[test]
fn test_codex_provider_uses_chat_completions_from_meta_api_format_for_compact() {
    let mut provider = create_provider(json!({
        "base_url": "https://example.com/v1"
    }));
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_chat".to_string()),
        ..Default::default()
    });

    assert!(codex_provider_uses_chat_completions(&provider));
    assert!(should_convert_codex_responses_to_chat(
        &provider,
        "/responses/compact?stream=true"
    ));
}

#[test]
fn test_codex_provider_uses_chat_completions_from_meta_api_format_for_responses() {
    let mut provider = create_provider(json!({
        "base_url": "https://api.deepseek.com/v1"
    }));
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_chat".to_string()),
        ..Default::default()
    });

    assert!(should_convert_codex_responses_to_chat(
        &provider,
        "/v1/responses"
    ));
}

#[test]
fn test_apply_codex_chat_upstream_model_uses_provider_config_model() {
    let mut provider = create_provider(json!({
        "config": r#"
model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#
    }));
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_chat".to_string()),
        ..Default::default()
    });
    let mut body = json!({
        "model": "placeholder-client-model",
        "input": "ping"
    });

    let upstream_model = apply_codex_chat_upstream_model(&provider, &mut body);

    assert_eq!(upstream_model.as_deref(), Some("deepseek-v4-flash"));
    assert_eq!(
        body.get("model").and_then(|v| v.as_str()),
        Some("deepseek-v4-flash")
    );
}

#[test]
fn test_apply_codex_chat_upstream_model_preserves_catalog_model_selection() {
    let mut provider = create_provider(json!({
        "config": r#"
model_provider = "deepseek"
model = "deepseek-v4-flash"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com/v1"
wire_api = "responses"
"#,
        "modelCatalog": {
            "models": [
                { "model": "deepseek-v4-flash" },
                { "model": "kimi-k2" }
            ]
        }
    }));
    provider.meta = Some(crate::provider::ProviderMeta {
        api_format: Some("openai_chat".to_string()),
        ..Default::default()
    });
    let mut body = json!({
        "model": "kimi-k2",
        "input": "ping"
    });

    let upstream_model = apply_codex_chat_upstream_model(&provider, &mut body);

    assert_eq!(upstream_model.as_deref(), Some("kimi-k2"));
    assert_eq!(body.get("model").and_then(|v| v.as_str()), Some("kimi-k2"));
}

#[test]
fn test_resolve_codex_chat_reasoning_infers_deepseek_effort_support() {
    let provider = create_provider(json!({
        "config": r#"
model_provider = "deepseek"
model = "deepseek-v4-pro"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com"
wire_api = "chat"
"#
    }));

    let config =
        resolve_codex_chat_reasoning_config(&provider, &json!({ "model": "deepseek-v4-pro" }))
            .unwrap();

    assert_eq!(config.supports_thinking, Some(true));
    assert_eq!(config.supports_effort, Some(true));
    assert_eq!(config.effort_value_mode.as_deref(), Some("deepseek"));
}

#[test]
fn test_resolve_codex_chat_reasoning_explicit_meta_overrides_inference() {
    let mut provider = create_provider(json!({
        "config": r#"
model_provider = "deepseek"
model = "deepseek-v4-pro"

[model_providers.deepseek]
name = "DeepSeek"
base_url = "https://api.deepseek.com"
wire_api = "chat"
"#
    }));
    provider.meta = Some(crate::provider::ProviderMeta {
        codex_chat_reasoning: Some(CodexChatReasoningConfig {
            supports_thinking: Some(false),
            supports_effort: Some(false),
            thinking_param: Some("none".to_string()),
            effort_param: Some("none".to_string()),
            effort_value_mode: None,
            output_format: Some("auto".to_string()),
        }),
        ..Default::default()
    });

    let config =
        resolve_codex_chat_reasoning_config(&provider, &json!({ "model": "deepseek-v4-pro" }))
            .unwrap();

    assert_eq!(config.supports_thinking, Some(false));
    assert_eq!(config.supports_effort, Some(false));
    assert_eq!(config.thinking_param.as_deref(), Some("none"));
}

#[test]
fn test_resolve_codex_chat_reasoning_openrouter_platform_overrides_model() {
    let provider = create_provider(json!({
        "config": r#"
model_provider = "openrouter"
model = "deepseek/deepseek-chat-v3.1"

[model_providers.openrouter]
name = "OpenRouter"
base_url = "https://openrouter.ai/api/v1"
wire_api = "chat"
"#
    }));

    // 模型名含 "deepseek"，但平台是 OpenRouter —— 平台规则必须覆盖模型规则。
    let config = resolve_codex_chat_reasoning_config(
        &provider,
        &json!({ "model": "deepseek/deepseek-chat-v3.1" }),
    )
    .unwrap();

    assert_eq!(config.thinking_param.as_deref(), Some("none"));
    assert_eq!(config.effort_param.as_deref(), Some("reasoning.effort"));
    assert_eq!(config.effort_value_mode.as_deref(), Some("openrouter"));
    assert_eq!(config.supports_effort, Some(true));
}

#[test]
fn test_resolve_codex_chat_reasoning_siliconflow_platform_overrides_minimax() {
    let provider = create_provider(json!({
        "config": r#"
model_provider = "siliconflow"
model = "MiniMaxAI/MiniMax-M2.7"

[model_providers.siliconflow]
name = "SiliconFlow"
base_url = "https://api.siliconflow.cn/v1"
wire_api = "chat"
"#
    }));

    // 模型是 MiniMax（官方用 reasoning_split），但平台是 SiliconFlow —— 应走平台的 enable_thinking。
    let config = resolve_codex_chat_reasoning_config(
        &provider,
        &json!({ "model": "MiniMaxAI/MiniMax-M2.7" }),
    )
    .unwrap();

    assert_eq!(config.thinking_param.as_deref(), Some("enable_thinking"));
    assert_eq!(config.supports_effort, Some(false));
    assert_eq!(config.output_format.as_deref(), Some("reasoning_content"));
}
