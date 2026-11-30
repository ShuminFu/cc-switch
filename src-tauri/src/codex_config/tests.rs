use super::*;
use serde_json::json;

#[test]
fn catalog_tool_profile_from_api_format() {
    assert_eq!(
        CodexCatalogToolProfile::from_api_format(Some("anthropic")),
        CodexCatalogToolProfile::Anthropic
    );
    assert_eq!(
        CodexCatalogToolProfile::from_api_format(Some("openai_responses")),
        CodexCatalogToolProfile::NativeResponses
    );
    assert_eq!(
        CodexCatalogToolProfile::from_api_format(Some("openai_chat")),
        CodexCatalogToolProfile::ProxyChat
    );
    assert_eq!(
        CodexCatalogToolProfile::from_api_format(None),
        CodexCatalogToolProfile::ProxyChat
    );
}

#[test]
fn unified_session_bucket_injects_for_empty_official_config() {
    let injected = inject_codex_unified_session_bucket("").expect("inject");
    let doc: toml::Table = toml::from_str(&injected).expect("parse injected config");

    assert_eq!(
        doc.get("model_provider").and_then(|v| v.as_str()),
        Some(CC_SWITCH_CODEX_MODEL_PROVIDER_ID)
    );
    let custom = doc["model_providers"][CC_SWITCH_CODEX_MODEL_PROVIDER_ID]
        .as_table()
        .expect("custom provider table");
    assert_eq!(custom.get("name").and_then(|v| v.as_str()), Some("OpenAI"));
    assert_eq!(
        custom.get("requires_openai_auth").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        custom.get("supports_websockets").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        custom.get("wire_api").and_then(|v| v.as_str()),
        Some("responses")
    );
}

#[test]
fn official_proxy_route_uses_native_auth_and_local_responses_provider() {
    let input = r#"model = "gpt-5.4"
experimental_bearer_token = "PROXY_MANAGED"

[mcp_servers.example]
command = "example"
"#;
    let output = apply_codex_official_proxy_route(input, "http://127.0.0.1:15721/v1")
        .expect("apply official proxy route");
    let doc: toml::Value = toml::from_str(&output).expect("parse output");

    assert_eq!(
        doc.get("model_provider").and_then(toml::Value::as_str),
        Some(CC_SWITCH_CODEX_OFFICIAL_PROXY_PROVIDER_ID)
    );
    assert!(doc.get("experimental_bearer_token").is_none());
    assert!(
        doc.get("mcp_servers").is_some(),
        "unrelated config survives"
    );

    let provider = &doc["model_providers"][CC_SWITCH_CODEX_OFFICIAL_PROXY_PROVIDER_ID];
    assert_eq!(
        provider.get("base_url").and_then(toml::Value::as_str),
        Some("http://127.0.0.1:15721/v1")
    );
    assert_eq!(
        provider
            .get("requires_openai_auth")
            .and_then(toml::Value::as_bool),
        Some(true)
    );
    assert_eq!(
        provider
            .get("supports_websockets")
            .and_then(toml::Value::as_bool),
        Some(false)
    );
    assert!(codex_config_has_official_proxy_route(&output));
}

#[test]
fn official_proxy_route_cleanup_only_removes_owned_provider() {
    let projected =
        apply_codex_official_proxy_route("model = \"gpt-5.4\"\n", "http://127.0.0.1:15721/v1")
            .expect("project");
    let cleaned = remove_codex_official_proxy_route(&projected).expect("clean");
    let doc: toml::Value = toml::from_str(&cleaned).expect("parse cleaned");
    assert!(doc.get("model_provider").is_none());
    assert!(doc.get("model_providers").is_none());
    assert_eq!(
        doc.get("model").and_then(toml::Value::as_str),
        Some("gpt-5.4")
    );
}

#[test]
fn official_proxy_route_rejects_non_table_model_providers_without_panicking() {
    for input in [
        "model_providers = 3\n",
        "[[model_providers]]\nname = \"broken\"\n",
    ] {
        let result = apply_codex_official_proxy_route(input, "http://127.0.0.1:15721/v1");
        assert!(result.is_err());
    }
}

