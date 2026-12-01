//! CCS-715 / CCS-1015: every switch is recorded; reverting goes through the
//! switch pipeline: byte-identical files when nothing changed since the
//! entry, the provider of that point otherwise; the timeline survives a
//! restart; retention is configurable.

use serde_json::json;

use cc_switch_lib::{
    get_claude_settings_path, get_codex_auth_path, get_codex_config_path, revert_switch,
    update_settings, AppSettings, AppType, Provider, ProviderService, RevertTarget, SwitchHistory,
    SwitchSource,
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
fn switches_are_recorded_and_revert_follows_the_pipeline() {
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
    ProviderService::switch(&state, AppType::Claude, "b").unwrap();
    // The user edits the file by hand, then switches on.
    std::fs::write(&path, b"{\"env\":{\"HAND\":\"edited\"}}\r\n").unwrap();
    let hand_edited = std::fs::read(&path).unwrap();
    ProviderService::switch(&state, AppType::Claude, "c").unwrap();

    let entries = history().list(Some("claude"));
    assert_eq!(entries.len(), 3, "{entries:#?}");
    assert!(entries
        .iter()
        .all(|e| e.source == Some(SwitchSource::Manual)));
    let to_b = entries
        .iter()
        .find(|e| e.to_id.as_deref() == Some("b"))
        .unwrap()
        .clone();
    assert_eq!(to_b.from_id.as_deref(), Some("a"));
    assert_eq!(to_b.to_name.as_deref(), Some("B"));
    let to_c = entries[0].clone();
    assert_eq!(to_c.to_id.as_deref(), Some("c"));

    // Undo the last switch, nothing changed since: the hand-edited bytes
    // come back exactly.
    let result = revert_switch(&state, &to_c.id, RevertTarget::Before).unwrap();
    assert!(result.byte_identical, "{:?}", result.warnings);
    assert_eq!(std::fs::read(&path).unwrap(), hand_edited);
    assert_eq!(
        state.db.get_current_provider("claude").unwrap().as_deref(),
        Some("b")
    );

    // The files changed after the switch to b: going back before it
    // restores provider a (a normal switch), with a warning.
    let result = revert_switch(&state, &to_b.id, RevertTarget::Before).unwrap();
    assert!(!result.byte_identical);
    assert_eq!(
        result.warnings,
        vec!["filesChangedSince:claude".to_string()]
    );
    let live: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(live["env"]["ANTHROPIC_BASE_URL"], "https://a.test");
    assert_eq!(
        state.db.get_current_provider("claude").unwrap().as_deref(),
        Some("a")
    );

    // Reverts are recorded too, and a new store (restart) sees everything.
    let reloaded = history().list(None);
    assert_eq!(reloaded.len(), 5);
    assert_eq!(reloaded[0].source, Some(SwitchSource::Revert));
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
    let result = revert_switch(&state, &entry.id, RevertTarget::Before).unwrap();
    assert!(result.byte_identical);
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

fn files_containing(dir: &std::path::Path, needle: &[u8]) -> Vec<std::path::PathBuf> {
    let mut hits = Vec::new();
    let Ok(read) = std::fs::read_dir(dir) else {
        return hits;
    };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            hits.extend(files_containing(&path, needle));
        } else if std::fs::read(&path)
            .unwrap_or_default()
            .windows(needle.len())
            .any(|w| w == needle)
        {
            hits.push(path);
        }
    }
    hits
}

/// CCS-907: after real switches, grepping the switch history and the live
/// backups for a planted key finds nothing, and revert is byte-identical.
#[test]
fn planted_keys_are_not_stored_in_clear() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    reset_test_fs();
    let state = create_test_state().expect("state");
    let planted = |id: &str| {
        Provider::with_id(
            id.into(),
            id.into(),
            json!({ "env": {
                "ANTHROPIC_BASE_URL": format!("https://{id}.test"),
                "ANTHROPIC_AUTH_TOKEN": format!("planted-907-{id}-secret"),
            }}),
            None,
        )
    };
    for id in ["a", "b", "c"] {
        state.db.save_provider("claude", &planted(id)).unwrap();
    }
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    let after_a = std::fs::read(get_claude_settings_path()).unwrap();
    ProviderService::switch(&state, AppType::Claude, "b").unwrap();
    ProviderService::switch(&state, AppType::Claude, "c").unwrap();

    let config_dir = ensure_test_home().join(".cc-switch");
    for dir in ["switch-history", "live-backups"] {
        let hits = files_containing(&config_dir.join(dir), b"planted-907-");
        assert!(hits.is_empty(), "plaintext key in {hits:?}");
    }
    assert!(
        config_dir.join("switch-history").join("blobs").is_dir(),
        "the history was recorded"
    );

    let to_b = history()
        .list(Some("claude"))
        .into_iter()
        .find(|e| e.to_id.as_deref() == Some("b"))
        .unwrap();
    revert_switch(&state, &to_b.id, RevertTarget::Before).unwrap();
    assert_eq!(std::fs::read(get_claude_settings_path()).unwrap(), after_a);
}
