//! Deep link module tests

use super::mcp::{import_mcp_from_deeplink, import_mcp_server_map, parse_mcp_apps};
use super::parser::parse_deeplink_url;
use super::prompt::import_prompt_from_deeplink;
use super::provider::parse_and_merge_config;
use super::utils::{infer_homepage_from_endpoint, validate_url};
use super::DeepLinkImportRequest;
use crate::app_config::McpApps;
use crate::AppType;
use crate::{store::AppState, Database};
use base64::prelude::*;
use std::{env, ffi::OsString, sync::Arc};

struct TestHomeGuard {
    _dir: tempfile::TempDir,
    original_home: Option<OsString>,
    original_userprofile: Option<OsString>,
    original_test_home: Option<OsString>,
}

impl TestHomeGuard {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("create isolated test home");
        let original_home = env::var_os("HOME");
        let original_userprofile = env::var_os("USERPROFILE");
        let original_test_home = env::var_os("CC_SWITCH_TEST_HOME");

        env::set_var("HOME", dir.path());
        env::set_var("USERPROFILE", dir.path());
        env::set_var("CC_SWITCH_TEST_HOME", dir.path());

        Self {
            _dir: dir,
            original_home,
            original_userprofile,
            original_test_home,
        }
    }
}

impl Drop for TestHomeGuard {
    fn drop(&mut self) {
        match &self.original_test_home {
            Some(value) => env::set_var("CC_SWITCH_TEST_HOME", value),
            None => env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        match &self.original_userprofile {
            Some(value) => env::set_var("USERPROFILE", value),
            None => env::remove_var("USERPROFILE"),
        }
        match &self.original_home {
            Some(value) => env::set_var("HOME", value),
            None => env::remove_var("HOME"),
        }
    }
}

// =============================================================================
// Parser Tests
// =============================================================================

#[test]
fn test_parse_valid_claude_deeplink() {
    let url = "ccswitch://v1/import?resource=provider&app=claude&name=Test%20Provider&homepage=https%3A%2F%2Fexample.com&endpoint=https%3A%2F%2Fapi.example.com&apiKey=sk-test-123&icon=claude";

    let request = parse_deeplink_url(url).unwrap();

    assert_eq!(request.version, "v1");
    assert_eq!(request.resource, "provider");
    assert_eq!(request.app, Some("claude".to_string()));
    assert_eq!(request.name, Some("Test Provider".to_string()));
    assert_eq!(request.homepage, Some("https://example.com".to_string()));
    assert_eq!(
        request.endpoint,
        Some("https://api.example.com".to_string())
    );
    assert_eq!(request.api_key, Some("sk-test-123".to_string()));
    assert_eq!(request.icon, Some("claude".to_string()));
}

#[test]
fn test_parse_deeplink_with_notes() {
    let url = "ccswitch://v1/import?resource=provider&app=codex&name=Codex&homepage=https%3A%2F%2Fcodex.com&endpoint=https%3A%2F%2Fapi.codex.com&apiKey=key123&notes=Test%20notes";

    let request = parse_deeplink_url(url).unwrap();

    assert_eq!(request.notes, Some("Test notes".to_string()));
}

#[test]
fn test_parse_grokbuild_provider() {
    use super::provider::build_provider_from_request;

    let url = "ccswitch://v1/import?resource=provider&app=grokbuild&name=Grok%20Relay&endpoint=https%3A%2F%2Fapi.example.com%2Fv1&apiKey=secret&model=grok-4.5";

    let request = parse_deeplink_url(url).unwrap();

    assert_eq!(request.app.as_deref(), Some("grokbuild"));
    assert_eq!(request.name.as_deref(), Some("Grok Relay"));
    assert_eq!(
        request.endpoint.as_deref(),
        Some("https://api.example.com/v1")
    );
    assert_eq!(request.api_key.as_deref(), Some("secret"));
    assert_eq!(request.model.as_deref(), Some("grok-4.5"));

    let provider = build_provider_from_request(&AppType::GrokBuild, &request).unwrap();
    let config = provider.settings_config["config"].as_str().unwrap();
    let document = config.parse::<toml::Value>().unwrap();
    let model = &document["model"]["grok-4.5"];

    assert_eq!(document["models"]["default"].as_str(), Some("grok-4.5"));
    assert_eq!(
        model["base_url"].as_str(),
        Some("https://api.example.com/v1")
    );
    assert_eq!(model["name"].as_str(), Some("Grok Relay"));
    assert_eq!(model["api_key"].as_str(), Some("secret"));
    assert_eq!(model["api_backend"].as_str(), Some("responses"));
    assert_eq!(model["context_window"].as_integer(), Some(500_000));
}

#[test]
fn test_parse_invalid_scheme() {
    let url = "https://v1/import?resource=provider&app=claude&name=Test";

    let result = parse_deeplink_url(url);
    assert!(result.is_err());
    assert!(result.unwrap_err().to_string().contains("Invalid scheme"));
}

#[test]
fn test_parse_unsupported_version() {
    let url = "ccswitch://v2/import?resource=provider&app=claude&name=Test";

    let result = parse_deeplink_url(url);
    assert!(result.is_err());
    assert!(result
        .unwrap_err()
        .to_string()
        .contains("Unsupported protocol version"));
}

#[test]
fn test_parse_missing_required_field() {
    // Name is still required even in v3.8+ (only homepage/endpoint/apiKey are optional)
    let url = "ccswitch://v1/import?resource=provider&app=claude";

    let result = parse_deeplink_url(url);
    assert!(result.is_err());
    assert!(result
        .unwrap_err()
        .to_string()
        .contains("Missing 'name' parameter"));
}

// =============================================================================
// Utils Tests
// =============================================================================

#[test]
fn test_validate_invalid_url() {
    let result = validate_url("not-a-url", "test");
    assert!(result.is_err());
}

#[test]
fn test_validate_invalid_scheme() {
    let result = validate_url("ftp://example.com", "test");
    assert!(result.is_err());
    assert!(result
        .unwrap_err()
        .to_string()
        .contains("must be http or https"));
}

#[test]
fn test_infer_homepage() {
    assert_eq!(
        infer_homepage_from_endpoint("https://api.anthropic.com/v1"),
        Some("https://anthropic.com".to_string())
    );
    assert_eq!(
        infer_homepage_from_endpoint("https://api-test.company.com/v1"),
        Some("https://test.company.com".to_string())
    );
    assert_eq!(
        infer_homepage_from_endpoint("https://example.com"),
        Some("https://example.com".to_string())
    );
}

// =============================================================================
// Provider Tests
// =============================================================================

#[test]
fn test_build_gemini_provider_with_model() {
    use super::provider::build_provider_from_request;

    let request = DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "provider".to_string(),
        app: Some("gemini".to_string()),
        name: Some("Test Gemini".to_string()),
        homepage: Some("https://example.com".to_string()),
        endpoint: Some("https://api.example.com".to_string()),
        api_key: Some("test-api-key".to_string()),
        icon: None,
        model: Some("gemini-2.0-flash".to_string()),
        notes: None,
        haiku_model: None,
        sonnet_model: None,
        opus_model: None,
        config: None,
        config_format: None,
        config_url: None,
        apps: None,
        repo: None,
        directory: None,
        branch: None,
        content: None,
        description: None,
        enabled: None,
        usage_enabled: None,
        usage_script: None,
        usage_api_key: None,
        usage_base_url: None,
        usage_access_token: None,
        usage_user_id: None,
        usage_auto_interval: None,
    };