#[test]
fn official_proxy_route_normalizes_inline_tables_and_cleans_stale_placeholder() {
    let input = r#"model_provider = "rightcode"
model_providers = { rightcode = { name = "RightCode", experimental_bearer_token = "PROXY_MANAGED" } }
"#;
    let projected = apply_codex_official_proxy_route(input, "http://127.0.0.1:15721/v1")
        .expect("project inline provider table");
    let projected_doc: toml::Value = toml::from_str(&projected).expect("parse projected");
    assert!(projected_doc["model_providers"]["rightcode"]
        .get("experimental_bearer_token")
        .is_none());
    assert!(projected_doc["model_providers"]
        .get(CC_SWITCH_CODEX_OFFICIAL_PROXY_PROVIDER_ID)
        .is_some());

    let cleaned = remove_codex_official_proxy_route(&projected).expect("clean projected");
    let cleaned_doc: toml::Value = toml::from_str(&cleaned).expect("parse cleaned");
    assert!(cleaned_doc.get("model_provider").is_none());
    assert!(cleaned_doc["model_providers"].get("rightcode").is_some());
    assert!(cleaned_doc["model_providers"]
        .get(CC_SWITCH_CODEX_OFFICIAL_PROXY_PROVIDER_ID)
        .is_none());
}

#[test]
fn unified_session_bucket_preserves_other_keys_and_explicit_routing() {
    let with_catalog = "model_catalog_json = \"cc-switch-model-catalog.json\"\n";
    let injected = inject_codex_unified_session_bucket(with_catalog).expect("inject");
    assert!(injected.contains("model_catalog_json"));
    assert!(injected.contains("model_provider = \"custom\""));

    // 用户显式指定过 model_provider 的官方配置不被覆盖
    let explicit = "model_provider = \"openai_https\"\n";
    let unchanged = inject_codex_unified_session_bucket(explicit).expect("inject");
    assert_eq!(unchanged, explicit);
}

#[test]
fn unified_session_bucket_skips_conflicting_custom_table() {
    // 残留的非注入形态 custom 表：设置 model_provider 会把官方流量
    // 路由到表里的第三方端点，必须整体拒绝注入。
    let stale = r#"[model_providers.custom]
name = "Relay"
base_url = "https://relay.example/v1"
"#;
    let unchanged = inject_codex_unified_session_bucket(stale).expect("inject");
    assert_eq!(unchanged, stale);

    // 已是注入形态的 custom 表（如重复注入）则照常补上 model_provider
    let injected_once = inject_codex_unified_session_bucket("").expect("inject");
    let reinjected = inject_codex_unified_session_bucket(&injected_once).expect("re-inject");
    assert_eq!(reinjected, injected_once);
}

#[test]
fn unified_session_bucket_strip_round_trips_injection() {
    let injected = inject_codex_unified_session_bucket("").expect("inject");
    let stripped = strip_codex_unified_session_bucket(&injected).expect("strip");
    assert_eq!(stripped.trim(), "");

    let with_catalog = "model_catalog_json = \"cc-switch-model-catalog.json\"\n";
    let injected = inject_codex_unified_session_bucket(with_catalog).expect("inject");
    let stripped = strip_codex_unified_session_bucket(&injected).expect("strip");
    assert_eq!(stripped, with_catalog);
}

#[test]
fn unified_session_bucket_strip_keeps_third_party_custom_entry() {
    // 第三方模板同样用 custom 路由，但条目带 base_url 等差异字段，
    // 形态不等于注入产物，必须原样保留。
    let third_party = r#"model_provider = "custom"

[model_providers.custom]
name = "Relay"
base_url = "https://relay.example/v1"
wire_api = "responses"
requires_openai_auth = true
"#;
    let untouched = strip_codex_unified_session_bucket(third_party).expect("strip");
    assert_eq!(untouched, third_party);
}

#[test]
fn unified_session_bucket_strip_from_settings_only_touches_config() {
    let injected = inject_codex_unified_session_bucket("").expect("inject");
    let mut settings = json!({
        "auth": { "tokens": { "access_token": "secret" } },
        "config": injected,
    });
    strip_codex_unified_session_bucket_from_settings(&mut settings).expect("strip settings");
    assert_eq!(
        settings
            .get("config")
            .and_then(|v| v.as_str())
            .map(str::trim),
        Some("")
    );
    assert!(settings.pointer("/auth/tokens/access_token").is_some());
}

