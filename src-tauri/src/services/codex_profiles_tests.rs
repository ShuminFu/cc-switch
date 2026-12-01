use std::sync::Arc;

use serde_json::json;
use serial_test::serial;

use super::*;
use crate::database::Database;
use crate::services::ProviderService;
use crate::test_support::TestHome;

fn codex_provider(id: &str, name: &str, url: &str, key: &str) -> Provider {
    Provider::with_id(
        id.into(),
        name.into(),
        json!({
            "auth": { "OPENAI_API_KEY": key },
            "config": format!(
                "model_provider = \"{id}\"\nmodel = \"{id}-model\"\nmodel_reasoning_effort = \"high\"\n\n[model_providers.{id}]\nname = \"{name}\"\nbase_url = \"{url}\"\nwire_api = \"responses\"\nrequires_openai_auth = true\n"
            )
        }),
        None,
    )
}

fn live_text() -> String {
    std::fs::read_to_string(crate::codex_config::get_codex_config_path()).unwrap()
}

#[test]
fn slugs_are_stable_and_safe() {
    assert_eq!(slug("My Relay (EU)", "x"), "cc-my-relay-eu");
    assert_eq!(slug("中文", "Abc_123"), "cc-abc123");
    assert_eq!(
        env_key_for("cc-my-relay-eu"),
        "CC_SWITCH_MY_RELAY_EU_API_KEY"
    );
}

#[test]
fn render_moves_the_key_to_an_env_var() {
    let p = codex_provider("relay", "Relay", "https://relay.example/v1", "sk-secret");
    let state = render(&p, "cc-relay").unwrap();
    assert!(!state.profile_toml.contains("sk-secret"));
    let body = state.provider_toml.as_deref().unwrap();
    assert!(!body.contains("sk-secret"));
    let t: toml::Table = toml::from_str(body).unwrap();
    assert_eq!(t["env_key"].as_str(), Some("CC_SWITCH_RELAY_API_KEY"));
    assert_eq!(t["base_url"].as_str(), Some("https://relay.example/v1"));
    assert_eq!(t["requires_openai_auth"].as_bool(), Some(false));
    let profile: toml::Table = toml::from_str(&state.profile_toml).unwrap();
    assert_eq!(profile["model_provider"].as_str(), Some("cc-relay"));
    assert_eq!(profile["model"].as_str(), Some("relay-model"));
    assert_eq!(profile["model_reasoning_effort"].as_str(), Some("high"));
}

#[test]
#[serial]
fn exposed_profile_selects_the_provider_and_keeps_the_default() {
    let _home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    let state = AppState::new(db.clone());
    let a = codex_provider("alpha", "Alpha", "https://alpha.example/v1", "sk-a");
    let b = codex_provider("beta", "Beta Relay", "https://beta.example/v1", "sk-b");
    db.save_provider("codex", &a).unwrap();
    db.save_provider("codex", &b).unwrap();
    ProviderService::switch(&state, AppType::Codex, "alpha").expect("switch");

    // A profile the user wrote by hand.
    let path = crate::codex_config::get_codex_config_path();
    let user_text = format!("{}\n[profiles.work]\nmodel = \"o3\"\n", live_text());
    std::fs::write(&path, &user_text).unwrap();

    set_exposed(&state, "beta", true).expect("expose");
    let doc: toml::Table = toml::from_str(&live_text()).unwrap();
    // Default provider unchanged.
    assert_eq!(doc["model_provider"].as_str(), Some("alpha"));
    // `codex --profile cc-beta-relay` resolves to the beta endpoint.
    let profile = &doc["profiles"]["cc-beta-relay"];
    let mp = profile["model_provider"].as_str().unwrap();
    assert_eq!(mp, "cc-beta-relay");
    assert_eq!(
        doc["model_providers"][mp]["base_url"].as_str(),
        Some("https://beta.example/v1")
    );
    assert_eq!(profile["model"].as_str(), Some("beta-model"));
    assert!(doc["profiles"].get("work").is_some());
    assert!(!live_text().contains("sk-b"));
    let listed = list(&state).unwrap();
    assert!(listed.iter().any(|e| e.provider_id == "beta" && e.exposed));

    // Provider switches keep the profile; readers never see it.
    ProviderService::switch(&state, AppType::Codex, "beta").expect("switch b");
    ProviderService::switch(&state, AppType::Codex, "alpha").expect("switch a");
    assert!(live_text().contains("[profiles.cc-beta-relay]"));
    let stored = db.get_all_providers("codex").unwrap();
    assert!(!stored["alpha"].settings_config["config"]
        .as_str()
        .unwrap()
        .contains("cc-beta-relay"));

    // Editing the provider refreshes the profile.
    let mut edited = stored["beta"].clone();
    edited.settings_config["config"] = json!(edited.settings_config["config"]
        .as_str()
        .unwrap()
        .replace("https://beta.example/v1", "https://beta2.example/v1"));
    ProviderService::update(&state, AppType::Codex, None, edited).expect("update");
    assert!(live_text().contains("https://beta2.example/v1"));

    // Removing the provider removes its profile; the user's stays.
    ProviderService::delete(&state, AppType::Codex, "beta").expect("delete");
    let after = live_text();
    assert!(!after.contains("cc-beta-relay"));
    assert!(after.contains("[profiles.work]"));
}

#[test]
#[serial]
fn unexposing_restores_the_file_exactly() {
    let _home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    let state = AppState::new(db.clone());
    db.save_provider(
        "codex",
        &codex_provider("gamma", "Gamma", "https://g.example/v1", "sk-g"),
    )
    .unwrap();
    let path = crate::codex_config::get_codex_config_path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let original = "model = \"gpt-5\"\n\n[profiles.work]\nmodel = \"o3\"\n";
    std::fs::write(&path, original).unwrap();
    set_exposed(&state, "gamma", true).unwrap();
    assert_ne!(live_text(), original);
    set_exposed(&state, "gamma", false).unwrap();
    assert_eq!(live_text(), original);
}
