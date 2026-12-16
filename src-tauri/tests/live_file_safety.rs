//! Live config files must survive provider switches: unparsable Gemini
//! `settings.json` is never replaced, and Claude/Codex/Gemini live files are
//! backed up under `~/.cc-switch/backups/<app>/` before being overwritten.

use std::fs;
use std::path::Path;

use serde_json::json;

use cc_switch_lib::{
    AppType, McpApps, McpServer, McpService, MultiAppConfig, Provider, ProviderService,
};

#[path = "support.rs"]
mod support;
use support::{create_test_state_with_config, ensure_test_home, TestEnv};

fn codex_config_with(providers: Vec<Provider>, current: &str) -> MultiAppConfig {
    let mut config = MultiAppConfig::default();
    let manager = config
        .get_manager_mut(&AppType::Codex)
        .expect("codex manager");
    manager.current = current.to_string();
    for p in providers {
        manager.providers.insert(p.id.clone(), p);
    }
    config
}

fn codex_provider(id: &str, category: &str, auth: serde_json::Value, config: &str) -> Provider {
    let mut p = Provider::with_id(
        id.to_string(),
        id.to_string(),
        json!({ "auth": auth, "config": config }),
        None,
    );
    p.category = Some(category.to_string());
    p
}

const CODEX_OAUTH: &str = r#"{"auth_mode":"chatgpt","tokens":{"access_token":"at","refresh_token":"rt"},"last_refresh":"2026-01-01T00:00:00Z"}"#;

/// Official provider carrying the ChatGPT login plus a third-party provider,
/// with the login and an official config already live.
fn codex_login_fixture(codex_dir: &Path) -> MultiAppConfig {
    fs::create_dir_all(codex_dir).unwrap();
    fs::write(codex_dir.join("auth.json"), CODEX_OAUTH).unwrap();
    fs::write(codex_dir.join("config.toml"), "model = \"gpt-5\"\n").unwrap();

    let official = codex_provider(
        "official",
        "official",
        serde_json::from_str(CODEX_OAUTH).unwrap(),
        "model = \"gpt-5\"\n",
    );
    let third = codex_provider(
        "third",
        "custom",
        json!({ "OPENAI_API_KEY": "sk-third" }),
        "model_provider = \"custom\"\nmodel = \"m\"\n\n[model_providers.custom]\nname = \"custom\"\nbase_url = \"https://third.example.com/v1\"\nwire_api = \"responses\"\n",
    );
    codex_config_with(vec![official, third], "official")
}

/// CFG-38 with "preserve official login" on: a ChatGPT login in auth.json
/// survives a round trip official -> third-party -> official.
#[test]
fn codex_preserved_switch_keeps_chatgpt_login_in_auth_json() {
    let _env = TestEnv::new();
    let home = ensure_test_home();
    let codex_dir = home.join(".codex");
    cc_switch_lib::update_settings(cc_switch_lib::AppSettings {
        preserve_codex_official_auth_on_switch: true,
        ..Default::default()
    })
    .expect("enable Codex auth preservation");
    let config = codex_login_fixture(&codex_dir);
    let state = create_test_state_with_config(&config).expect("state");

    ProviderService::switch(&state, AppType::Codex, "third").expect("switch to third");
    assert_eq!(
        fs::read_to_string(codex_dir.join("auth.json")).unwrap(),
        CODEX_OAUTH,
        "third-party switch must not touch the ChatGPT login"
    );
    let live_config = fs::read_to_string(codex_dir.join("config.toml")).unwrap();
    assert!(live_config.contains("sk-third"), "{live_config}");

    ProviderService::switch(&state, AppType::Codex, "official").expect("switch back");
    let auth: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(codex_dir.join("auth.json")).unwrap()).unwrap();
    assert_eq!(auth["tokens"]["refresh_token"], "rt");
    assert!(auth.get("OPENAI_API_KEY").is_none());
}