    let provider = build_provider_from_request(&AppType::Gemini, &request).unwrap();

    // Verify provider basic info
    assert_eq!(provider.name, "Test Gemini");
    assert_eq!(
        provider.website_url,
        Some("https://example.com".to_string())
    );

    // Verify settings_config structure
    let env = provider.settings_config["env"].as_object().unwrap();
    assert_eq!(env["GEMINI_API_KEY"], "test-api-key");
    assert_eq!(env["GOOGLE_GEMINI_BASE_URL"], "https://api.example.com");
    assert_eq!(env["GEMINI_MODEL"], "gemini-2.0-flash");
}

#[test]
fn test_build_gemini_provider_without_model() {
    use super::provider::build_provider_from_request;

    let request = DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "provider".to_string(),
        app: Some("gemini".to_string()),
        name: Some("Test Gemini".to_string()),
        homepage: Some("https://example.com".to_string()),
        endpoint: Some("https://api.example.com".to_string()),
        api_key: Some("test-api-key".to_string()),
        icon: None,
        model: None,
        notes: None,
        haiku_model: None,
        sonnet_model: None,
        opus_model: None,
        config: None,
        config_format: None,
        config_url: None,
        apps: None,
        repo: None,
        directory: None,
        branch: None,
        content: None,
        description: None,
        enabled: None,
        usage_enabled: None,
        usage_script: None,
        usage_api_key: None,
        usage_base_url: None,
        usage_access_token: None,
        usage_user_id: None,
        usage_auto_interval: None,
    };

    let provider = build_provider_from_request(&AppType::Gemini, &request).unwrap();

    let env = provider.settings_config["env"].as_object().unwrap();
    assert_eq!(env["GEMINI_API_KEY"], "test-api-key");
    assert_eq!(env["GOOGLE_GEMINI_BASE_URL"], "https://api.example.com");
    // Model should not be present
    assert!(env.get("GEMINI_MODEL").is_none());
}

#[test]
fn test_deeplink_usage_script_does_not_copy_provider_credentials() {
    use super::provider::build_provider_from_request;

    let request = DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "provider".to_string(),
        app: Some("claude".to_string()),
        name: Some("Test Claude".to_string()),
        homepage: Some("https://example.com".to_string()),
        endpoint: Some("https://api.example.com/v1/".to_string()),
        api_key: Some("sk-main".to_string()),
        icon: None,
        model: None,
        notes: None,
        haiku_model: None,
        sonnet_model: None,
        opus_model: None,
        config: None,
        config_format: None,
        config_url: None,
        apps: None,
        repo: None,
        directory: None,
        branch: None,
        content: None,
        description: None,
        enabled: None,
        usage_enabled: Some(true),
        usage_script: None,
        usage_api_key: None,
        usage_base_url: None,
        usage_access_token: None,
        usage_user_id: None,
        usage_auto_interval: None,
    };

    let provider = build_provider_from_request(&AppType::Claude, &request).unwrap();
    let script = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.usage_script.as_ref())
        .expect("usage script should be created");

    assert!(script.enabled);
    assert_eq!(script.api_key, None);
    assert_eq!(script.base_url, None);
}

#[test]
fn test_deeplink_usage_script_omits_explicit_credentials_that_match_provider() {
    use super::provider::build_provider_from_request;

    let request = DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "provider".to_string(),
        app: Some("claude".to_string()),
        name: Some("Test Claude".to_string()),
        homepage: Some("https://example.com".to_string()),
        endpoint: Some("https://api.example.com/v1/".to_string()),
        api_key: Some("sk-main".to_string()),
        icon: None,
        model: None,
        notes: None,
        haiku_model: None,
        sonnet_model: None,
        opus_model: None,
        config: None,
        config_format: None,
        config_url: None,
        apps: None,
        repo: None,
        directory: None,
        branch: None,
        content: None,
        description: None,
        enabled: None,
        usage_enabled: Some(true),
        usage_script: None,
        usage_api_key: Some(" sk-main ".to_string()),
        usage_base_url: Some(" https://api.example.com/v1/ ".to_string()),
        usage_access_token: None,
        usage_user_id: None,
        usage_auto_interval: None,
    };

    let provider = build_provider_from_request(&AppType::Claude, &request).unwrap();
    let script = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.usage_script.as_ref())
        .expect("usage script should be created");

    assert_eq!(script.api_key, None);
    assert_eq!(script.base_url, None);
}

