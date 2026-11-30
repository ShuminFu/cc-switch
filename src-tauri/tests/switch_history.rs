//! CCS-715: every switch is recorded; reverting restores byte-identical
//! files and the provider of that point; the timeline survives a restart;
//! retention is configurable.

use serde_json::json;

use cc_switch_lib::{
    get_claude_settings_path, get_codex_auth_path, get_codex_config_path, revert_switch,
    update_settings, AppSettings, AppType, Provider, ProviderService, RevertTarget, SwitchHistory,
};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

fn history() -> SwitchHistory {
    SwitchHistory::at(ensure_test_home().join(".cc-switch").join("switch-history"))
}

fn claude(id: &str, url: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({ "env": { "ANTHROPIC_BASE_URL": url, "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}") } }),
        None,
    )
}

#[test]
fn switches_are_recorded_and_revert_is_byte_identical() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    reset_test_fs();
    let state = create_test_state().expect("state");
    for (id, url) in [
        ("a", "https://a.test"),
        ("b", "https://b.test"),
        ("c", "https://c.test"),
    ] {
        state.db.save_provider("claude", &claude(id, url)).unwrap();
    }
    let path = get_claude_settings_path();

    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    let after_a = std::fs::read(&path).unwrap();
    ProviderService::switch(&state, AppType::Claude, "b").unwrap();
    let after_b = std::fs::read(&path).unwrap();
    // The user edits the file by hand, then switches on.
    std::fs::write(&path, b"{\"env\":{\"HAND\":\"edited\"}}\r\n").unwrap();
    let hand_edited = std::fs::read(&path).unwrap();
    ProviderService::switch(&state, AppType::Claude, "c").unwrap();

    let entries = history().list(Some("claude"));
    assert_eq!(entries.len(), 3, "{entries:#?}");
    let to_b = entries
        .iter()
        .find(|e| e.to_id.as_deref() == Some("b"))
        .unwrap();
    assert_eq!(to_b.from_id.as_deref(), Some("a"));
    assert_eq!(to_b.to_name.as_deref(), Some("B"));
    let to_c = &entries[0];
    assert_eq!(to_c.to_id.as_deref(), Some("c"));

    // Back to right after the switch to b.
    futures::executor::block_on(revert_switch(&state, &to_b.id, RevertTarget::After)).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), after_b);
    assert_eq!(
        state.db.get_current_provider("claude").unwrap().as_deref(),
        Some("b")
    );
    // Back to right before it.
    futures::executor::block_on(revert_switch(&state, &to_b.id, RevertTarget::Before)).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), after_a);
    assert_eq!(
        state.db.get_current_provider("claude").unwrap().as_deref(),
        Some("a")
    );
    // Undo the last switch: the hand-edited bytes come back exactly.
    futures::executor::block_on(revert_switch(&state, &to_c.id, RevertTarget::Before)).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), hand_edited);

    // Reverts are recorded too, and a new store (restart) sees everything.
    let reloaded = history().list(None);
    assert_eq!(reloaded.len(), 6);
    let diff = history().diff(&to_b.id).unwrap();
    assert!(diff[0].diff.contains("https://b.test"));
}

#[test]
fn codex_two_file_switch_reverts_both_files() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    reset_test_fs();
    let state = create_test_state().expect("state");
    for name in ["x", "y"] {
        let mut provider = Provider::with_id(
            name.into(),
            name.into(),
            json!({
                "auth": { "OPENAI_API_KEY": format!("sk-{name}") },
                "config": format!("model_provider = \"{name}\"\nmodel = \"m\"\n\n[model_providers.{name}]\nname = \"{name}\"\nbase_url = \"https://{name}.test/v1\"\nwire_api = \"responses\"\n"),
            }),
            None,
        );
        provider.category = Some("custom".into());
        state.db.save_provider("codex", &provider).unwrap();
    }
    ProviderService::switch(&state, AppType::Codex, "x").unwrap();
    let auth_x = std::fs::read(get_codex_auth_path()).unwrap();
    let config_x = std::fs::read(get_codex_config_path()).unwrap();
    ProviderService::switch(&state, AppType::Codex, "y").unwrap();
    assert_ne!(std::fs::read(get_codex_auth_path()).unwrap(), auth_x);

    let entry = history().list(Some("codex"))[0].clone();
    assert_eq!(entry.files.len(), 2);
    futures::executor::block_on(revert_switch(&state, &entry.id, RevertTarget::Before)).unwrap();
    assert_eq!(std::fs::read(get_codex_auth_path()).unwrap(), auth_x);
    assert_eq!(std::fs::read(get_codex_config_path()).unwrap(), config_x);
}

#[test]
fn retention_setting_limits_the_timeline() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    reset_test_fs();
    update_settings(AppSettings {
        switch_history_retain: Some(2),
        ..AppSettings::default()
    })
    .unwrap();
    let state = create_test_state().expect("state");
    for i in 0..4 {
        state
            .db
            .save_provider(
                "claude",
                &claude(&format!("p{i}"), &format!("https://{i}.test")),
            )
            .unwrap();
    }
    for i in 0..4 {
        ProviderService::switch(&state, AppType::Claude, &format!("p{i}")).unwrap();
    }
    let entries = history().list(None);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].to_id.as_deref(), Some("p3"));
    update_settings(AppSettings::default()).unwrap();
}