/// Default settings (integration decision 2, upstream's Codex 0.149 design):
/// the third-party switch is config-only and removes auth.json, but a
/// ChatGPT login is backed up first (CFG-38) so it can be recovered.
#[test]
fn codex_default_switch_backs_up_chatgpt_login_before_removing_it() {
    let _env = TestEnv::new();
    let home = ensure_test_home();
    let codex_dir = home.join(".codex");
    let config = codex_login_fixture(&codex_dir);
    let state = create_test_state_with_config(&config).expect("state");

    ProviderService::switch(&state, AppType::Codex, "third").expect("switch to third");
    assert!(
        !codex_dir.join("auth.json").exists(),
        "preservation is off by default: auth.json is removed"
    );
    let live_config = fs::read_to_string(codex_dir.join("config.toml")).unwrap();
    assert!(live_config.contains("sk-third"), "{live_config}");

    let backups = backups_in(&home.join(".cc-switch").join("backups").join("codex"));
    assert!(
        backups
            .iter()
            .any(|(_, bytes)| bytes.as_slice() == CODEX_OAUTH.as_bytes()),
        "the ChatGPT login must be backed up before removal: {:?}",
        backups.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
}

/// CFG-38: switching to an official provider without stored login material
/// never leaves a third-party key in auth.json.
#[test]
fn codex_official_switch_strips_leftover_third_party_key() {
    let _env = TestEnv::new();
    let home = ensure_test_home();
    let codex_dir = home.join(".codex");
    fs::create_dir_all(&codex_dir).unwrap();
    fs::write(
        codex_dir.join("auth.json"),
        r#"{"OPENAI_API_KEY":"sk-third"}"#,
    )
    .unwrap();
    fs::write(codex_dir.join("config.toml"), "model = \"m\"\n").unwrap();

    let official = codex_provider("official", "official", json!({}), "model = \"gpt-5\"\n");
    let third = codex_provider(
        "third",
        "custom",
        json!({ "OPENAI_API_KEY": "sk-third" }),
        "model = \"m\"\n",
    );
    let config = codex_config_with(vec![official, third], "third");
    let state = create_test_state_with_config(&config).expect("state");

    ProviderService::switch(&state, AppType::Codex, "official").expect("switch");
    // Upstream clears stale third-party residue by removing the file; either
    // way no third-party key may remain.
    let raw = fs::read_to_string(codex_dir.join("auth.json")).unwrap_or_default();
    assert!(!raw.contains("sk-third"), "{raw}");
}

fn backups_in(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .map(|e| {
                (
                    e.file_name().to_string_lossy().to_string(),
                    fs::read(e.path()).expect("read backup"),
                )
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    out.sort();
    out
}

fn gemini_config(providers: Vec<Provider>, current: &str) -> MultiAppConfig {
    let mut config = MultiAppConfig::default();
    let manager = config
        .get_manager_mut(&AppType::Gemini)
        .expect("gemini manager");
    manager.current = current.to_string();
    for p in providers {
        manager.providers.insert(p.id.clone(), p);
    }
    config
}

fn gemini_provider(id: &str, with_config: bool) -> Provider {
    let mut settings = json!({
        "env": {
            "GEMINI_API_KEY": format!("{id}-key"),
            "GOOGLE_GEMINI_BASE_URL": "https://example.com"
        }
    });
    if with_config {
        settings["config"] = json!({});
    }
    Provider::with_id(id.to_string(), id.to_string(), settings, None)
}

#[test]
fn gemini_switch_fails_and_keeps_unparsable_settings_json() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let gemini_dir = home.join(".gemini");
    fs::create_dir_all(&gemini_dir).unwrap();
    let settings_path = gemini_dir.join("settings.json");
    fs::write(&settings_path, "{").unwrap();

    for with_config in [true, false] {
        let config = gemini_config(vec![gemini_provider("target", with_config)], "target");
        let state = create_test_state_with_config(&config).expect("create test state");

        let err = ProviderService::switch(&state, AppType::Gemini, "target")
            .expect_err("switch must fail when settings.json cannot be parsed");
        assert!(
            err.to_string().contains("settings.json"),
            "error should name the file: {err}"
        );
        assert_eq!(
            fs::read_to_string(&settings_path).unwrap(),
            "{",
            "unparsable settings.json must be left untouched (with_config={with_config})"
        );
    }
}

#[test]
fn gemini_switch_preserves_commented_settings_and_backs_up_original() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let gemini_dir = home.join(".gemini");
    fs::create_dir_all(&gemini_dir).unwrap();
    let settings_path = gemini_dir.join("settings.json");
    let original = r#"// user comment
{
  "mcpServers": { "foo": { "command": "foo-bin" } },
  "ui": { "theme": "GitHub" }
}
"#;
    fs::write(&settings_path, original).unwrap();

    let config = gemini_config(vec![gemini_provider("target", true)], "target");
    let state = create_test_state_with_config(&config).expect("create test state");

    ProviderService::switch(&state, AppType::Gemini, "target").expect("switch should succeed");

    // CCS-079 / P5-06: the switch patches settings.json in place, so the
    // user's comment survives (Gemini CLI accepts comments).
    let text = fs::read_to_string(&settings_path).unwrap();
    assert!(text.contains("// user comment"), "comment kept:\n{text}");
    let value: serde_json::Value = json_five::from_str(&text).unwrap();
    assert_eq!(
        value.pointer("/ui/theme").and_then(|v| v.as_str()),
        Some("GitHub"),
        "user settings must survive: {value}"
    );
    assert_eq!(
        value
            .pointer("/security/auth/selectedType")
            .and_then(|v| v.as_str()),
        Some("gemini-api-key")
    );

    let backups = backups_in(&home.join(".cc-switch").join("backups").join("gemini"));
    assert!(
        backups
            .iter()
            .any(|(name, bytes)| name.starts_with("settings_") && bytes == original.as_bytes()),
        "original settings.json (with comments) must be backed up: {:?}",
        backups.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
}

#[test]
fn claude_switch_backs_up_live_settings_and_warns_when_unreadable() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let claude_dir = home.join(".claude");
    fs::create_dir_all(&claude_dir).unwrap();
    let settings_path = claude_dir.join("settings.json");
    // Hand-edited file with a trailing comma: unreadable for backfill.
    let original = "{ \"env\": { \"ANTHROPIC_API_KEY\": \"a-key\" }, \"hooks\": {}, }";
    fs::write(&settings_path, original).unwrap();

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
                    id.to_uppercase(),
                    json!({ "env": { "ANTHROPIC_API_KEY": format!("{id}-key") } }),
                    None,
                ),
            );
        }
    }
    let state = create_test_state_with_config(&config).expect("create test state");

    let result =
        ProviderService::switch(&state, AppType::Claude, "b").expect("switch should succeed");
    assert!(
        result.warnings.iter().any(|w| w == "backfill_skipped:a"),
        "unreadable live file must surface a backfill warning: {:?}",
        result.warnings
    );

    let backups = backups_in(&home.join(".cc-switch").join("backups").join("claude"));
    assert!(
        backups
            .iter()
            .any(|(name, bytes)| name.starts_with("settings_") && bytes == original.as_bytes()),
        "previous Claude settings.json must be backed up"
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for (name, _) in &backups {
            let path = home
                .join(".cc-switch")
                .join("backups")
                .join("claude")
                .join(name);
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600,
                "backups hold secrets and must be 0600"
            );
        }
    }
}

