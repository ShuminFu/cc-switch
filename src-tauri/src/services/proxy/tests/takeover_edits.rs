//! CCS-052: edits Claude Code, Codex or the user make to a live file during
//! takeover survive hot switches and the restore.

use super::*;

fn claude_provider(id: &str) -> Provider {
    Provider::with_id(
        id.to_string(),
        id.to_uppercase(),
        json!({ "env": {
            "ANTHROPIC_API_KEY": format!("{id}-key"),
            "ANTHROPIC_BASE_URL": format!("https://{id}.example.com")
        } }),
        None,
    )
}

fn seed_claude(db: &Database) {
    for id in ["a", "b"] {
        db.save_provider("claude", &claude_provider(id))
            .expect("save claude provider");
    }
    db.set_current_provider("claude", "a").expect("set current");
    crate::settings::set_current_provider(&AppType::Claude, Some("a")).expect("set local");
}

fn codex_provider(id: &str) -> Provider {
    let mut provider = Provider::with_id(
        id.to_string(),
        id.to_uppercase(),
        json!({
            "auth": { "OPENAI_API_KEY": format!("{id}-key") },
            "config": codex_config(id),
        }),
        None,
    );
    provider.category = Some("custom".to_string());
    provider
}

fn codex_config(id: &str) -> String {
    format!(
        "model_provider = \"{id}\"\n\n[model_providers.{id}]\nname = \"{id}\"\nbase_url = \"https://{id}.example/v1\"\nwire_api = \"responses\"\n"
    )
}

fn assert_no_takeover_state(text: &str) {
    assert!(!text.contains(PROXY_TOKEN_PLACEHOLDER), "{text}");
    assert!(!text.contains("127.0.0.1"), "{text}");
}

#[tokio::test]
#[serial]
#[allow(clippy::disallowed_methods)] // CCS-037: the test plays Claude Code editing its live file
async fn claude_plugins_and_hooks_added_during_takeover_survive_hot_switch_and_stop() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    seed_claude(&db);
    let mut original = claude_provider("a").settings_config;
    original["enabledPlugins"] = json!({ "pre@market": true });
    service.write_claude_live(&original).expect("seed live");

    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("take over claude");

    // Claude Code writes into the taken-over file.
    let mut live = service.read_claude_live().expect("read live");
    live["enabledPlugins"]["new@market"] = json!(true);
    live["hooks"] =
        json!({ "Stop": [{ "hooks": [{ "type": "command", "command": "say done" }] }] });
    write_json_file(&crate::config::get_claude_settings_path(), &live).expect("edit live");

    service
        .hot_switch_provider("claude", "b")
        .await
        .expect("hot switch to b");
    let live = service.read_claude_live().expect("read live after switch");
    assert_eq!(live["enabledPlugins"]["new@market"], json!(true));
    assert_eq!(live["enabledPlugins"]["pre@market"], json!(true));
    assert!(live.get("hooks").is_some());
    assert_eq!(live["env"]["ANTHROPIC_AUTH_TOKEN"].as_str(), None);
    assert!(service.detect_takeover_in_live_config_for_app(&AppType::Claude));

    let backup = db.get_live_backup("claude").await.unwrap().unwrap();
    assert_no_takeover_state(&backup.original_config);
    if let Some(snippet) = db.get_config_snippet("claude").unwrap() {
        assert_no_takeover_state(&snippet);
    }

    service
        .stop_with_restore()
        .await
        .expect("stop with restore");
    let restored = service.read_claude_live().expect("read restored");
    assert_eq!(restored["enabledPlugins"]["new@market"], json!(true));
    assert_eq!(restored["enabledPlugins"]["pre@market"], json!(true));
    assert_eq!(
        restored["hooks"]["Stop"][0]["hooks"][0]["command"],
        json!("say done")
    );
    assert_eq!(restored["env"]["ANTHROPIC_API_KEY"], json!("b-key"));
    assert_eq!(
        restored["env"]["ANTHROPIC_BASE_URL"],
        json!("https://b.example.com")
    );
    assert_no_takeover_state(&restored.to_string());
}

#[tokio::test]
#[serial]
async fn claude_restore_without_edits_is_byte_identical() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    seed_claude(&db);
    let mut original = claude_provider("a").settings_config;
    original["permissions"] = json!({ "allow": ["Bash(ls)"] });
    service.write_claude_live(&original).expect("seed live");
    let path = crate::config::get_claude_settings_path();
    let before = std::fs::read(&path).unwrap();

    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("take over claude");
    service
        .stop_with_restore()
        .await
        .expect("stop with restore");

    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[tokio::test]
