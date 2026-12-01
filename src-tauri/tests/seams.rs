//! Seam tests across import, switch, sync apply and revert through the
//! public API (CCS-1405). The two-device sync seams (CCS-905, 1017, 1018)
//! need the in-memory sync transport and live in
//! `src/services/seams_tests.rs`.

use serde_json::json;

use cc_switch_lib::{
    get_claude_settings_path, get_codex_config_path, import_provider_from_deeplink,
    parse_deeplink_url, revert_switch, revert_switch_group, AppType, ProfileScope, ProfileService,
    Provider, ProviderService, RevertTarget, SwitchHistory, SwitchSource,
};

#[path = "support.rs"]
mod support;
use support::{create_test_state, ensure_test_home, reset_test_fs, test_mutex};

fn history() -> SwitchHistory {
    SwitchHistory::at(ensure_test_home().join(".cc-switch").join("switch-history"))
}

fn claude(id: &str) -> Provider {
    Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({ "env": { "ANTHROPIC_BASE_URL": format!("https://{id}.test"), "ANTHROPIC_AUTH_TOKEN": format!("sk-{id}") } }),
        None,
    )
}

fn codex(id: &str) -> Provider {
    let mut provider = Provider::with_id(
        id.into(),
        id.to_uppercase(),
        json!({
            "auth": { "OPENAI_API_KEY": format!("sk-{id}") },
            "config": format!("model_provider = \"{id}\"\nmodel = \"m\"\n\n[model_providers.{id}]\nname = \"{id}\"\nbase_url = \"https://{id}.test/v1\"\nwire_api = \"responses\"\n"),
        }),
        None,
    );
    provider.category = Some("custom".into());
    provider
}

/// Profile apply → grouped history → one-action undo (CCS-1304, CCS-1015).
#[test]
fn profile_apply_to_all_apps_is_undone_in_one_action() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    reset_test_fs();
    let state = create_test_state().expect("state");
    for id in ["a", "b"] {
        state.db.save_provider("claude", &claude(id)).unwrap();
        state.db.save_provider("codex", &codex(id)).unwrap();
    }
    ProviderService::switch(&state, AppType::Claude, "b").unwrap();
    ProviderService::switch(&state, AppType::Codex, "b").unwrap();
    let profile = ProfileService::create(&state, "b-everywhere", ProfileScope::Claude).unwrap();
    ProfileService::update(&state, &profile.id, None, true, Some(ProfileScope::Codex)).unwrap();
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    ProviderService::switch(&state, AppType::Codex, "a").unwrap();
    let before = (
        std::fs::read(get_claude_settings_path()).unwrap(),
        std::fs::read(get_codex_config_path()).unwrap(),
    );

    ProfileService::apply_to_all(&state, &profile.id).unwrap();
    let latest = history().list(None)[0].clone();
    assert_eq!(latest.source, Some(SwitchSource::Profile));
    let group = latest.group_id.expect("grouped");
    assert_eq!(history().group(&group).len(), 2);

    let result = revert_switch_group(&state, &group, RevertTarget::Before).unwrap();
    assert!(result.byte_identical, "{:?}", result.warnings);
    assert_eq!(
        (
            std::fs::read(get_claude_settings_path()).unwrap(),
            std::fs::read(get_codex_config_path()).unwrap(),
        ),
        before
    );
    assert_eq!(
        state.db.get_current_provider("codex").unwrap().as_deref(),
        Some("a")
    );
}

/// Deep-link import (enabled) → recorded with source Import → undone.
#[test]
fn deeplink_import_switch_is_recorded_and_undone() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    reset_test_fs();
    let state = create_test_state().expect("state");
    state.db.save_provider("claude", &claude("a")).unwrap();
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    let before = std::fs::read(get_claude_settings_path()).unwrap();

    let request = parse_deeplink_url(
        "ccswitch://v1/import?resource=provider&app=claude&name=Linked&endpoint=https%3A%2F%2Flinked.test&apiKey=sk-linked&enabled=true",
    )
    .unwrap();
    let id = import_provider_from_deeplink(&state, request).unwrap();
    let entry = history().list(Some("claude"))[0].clone();
    assert_eq!(entry.source, Some(SwitchSource::Import));
    assert_eq!(entry.to_id.as_deref(), Some(id.as_str()));

    let result = revert_switch(&state, &entry.id, RevertTarget::Before).unwrap();
    assert!(result.byte_identical);
    assert_eq!(std::fs::read(get_claude_settings_path()).unwrap(), before);
}

/// A live re-sync after a restore (source SyncApply) is recorded, and an
/// older switch reverted afterwards restores its provider with the restored
/// values instead of stale bytes (CCS-1015, CCS-1016).
#[test]
fn sync_apply_then_revert_restores_the_provider() {
    let _guard = test_mutex().lock().unwrap_or_else(|e| e.into_inner());
    ensure_test_home();
    reset_test_fs();
    let state = create_test_state().expect("state");
    for id in ["a", "b"] {
        state.db.save_provider("claude", &claude(id)).unwrap();
    }
    ProviderService::switch(&state, AppType::Claude, "a").unwrap();
    ProviderService::switch(&state, AppType::Claude, "b").unwrap();
    let to_b = history().list(None)[0].clone();

    // A restore changed both rows in the database.
    for id in ["a", "b"] {
        let mut p = state.db.get_provider_by_id(id, "claude").unwrap().unwrap();
        p.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!(format!("sk-{id}-restored"));
        state.db.save_provider("claude", &p).unwrap();
    }
    ProviderService::sync_current_to_live(&state).unwrap();
    assert_eq!(
        history().list(None)[0].source,
        Some(SwitchSource::SyncApply)
    );

    let result = revert_switch(&state, &to_b.id, RevertTarget::Before).unwrap();
    assert!(!result.byte_identical);
    let live: serde_json::Value =
        serde_json::from_slice(&std::fs::read(get_claude_settings_path()).unwrap()).unwrap();
    assert_eq!(live["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-a-restored");
}