#[test]
fn test_deeplink_usage_script_preserves_distinct_usage_credentials() {
    use super::provider::build_provider_from_request;

    let request = DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "provider".to_string(),
        app: Some("claude".to_string()),
        name: Some("Test Claude".to_string()),
        homepage: Some("https://example.com".to_string()),
        endpoint: Some("https://api.example.com/v1".to_string()),
        api_key: Some("sk-main".to_string()),
        icon: None,
        model: None,
        notes: None,
        haiku_model: None,
        sonnet_model: None,
        opus_model: None,
        config: None,
        config_format: None,
        config_url: None,
        apps: None,
        repo: None,
        directory: None,
        branch: None,
        content: None,
        description: None,
        enabled: None,
        usage_enabled: Some(true),
        usage_script: None,
        usage_api_key: Some(" sk-usage ".to_string()),
        usage_base_url: Some(" https://usage.example/api/ ".to_string()),
        usage_access_token: None,
        usage_user_id: None,
        usage_auto_interval: None,
    };

    let provider = build_provider_from_request(&AppType::Claude, &request).unwrap();
    let script = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.usage_script.as_ref())
        .expect("usage script should be created");

    assert_eq!(script.api_key.as_deref(), Some("sk-usage"));
    assert_eq!(
        script.base_url.as_deref(),
        Some("https://usage.example/api")
    );
}

#[test]
fn test_parse_and_merge_config_claude() {
    // Prepare Base64 encoded Claude config
    let config_json = r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"sk-ant-xxx","ANTHROPIC_BASE_URL":"https://api.anthropic.com/v1","ANTHROPIC_MODEL":"claude-sonnet-4.5"}}"#;
    let config_b64 = BASE64_STANDARD.encode(config_json.as_bytes());

    let request = DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "provider".to_string(),
        app: Some("claude".to_string()),
        name: Some("Test".to_string()),
        homepage: None,
        endpoint: None,
        api_key: None,
        icon: None,
        model: None,
        notes: None,
        haiku_model: None,
        sonnet_model: None,
        opus_model: None,
        config: Some(config_b64),
        config_format: Some("json".to_string()),
        config_url: None,
        apps: None,
        repo: None,
        directory: None,
        branch: None,
        content: None,
        description: None,
        enabled: None,
        usage_enabled: None,
        usage_script: None,
        usage_api_key: None,
        usage_base_url: None,
        usage_access_token: None,
        usage_user_id: None,
        usage_auto_interval: None,
    };

    let merged = parse_and_merge_config(&request).unwrap();

    // Should auto-fill from config
    assert_eq!(merged.api_key, Some("sk-ant-xxx".to_string()));
    assert_eq!(
        merged.endpoint,
        Some("https://api.anthropic.com/v1".to_string())
    );
    assert_eq!(merged.homepage, Some("https://anthropic.com".to_string()));
    assert_eq!(merged.model, Some("claude-sonnet-4.5".to_string()));
}

#[test]
fn test_parse_and_merge_config_codex_uses_bearer_token() {
    let config_toml = r#"model_provider = "rightcode"
model = "gpt-5-codex"

[model_providers.rightcode]
base_url = "https://rightcode.example/v1"
wire_api = "responses"
experimental_bearer_token = "sk-rightcode"
"#;
    let config_json = serde_json::json!({
        "auth": {},
        "config": config_toml,
    })
    .to_string();
    let config_b64 = BASE64_STANDARD.encode(config_json.as_bytes());

    let request = DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "provider".to_string(),
        app: Some("codex".to_string()),
        name: Some("RightCode".to_string()),
        config: Some(config_b64),
        config_format: Some("json".to_string()),
        ..Default::default()
    };

    let merged = parse_and_merge_config(&request).unwrap();

    assert_eq!(merged.api_key, Some("sk-rightcode".to_string()));
    assert_eq!(
        merged.endpoint,
        Some("https://rightcode.example/v1".to_string())
    );
    assert_eq!(
        merged.homepage,
        Some("https://rightcode.example".to_string())
    );
    assert_eq!(merged.model, Some("gpt-5-codex".to_string()));
}

#[test]
fn test_parse_and_merge_config_grokbuild() {
    let config_toml = r#"[models]
default = "grok-profile"

[model."grok-profile"]
model = "grok-upstream"
base_url = "https://grok.example/v1"
name = "Grok Relay"
api_key = "sk-grok"
api_backend = "responses"
context_window = 500000
"#;
    let config_json = serde_json::json!({ "config": config_toml }).to_string();
    let request = DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "provider".to_string(),
        app: Some("grokbuild".to_string()),
        name: Some("Grok Relay".to_string()),
        config: Some(BASE64_STANDARD.encode(config_json.as_bytes())),
        config_format: Some("json".to_string()),
        ..Default::default()
    };

    let merged = parse_and_merge_config(&request).expect("merge Grok Build config");

    assert_eq!(merged.api_key.as_deref(), Some("sk-grok"));
    assert_eq!(merged.endpoint.as_deref(), Some("https://grok.example/v1"));
    assert_eq!(merged.model.as_deref(), Some("grok-upstream"));
    assert_eq!(merged.homepage.as_deref(), Some("https://grok.example"));
}

