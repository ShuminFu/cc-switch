//! CCS-1022: the cross-process lock between the app and `cc-switch
//! --direct`, exercised with a real second process (the `cc-switch` binary).
//!
//! This test process plays the running app: it holds the lock like
//! `start_app_server` does and keeps its settings in memory.

use std::process::Command;

use serde_json::json;

use cc_switch_lib::cli::process_lock;
use cc_switch_lib::{AppType, Provider, ProviderService};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

fn cli(args: &[&str]) -> std::process::Output {
    let home = ensure_test_home();
    Command::new(env!("CARGO_BIN_EXE_cc-switch"))
        .args(args)
        .env("CC_SWITCH_TEST_HOME", home)
        .env("HOME", home)
        .env("CC_SWITCH_DISABLE_KEYCHAIN", "1")
        .output()
        .expect("run the cc-switch binary")
}

fn provider(app: &str, id: &str) -> Provider {
    let settings = if app == "codex" {
        json!({
            "auth": { "OPENAI_API_KEY": format!("sk-{id}") },
            "config": format!("model_provider = \"{id}\"\nmodel = \"m\"\n\n[model_providers.{id}]\nname = \"{id}\"\nbase_url = \"https://{id}.test/v1\"\nwire_api = \"responses\"\n"),
        })
    } else {
        json!({ "env": {
            "ANTHROPIC_BASE_URL": format!("https://{id}.test"),
            "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}"),
        }})
    };
    let mut provider = Provider::with_id(id.into(), id.to_uppercase(), settings, None);
    provider.category = Some("custom".into());
    provider
}

fn settings_file() -> serde_json::Value {
    let path = ensure_test_home().join(".cc-switch").join("settings.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn direct_mode_is_refused_while_the_app_holds_the_lock() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    reset_test_fs();
    let state = create_test_state().expect("state");
    for (app, id) in [("claude", "alpha"), ("claude", "beta"), ("codex", "x")] {
        state.db.save_provider(app, &provider(app, id)).unwrap();
    }
    ProviderService::switch(&state, AppType::Claude, "alpha").unwrap();

    // The app holds the lock: direct mode in another process fails clearly
    // and changes nothing.
    let app_lock = process_lock::try_acquire().unwrap().expect("lock is free");
    let out = cli(&["use", "beta", "--direct"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("holds"), "{stderr}");
    assert!(stderr.contains(".lock"), "{stderr}");
    assert_eq!(
        settings_file()["currentProviderClaude"],
        "alpha",
        "nothing switched"
    );

    // Without the app, direct mode works.
    drop(app_lock);
    let out = cli(&["use", "beta", "--direct"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(settings_file()["currentProviderClaude"], "beta");

    // The "app" still has `alpha` in memory. Its next settings mutation
    // reloads the changed file first instead of writing the stale copy.
    ProviderService::switch(&state, AppType::Codex, "x").unwrap();
    let settings = settings_file();
    assert_eq!(settings["currentProviderClaude"], "beta", "not clobbered");
    assert_eq!(settings["currentProviderCodex"], "x");
}
