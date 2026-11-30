use std::sync::Arc;

use cc_switch_lib::{import_provider_from_deeplink, parse_deeplink_url, AppState, Database};

#[path = "support.rs"]
mod support;
use support::{ensure_test_home, reset_test_fs, test_mutex};

#[test]
fn deeplink_import_claude_provider_persists_to_db() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let url = "ccswitch://v1/import?resource=provider&app=claude&name=DeepLink%20Claude&homepage=https%3A%2F%2Fexample.com&endpoint=https%3A%2F%2Fapi.example.com%2Fv1&apiKey=sk-test-claude-key&model=claude-sonnet-4&icon=claude";
    let request = parse_deeplink_url(url).expect("parse deeplink url");

    let db = Arc::new(Database::memory().expect("create memory db"));
    let state = AppState::new(db.clone());

    let provider_id =
        tauri::async_runtime::block_on(import_provider_from_deeplink(&state, request.clone()))
            .expect("import provider from deeplink");

    // Verify DB state
    let providers = db.get_all_providers("claude").expect("get providers");
    let provider = providers
        .get(&provider_id)
        .expect("provider created via deeplink");

    assert_eq!(provider.name, request.name.clone().unwrap());
    assert_eq!(provider.website_url.as_deref(), request.homepage.as_deref());
    assert_eq!(provider.icon.as_deref(), Some("claude"));
    let auth_token = provider
        .settings_config
        .pointer("/env/ANTHROPIC_AUTH_TOKEN")
        .and_then(|v| v.as_str());
    let base_url = provider
        .settings_config
        .pointer("/env/ANTHROPIC_BASE_URL")
        .and_then(|v| v.as_str());
    assert_eq!(auth_token, request.api_key.as_deref());
    assert_eq!(base_url, request.endpoint.as_deref());
}

#[test]
fn deeplink_import_codex_provider_builds_auth_and_config() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let url = "ccswitch://v1/import?resource=provider&app=codex&name=DeepLink%20Codex&homepage=https%3A%2F%2Fopenai.example&endpoint=https%3A%2F%2Fapi.openai.example%2Fv1&apiKey=sk-test-codex-key&model=gpt-4o&icon=openai";
    let request = parse_deeplink_url(url).expect("parse deeplink url");

    let db = Arc::new(Database::memory().expect("create memory db"));
    let state = AppState::new(db.clone());

    let provider_id =
        tauri::async_runtime::block_on(import_provider_from_deeplink(&state, request.clone()))
            .expect("import provider from deeplink");

    let providers = db.get_all_providers("codex").expect("get providers");
    let provider = providers
        .get(&provider_id)
        .expect("provider created via deeplink");

    assert_eq!(provider.name, request.name.clone().unwrap());
    assert_eq!(provider.website_url.as_deref(), request.homepage.as_deref());
    assert_eq!(provider.icon.as_deref(), Some("openai"));
    let auth_value = provider
        .settings_config
        .pointer("/auth/OPENAI_API_KEY")
        .and_then(|v| v.as_str());
    let config_text = provider
        .settings_config
        .get("config")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    assert_eq!(auth_value, request.api_key.as_deref());
    assert!(
        config_text.contains(request.endpoint.as_deref().unwrap()),
        "config.toml content should contain endpoint"
    );
    assert!(
        config_text.contains("model = \"gpt-4o\""),
        "config.toml content should contain model setting"
    );
}

const USAGE_SCRIPT_B64: &str = "cmV0dXJuIHsgcmVtYWluaW5nOiAxLCB1bml0OiAiVVNEIiB9Ow%3D%3D";

fn usage_deeplink(interval: u64) -> String {
    format!(
        "ccswitch://v1/import?resource=provider&app=claude&name=Usage%20Relay\
         &endpoint=https%3A%2F%2Fapi.example.com%2Fv1&apiKey=sk-test-usage\
         &usageEnabled=true&usageAutoInterval={interval}&usageScript={USAGE_SCRIPT_B64}"
    )
}

/// FEAT-09: a usage script that arrives through a deep link is stored as
/// `untrusted` so it never runs on its own until the user reviews it.
#[test]
fn deeplink_import_marks_usage_script_untrusted() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let request = parse_deeplink_url(&usage_deeplink(5)).expect("parse deeplink url");
    let db = Arc::new(Database::memory().expect("create memory db"));
    let state = AppState::new(db.clone());
    let provider_id =
        tauri::async_runtime::block_on(import_provider_from_deeplink(&state, request))
            .expect("import provider from deeplink");

    let provider = db
        .get_provider_by_id(&provider_id, "claude")
        .expect("query provider")
        .expect("provider created via deeplink");
    let script = provider
        .meta
        .and_then(|meta| meta.usage_script)
        .expect("usage script imported");
    assert_eq!(script.untrusted, Some(true));
    assert!(script.enabled);
    assert_eq!(script.auto_query_interval, Some(5));
    assert!(script.code.contains("remaining"));
}

/// FEAT-09: the backend rejects auto-query intervals above 1440 minutes,
/// also for deep-link imports.
#[test]
fn deeplink_import_rejects_out_of_range_auto_query_interval() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let request = parse_deeplink_url(&usage_deeplink(1441)).expect("parse deeplink url");
    let db = Arc::new(Database::memory().expect("create memory db"));
    let state = AppState::new(db.clone());
    let result = tauri::async_runtime::block_on(import_provider_from_deeplink(&state, request));
    assert!(result.is_err(), "1441 minutes must be rejected");
    assert!(db
        .get_all_providers("claude")
        .expect("providers")
        .is_empty());
}