#[test]
fn strip_mcp_servers_from_settings_removes_table_and_legacy_form() {
    let mut settings = json!({
        "auth": { "OPENAI_API_KEY": "sk-test" },
        "config": "# user comment\nmodel = \"gpt-5.5\"\n\n[mcp_servers.echo]\ntype = \"stdio\"\ncommand = \"echo\"\n\n[mcp.servers.legacy]\ncommand = \"noop\"\n",
    });
    strip_codex_mcp_servers_from_settings(&mut settings).expect("strip mcp");
    let config = settings
        .get("config")
        .and_then(|v| v.as_str())
        .expect("config text");
    assert!(!config.contains("mcp_servers"), "got: {config}");
    assert!(
        !config.contains("[mcp"),
        "legacy [mcp.servers] gone: {config}"
    );
    assert!(config.contains("# user comment"), "comments preserved");
    assert!(config.contains("model = \"gpt-5.5\""));
}

#[test]
fn strip_mcp_servers_from_settings_is_noop_without_mcp() {
    let original = "# comment\nmodel = \"gpt-5.5\"\n";
    let mut settings = json!({
        "auth": {},
        "config": original,
    });
    strip_codex_mcp_servers_from_settings(&mut settings).expect("strip mcp");
    assert_eq!(
        settings.get("config").and_then(|v| v.as_str()),
        Some(original),
        "config text must be byte-identical when nothing is stripped"
    );
}

#[test]
fn extract_base_url_prefers_active_provider_section() {
    let input = r#"model_provider = "azure"

[model_providers.azure]
base_url = "https://azure.example.com/v1"

[model_providers.other]
base_url = "https://other.example.com/v1"
"#;

    assert_eq!(
        extract_codex_base_url(input).as_deref(),
        Some("https://azure.example.com/v1")
    );
}

#[test]
fn extract_base_url_falls_back_to_top_level_only() {
    let top_level = r#"base_url = "https://top-level.example.com/v1""#;
    assert_eq!(
        extract_codex_base_url(top_level).as_deref(),
        Some("https://top-level.example.com/v1")
    );
}

// Mirrors the frontend extractCodexBaseUrl: a non-active provider section
// is never a credential source, whether the active provider points
// elsewhere (e.g. the built-in "openai") or none is selected at all.
#[test]
fn extract_base_url_ignores_non_active_provider_sections() {
    let mismatched = r#"model_provider = "openai"

[model_providers.custom]
base_url = "https://leftover.example.com/v1"
"#;
    assert_eq!(extract_codex_base_url(mismatched), None);

    let no_active = r#"[model_providers.any]
base_url = "https://single.example.com/v1"
"#;
    assert_eq!(extract_codex_base_url(no_active), None);
}

#[test]
fn prepare_provider_live_config_rejects_key_without_config() {
    let err = prepare_codex_provider_live_config(&json!({"OPENAI_API_KEY": "sk-test"}), "")
        .expect_err("empty config with API key should not truncate live config");

    assert!(
        err.to_string().contains("config.toml"),
        "error should explain missing config.toml, got: {err}"
    );
}

#[test]
fn prepare_provider_live_config_uses_top_level_token_for_reserved_provider() {
    let input = r#"model_provider = "openai"
model = "gpt-5"
"#;

    let output = prepare_codex_provider_live_config(&json!({"OPENAI_API_KEY": "sk-test"}), input)
        .expect("prepare live config");
    let parsed: toml::Value = toml::from_str(&output).expect("parse output");

    assert_eq!(
        parsed
            .get("experimental_bearer_token")
            .and_then(|v| v.as_str()),
        Some("sk-test")
    );
    assert!(
        parsed.get("model_providers").is_none(),
        "reserved provider tables should not be synthesized"
    );
}

#[test]
fn extract_bearer_uses_top_level_token_for_reserved_provider() {
    let input = r#"model_provider = "openai"
experimental_bearer_token = "top-level-key"

[model_providers.openai]
experimental_bearer_token = "stale-table-key"
"#;

    assert_eq!(
        extract_codex_experimental_bearer_token(input).as_deref(),
        Some("top-level-key")
    );
}

#[test]
fn should_not_restore_provider_token_for_oauth_only_template() {
    let oauth_template = json!({
        "auth": {
            "auth_mode": "chatgpt",
            "tokens": {
                "access_token": "oauth-access"
            }
        }
    });
    let api_key_template = json!({
        "auth": {
            "OPENAI_API_KEY": "sk-test"
        }
    });

    assert!(
        !should_restore_codex_provider_token_for_backfill(Some("custom"), &oauth_template),
        "OAuth-only templates should not backfill bearer tokens into OPENAI_API_KEY"
    );
    assert!(
        should_restore_codex_provider_token_for_backfill(Some("custom"), &api_key_template),
        "custom API-key providers should still restore provider bearer tokens"
    );
    assert!(
        !should_restore_codex_provider_token_for_backfill(Some("official"), &api_key_template),
        "official providers should never restore third-party bearer tokens"
    );
}

