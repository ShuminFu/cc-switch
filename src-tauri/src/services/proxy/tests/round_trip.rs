//! CCS-059 / B1-22: enabling and then disabling takeover restores every app's
//! live files byte for byte, including keys, comments and ordering the proxy
//! does not own.

use super::*;
use std::path::PathBuf;

/// Live files of one app: `(path, original bytes)`.
fn seed_live_files(files: &[(PathBuf, &'static str)]) {
    for (path, content) in files {
        std::fs::create_dir_all(path.parent().expect("live dir")).expect("create live dir");
        std::fs::write(path, content).expect("seed live file");
    }
}

fn read_bytes(path: &PathBuf) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// A live file: how to resolve its path, and its original bytes.
type LiveFile = (fn() -> PathBuf, &'static str);

/// `files` holds `(live path resolver, original bytes)`; paths are resolved
/// after the temporary HOME is in place.
async fn assert_round_trip(app: &str, provider: Provider, files: Vec<LiveFile>) {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let files: Vec<(PathBuf, &'static str)> = files
        .into_iter()
        .map(|(path, bytes)| (path(), bytes))
        .collect();

    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let app_type = AppType::from_str(app).expect("app type");
    db.save_provider(app, &provider).expect("save provider");
    db.set_current_provider(app, &provider.id)
        .expect("set db current provider");
    crate::settings::set_current_provider(&app_type, Some(&provider.id))
        .expect("set local current provider");
    seed_live_files(&files);

    service
        .set_takeover_for_app(app, true)
        .await
        .unwrap_or_else(|e| panic!("take over {app}: {e}"));
    let port = service.get_status().await.expect("status").port;
    let taken_over: String = files
        .iter()
        .map(|(path, _)| std::fs::read_to_string(path).unwrap_or_default())
        .collect();
    assert!(
        taken_over.contains(&format!("127.0.0.1:{port}")),
        "{app}: takeover must point the live config at the proxy:\n{taken_over}"
    );

    service
        .set_takeover_for_app(app, false)
        .await
        .unwrap_or_else(|e| panic!("release {app}: {e}"));
    for (path, original) in &files {
        assert_eq!(
            read_bytes(path),
            *original,
            "{app}: {} must be restored byte for byte",
            path.display()
        );
    }
    let _ = service.stop().await;
}

#[tokio::test]
#[serial]
async fn claude_takeover_round_trip_restores_live_bytes() {
    let provider = Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        json!({"env": {
            "ANTHROPIC_AUTH_TOKEN": "sk-live-claude",
            "ANTHROPIC_BASE_URL": "https://claude.example.com"
        }}),
        None,
    );
    let live = r#"{
  "permissions": {
    "allow": [
      "Bash(git status)"
    ]
  },
  "env": {
    "ANTHROPIC_BASE_URL": "https://claude.example.com",
    "ANTHROPIC_AUTH_TOKEN": "sk-live-claude",
    "DISABLE_TELEMETRY": "1"
  },
  "model": "opus"
}
"#;
    assert_round_trip(
        "claude",
        provider,
        vec![(crate::config::get_claude_settings_path, live)],
    )
    .await;
}

#[tokio::test]
#[serial]
async fn codex_takeover_round_trip_restores_live_bytes() {
    let config = r#"# my codex config
model_provider = "custom"
model = "gpt-5"

[model_providers.custom]
name = "custom"
base_url = "https://codex.example.com/v1"
wire_api = "responses"

[mcp_servers.demo]
command = "demo" # keep me
"#;
    let auth = "{\n  \"OPENAI_API_KEY\": \"sk-live-codex\"\n}\n";
    let provider = Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        json!({"auth": {"OPENAI_API_KEY": "sk-live-codex"}, "config": config}),
        None,
    );
    assert_round_trip(
        "codex",
        provider,
        vec![
            (crate::codex_config::get_codex_config_path, config),
            (crate::codex_config::get_codex_auth_path, auth),
        ],
    )
    .await;
}

/// Review B17: the release path keeps the user's own `auth.json` style.
/// 4-space indentation and non-alphabetical key order must survive, not
/// only the trailing newline of the default 2-space style.
#[tokio::test]
#[serial]
async fn codex_takeover_round_trip_keeps_custom_auth_json_style() {
    let config = r#"model_provider = "custom"
model = "gpt-5"

[model_providers.custom]
name = "custom"
base_url = "https://codex.example.com/v1"
wire_api = "responses"
"#;
    let auth = "{\n    \"tokens\": null,\n    \"OPENAI_API_KEY\": \"sk-live-codex\"\n}\n";
    let provider = Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        json!({"auth": {"OPENAI_API_KEY": "sk-live-codex"}, "config": config}),
        None,
    );
    assert_round_trip(
        "codex",
        provider,
        vec![
            (crate::codex_config::get_codex_config_path, config),
            (crate::codex_config::get_codex_auth_path, auth),
        ],
    )
    .await;
}

#[tokio::test]
#[serial]
async fn gemini_takeover_round_trip_restores_live_bytes() {
    let env = "# gemini env\nGEMINI_API_KEY=gm-live\nGOOGLE_GEMINI_BASE_URL=https://gemini.example.com\nGEMINI_MODEL=gemini-2.5-pro\n";
    let settings = "{\n  \"theme\": \"dark\",\n  \"security\": {\n    \"auth\": {\n      \"selectedType\": \"gemini-api-key\"\n    }\n  }\n}\n";
    let provider = Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        json!({"env": {
            "GEMINI_API_KEY": "gm-live",
            "GOOGLE_GEMINI_BASE_URL": "https://gemini.example.com",
            "GEMINI_MODEL": "gemini-2.5-pro"
        }}),
        None,
    );
    assert_round_trip(
        "gemini",
        provider,
        vec![
            (crate::gemini_config::get_gemini_env_path, env),
            (crate::gemini_config::get_gemini_settings_path, settings),
        ],
    )
    .await;
}

#[tokio::test]
#[serial]
async fn grokbuild_takeover_round_trip_restores_live_bytes() {
    let config = "# grok build\n[models]\ndefault = \"grok-4.5\"\n\n[model.\"grok-4.5\"]\nmodel = \"grok-4.5\"\nbase_url = \"https://grok.example.com/v1\"\nname = \"Grok\"\napi_key = \"live-key\"\napi_backend = \"responses\"\ncontext_window = 500000\n\n[mcp_servers.demo]\ncommand = \"demo\"\n";
    let provider = Provider::with_id(
        "p1".to_string(),
        "P1".to_string(),
        grok_provider_config("https://grok.example.com/v1", "live-key"),
        None,
    );
    assert_round_trip(
        "grokbuild",
        provider,
        vec![(crate::grok_config::get_grok_config_path, config)],
    )
    .await;
}