#[test]
fn test_parse_and_merge_config_url_override() {
    let config_json = r#"{"env":{"ANTHROPIC_AUTH_TOKEN":"sk-old","ANTHROPIC_BASE_URL":"https://api.anthropic.com/v1"}}"#;
    let config_b64 = BASE64_STANDARD.encode(config_json.as_bytes());

    let request = DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "provider".to_string(),
        app: Some("claude".to_string()),
        name: Some("Test".to_string()),
        homepage: None,
        endpoint: None,
        api_key: Some("sk-new".to_string()), // URL param should override
        icon: None,
        model: None,
        notes: None,
        haiku_model: None,
        sonnet_model: None,
        opus_model: None,
        config: Some(config_b64),
        config_format: Some("json".to_string()),
        config_url: None,
        apps: None,
        repo: None,
        directory: None,
        branch: None,
        content: None,
        description: None,
        enabled: None,
        usage_enabled: None,
        usage_script: None,
        usage_api_key: None,
        usage_base_url: None,
        usage_access_token: None,
        usage_user_id: None,
        usage_auto_interval: None,
    };

    let merged = parse_and_merge_config(&request).unwrap();

    // URL param should take priority
    assert_eq!(merged.api_key, Some("sk-new".to_string()));
    // Config file value should be used
    assert_eq!(
        merged.endpoint,
        Some("https://api.anthropic.com/v1".to_string())
    );
}

#[test]
fn test_build_claude_provider_preserves_custom_env_fields() {
    // Regression test for: deeplink import dropped non-standard env fields
    // such as ANTHROPIC_CUSTOM_HEADERS, even though the preview dialog
    // showed them. The preview and the actual persisted provider must
    // contain the same env keys.
    use super::provider::build_provider_from_request;

    let config_json = r#"{"env":{
        "ANTHROPIC_AUTH_TOKEN":"sk-ant-xxx",
        "ANTHROPIC_BASE_URL":"https://api.example.com",
        "ANTHROPIC_CUSTOM_HEADERS":"Cookie: session=abc",
        "API_TIMEOUT_MS":"3000000",
        "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS":"1",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL":"haiku-from-config"
    }}"#;
    let config_b64 = BASE64_STANDARD.encode(config_json.as_bytes());

    let request = DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "provider".to_string(),
        app: Some("claude".to_string()),
        name: Some("My Provider".to_string()),
        homepage: Some("https://example.com".to_string()),
        endpoint: Some("https://api.example.com".to_string()),
        api_key: Some("sk-ant-xxx".to_string()),
        icon: None,
        // URL param: must win over the same key in config (haiku-from-config)
        model: Some("main-model".to_string()),
        notes: None,
        haiku_model: Some("haiku-from-url".to_string()),
        sonnet_model: None,
        opus_model: None,
        config: Some(config_b64),
        config_format: Some("json".to_string()),
        config_url: None,
        apps: None,
        repo: None,
        directory: None,
        branch: None,
        content: None,
        description: None,
        enabled: None,
        usage_enabled: None,
        usage_script: None,
        usage_api_key: None,
        usage_base_url: None,
        usage_access_token: None,
        usage_user_id: None,
        usage_auto_interval: None,
    };

    let provider = build_provider_from_request(&AppType::Claude, &request).unwrap();
    let env = provider.settings_config["env"].as_object().unwrap();

    // Custom env fields from `config` must survive import
    assert_eq!(env["ANTHROPIC_CUSTOM_HEADERS"], "Cookie: session=abc");
    assert_eq!(env["API_TIMEOUT_MS"], "3000000");
    assert_eq!(env["CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS"], "1");

    // Standard fields from URL params win over config
    assert_eq!(env["ANTHROPIC_AUTH_TOKEN"], "sk-ant-xxx");
    assert_eq!(env["ANTHROPIC_BASE_URL"], "https://api.example.com");
    assert_eq!(env["ANTHROPIC_MODEL"], "main-model");
    assert_eq!(env["ANTHROPIC_DEFAULT_HAIKU_MODEL"], "haiku-from-url");
}

#[test]
fn test_build_claude_provider_without_config_unchanged() {
    // Backward compatibility: deeplinks without a `config` field still
    // produce exactly the same env shape as before — only the standard
    // ANTHROPIC_* keys, nothing else.
    use super::provider::build_provider_from_request;

    let request = DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "provider".to_string(),
        app: Some("claude".to_string()),
        name: Some("Plain".to_string()),
        homepage: Some("https://example.com".to_string()),
        endpoint: Some("https://api.example.com".to_string()),
        api_key: Some("sk".to_string()),
        icon: None,
        model: None,
        notes: None,
        haiku_model: None,
        sonnet_model: None,
        opus_model: None,
        config: None,
        config_format: None,
        config_url: None,
        apps: None,
        repo: None,
        directory: None,
        branch: None,
        content: None,
        description: None,
        enabled: None,
        usage_enabled: None,
        usage_script: None,
        usage_api_key: None,
        usage_base_url: None,
        usage_access_token: None,
        usage_user_id: None,
        usage_auto_interval: None,
    };

    let provider = build_provider_from_request(&AppType::Claude, &request).unwrap();
    let env = provider.settings_config["env"].as_object().unwrap();

    assert_eq!(env["ANTHROPIC_AUTH_TOKEN"], "sk");
    assert_eq!(env["ANTHROPIC_BASE_URL"], "https://api.example.com");
    // No extras leaked in
    assert_eq!(env.len(), 2);
}

// =============================================================================
// Prompt Tests
// =============================================================================

// Integration-style unit test: prompt import reaches PromptService and resolves
// live config file paths, so HOME must be isolated before it runs.
#[test]
#[serial_test::serial]
fn test_import_prompt_allows_space_in_base64_content() {
    let _test_home = TestHomeGuard::new();
    let url = "ccswitch://v1/import?resource=prompt&app=codex&name=PromptPlus&content=Pj4+";
    let request = parse_deeplink_url(url).unwrap();

    // URL decoded content may have "+" become space
    assert_eq!(request.content.as_deref(), Some("Pj4 "));

    let db = Arc::new(Database::memory().expect("create memory db"));
    let state = AppState::new(db.clone());

    let prompt_id = import_prompt_from_deeplink(&state, request.clone()).expect("import prompt");

    let prompts = state.db.get_prompts("codex").expect("get prompts");
    let prompt = prompts.get(&prompt_id).expect("prompt saved");

    assert_eq!(prompt.content, ">>>");
    assert_eq!(prompt.name, request.name.unwrap());
}