#[test]
fn prepare_provider_live_config_does_not_create_incomplete_provider_table() {
    let input = r#"model_provider = "vendor_x"
model = "gpt-5"
"#;

    let output = prepare_codex_provider_live_config(&json!({"OPENAI_API_KEY": "sk-test"}), input)
        .expect("prepare live config");
    let parsed: toml::Value = toml::from_str(&output).expect("parse output");

    assert_eq!(
        parsed
            .get("experimental_bearer_token")
            .and_then(|v| v.as_str()),
        Some("sk-test")
    );
    assert!(
        parsed.get("model_providers").is_none(),
        "missing provider tables should not be synthesized without endpoint fields"
    );
}

#[test]
fn prepare_provider_live_config_preserves_custom_provider_id() {
    let input = r#"model_provider = "vendor_alpha"
model = "gpt-5.4"
profile = "work"

[model_providers.vendor_alpha]
name = "Vendor Alpha"
base_url = "https://alpha.example/v1"
wire_api = "responses"

[profiles.work]
model_provider = "vendor_alpha"
model = "gpt-5.4"
"#;

    let result = prepare_codex_provider_live_config(&json!({"OPENAI_API_KEY": "sk-test"}), input)
        .expect("prepare live config");
    let parsed: toml::Value = toml::from_str(&result).unwrap();

    assert_eq!(
        parsed.get("model_provider").and_then(|v| v.as_str()),
        Some("vendor_alpha")
    );
    assert!(
        parsed
            .get("model_providers")
            .and_then(|v| v.get("custom"))
            .is_none(),
        "provider writes should not force custom provider ids"
    );
    assert_eq!(
        parsed
            .get("model_providers")
            .and_then(|v| v.get("vendor_alpha"))
            .and_then(|v| v.get("experimental_bearer_token"))
            .and_then(|v| v.as_str()),
        Some("sk-test")
    );
    assert_eq!(
        parsed
            .get("profiles")
            .and_then(|v| v.get("work"))
            .and_then(|v| v.get("model_provider"))
            .and_then(|v| v.as_str()),
        Some("vendor_alpha"),
        "profile provider references should be preserved"
    );
}

#[test]
fn backfill_preserves_live_model_provider_id() {
    let mut live_settings = json!({
        "auth": {},
        "config": r#"model_provider = "vendor_beta"

[model_providers.vendor_beta]
name = "Vendor Beta"
base_url = "https://beta.example/v1"
wire_api = "responses"
"#,
    });
    let template_settings = json!({
        "auth": {},
        "config": r#"model_provider = "custom"

[model_providers.custom]
name = "Custom"
base_url = "https://custom.example/v1"
wire_api = "responses"
"#,
    });

    restore_codex_settings_for_backfill(&mut live_settings, &template_settings, false).unwrap();
    let config = live_settings.get("config").and_then(Value::as_str).unwrap();
    let parsed: toml::Value = toml::from_str(config).unwrap();

    assert_eq!(
        parsed.get("model_provider").and_then(|v| v.as_str()),
        Some("vendor_beta")
    );
    assert!(
        parsed
            .get("model_providers")
            .and_then(|v| v.get("vendor_beta"))
            .is_some(),
        "backfill should not rewrite user-selected provider tables"
    );
}

#[test]
fn base_url_writes_into_correct_model_provider_section() {
    let input = r#"model_provider = "any"
model = "gpt-5.1-codex"

[model_providers.any]
name = "any"
wire_api = "responses"
"#;

    let result = update_codex_toml_field(input, "base_url", "https://example.com/v1").unwrap();
    let parsed: toml::Value = toml::from_str(&result).unwrap();

    let base_url = parsed
        .get("model_providers")
        .and_then(|v| v.get("any"))
        .and_then(|v| v.get("base_url"))
        .and_then(|v| v.as_str())
        .expect("base_url should be in model_providers.any");
    assert_eq!(base_url, "https://example.com/v1");

    // Should NOT have top-level base_url
    assert!(parsed.get("base_url").is_none());

    // wire_api preserved
    let wire_api = parsed
        .get("model_providers")
        .and_then(|v| v.get("any"))
        .and_then(|v| v.get("wire_api"))
        .and_then(|v| v.as_str());
    assert_eq!(wire_api, Some("responses"));
}

