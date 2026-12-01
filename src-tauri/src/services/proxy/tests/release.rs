//! FIX-19: releasing takeover keeps edits made to the live config while the
//! proxy owned it, and restores only what takeover changed.

use super::*;

async fn setup() -> (TempHome, Arc<Database>, ProxyService) {
    let home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    (home, db, service)
}

fn make_current(db: &Database, app: AppType, provider: &Provider) {
    db.save_provider(app.as_str(), provider)
        .expect("save provider");
    db.set_current_provider(app.as_str(), &provider.id)
        .expect("set current");
    crate::settings::set_current_provider(&app, Some(&provider.id)).expect("local current");
}

#[tokio::test]
#[serial]
async fn fix19_claude_edit_during_takeover_survives_release() {
    let (_home, db, service) = setup().await;
    let settings = json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://real.example",
            "ANTHROPIC_AUTH_TOKEN": "sk-real",
            "ANTHROPIC_MODEL": "glm-5"
        },
        "permissions": { "allow": ["Read"] }
    });
    make_current(
        &db,
        AppType::Claude,
        &Provider::with_id("p".into(), "P".into(), settings.clone(), None),
    );
    service.write_claude_live(&settings).expect("seed live");

    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("enable takeover");
    let mut live = service.read_claude_live().expect("live");
    assert_ne!(live["env"]["ANTHROPIC_BASE_URL"], "https://real.example");

    // Claude Code / the user edits unrelated keys while the proxy owns the file.
    live["permissions"]["allow"] = json!(["Read", "Bash(git status)"]);
    live["hooks"] = json!({ "Stop": [{ "command": "notify" }] });
    live["env"]["MY_FLAG"] = json!("1");
    service.write_claude_live(&live).expect("edit live");

    service
        .set_takeover_for_app("claude", false)
        .await
        .expect("disable takeover");
    let restored = service.read_claude_live().expect("restored");
    assert_eq!(
        restored["env"]["ANTHROPIC_BASE_URL"],
        "https://real.example"
    );
    assert_eq!(restored["env"]["ANTHROPIC_AUTH_TOKEN"], "sk-real");
    assert_eq!(
        restored["env"]["ANTHROPIC_MODEL"], "glm-5",
        "takeover alias reverted"
    );
    assert_eq!(restored["env"]["MY_FLAG"], "1", "edit survives");
    assert_eq!(
        restored["permissions"]["allow"],
        json!(["Read", "Bash(git status)"])
    );
    assert_eq!(restored["hooks"]["Stop"][0]["command"], "notify");
    assert!(!restored.to_string().contains(LEGACY_TOKEN));
    assert!(!release_merge::snapshot_path(&AppType::Claude).exists());
}

#[tokio::test]
#[serial]
async fn fix19_codex_toml_edit_and_comments_survive_release() {
    let (_home, db, service) = setup().await;
    let config = "# my codex setup\nmodel_provider = \"relay\"\nmodel = \"gpt-5.4\"\n\n[model_providers.relay]\nname = \"relay\"\nbase_url = \"https://relay.example/v1\"\nwire_api = \"responses\"\n";
    let auth = json!({ "OPENAI_API_KEY": "sk-relay" });
    make_current(
        &db,
        AppType::Codex,
        &Provider::with_id(
            "relay".into(),
            "Relay".into(),
            json!({ "auth": auth, "config": config }),
            None,
        ),
    );
    crate::codex_config::write_codex_live_atomic(&auth, Some(config)).expect("seed live");

    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("enable takeover");
    let path = crate::codex_config::get_codex_config_path();
    let taken = std::fs::read_to_string(&path).expect("taken-over config");
    assert!(!taken.contains("https://relay.example/v1"), "{taken}");

    // Edit during takeover: a new setting with a comment of its own.
    let edited = format!(
        "{taken}\n# trust this repo\n[projects.\"/work/repo\"]\ntrust_level = \"trusted\"\n"
    );
    std::fs::write(&path, &edited).expect("edit live");

    service
        .set_takeover_for_app("codex", false)
        .await
        .expect("disable takeover");
    let restored = std::fs::read_to_string(&path).expect("restored config");
    assert!(restored.contains("# my codex setup"), "{restored}");
    assert!(restored.contains("# trust this repo"), "{restored}");
    assert!(restored.contains("trust_level = \"trusted\""), "{restored}");
    assert!(
        restored.contains("base_url = \"https://relay.example/v1\""),
        "{restored}"
    );
    assert!(
        restored.contains("model_provider = \"relay\""),
        "{restored}"
    );
    assert!(!restored.contains(LEGACY_TOKEN), "{restored}");
    assert!(!restored.contains("127.0.0.1"), "{restored}");
    let auth_after: Value =
        crate::config::read_json_file(&crate::codex_config::get_codex_auth_path()).expect("auth");
    assert_eq!(auth_after["OPENAI_API_KEY"], "sk-relay");
}

#[tokio::test]
#[serial]
async fn fix19_gemini_env_edit_survives_release() {
    let (_home, db, service) = setup().await;
    let env = json!({
        "env": {
            "GEMINI_API_KEY": "real-gemini-key",
            "GOOGLE_GEMINI_BASE_URL": "https://gemini.example"
        }
    });
    make_current(
        &db,
        AppType::Gemini,
        &Provider::with_id("g".into(), "G".into(), env.clone(), None),
    );
    service.write_gemini_live(&env).expect("seed live");

    service
        .set_takeover_for_app("gemini", true)
        .await
        .expect("enable takeover");
    let mut live = service.read_gemini_live().expect("live");
    assert_ne!(live["env"]["GEMINI_API_KEY"], "real-gemini-key");
    live["env"]["GEMINI_MODEL"] = json!("gemini-3-pro");
    service.write_gemini_live(&live).expect("edit live");

    service
        .set_takeover_for_app("gemini", false)
        .await
        .expect("disable takeover");
    let restored = service.read_gemini_live().expect("restored");
    assert_eq!(restored["env"]["GEMINI_API_KEY"], "real-gemini-key");
    assert_eq!(
        restored["env"]["GOOGLE_GEMINI_BASE_URL"],
        "https://gemini.example"
    );
    assert_eq!(
        restored["env"]["GEMINI_MODEL"], "gemini-3-pro",
        "edit survives"
    );
}

/// Without a snapshot (takeover from an older build) release restores the backup.
#[tokio::test]
#[serial]
async fn fix19_release_without_snapshot_restores_backup() {
    let (_home, db, service) = setup().await;
    let original = json!({ "env": { "ANTHROPIC_BASE_URL": "https://real.example" } });
    db.save_live_backup("claude", &original.to_string())
        .await
        .expect("backup");
    service
        .write_claude_live(&json!({ "env": {
            "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721",
            "ANTHROPIC_AUTH_TOKEN": LEGACY_TOKEN
        }}))
        .expect("taken over");
    release_merge::clear_snapshot(&AppType::Claude);
    service
        .restore_live_config_for_app_with_fallback(&AppType::Claude)
        .await
        .expect("restore");
    assert_eq!(service.read_claude_live().expect("live"), original);
}