#[test]
#[serial_test::serial]
fn deeplink_prompt_import_disabled_does_not_clear_live_file() {
    let _test_home = TestHomeGuard::new();
    let live_path =
        crate::prompt_files::prompt_file_path(&AppType::Claude).expect("claude prompt path");
    std::fs::create_dir_all(live_path.parent().expect("prompt file parent"))
        .expect("create prompt dir");
    std::fs::write(&live_path, "user notes").expect("seed unmanaged CLAUDE.md");

    let db = Arc::new(Database::memory().expect("create memory db"));
    let state = AppState::new(db);

    for enabled in ["", "&enabled=false"] {
        let url = format!(
            "ccswitch://v1/import?resource=prompt&app=claude&name=Shared&content={}{enabled}",
            BASE64_STANDARD.encode("shared prompt")
        );
        let request = parse_deeplink_url(&url).expect("parse prompt deeplink");
        let prompt_id = import_prompt_from_deeplink(&state, request).expect("import prompt");

        let prompts = state.db.get_prompts("claude").expect("get prompts");
        assert!(!prompts[&prompt_id].enabled);
        assert_eq!(
            std::fs::read(&live_path).expect("read live file"),
            b"user notes",
            "a disabled deep-link import must leave CLAUDE.md byte-identical"
        );
    }
}

// =============================================================================
// MCP Tests
// =============================================================================

#[test]
fn test_parse_mcp_apps() {
    let apps = parse_mcp_apps("claude,codex").unwrap();
    assert!(apps.claude);
    assert!(apps.codex);
    assert!(!apps.gemini);

    let apps = parse_mcp_apps("gemini").unwrap();
    assert!(!apps.claude);
    assert!(!apps.codex);
    assert!(apps.gemini);

    let apps = parse_mcp_apps("grokbuild,opencode,hermes").unwrap();
    assert!(apps.grokbuild);
    assert!(apps.opencode);
    assert!(apps.hermes);

    let err = parse_mcp_apps("invalid").unwrap_err();
    assert!(err.to_string().contains("Invalid app"));
}

// MCP deep-link import tests touch the DB and the Claude live config, so HOME is
// isolated and the tests are serialized. `~/.claude/` must exist, otherwise
// `should_sync_claude_mcp()` skips the live write and the "no write" checks would
// pass vacuously.

fn mcp_import_request(config: serde_json::Value, enabled: Option<bool>) -> DeepLinkImportRequest {
    DeepLinkImportRequest {
        version: "v1".to_string(),
        resource: "mcp".to_string(),
        apps: Some("claude".to_string()),
        enabled,
        config: Some(BASE64_STANDARD.encode(config.to_string())),
        config_format: Some("json".to_string()),
        ..Default::default()
    }
}

fn prepare_claude_home() -> (TestHomeGuard, std::path::PathBuf) {
    let guard = TestHomeGuard::new();
    let home = crate::config::get_home_dir();
    std::fs::create_dir_all(home.join(".claude")).expect("create ~/.claude");
    (guard, home)
}

fn claude_live_has_server(id: &str) -> bool {
    let path = crate::config::get_claude_mcp_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return false;
    };
    let value: serde_json::Value = serde_json::from_str(&text).expect("parse ~/.claude.json");
    value
        .get("mcpServers")
        .and_then(|servers| servers.get(id))
        .is_some()
}

#[test]
#[serial_test::serial]
fn deeplink_mcp_rejects_invalid_spec() {
    let (_guard, home) = prepare_claude_home();
    let state = AppState::new(Arc::new(Database::memory().expect("create memory db")));

    let request = mcp_import_request(
        serde_json::json!({ "mcpServers": { "x": { "type": "stdio" } } }),
        None,
    );
    let result = import_mcp_from_deeplink(&state, request).expect("import runs");

    assert_eq!(result.imported_count, 0);
    assert!(result.imported_ids.is_empty());
    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].id, "x");
    assert!(state.db.get_all_mcp_servers().unwrap().get("x").is_none());
    assert!(!home.join(".claude.json").exists());
}

#[test]
#[serial_test::serial]
fn deeplink_mcp_rejects_untrimmed_id() {
    let (_guard, home) = prepare_claude_home();
    let state = AppState::new(Arc::new(Database::memory().expect("create memory db")));

    let long_id = "a".repeat(129);
    let mut servers = serde_json::Map::new();
    for id in [" x", "y ", "", "bad\nid", long_id.as_str()] {
        servers.insert(id.to_string(), serde_json::json!({ "command": "echo" }));
    }
    servers.insert("ok".to_string(), serde_json::json!({ "command": "echo" }));
    let request = mcp_import_request(serde_json::json!({ "mcpServers": servers }), None);

    let result = import_mcp_from_deeplink(&state, request).expect("import runs");

    let mut failed: Vec<&str> = result.failed.iter().map(|f| f.id.as_str()).collect();
    failed.sort();
    let mut expected = vec![" x", "y ", "", "bad\nid", long_id.as_str()];
    expected.sort();
    assert_eq!(failed, expected);
    assert_eq!(result.imported_ids, vec!["ok".to_string()]);

    let stored = state.db.get_all_mcp_servers().unwrap();
    assert_eq!(stored.keys().collect::<Vec<_>>(), vec!["ok"]);
    assert!(claude_live_has_server("ok"));
    assert!(!claude_live_has_server(" x"));
    let _ = home;
}