#[test]
fn wire_api_writes_into_correct_model_provider_section() {
    let input = r#"model_provider = "chat_only"
model = "gpt-5.1-codex"

[model_providers.chat_only]
name = "Chat Only"
base_url = "https://example.com/v1"
wire_api = "chat"
"#;

    let result = update_codex_toml_field(input, "wire_api", "responses").unwrap();
    let parsed: toml::Value = toml::from_str(&result).unwrap();

    let provider = parsed
        .get("model_providers")
        .and_then(|v| v.get("chat_only"))
        .expect("model_providers.chat_only should exist");

    assert_eq!(
        provider.get("wire_api").and_then(|v| v.as_str()),
        Some("responses")
    );
    assert_eq!(
        provider.get("base_url").and_then(|v| v.as_str()),
        Some("https://example.com/v1")
    );
    assert!(parsed.get("wire_api").is_none());
}

#[test]
fn base_url_creates_section_when_missing() {
    let input = r#"model_provider = "custom"
model = "gpt-4"
"#;

    let result = update_codex_toml_field(input, "base_url", "https://custom.api/v1").unwrap();
    let parsed: toml::Value = toml::from_str(&result).unwrap();

    let base_url = parsed
        .get("model_providers")
        .and_then(|v| v.get("custom"))
        .and_then(|v| v.get("base_url"))
        .and_then(|v| v.as_str())
        .expect("should create section and set base_url");
    assert_eq!(base_url, "https://custom.api/v1");
}

#[test]
fn base_url_falls_back_to_top_level_without_model_provider() {
    let input = r#"model = "gpt-4"
"#;

    let result = update_codex_toml_field(input, "base_url", "https://fallback.api/v1").unwrap();
    let parsed: toml::Value = toml::from_str(&result).unwrap();

    let base_url = parsed
        .get("base_url")
        .and_then(|v| v.as_str())
        .expect("should set top-level base_url");
    assert_eq!(base_url, "https://fallback.api/v1");
}

#[test]
fn clearing_base_url_removes_only_from_correct_section() {
    let input = r#"model_provider = "any"

[model_providers.any]
name = "any"
base_url = "https://old.api/v1"
wire_api = "responses"

[mcp_servers.context7]
command = "npx"
"#;

    let result = update_codex_toml_field(input, "base_url", "").unwrap();
    let parsed: toml::Value = toml::from_str(&result).unwrap();

    // base_url removed from model_providers.any
    let any_section = parsed
        .get("model_providers")
        .and_then(|v| v.get("any"))
        .expect("model_providers.any should exist");
    assert!(any_section.get("base_url").is_none());

    // wire_api preserved
    assert_eq!(
        any_section.get("wire_api").and_then(|v| v.as_str()),
        Some("responses")
    );

    // mcp_servers untouched
    assert!(parsed.get("mcp_servers").is_some());
}

#[test]
fn model_field_operates_on_top_level() {
    let input = r#"model_provider = "any"
model = "gpt-4"

[model_providers.any]
name = "any"
"#;

    let result = update_codex_toml_field(input, "model", "gpt-5").unwrap();
    let parsed: toml::Value = toml::from_str(&result).unwrap();
    assert_eq!(parsed.get("model").and_then(|v| v.as_str()), Some("gpt-5"));

    // Clear model
    let result2 = update_codex_toml_field(&result, "model", "").unwrap();
    let parsed2: toml::Value = toml::from_str(&result2).unwrap();
    assert!(parsed2.get("model").is_none());
}

#[test]
fn preserves_comments_and_whitespace() {
    let input = r#"# My Codex config
model_provider = "any"
model = "gpt-4"

# Provider section
[model_providers.any]
name = "any"
base_url = "https://old.api/v1"
"#;

    let result = update_codex_toml_field(input, "base_url", "https://new.api/v1").unwrap();

    // Comments should be preserved
    assert!(result.contains("# My Codex config"));
    assert!(result.contains("# Provider section"));
}

#[test]
fn does_not_misplace_when_profiles_section_follows() {
    let input = r#"model_provider = "any"

[model_providers.any]
name = "any"
base_url = "https://old.api/v1"

[profiles.default]
model = "gpt-4"
"#;

    let result = update_codex_toml_field(input, "base_url", "https://new.api/v1").unwrap();
    let parsed: toml::Value = toml::from_str(&result).unwrap();

    // base_url in correct section
    let base_url = parsed
        .get("model_providers")
        .and_then(|v| v.get("any"))
        .and_then(|v| v.get("base_url"))
        .and_then(|v| v.as_str());
    assert_eq!(base_url, Some("https://new.api/v1"));

    // profiles section untouched
    let profile_model = parsed
        .get("profiles")
        .and_then(|v| v.get("default"))
        .and_then(|v| v.get("model"))
        .and_then(|v| v.as_str());
    assert_eq!(profile_model, Some("gpt-4"));
}

