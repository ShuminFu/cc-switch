//! CCS-037: every live writer refuses a config that still carries an
//! unresolved secrets-vault placeholder and leaves the existing file as it
//! was. One case per adapter; the proxy takeover/restore writers are covered
//! in `services/proxy/tests/live_guard.rs`.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::adapter_for;
use crate::app_config::AppType;
use crate::provider::Provider;
use crate::secrets::provider_vault::PLACEHOLDER_PREFIX;

fn placeholder() -> String {
    format!("{PLACEHOLDER_PREFIX}claude/p/env/KEY")
}

fn seed(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn assert_refused(app: AppType, settings: Value, files: &[(PathBuf, &str)]) {
    for (path, content) in files {
        seed(path, content);
    }
    let provider = Provider::with_id("p".into(), "P".into(), settings, None);
    let err = adapter_for(&app)
        .write_live(&provider)
        .expect_err("a placeholder must be refused");
    assert!(
        matches!(&err, crate::error::AppError::Localized { key, .. } if *key == "secrets.placeholderInLiveConfig"),
        "{app:?}: {err:?}"
    );
    for (path, content) in files {
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            *content,
            "{app:?} changed {}",
            path.display()
        );
    }
}

#[test]
fn claude_refuses_placeholder() {
    let _home = crate::test_support::isolated_home();
    assert_refused(
        AppType::Claude,
        json!({ "env": { "ANTHROPIC_AUTH_TOKEN": placeholder() } }),
        &[(
            crate::config::get_claude_settings_path(),
            "{\n  \"env\": {}\n}\n",
        )],
    );
}

#[test]
fn codex_refuses_placeholder() {
    let _home = crate::test_support::isolated_home();
    assert_refused(
        AppType::Codex,
        json!({
            "auth": { "OPENAI_API_KEY": placeholder() },
            "config": "model = \"gpt-5\"\n"
        }),
        &[
            (
                crate::codex_config::get_codex_auth_path(),
                "{\"OPENAI_API_KEY\":\"sk-old\"}",
            ),
            (
                crate::codex_config::get_codex_config_path(),
                "model = \"old\"\n",
            ),
        ],
    );
}

#[test]
fn gemini_refuses_placeholder() {
    let _home = crate::test_support::isolated_home();
    assert_refused(
        AppType::Gemini,
        json!({ "env": { "GEMINI_API_KEY": placeholder() }, "config": {} }),
        &[(
            crate::gemini_config::get_gemini_env_path(),
            "GEMINI_API_KEY=old\n",
        )],
    );
}

#[test]
fn opencode_refuses_placeholder() {
    let _home = crate::test_support::isolated_home();
    assert_refused(
        AppType::OpenCode,
        json!({
            "npm": "@ai-sdk/openai-compatible",
            "options": { "baseURL": "https://relay.example/v1", "apiKey": placeholder() },
            "models": {}
        }),
        &[(
            crate::opencode_config::get_opencode_config_path(),
            "{\n  \"provider\": {}\n}\n",
        )],
    );
}

#[test]
fn hermes_refuses_placeholder() {
    let _home = crate::test_support::isolated_home();
    assert_refused(
        AppType::Hermes,
        json!({
            "name": "p",
            "base_url": "https://relay.example/v1",
            "api_key": placeholder(),
            "model": "m"
        }),
        &[(
            crate::hermes_config::get_hermes_config_path(),
            "model:\n  default: old\n",
        )],
    );
}

#[test]
fn openclaw_refuses_placeholder() {
    let _home = crate::test_support::isolated_home();
    assert_refused(
        AppType::OpenClaw,
        json!({
            "baseUrl": "https://relay.example/v1",
            "apiKey": placeholder(),
            "api": "openai-completions",
            "models": []
        }),
        &[(
            crate::openclaw_config::get_openclaw_config_path(),
            "{\n  \"models\": {\n    \"providers\": {}\n  }\n}\n",
        )],
    );
}

#[test]
fn pi_refuses_placeholder() {
    let _home = crate::test_support::isolated_home();
    let path = crate::pi_config::get_pi_models_path().unwrap();
    let seeded = "{\n  \"providers\": {}\n}\n";
    seed(&path, seeded);
    let err = crate::pi_config::insert_pi_provider(
        "p",
        &json!({ "baseUrl": "https://relay.example/v1", "apiKey": placeholder() }),
    )
    .expect_err("a placeholder must be refused");
    assert!(
        matches!(&err, crate::error::AppError::Localized { key, .. } if *key == "secrets.placeholderInLiveConfig"),
        "{err:?}"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), seeded);
}