#[serial]
async fn codex_trust_and_mcp_tables_added_during_takeover_survive_hot_switch_and_disable() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    for id in ["alpha", "beta"] {
        db.save_provider("codex", &codex_provider(id))
            .expect("save codex provider");
    }
    db.set_current_provider("codex", "alpha").expect("current");
    crate::settings::set_current_provider(&AppType::Codex, Some("alpha")).expect("local");
    crate::codex_config::write_codex_live_atomic(
        &json!({ "OPENAI_API_KEY": "alpha-key" }),
        Some(&codex_config("alpha")),
    )
    .expect("seed codex live");

    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("take over codex");

    // Codex records a trusted directory and the user adds an MCP server.
    let config_path = crate::codex_config::get_codex_config_path();
    let mut text = std::fs::read_to_string(&config_path).unwrap();
    text.push_str(
        "\n[projects.'/tmp/x']\ntrust_level = \"trusted\"\n\n[mcp_servers.added]\ncommand = \"added-mcp\"\n",
    );
    std::fs::write(&config_path, &text).unwrap();

    service
        .hot_switch_provider("codex", "beta")
        .await
        .expect("hot switch to beta");
    let switched = std::fs::read_to_string(&config_path).unwrap();
    assert!(switched.contains("trust_level = \"trusted\""), "{switched}");
    assert!(switched.contains("/tmp/x"), "{switched}");
    assert!(switched.contains("added-mcp"), "{switched}");

    let backup = db.get_live_backup("codex").await.unwrap().unwrap();
    assert_no_takeover_state(&backup.original_config);

    service
        .set_takeover_for_app("codex", false)
        .await
        .expect("disable codex takeover");
    let restored = std::fs::read_to_string(&config_path).unwrap();
    let doc: toml::Value = toml::from_str(&restored).expect("restored toml parses");
    assert_eq!(
        doc["projects"]["/tmp/x"]["trust_level"].as_str(),
        Some("trusted"),
        "{restored}"
    );
    assert_eq!(
        doc["mcp_servers"]["added"]["command"].as_str(),
        Some("added-mcp")
    );
    assert_eq!(doc["model_provider"].as_str(), Some("beta"));
    assert_no_takeover_state(&restored);
}

#[tokio::test]
#[serial]
async fn codex_restore_without_edits_is_byte_identical() {
    let _home = TempHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    db.save_provider("codex", &codex_provider("alpha"))
        .expect("save codex provider");
    db.set_current_provider("codex", "alpha").expect("current");
    crate::settings::set_current_provider(&AppType::Codex, Some("alpha")).expect("local");
    crate::codex_config::write_codex_live_atomic(
        &json!({ "OPENAI_API_KEY": "alpha-key" }),
        Some(&format!(
            "{}\n[projects.'/tmp/pre']\ntrust_level = \"trusted\"\n",
            codex_config("alpha")
        )),
    )
    .expect("seed codex live");
    let config_path = crate::codex_config::get_codex_config_path();
    let before = std::fs::read(&config_path).unwrap();

    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("take over codex");
    service
        .stop_with_restore()
        .await
        .expect("stop with restore");

    assert_eq!(
        String::from_utf8(std::fs::read(&config_path).unwrap()).unwrap(),
        String::from_utf8(before).unwrap()
    );
}

#[test]
fn carried_additions_skip_owned_keys_and_placeholders() {
    let base = json!({ "env": { "ANTHROPIC_API_KEY": "real" }, "permissions": { "allow": ["a"] } });
    let live = json!({
        "env": {
            "ANTHROPIC_API_KEY": PROXY_TOKEN_PLACEHOLDER,
            "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721",
            "ANTHROPIC_DEFAULT_SONNET_MODEL": "claude-sonnet-5",
            "MY_FLAG": "1"
        },
        "permissions": { "allow": ["a", "b"], "deny": ["c"] },
        "statusLine": { "type": "command", "command": "x" },
        "leak": { "token": PROXY_TOKEN_PLACEHOLDER }
    });
    let mut target = base.clone();
    assert!(live_edits::carry_json_additions(
        &mut target,
        &live,
        &base,
        &live_edits::claude_path_is_owned
    ));
    assert_eq!(
        target,
        json!({
            "env": { "ANTHROPIC_API_KEY": "real", "MY_FLAG": "1" },
            "permissions": { "allow": ["a", "b"], "deny": ["c"] },
            "statusLine": { "type": "command", "command": "x" }
        })
    );
}