#[test]
fn remove_base_url_if_predicate() {
    let input = r#"model_provider = "any"

[model_providers.any]
name = "any"
base_url = "http://127.0.0.1:5000/v1"
wire_api = "responses"
"#;

    let result = remove_codex_toml_base_url_if(input, |url| url.starts_with("http://127.0.0.1"));
    let parsed: toml::Value = toml::from_str(&result).unwrap();

    let any_section = parsed
        .get("model_providers")
        .and_then(|v| v.get("any"))
        .unwrap();
    assert!(any_section.get("base_url").is_none());
    assert_eq!(
        any_section.get("wire_api").and_then(|v| v.as_str()),
        Some("responses")
    );
}

#[test]
fn remove_base_url_if_keeps_non_matching() {
    let input = r#"model_provider = "any"

[model_providers.any]
base_url = "https://production.api/v1"
"#;

    let result = remove_codex_toml_base_url_if(input, |url| url.starts_with("http://127.0.0.1"));
    let parsed: toml::Value = toml::from_str(&result).unwrap();

    let base_url = parsed
        .get("model_providers")
        .and_then(|v| v.get("any"))
        .and_then(|v| v.get("base_url"))
        .and_then(|v| v.as_str());
    assert_eq!(base_url, Some("https://production.api/v1"));
}

#[test]
fn codex_model_catalog_uses_provider_models_and_context() {
    let template = json!({
        "slug": "gpt-5.5",
        "display_name": "GPT-5.5",
        "description": "Frontier model",
        "base_instructions": "gpt-5.5 base instructions",
        "model_messages": {
            "instructions_template": "gpt-5.5 instructions template",
            "instructions_variables": {
                "personality_default": "",
                "personality_friendly": "",
                "personality_pragmatic": ""
            }
        },
        "additional_speed_tiers": ["fast"],
        "service_tiers": [
            {
                "id": "priority",
                "name": "Fast",
                "description": "1.5x speed, increased usage"
            }
        ],
        "availability_nux": {
            "message": "GPT-5.5 is now available."
        },
        "upgrade": {
            "target": "gpt-5.5"
        },
        "context_window": 272000,
        "max_context_window": 272000
    });
    let settings = json!({
        "modelCatalog": {
            "models": [
                {
                    "model": "deepseek-v4-flash",
                    "displayName": "DeepSeek V4 Flash",
                    "contextWindow": "64000"
                },
                {
                    "model": "kimi-k2",
                    "display_name": "Kimi K2"
                }
            ]
        }
    });
    let specs = codex_catalog_model_specs(&settings, r#"model_context_window = 128000"#);
    let catalog =
        codex_model_catalog_from_specs(&specs, &template, CodexCatalogToolProfile::ProxyChat);
    let models = catalog
        .get("models")
        .and_then(|value| value.as_array())
        .expect("models should be an array");

    assert_eq!(models.len(), 2);
    assert_eq!(
        models[0].get("slug").and_then(|value| value.as_str()),
        Some("deepseek-v4-flash")
    );
    assert_eq!(
        models[0]
            .get("context_window")
            .and_then(|value| value.as_u64()),
        Some(64_000)
    );
    assert_eq!(
        models[1]
            .get("context_window")
            .and_then(|value| value.as_u64()),
        Some(128_000)
    );
    assert!(
        models[0].get("model_messages").is_some(),
        "Codex requires model_messages in custom catalogs"
    );
    assert_eq!(
        models[0]
            .get("base_instructions")
            .and_then(|value| value.as_str()),
        Some("gpt-5.5 base instructions")
    );
    assert_eq!(
        models[0].get("model_messages"),
        template.get("model_messages"),
        "custom catalog entries should keep the gpt-5.5 agent template"
    );
    assert_eq!(
        models[0].get("additional_speed_tiers"),
        Some(&json!([])),
        "generated third-party entries should not inherit OpenAI speed tiers"
    );
    assert!(
        models[0]
            .get("availability_nux")
            .is_some_and(|value| value.is_null()),
        "generated third-party entries should not inherit GPT-5.5 launch messaging"
    );
}

mod part2;