#[test]
fn codex_switch_backs_up_auth_and_config() {
    let _env = TestEnv::new();
    let home = ensure_test_home();
    // compat mode: third-party switches replace auth.json
    cc_switch_lib::update_settings(cc_switch_lib::AppSettings {
        preserve_codex_official_auth_on_switch: false,
        ..Default::default()
    })
    .unwrap();

    let codex_dir = home.join(".codex");
    fs::create_dir_all(&codex_dir).unwrap();
    let auth_original = r#"{"OPENAI_API_KEY":"old-key"}"#;
    let config_original = "model = \"old-model\"\n";
    fs::write(codex_dir.join("auth.json"), auth_original).unwrap();
    fs::write(codex_dir.join("config.toml"), config_original).unwrap();

    let mut config = MultiAppConfig::default();
    {
        let manager = config
            .get_manager_mut(&AppType::Codex)
            .expect("codex manager");
        manager.current = "target".to_string();
        manager.providers.insert(
            "target".to_string(),
            Provider::with_id(
                "target".to_string(),
                "Target".to_string(),
                json!({
                    "auth": { "OPENAI_API_KEY": "new-key" },
                    "config": "model = \"new-model\"\n"
                }),
                None,
            ),
        );
    }
    let state = create_test_state_with_config(&config).expect("create test state");

    ProviderService::switch(&state, AppType::Codex, "target").expect("switch should succeed");

    let backups = backups_in(&home.join(".cc-switch").join("backups").join("codex"));
    assert!(
        backups
            .iter()
            .any(|(name, bytes)| name.starts_with("config_") && bytes == config_original.as_bytes()),
        "previous config.toml must be backed up: {:?}",
        backups.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
    assert!(
        backups
            .iter()
            .any(|(name, bytes)| name.starts_with("auth_") && bytes == auth_original.as_bytes()),
        "previous auth.json must be backed up"
    );
}

/// CCS-079: switch A -> B, delete an MCP server in the app, change a Gemini
/// CLI preference while on B, switch back to A. The deleted server stays
/// gone, the preference survives, and the user's comment is kept.
#[test]
fn gemini_switch_back_does_not_resurrect_mcp_servers_or_revert_preferences() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let gemini_dir = home.join(".gemini");
    fs::create_dir_all(&gemini_dir).unwrap();
    let settings_path = gemini_dir.join("settings.json");
    fs::write(
        gemini_dir.join(".env"),
        "GEMINI_API_KEY=a-key\nGOOGLE_GEMINI_BASE_URL=https://example.com\n",
    )
    .unwrap();
    fs::write(
        &settings_path,
        "// keep me\n{\n  \"ui\": { \"theme\": \"Dark\" }\n}\n",
    )
    .unwrap();

    let mut a = gemini_provider("a", true);
    a.settings_config["config"] = json!({ "model": { "name": "gemini-2.5-pro" } });
    let config = gemini_config(vec![a, gemini_provider("b", true)], "a");
    let state = create_test_state_with_config(&config).expect("create test state");
    ProviderService::switch(&state, AppType::Gemini, "a").expect("activate A");

    McpService::upsert_server(
        &state,
        McpServer {
            id: "github".to_string(),
            name: "github".to_string(),
            server: json!({ "type": "stdio", "command": "gh-mcp" }),
            apps: McpApps {
                gemini: true,
                ..Default::default()
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        },
    )
    .expect("add MCP server");
    let read = || -> (String, serde_json::Value) {
        let text = fs::read_to_string(&settings_path).unwrap();
        let value = json_five::from_str(&text).unwrap();
        (text, value)
    };
    assert!(read().1.pointer("/mcpServers/github").is_some());

    ProviderService::switch(&state, AppType::Gemini, "b").expect("switch to B");
    let stored_a = state
        .db
        .get_provider_by_id("a", "gemini")
        .unwrap()
        .expect("A row");
    assert!(
        stored_a.settings_config["config"]
            .get("mcpServers")
            .is_none(),
        "backfill must not store MCP servers: {}",
        stored_a.settings_config
    );
    assert!(
        stored_a.settings_config["config"].get("ui").is_none(),
        "backfill keeps only provider-owned keys: {}",
        stored_a.settings_config
    );
    assert_eq!(
        stored_a.settings_config["config"]["model"]["name"],
        "gemini-2.5-pro"
    );

    McpService::delete_server(&state, "github").expect("delete MCP server");
    let (text, _) = read();
    fs::write(&settings_path, text.replace("\"Dark\"", "\"Light\"")).unwrap();

    ProviderService::switch(&state, AppType::Gemini, "a").expect("switch back to A");
    let (text, value) = read();
    assert!(
        value.pointer("/mcpServers/github").is_none(),
        "deleted server must stay gone:\n{text}"
    );
    assert_eq!(
        value.pointer("/ui/theme").and_then(|v| v.as_str()),
        Some("Light"),
        "preference changed on B survives:\n{text}"
    );
    assert!(text.contains("// keep me"), "comment kept:\n{text}");
    assert_eq!(
        value.pointer("/model/name").and_then(|v| v.as_str()),
        Some("gemini-2.5-pro")
    );
}

/// Review B21: a key the user added to a Gemini provider's config on purpose
/// (`tools`) is kept in the stored row on switch-away and written again on
/// switch-back.
#[test]
fn gemini_hand_added_provider_key_survives_switch_away_and_back() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let gemini_dir = home.join(".gemini");
    fs::create_dir_all(&gemini_dir).unwrap();
    let settings_path = gemini_dir.join("settings.json");
    fs::write(
        gemini_dir.join(".env"),
        "GEMINI_API_KEY=a-key\nGOOGLE_GEMINI_BASE_URL=https://example.com\n",
    )
    .unwrap();
    fs::write(&settings_path, "{}\n").unwrap();

    let mut a = gemini_provider("a", true);
    a.settings_config["config"] = json!({
        "model": { "name": "gemini-2.5-pro" },
        "tools": { "sandbox": true }
    });
    let config = gemini_config(vec![a, gemini_provider("b", true)], "a");
    let state = create_test_state_with_config(&config).expect("create test state");
    ProviderService::switch(&state, AppType::Gemini, "a").expect("activate A");

    ProviderService::switch(&state, AppType::Gemini, "b").expect("switch to B");
    let stored_a = state
        .db
        .get_provider_by_id("a", "gemini")
        .unwrap()
        .expect("A row");
    assert_eq!(
        stored_a.settings_config["config"]["tools"],
        json!({ "sandbox": true }),
        "hand-added key must stay in the source of truth: {}",
        stored_a.settings_config
    );

    ProviderService::switch(&state, AppType::Gemini, "a").expect("switch back to A");
    let text = fs::read_to_string(&settings_path).unwrap();
    let value: serde_json::Value = json_five::from_str(&text).unwrap();
    assert_eq!(
        value.pointer("/tools/sandbox").and_then(|v| v.as_bool()),
        Some(true),
        "hand-added key is written again:\n{text}"
    );
}