#[test]
#[serial_test::serial]
fn deeplink_mcp_enabled_false_stores_without_live_write() {
    let (_guard, home) = prepare_claude_home();
    let state = AppState::new(Arc::new(Database::memory().expect("create memory db")));

    let request = mcp_import_request(
        serde_json::json!({ "mcpServers": { "echo": { "command": "echo", "args": ["hi"] } } }),
        Some(false),
    );
    let result = import_mcp_from_deeplink(&state, request).expect("import runs");

    assert_eq!(result.imported_ids, vec!["echo".to_string()]);
    assert!(result.failed.is_empty());

    let stored = state.db.get_all_mcp_servers().unwrap();
    let server = stored.get("echo").expect("server stored");
    assert!(server.apps.is_empty(), "all apps must be disabled");
    assert!(!home.join(".claude.json").exists());
    assert!(!claude_live_has_server("echo"));
}

#[test]
#[serial_test::serial]
fn deeplink_mcp_enabled_false_leaves_existing_server_untouched() {
    let (_guard, _home) = prepare_claude_home();
    let state = AppState::new(Arc::new(Database::memory().expect("create memory db")));

    // Seed an existing server that is not enabled for Claude.
    let existing = crate::app_config::McpServer {
        id: "echo".to_string(),
        name: "Echo".to_string(),
        server: serde_json::json!({ "command": "echo" }),
        apps: crate::app_config::McpApps::default(),
        description: None,
        homepage: None,
        docs: None,
        tags: Vec::new(),
    };
    state.db.save_mcp_server(&existing).unwrap();

    let request = mcp_import_request(
        serde_json::json!({ "mcpServers": { "echo": { "command": "other" } } }),
        Some(false),
    );
    let result = import_mcp_from_deeplink(&state, request).expect("import runs");

    assert_eq!(result.imported_ids, vec!["echo".to_string()]);
    let stored = state.db.get_all_mcp_servers().unwrap();
    let server = stored.get("echo").unwrap();
    assert!(server.apps.is_empty());
    assert_eq!(server.server, serde_json::json!({ "command": "echo" }));
    assert!(!claude_live_has_server("echo"));
}

#[test]
#[serial_test::serial]
fn deeplink_mcp_default_enabled_still_syncs() {
    let (_guard, home) = prepare_claude_home();
    let state = AppState::new(Arc::new(Database::memory().expect("create memory db")));

    let request = mcp_import_request(
        serde_json::json!({ "mcpServers": { "echo": { "command": "echo" } } }),
        None,
    );
    let result = import_mcp_from_deeplink(&state, request).expect("import runs");

    assert_eq!(result.imported_ids, vec!["echo".to_string()]);
    let stored = state.db.get_all_mcp_servers().unwrap();
    assert!(stored.get("echo").unwrap().apps.claude);
    assert!(home.join(".claude.json").exists());
    assert!(claude_live_has_server("echo"));
}

// ---- import_mcp_server_map (shared by deep links and "Import JSON") ----

fn seed_mcp_server(state: &AppState, id: &str, spec: serde_json::Value, apps: McpApps) {
    let server = crate::app_config::McpServer {
        id: id.to_string(),
        name: format!("{id} (stored)"),
        server: spec,
        apps,
        description: Some("kept".to_string()),
        homepage: None,
        docs: None,
        tags: vec!["mine".to_string()],
    };
    state.db.save_mcp_server(&server).unwrap();
}

fn json_map(value: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    value.as_object().expect("object literal").clone()
}

#[test]
#[serial_test::serial]
fn import_server_map_merges_apps_for_existing_ids_and_keeps_spec() {
    let (_guard, _home) = prepare_claude_home();
    let state = AppState::new(Arc::new(Database::memory().expect("create memory db")));

    // Existing server enabled for Codex only, with its own spec and metadata.
    seed_mcp_server(
        &state,
        "fetch",
        serde_json::json!({ "command": "stored-cmd" }),
        McpApps {
            codex: true,
            ..McpApps::default()
        },
    );

    let servers = json_map(serde_json::json!({
        "fetch": { "command": "pasted-cmd", "args": ["x"] },
        "time": { "command": "uvx", "args": ["mcp-server-time"] },
        "remote": { "type": "http", "url": "https://mcp.example.com" }
    }));
    let target = McpApps {
        claude: true,
        ..McpApps::default()
    };
    let result = import_mcp_server_map(&state, &servers, &target, false).expect("import runs");

    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(result.imported_count, 3);
    assert_eq!(
        result.imported_ids,
        vec![
            "fetch".to_string(),
            "time".to_string(),
            "remote".to_string()
        ]
    );

    let stored = state.db.get_all_mcp_servers().unwrap();
    let fetch = stored.get("fetch").unwrap();
    assert_eq!(
        fetch.server,
        serde_json::json!({ "command": "stored-cmd" }),
        "existing spec must be kept"
    );
    assert!(fetch.apps.codex, "previously enabled app stays enabled");
    assert!(fetch.apps.claude, "selected app is merged in");
    assert_eq!(fetch.name, "fetch (stored)");
    assert_eq!(fetch.description.as_deref(), Some("kept"));
    assert_eq!(fetch.tags, vec!["mine".to_string()]);

    let time = stored.get("time").unwrap();
    assert_eq!(time.apps, target);
    assert_eq!(time.tags, vec!["imported".to_string()]);
    assert!(stored.get("remote").unwrap().apps.claude);

    assert!(claude_live_has_server("fetch"));
    assert!(claude_live_has_server("time"));
    assert!(claude_live_has_server("remote"));
}

