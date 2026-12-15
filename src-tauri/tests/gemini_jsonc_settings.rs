//! Gemini settings.json is read by Gemini CLI as JSONC; switching providers must
//! keep comments and user keys, and must never replace an unparsable file.

use serde_json::{json, Value};

use cc_switch_lib::{AppError, AppType, MultiAppConfig, Provider, ProviderService, SwitchWarning};

#[path = "support.rs"]
mod support;
use support::{create_test_state_with_config, ensure_test_home, lock_test_mutex, reset_test_fs};

const JSONC_SETTINGS: &str = r#"{
  // personal tweaks, keep me
  "ui": { "theme": "GitHub" },
  "mcpServers": {
    "my-local": { "command": "node", "args": ["server.js"] }
  },
  "security": { "folderTrust": { "enabled": true } }
}
"#;

fn api_key_provider(id: &str, key: &str, config: Value) -> Provider {
    Provider::with_id(
        id.to_string(),
        format!("Relay {id}"),
        json!({
            "env": {
                "GEMINI_API_KEY": key,
                "GOOGLE_GEMINI_BASE_URL": "https://relay.example.com"
            },
            "config": config
        }),
        None,
    )
}

fn config_with_two_providers(next_config: Value) -> MultiAppConfig {
    let mut config = MultiAppConfig::default();
    let manager = config
        .get_manager_mut(&AppType::Gemini)
        .expect("gemini manager");
    manager.current = "a".to_string();
    manager
        .providers
        .insert("a".to_string(), api_key_provider("a", "key-a", json!({})));
    manager
        .providers
        .insert("b".to_string(), api_key_provider("b", "key-b", next_config));
    config
}

fn write_live(home: &std::path::Path, settings: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = home.join(".gemini");
    std::fs::create_dir_all(&dir).expect("create .gemini");
    let env_path = dir.join(".env");
    let settings_path = dir.join("settings.json");
    std::fs::write(&env_path, "GEMINI_API_KEY=key-a\n").expect("write .env");
    std::fs::write(&settings_path, settings).expect("write settings.json");
    (env_path, settings_path)
}

#[test]
fn switch_keeps_jsonc_comments_mcp_servers_and_ui_theme() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    let (_env_path, settings_path) = write_live(home, JSONC_SETTINGS);

    let state = create_test_state_with_config(&config_with_two_providers(json!({})))
        .expect("create test state");
    let result =
        ProviderService::switch(&state, AppType::Gemini, "b").expect("switch should succeed");
    assert!(
        result.warnings.is_empty(),
        "JSONC live settings must be readable for backfill: {:?}",
        result.warnings
    );

    let raw = std::fs::read_to_string(&settings_path).expect("read settings.json");
    assert!(raw.contains("// personal tweaks, keep me"), "{raw}");
    let value: Value = json5::from_str(&raw).expect("settings.json stays valid JSONC");
    assert_eq!(value["ui"]["theme"], "GitHub");
    assert_eq!(value["mcpServers"]["my-local"]["command"], "node");
    assert_eq!(value["security"]["folderTrust"]["enabled"], true);
    assert_eq!(value["security"]["auth"]["selectedType"], "gemini-api-key");
}

#[test]
fn switch_deep_merges_provider_config_without_touching_mcp_servers() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    let (_env_path, settings_path) = write_live(home, JSONC_SETTINGS);

    let state = create_test_state_with_config(&config_with_two_providers(json!({
        "general": { "previewFeatures": true },
        "mcpServers": {},
        "security": { "auth": { "selectedType": "gemini-api-key" } }
    })))
    .expect("create test state");
    ProviderService::switch(&state, AppType::Gemini, "b").expect("switch should succeed");

    let value: Value = json5::from_str(&std::fs::read_to_string(&settings_path).unwrap()).unwrap();
    assert_eq!(value["general"]["previewFeatures"], true);
    assert_eq!(value["security"]["folderTrust"]["enabled"], true);
    assert_eq!(value["mcpServers"]["my-local"]["command"], "node");
    assert_eq!(value["ui"]["theme"], "GitHub");
}

#[test]
fn switch_with_unparsable_settings_fails_and_leaves_both_files_unchanged() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    let broken = "{ \"ui\": { \"theme\": \"GitHub\" }, this is not json";
    let (env_path, settings_path) = write_live(home, broken);

    let state = create_test_state_with_config(&config_with_two_providers(json!({})))
        .expect("create test state");
    let err = ProviderService::switch(&state, AppType::Gemini, "b")
        .expect_err("switch must not overwrite an unparsable settings.json");
    assert!(
        matches!(
            err,
            AppError::Localized {
                key: "jsonc.parse_failed",
                ..
            }
        ),
        "unexpected error: {err:?}"
    );

    assert_eq!(std::fs::read_to_string(&settings_path).unwrap(), broken);
    assert_eq!(
        std::fs::read_to_string(&env_path).unwrap(),
        "GEMINI_API_KEY=key-a\n"
    );
}

#[test]
fn unreadable_live_config_during_backfill_is_reported_as_warning() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();

    let mut config = MultiAppConfig::default();
    {
        let manager = config
            .get_manager_mut(&AppType::Claude)
            .expect("claude manager");
        manager.current = "a".to_string();
        for id in ["a", "b"] {
            manager.providers.insert(
                id.to_string(),
                Provider::with_id(
                    id.to_string(),
                    format!("Claude {id}"),
                    json!({ "env": { "ANTHROPIC_AUTH_TOKEN": format!("token-{id}") } }),
                    None,
                ),
            );
        }
    }
    let claude_dir = home.join(".claude");
    std::fs::create_dir_all(&claude_dir).unwrap();
    std::fs::write(claude_dir.join("settings.json"), "{ not valid json").unwrap();

    let state = create_test_state_with_config(&config).expect("create test state");
    let result = ProviderService::switch(&state, AppType::Claude, "b").expect("switch succeeds");
    assert!(
        result
            .warnings
            .contains(&SwitchWarning::BackfillReadFailed {
                provider_id: "a".into(),
            }),
        "expected a backfill warning, got {:?}",
        result.warnings
    );
}