/// Review B19 (CCS-079): the auto-imported Gemini `default` provider stores
/// only provider settings. A theme changed while on B survives switching back
/// to `default`.
#[test]
fn gemini_imported_default_does_not_revert_preferences_on_switch_back() {
    let _env = TestEnv::new();
    let home = ensure_test_home();

    let gemini_dir = home.join(".gemini");
    fs::create_dir_all(&gemini_dir).unwrap();
    let settings_path = gemini_dir.join("settings.json");
    fs::write(
        gemini_dir.join(".env"),
        "GEMINI_API_KEY=live-key\nGOOGLE_GEMINI_BASE_URL=https://example.com\n",
    )
    .unwrap();
    fs::write(
        &settings_path,
        "{\n  \"ui\": { \"theme\": \"Dark\" },\n  \"general\": { \"vimMode\": true },\n  \"model\": { \"name\": \"gemini-2.5-pro\" }\n}\n",
    )
    .unwrap();

    let config = gemini_config(vec![gemini_provider("b", true)], "");
    let state = create_test_state_with_config(&config).expect("create test state");
    // The test state holds B, so drop it to let the default import run.
    state.db.delete_provider("gemini", "b").expect("remove B");
    assert!(
        ProviderService::import_default_config(&state, AppType::Gemini).expect("import default")
    );
    let imported = state
        .db
        .get_provider_by_id("default", "gemini")
        .unwrap()
        .expect("default row");
    assert_eq!(
        imported.settings_config["config"],
        json!({ "model": { "name": "gemini-2.5-pro" } }),
        "only provider settings are imported: {}",
        imported.settings_config
    );

    state
        .db
        .save_provider("gemini", &gemini_provider("b", true))
        .expect("add B");
    ProviderService::switch(&state, AppType::Gemini, "b").expect("switch to B");
    let text = fs::read_to_string(&settings_path).unwrap();
    fs::write(
        &settings_path,
        text.replace("\"Dark\"", "\"Light\"")
            .replace("\"vimMode\": true", "\"vimMode\": false"),
    )
    .unwrap();

    ProviderService::switch(&state, AppType::Gemini, "default").expect("switch back");
    let text = fs::read_to_string(&settings_path).unwrap();
    let value: serde_json::Value = json_five::from_str(&text).unwrap();
    assert_eq!(
        value.pointer("/ui/theme").and_then(|v| v.as_str()),
        Some("Light"),
        "theme changed on B survives:\n{text}"
    );
    assert_eq!(
        value.pointer("/general/vimMode").and_then(|v| v.as_bool()),
        Some(false),
        "preference changed on B survives:\n{text}"
    );
    assert_eq!(
        value.pointer("/model/name").and_then(|v| v.as_str()),
        Some("gemini-2.5-pro")
    );
}