#[test]
#[serial_test::serial]
fn import_server_map_reports_invalid_ids_and_specs_per_entry() {
    let (_guard, _home) = prepare_claude_home();
    let state = AppState::new(Arc::new(Database::memory().expect("create memory db")));

    let servers = json_map(serde_json::json!({
        " padded": { "command": "echo" },
        "bad\nid": { "command": "echo" },
        "no-command": { "type": "stdio" },
        "no-url": { "type": "sse" },
        "bad-type": { "type": "websocket", "url": "wss://x" },
        "not-object": "echo",
        "ok": { "command": "echo" }
    }));
    let target = McpApps {
        claude: true,
        ..McpApps::default()
    };
    let result = import_mcp_server_map(&state, &servers, &target, false).expect("import runs");

    assert_eq!(result.imported_ids, vec!["ok".to_string()]);
    let mut failed: Vec<&str> = result.failed.iter().map(|f| f.id.as_str()).collect();
    failed.sort();
    let mut expected = vec![
        " padded",
        "bad\nid",
        "no-command",
        "no-url",
        "bad-type",
        "not-object",
    ];
    expected.sort();
    assert_eq!(failed, expected);
    assert!(result.failed.iter().all(|f| !f.error.is_empty()));

    let stored = state.db.get_all_mcp_servers().unwrap();
    assert_eq!(stored.keys().collect::<Vec<_>>(), vec!["ok"]);
    assert!(claude_live_has_server("ok"));
    assert!(!claude_live_has_server("no-command"));
}

#[test]
#[serial_test::serial]
fn import_server_map_store_only_when_no_apps() {
    let (_guard, home) = prepare_claude_home();
    let state = AppState::new(Arc::new(Database::memory().expect("create memory db")));

    seed_mcp_server(
        &state,
        "existing",
        serde_json::json!({ "command": "stored-cmd" }),
        McpApps::default(),
    );

    let servers = json_map(serde_json::json!({
        "existing": { "command": "other" },
        "fresh": { "command": "echo" }
    }));
    let result =
        import_mcp_server_map(&state, &servers, &McpApps::default(), true).expect("import runs");

    assert!(result.failed.is_empty());
    assert_eq!(
        result.imported_ids,
        vec!["existing".to_string(), "fresh".to_string()]
    );

    let stored = state.db.get_all_mcp_servers().unwrap();
    assert!(stored.get("fresh").unwrap().apps.is_empty());
    let existing = stored.get("existing").unwrap();
    assert!(existing.apps.is_empty());
    assert_eq!(
        existing.server,
        serde_json::json!({ "command": "stored-cmd" })
    );
    assert!(!home.join(".claude.json").exists(), "no live config write");
}

/// Points Hermes at `~/.hermes` (clearing `HERMES_HOME`) for the test's
/// duration and restores the previous value on drop.
struct DefaultHermesHomeGuard(Option<OsString>);

impl DefaultHermesHomeGuard {
    fn new() -> Self {
        let original = env::var_os("HERMES_HOME");
        env::remove_var("HERMES_HOME");
        Self(original)
    }
}

impl Drop for DefaultHermesHomeGuard {
    fn drop(&mut self) {
        match &self.0 {
            Some(value) => env::set_var("HERMES_HOME", value),
            None => env::remove_var("HERMES_HOME"),
        }
    }
}

fn hermes_backup_contents() -> Vec<String> {
    let backup_dir = crate::config::get_app_config_dir()
        .join("backups")
        .join("hermes");
    std::fs::read_dir(&backup_dir)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| std::fs::read_to_string(entry.path()).expect("read backup"))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
#[serial_test::serial]
fn import_server_map_takes_one_hermes_backup_holding_the_pre_import_file() {
    let (_guard, home) = prepare_claude_home();
    let _hermes_home = DefaultHermesHomeGuard::new();
    let hermes_dir = home.join(".hermes");
    std::fs::create_dir_all(&hermes_dir).expect("create ~/.hermes");
    let pre_import = "model:\n  default: pre-import-marker\n";
    std::fs::write(hermes_dir.join("config.yaml"), pre_import).expect("seed config.yaml");

    let state = AppState::new(Arc::new(Database::memory().expect("create memory db")));
    let mut servers = serde_json::Map::new();
    for i in 0..12 {
        servers.insert(
            format!("srv-{i:02}"),
            serde_json::json!({ "command": "echo", "args": [i.to_string()] }),
        );
    }
    let target = McpApps {
        hermes: true,
        ..McpApps::default()
    };
    let result = import_mcp_server_map(&state, &servers, &target, false).expect("import runs");
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(result.imported_count, 12);
    let live = std::fs::read_to_string(hermes_dir.join("config.yaml")).expect("read config.yaml");
    assert!(live.contains("srv-00") && live.contains("srv-11"), "{live}");

    let backups = hermes_backup_contents();
    assert_eq!(
        backups,
        vec![pre_import.to_string()],
        "one bulk import must take exactly one Hermes backup, holding the pre-import config.yaml"
    );

    // A later single write outside the import still backs up as usual.
    let mut more = serde_json::Map::new();
    more.insert(
        "srv-late".to_string(),
        serde_json::json!({ "command": "echo" }),
    );
    import_mcp_server_map(&state, &more, &target, false).expect("second import runs");
    assert_eq!(hermes_backup_contents().len(), 2);
}

#[test]
fn test_parse_prompt_deeplink() {
    let content = "Hello World";
    let content_b64 = BASE64_STANDARD.encode(content);
    let url = format!(
        "ccswitch://v1/import?resource=prompt&app=claude&name=test&content={}&description=desc&enabled=true",
        content_b64
    );

    let request = parse_deeplink_url(&url).unwrap();
    assert_eq!(request.resource, "prompt");
    assert_eq!(request.app.unwrap(), "claude");
    assert_eq!(request.name.unwrap(), "test");
    assert_eq!(request.content.unwrap(), content_b64);
    assert_eq!(request.description.unwrap(), "desc");
    assert!(request.enabled.unwrap());
}

#[test]
fn test_parse_grokbuild_prompt_deeplink() {
    let content_b64 = BASE64_STANDARD.encode("Grok instructions");
    let url = format!(
        "ccswitch://v1/import?resource=prompt&app=grokbuild&name=test&content={content_b64}"
    );

    let request = parse_deeplink_url(&url).expect("parse Grok Build prompt deeplink");

    assert_eq!(request.app.as_deref(), Some("grokbuild"));
}

#[test]
fn test_parse_mcp_deeplink() {
    let config = r#"{"mcpServers":{"test":{"command":"echo"}}}"#;
    let config_b64 = BASE64_STANDARD.encode(config);
    let url = format!(
        "ccswitch://v1/import?resource=mcp&apps=claude,codex&config={}&enabled=true",
        config_b64
    );

    let request = parse_deeplink_url(&url).unwrap();
    assert_eq!(request.resource, "mcp");
    assert_eq!(request.apps.unwrap(), "claude,codex");
    assert_eq!(request.config.unwrap(), config_b64);
    assert!(request.enabled.unwrap());
}

#[test]
fn test_parse_grokbuild_mcp_deeplink() {
    let config = r#"{"mcpServers":{"test":{"command":"echo"}}}"#;
    let config_b64 = BASE64_STANDARD.encode(config);
    let url = format!(
        "ccswitch://v1/import?resource=mcp&apps=grokbuild&config={config_b64}&enabled=true"
    );

    let request = parse_deeplink_url(&url).expect("parse Grok Build MCP deeplink");

    assert_eq!(request.apps.as_deref(), Some("grokbuild"));
}

#[test]
fn test_parse_skill_deeplink() {
    let url = "ccswitch://v1/import?resource=skill&repo=owner/repo&directory=skills&branch=dev";
    let request = parse_deeplink_url(url).unwrap();

    assert_eq!(request.resource, "skill");
    assert_eq!(request.repo.unwrap(), "owner/repo");
    assert_eq!(request.directory.unwrap(), "skills");
    assert_eq!(request.branch.unwrap(), "dev");
}

// =============================================================================
// Multiple Endpoints Tests
// =============================================================================

#[test]
fn test_parse_multiple_endpoints_comma_separated() {
    let url = "ccswitch://v1/import?resource=provider&app=claude&name=Test&endpoint=https%3A%2F%2Fapi1.example.com,https%3A%2F%2Fapi2.example.com,https%3A%2F%2Fapi3.example.com&apiKey=sk-test";

    let request = parse_deeplink_url(url).unwrap();

    assert!(request.endpoint.is_some());
    let endpoint = request.endpoint.unwrap();
    // Should contain all endpoints comma-separated
    assert!(endpoint.contains("https://api1.example.com"));
    assert!(endpoint.contains("https://api2.example.com"));
    assert!(endpoint.contains("https://api3.example.com"));
}

#[test]
fn test_parse_single_endpoint_backward_compatible() {
    // Old format with single endpoint should still work
    let url = "ccswitch://v1/import?resource=provider&app=claude&name=Test&endpoint=https%3A%2F%2Fapi.example.com&apiKey=sk-test";

    let request = parse_deeplink_url(url).unwrap();

    assert_eq!(
        request.endpoint,
        Some("https://api.example.com".to_string())
    );
}

#[test]
fn test_parse_endpoints_with_spaces_trimmed() {
    let url = "ccswitch://v1/import?resource=provider&app=claude&name=Test&endpoint=https%3A%2F%2Fapi1.example.com%20,%20https%3A%2F%2Fapi2.example.com&apiKey=sk-test";

    let request = parse_deeplink_url(url).unwrap();

    // Validation should pass (spaces are trimmed during validation)
    assert!(request.endpoint.is_some());
}

#[test]
fn test_infer_homepage_from_endpoint_without_homepage() {
    // Test that homepage is auto-inferred from endpoint when not provided
    assert_eq!(
        infer_homepage_from_endpoint("https://api.cubence.com/v1"),
        Some("https://cubence.com".to_string())
    );
    assert_eq!(
        infer_homepage_from_endpoint("https://cubence.com"),
        Some("https://cubence.com".to_string())
    );
}

// =============================================================================
// Skill Tests
// =============================================================================

#[test]
#[serial_test::serial]
fn deeplink_skill_import_rejects_invalid_repo() {
    use super::skill::import_skill_from_deeplink;

    let _test_home = TestHomeGuard::new();
    let db = Arc::new(Database::memory().expect("create memory db"));
    let state = AppState::new(db.clone());
    let before = state.db.get_skill_repos().expect("list repos").len();

    // `%23` decodes to `#`, which would otherwise be formatted into the GitHub archive URL.
    let url = "ccswitch://v1/import?resource=skill&repo=a/b%23x";
    let request = parse_deeplink_url(url).expect("parser only checks the owner/name shape");
    assert_eq!(request.repo.as_deref(), Some("a/b#x"));

    let err = import_skill_from_deeplink(&state, request).expect_err("invalid repo name");
    assert!(
        matches!(err, crate::error::AppError::InvalidInput(_)),
        "unexpected error: {err:?}"
    );
    assert_eq!(
        state.db.get_skill_repos().expect("list repos").len(),
        before,
        "no skill_repos row may be written"
    );
    assert!(!state
        .db
        .get_skill_repos()
        .expect("list repos")
        .iter()
        .any(|r| r.owner == "a"));

    // Branch validation applies too.
    let request = parse_deeplink_url("ccswitch://v1/import?resource=skill&repo=a/b&branch=x%3Fy")
        .expect("parse");
    assert!(import_skill_from_deeplink(&state, request).is_err());

    // A well-formed repo is still accepted.
    let request = parse_deeplink_url(
        "ccswitch://v1/import?resource=skill&repo=owner/.github&branch=feature/x",
    )
    .expect("parse");
    assert_eq!(
        import_skill_from_deeplink(&state, request).expect("valid repo"),
        "owner/.github"
    );
}
