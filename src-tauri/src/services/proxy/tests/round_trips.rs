use super::*;

#[tokio::test]
#[serial]
async fn claude_hot_switch_with_common_config_keeps_in_app_edits_live() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    db.set_config_snippet(
        "claude",
        Some(json!({ "includeCoAuthoredBy": false }).to_string()),
    )
    .expect("set snippet");
    let service = ProxyService::new(db.clone());
    let provider_a = claude_provider("a", "a-key", "https://api.a.example", true);
    let provider_b = claude_provider("b", "b-key", "https://api.b.example", true);
    seed_claude_takeover(&db, &service, &[&provider_a, &provider_b]).await;

    add_claude_in_app_edits(&service);
    service
        .hot_switch_provider("claude", "b")
        .await
        .expect("hot switch to b");

    let live = service.read_claude_live().expect("read live");
    assert_claude_in_app_edits("live after hot switch", &live);
    assert_eq!(
        live.pointer("/env/ANTHROPIC_BASE_URL")
            .and_then(Value::as_str)
            .map(ProxyService::is_local_proxy_url),
        Some(true),
        "live must stay taken over"
    );

    let snippet: Value = serde_json::from_str(
        &db.get_config_snippet("claude")
            .expect("read snippet")
            .expect("snippet exists"),
    )
    .expect("snippet json");
    assert_claude_in_app_edits("common config snippet", &snippet);
    assert_no_takeover_artifacts("common config snippet", &snippet.to_string());

    service
        .stop_with_restore_keep_state()
        .await
        .expect("stop with restore");
    let restored = service.read_claude_live().expect("read restored");
    assert_claude_in_app_edits("restored live", &restored);
    assert_eq!(
        restored
            .pointer("/env/ANTHROPIC_API_KEY")
            .and_then(Value::as_str),
        Some("b-key")
    );
}

#[tokio::test]
#[serial]
async fn codex_project_trust_added_during_takeover_survives_disable() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());

    let config = r#"model_provider = "rightcode"
model = "gpt-5.4"

[model_providers.rightcode]
name = "RightCode"
base_url = "https://rightcode.example/v1"
wire_api = "responses"
"#;
    let provider = Provider::with_id(
        "rightcode".to_string(),
        "RightCode".to_string(),
        json!({ "auth": { "OPENAI_API_KEY": "sk-rightcode" }, "config": config }),
        None,
    );
    db.save_provider("codex", &provider).expect("save provider");
    db.set_current_provider("codex", "rightcode")
        .expect("set current");
    crate::settings::set_current_provider(&AppType::Codex, Some("rightcode"))
        .expect("set local current");
    crate::codex_config::write_codex_live_atomic(
        &json!({ "OPENAI_API_KEY": "sk-rightcode" }),
        Some(config),
    )
    .expect("seed codex live");

    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("enable codex takeover");
    assert!(service.detect_takeover_in_live_config_for_app(&AppType::Codex));

    // Codex records a trusted project while the proxy owns the live config.
    let config_path = crate::codex_config::get_codex_config_path();
    let mut live_toml = std::fs::read_to_string(&config_path).expect("read live toml");
    live_toml.push_str("\n[projects.\"/tmp/x\"]\ntrust_level = \"trusted\"\n");
    std::fs::write(&config_path, live_toml).expect("write trust entry");

    service
        .set_takeover_for_app("codex", false)
        .await
        .expect("disable codex takeover");

    let restored = std::fs::read_to_string(&config_path).expect("read restored toml");
    let doc: toml::Value = toml::from_str(&restored).expect("valid toml");
    assert_eq!(
        doc["projects"]["/tmp/x"]["trust_level"].as_str(),
        Some("trusted"),
        "trust entry must survive restore: {restored}"
    );
    assert_eq!(
        doc["model_providers"]["rightcode"]["base_url"].as_str(),
        Some("https://rightcode.example/v1")
    );
    assert_no_takeover_artifacts("restored config.toml", &restored);
    let auth = std::fs::read_to_string(crate::codex_config::get_codex_auth_path())
        .expect("read restored auth");
    assert_no_takeover_artifacts("restored auth.json", &auth);
}
/// CCS-252: a provider written as an inline table is routed through the
/// proxy while takeover is on (not left pointing at the relay next to a
/// top-level base_url Codex ignores) and is restored without a local base_url.
#[tokio::test]
#[serial]
async fn codex_inline_table_provider_round_trips_through_the_proxy() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());

    let config = r#"model_provider = "custom"
model = "gpt-5.4"

[model_providers]
custom = { name = "relay", base_url = "https://relay.example/v1", wire_api = "responses" }
"#;
    let provider = Provider::with_id(
        "relay".to_string(),
        "Relay".to_string(),
        json!({ "auth": { "OPENAI_API_KEY": "sk-relay" }, "config": config }),
        None,
    );
    db.save_provider("codex", &provider).expect("save provider");
    db.set_current_provider("codex", "relay")
        .expect("set current");
    crate::settings::set_current_provider(&AppType::Codex, Some("relay"))
        .expect("set local current");
    crate::codex_config::write_codex_live_atomic(
        &json!({ "OPENAI_API_KEY": "sk-relay" }),
        Some(config),
    )
    .expect("seed codex live");

    service
        .set_takeover_for_app("codex", true)
        .await
        .expect("enable codex takeover");
    let config_path = crate::codex_config::get_codex_config_path();
    let live: toml::Value =
        toml::from_str(&std::fs::read_to_string(&config_path).expect("read live toml"))
            .expect("valid toml");
    assert!(live.get("base_url").is_none(), "{live}");
    assert!(
        live["model_providers"]["custom"]["base_url"]
            .as_str()
            .is_some_and(|url| url.starts_with("http://127.0.0.1:")),
        "the active provider must point at the proxy: {live}"
    );
    assert!(service.detect_takeover_in_live_config_for_app(&AppType::Codex));

    service
        .set_takeover_for_app("codex", false)
        .await
        .expect("disable codex takeover");

    let restored = std::fs::read_to_string(&config_path).expect("read restored toml");
    let doc: toml::Value = toml::from_str(&restored).expect("valid toml");
    assert_eq!(
        doc["model_providers"]["custom"]["base_url"].as_str(),
        Some("https://relay.example/v1")
    );
    assert!(doc.get("base_url").is_none(), "{restored}");
    assert_no_takeover_artifacts("restored config.toml", &restored);
}

// ==================== CCS-023: per-install caller token in takeover configs ====================

pub(super) fn read_live_for_test(service: &ProxyService, app: &AppType) -> Value {
    match app {
        AppType::Claude => service.read_claude_live(),
        AppType::Codex => service.read_codex_live(),
        AppType::Gemini => service.read_gemini_live(),
        AppType::GrokBuild => service.read_grok_live(),
        _ => unreachable!(),
    }
    .expect("read live")
}

pub(super) fn assert_no_bare_placeholder(label: &str, text: &str) {
    let bare_json = format!("\"{PROXY_TOKEN_PLACEHOLDER}\"");
    let bare_escaped = format!("\\\"{PROXY_TOKEN_PLACEHOLDER}\\\"");
    assert!(
        !text.contains(&bare_json) && !text.contains(&bare_escaped),
        "{label} still carries the shared placeholder: {text}"
    );
}

#[tokio::test]
#[serial]
async fn takeover_writes_per_install_token_for_every_app_and_round_trips() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let token = service.proxy_caller_token();
    assert!(is_proxy_token(&token) && token != PROXY_TOKEN_PLACEHOLDER);

    let cases: Vec<(AppType, Value, &str)> = vec![
        (
            AppType::Claude,
            json!({"env": {"ANTHROPIC_API_KEY": "claude-key", "ANTHROPIC_BASE_URL": "https://c.example"}}),
            "claude-key",
        ),
        (
            AppType::Codex,
            json!({
                "auth": {"OPENAI_API_KEY": "codex-key"},
                "config": "model_provider = \"rc\"\nmodel = \"gpt-5.4\"\n\n[model_providers.rc]\nname = \"rc\"\nbase_url = \"https://rc.example/v1\"\nwire_api = \"responses\"\n"
            }),
            "codex-key",
        ),
        (
            AppType::Gemini,
            json!({"env": {"GEMINI_API_KEY": "gemini-key", "GOOGLE_GEMINI_BASE_URL": "https://g.example"}}),
            "gemini-key",
        ),
        (
            AppType::GrokBuild,
            grok_provider_config("https://grok.example/v1", "grok-key"),
            "grok-key",
        ),
    ];

    for (app, settings, real_key) in cases {
        let label = app.as_str();
        let provider = Provider::with_id(format!("{label}-p"), label.to_string(), settings, None);
        db.save_provider(label, &provider).expect("save provider");
        db.set_current_provider(label, &provider.id)
            .expect("set current");
        crate::settings::set_current_provider(&app, Some(&provider.id)).expect("set local current");
        write_live_with_common_config(db.as_ref(), &app, &provider).expect("seed live");

        service
            .set_takeover_for_app(label, true)
            .await
            .unwrap_or_else(|e| panic!("enable {label} takeover: {e}"));
        let live = read_live_for_test(&service, &app).to_string();
        assert!(
            live.contains(&token),
            "{label} live must carry the token: {live}"
        );
        if !matches!(app, AppType::Codex) {
            // Codex keeps its own auth.json; the token goes into config.toml.
            assert!(
                !live.contains(real_key),
                "{label} live must not expose the real key"
            );
        }
        assert_no_bare_placeholder(label, &live);
        assert!(service.detect_takeover_in_live_config_for_app(&app));
        assert!(
            service
                .live_takeover_matches_current_proxy(&app)
                .await
                .unwrap(),
            "{label} takeover should be recognised as current"
        );

        service
            .set_takeover_for_app(label, false)
            .await
            .unwrap_or_else(|e| panic!("disable {label} takeover: {e}"));
        let restored = read_live_for_test(&service, &app).to_string();
        assert!(restored.contains(real_key), "{label} restore lost the key");
        assert!(
            !restored.contains(PROXY_TOKEN_PLACEHOLDER),
            "{label}: {restored}"
        );
        let stored = db.get_provider_by_id(&provider.id, label).unwrap().unwrap();
        assert!(
            !stored.settings_config.to_string().contains(&token),
            "{label}: token must never be synced into the provider"
        );
    }
}

#[tokio::test]
#[serial]
async fn legacy_bare_placeholder_takeover_is_migrated_to_token() {
    let _home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    let provider = Provider::with_id(
        "a".to_string(),
        "A".to_string(),
        json!({"env": {"ANTHROPIC_API_KEY": "a-key", "ANTHROPIC_BASE_URL": "https://a.example"}}),
        None,
    );
    db.save_provider("claude", &provider).unwrap();
    db.set_current_provider("claude", "a").unwrap();
    crate::settings::set_current_provider(&AppType::Claude, Some("a")).unwrap();
    write_live_with_common_config(db.as_ref(), &AppType::Claude, &provider).unwrap();
    service.set_takeover_for_app("claude", true).await.unwrap();

    // Simulate a live file written by an older version: bare shared placeholder.
    let mut legacy = service.read_claude_live().unwrap();
    legacy["env"]["ANTHROPIC_API_KEY"] = json!(PROXY_TOKEN_PLACEHOLDER);
    let path = get_claude_settings_path();
    crate::config::write_json_file(&path, &legacy).unwrap();
    assert!(service.detect_takeover_in_live_config_for_app(&AppType::Claude));
    assert!(!service
        .live_takeover_matches_current_proxy(&AppType::Claude)
        .await
        .unwrap());

    // Re-running takeover rewrites the live config with the per-install token.
    service.set_takeover_for_app("claude", true).await.unwrap();
    let live = service.read_claude_live().unwrap();
    assert_eq!(
        live.pointer("/env/ANTHROPIC_API_KEY")
            .and_then(Value::as_str),
        Some(service.proxy_caller_token().as_str())
    );

    // A bare legacy live file is still restored.
    crate::config::write_json_file(&path, &legacy).unwrap();
    service.set_takeover_for_app("claude", false).await.unwrap();
    let restored = service.read_claude_live().unwrap();
    assert_eq!(
        restored
            .pointer("/env/ANTHROPIC_API_KEY")
            .and_then(Value::as_str),
        Some("a-key")
    );
}

// ==================== CCS-087: quit restore, crash recovery, per-app round trips ====================

pub(super) async fn takeover_fixture() -> (TestHome, Arc<Database>, ProxyService) {
    let home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let service = ProxyService::new(db.clone());
    (home, db, service)
}

pub(super) fn save_current(db: &Database, app: AppType, provider: &Provider) {
    db.save_provider(app.as_str(), provider)
        .expect("save provider");
    db.set_current_provider(app.as_str(), &provider.id)
        .expect("set db current");
    crate::settings::set_current_provider(&app, Some(&provider.id)).expect("set local current");
}

pub(super) fn claude_live_original() -> Value {
    json!({
        "env": {
            "ANTHROPIC_BASE_URL": "https://claude.example.com",
            "ANTHROPIC_AUTH_TOKEN": "sk-claude-real"
        },
        "permissions": { "allow": ["Bash(ls:*)"] }
    })
}

pub(super) fn seed_claude(db: &Database) -> Value {
    let original = claude_live_original();
    let path = crate::config::get_claude_settings_path();
    std::fs::create_dir_all(path.parent().unwrap()).expect("create claude dir");
    crate::config::write_json_file(&path, &original).expect("write claude live");
    let provider = Provider::with_id(
        "claude-a".to_string(),
        "Claude A".to_string(),
        json!({ "env": original["env"].clone() }),
        None,
    );
    save_current(db, AppType::Claude, &provider);
    original
}

pub(super) fn read_claude_live_file() -> Value {
    crate::config::read_json_file(&crate::config::get_claude_settings_path())
        .expect("read claude live")
}

pub(super) async fn proxy_origin(service: &ProxyService) -> String {
    let status = service.get_status().await.expect("status");
    assert!(status.running, "takeover starts the proxy");
    format!("http://127.0.0.1:{}", status.port)
}

pub(super) async fn assert_takeover_cleared(db: &Database, app: &str) {
    assert!(
        db.get_live_backup(app).await.unwrap().is_none(),
        "{app} backup removed"
    );
    assert!(
        !db.get_proxy_config_for_app(app).await.unwrap().enabled,
        "{app} takeover flag cleared"
    );
}

#[tokio::test]
#[serial]
async fn claude_takeover_round_trip_restores_original_live() {
    let (_home, db, service) = takeover_fixture().await;
    let original = seed_claude(&db);

    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("enable claude takeover");
    let live = read_claude_live_file();
    assert_eq!(
        live["env"]["ANTHROPIC_BASE_URL"],
        json!(proxy_origin(&service).await)
    );
    assert_eq!(
        live["env"]["ANTHROPIC_AUTH_TOKEN"],
        json!(service.proxy_caller_token()),
        "the real key is replaced by the proxy caller token"
    );
    assert!(db.get_proxy_config_for_app("claude").await.unwrap().enabled);
    assert!(db.get_live_backup("claude").await.unwrap().is_some());

    service
        .set_takeover_for_app("claude", false)
        .await
        .expect("disable claude takeover");
    assert_eq!(read_claude_live_file(), original);
    assert_takeover_cleared(&db, "claude").await;
    let _ = service.stop().await;
}

#[tokio::test]
#[serial]
async fn gemini_takeover_round_trip_restores_the_exact_env_map() {
    let (_home, db, service) = takeover_fixture().await;
    let original: std::collections::HashMap<String, String> = [
        ("GOOGLE_GEMINI_BASE_URL", "https://gemini.example.com"),
        ("GEMINI_API_KEY", "gemini-real-key"),
        ("GEMINI_MODEL", "gemini-2.5-pro"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    std::fs::create_dir_all(crate::gemini_config::get_gemini_dir()).expect("gemini dir");
    crate::gemini_config::write_gemini_env_atomic(&original).expect("seed gemini env");
    let provider = Provider::with_id(
        "gemini-a".to_string(),
        "Gemini A".to_string(),
        json!({ "env": original.clone() }),
        None,
    );
    save_current(&db, AppType::Gemini, &provider);

    service
        .set_takeover_for_app("gemini", true)
        .await
        .expect("enable gemini takeover");
    let live = crate::gemini_config::read_gemini_env().expect("read gemini env");
    assert_eq!(
        live.get("GOOGLE_GEMINI_BASE_URL"),
        Some(&proxy_origin(&service).await)
    );
    assert_eq!(
        live.get("GEMINI_API_KEY"),
        Some(&service.proxy_caller_token())
    );
    assert_eq!(
        live.get("GEMINI_MODEL").map(String::as_str),
        Some("gemini-2.5-pro")
    );

    service
        .set_takeover_for_app("gemini", false)
        .await
        .expect("disable gemini takeover");
    assert_eq!(
        crate::gemini_config::read_gemini_env().expect("read restored env"),
        original,
        "the restored env map equals the map from before takeover"
    );
    assert_takeover_cleared(&db, "gemini").await;
    let _ = service.stop().await;
}

/// Seed the Gemini .env with `text` and a current provider using `api_key`.
fn seed_gemini_env_text(db: &Database, text: &str, api_key: &str) {
    std::fs::create_dir_all(crate::gemini_config::get_gemini_dir()).expect("gemini dir");
    std::fs::write(crate::gemini_config::get_gemini_env_path(), text).expect("seed gemini env");
    let provider = Provider::with_id(
        "gemini-a".to_string(),
        "Gemini A".to_string(),
        json!({ "env": {
            "GOOGLE_GEMINI_BASE_URL": "https://gemini.example.com",
            "GEMINI_API_KEY": api_key
        }}),
        None,
    );
    save_current(db, AppType::Gemini, &provider);
}

fn gemini_env_text() -> String {
    std::fs::read_to_string(crate::gemini_config::get_gemini_env_path()).expect("read gemini env")
}

/// CCS-222: takeover rewrites only the two takeover lines of the Gemini .env,
/// and turning it off puts the file back byte for byte: comments, blank lines,
/// order and `export` prefixes included.
#[tokio::test]
#[serial]
async fn gemini_takeover_round_trip_keeps_the_env_file_byte_identical() {
    let (_home, db, service) = takeover_fixture().await;
    let original = "# Gemini CLI\n\nexport FOO=bar\nGEMINI_MODEL=gemini-2.5-pro # pinned\nexport GEMINI_API_KEY=k\nGOOGLE_GEMINI_BASE_URL=https://gemini.example.com\n";
    seed_gemini_env_text(&db, original, "k");

    service
        .set_takeover_for_app("gemini", true)
        .await
        .expect("enable gemini takeover");
    let proxy_url = proxy_origin(&service).await;
    let token = service.proxy_caller_token();
    assert_eq!(
        gemini_env_text(),
        format!(
            "# Gemini CLI\n\nexport FOO=bar\nGEMINI_MODEL=gemini-2.5-pro # pinned\nexport GEMINI_API_KEY={token}\nGOOGLE_GEMINI_BASE_URL={proxy_url}\n"
        ),
        "only the two takeover lines change, export kept"
    );

    service
        .set_takeover_for_app("gemini", false)
        .await
        .expect("disable gemini takeover");
    assert_eq!(gemini_env_text(), original);
    assert_takeover_cleared(&db, "gemini").await;
    let _ = service.stop().await;
}

/// CCS-222 follow-up: a hot switch during a Gemini takeover carries the .env
/// text over to the new provider. Enable → hot switch → disable keeps the
/// comment, the `export` prefixes and the user's own variable, puts the new
/// provider's values in, and drops the variable only the old provider set.
#[tokio::test]
#[serial]
async fn gemini_hot_switch_keeps_the_users_env_lines() {
    let (_home, db, service) = takeover_fixture().await;
    let gemini = |id: &str, env: Value| {
        Provider::with_id(id.to_string(), id.to_string(), json!({ "env": env }), None)
    };
    let provider_a = gemini(
        "gemini-a",
        json!({
            "GOOGLE_GEMINI_BASE_URL": "https://a.example.com",
            "GEMINI_API_KEY": "a-key",
            "GEMINI_MODEL": "gemini-2.5-pro"
        }),
    );
    let provider_b = gemini(
        "gemini-b",
        json!({
            "GOOGLE_GEMINI_BASE_URL": "https://b.example.com",
            "GEMINI_API_KEY": "b-key",
            "GOOGLE_CLOUD_PROJECT": "b-project"
        }),
    );
    std::fs::create_dir_all(crate::gemini_config::get_gemini_dir()).expect("gemini dir");
    std::fs::write(
        crate::gemini_config::get_gemini_env_path(),
        "# Gemini CLI\n\nexport FOO=bar\nGEMINI_MODEL=gemini-2.5-pro # pinned\nUSER_FLAG=1\nexport GEMINI_API_KEY=a-key\nGOOGLE_GEMINI_BASE_URL=https://a.example.com\n",
    )
    .expect("seed gemini env");
    save_current(&db, AppType::Gemini, &provider_a);
    db.save_provider("gemini", &provider_b)
        .expect("save provider b");

    service
        .set_takeover_for_app("gemini", true)
        .await
        .expect("enable gemini takeover");
    service
        .hot_switch_provider("gemini", "gemini-b")
        .await
        .expect("hot switch to b");
    assert!(
        service.detect_takeover_in_live_config_for_app(&AppType::Gemini),
        "live stays taken over"
    );
    service
        .set_takeover_for_app("gemini", false)
        .await
        .expect("disable gemini takeover");

    assert_eq!(
        gemini_env_text(),
        "# Gemini CLI\n\nexport FOO=bar\nUSER_FLAG=1\nexport GEMINI_API_KEY=b-key\nGOOGLE_GEMINI_BASE_URL=https://b.example.com\nGOOGLE_CLOUD_PROJECT=b-project\n"
    );
    assert_takeover_cleared(&db, "gemini").await;
    let _ = service.stop().await;
}

/// CCS-222 follow-up: a Gemini takeover whose provider uses the common config,
/// with a shared key from it in the .env, ready for the common config to lose
/// that key while the takeover runs.
async fn gemini_takeover_with_common_key() -> (TestHome, Arc<Database>, crate::store::AppState) {
    let home = TestHome::new();
    crate::settings::reload_settings().expect("reload settings");
    let db = Arc::new(Database::memory().expect("init db"));
    use_ephemeral_proxy_port(&db).await;
    let state = crate::store::AppState::new(db.clone());
    let mut provider = Provider::with_id(
        "gemini-a".to_string(),
        "Gemini A".to_string(),
        json!({ "env": {
            "GOOGLE_GEMINI_BASE_URL": "https://a.example.com",
            "GEMINI_API_KEY": "a-key"
        }}),
        None,
    );
    provider.meta = Some(ProviderMeta {
        common_config_enabled: Some(true),
        ..Default::default()
    });
    db.set_config_snippet(
        "gemini",
        Some(r#"{"GOOGLE_API_KEY":"shared-secret"}"#.to_string()),
    )
    .expect("save common config");
    save_current(&db, AppType::Gemini, &provider);
    std::fs::create_dir_all(crate::gemini_config::get_gemini_dir()).expect("gemini dir");
    std::fs::write(
        crate::gemini_config::get_gemini_env_path(),
        "# Gemini CLI\nUSER_FLAG=1\nGEMINI_API_KEY=a-key\nGOOGLE_API_KEY=shared-secret\nGOOGLE_GEMINI_BASE_URL=https://a.example.com\n",
    )
    .expect("seed gemini env");
    state
        .proxy_service
        .set_takeover_for_app("gemini", true)
        .await
        .expect("enable gemini takeover");
    // The edit removes the shared key and adds another one.
    db.set_config_snippet(
        "gemini",
        Some(r#"{"GEMINI_MODEL":"gemini-2.5-flash"}"#.to_string()),
    )
    .expect("edit common config");
    (home, db, state)
}

/// Turning the takeover off: the removed shared key must not come back.
async fn assert_common_key_stays_removed(db: &Database, state: &crate::store::AppState) {
    state
        .proxy_service
        .set_takeover_for_app("gemini", false)
        .await
        .expect("disable gemini takeover");
    assert_eq!(
        gemini_env_text(),
        "# Gemini CLI\nUSER_FLAG=1\nGEMINI_API_KEY=a-key\nGOOGLE_GEMINI_BASE_URL=https://a.example.com\nGEMINI_MODEL=gemini-2.5-flash\n"
    );
    assert_takeover_cleared(db, "gemini").await;
    let _ = state.proxy_service.stop().await;
}

/// set_common_config_snippet saves the snippet, then syncs the current
/// provider, which rebuilds the takeover backup after the change.
#[tokio::test]
#[serial]
async fn gemini_common_config_key_removed_during_takeover_stays_removed() {
    let (_home, db, state) = gemini_takeover_with_common_key().await;
    crate::services::provider::ProviderService::sync_current_provider_for_app(
        &state,
        AppType::Gemini,
    )
    .expect("sync the current provider");
    assert_common_key_stays_removed(&db, &state).await;
}

/// An import or a sync download replaces the database first, then
/// sync_current_to_live rebuilds the takeover backup.
#[tokio::test]
#[serial]
async fn gemini_common_config_key_removed_by_an_import_stays_removed() {
    let (_home, db, state) = gemini_takeover_with_common_key().await;
    crate::services::provider::ProviderService::sync_current_to_live(&state)
        .expect("sync current providers");
    assert_common_key_stays_removed(&db, &state).await;
}

/// CCS-222: a backup written before the verbatim copy existed (the env map
/// only) still restores.
#[tokio::test]
#[serial]
async fn gemini_backup_without_raw_text_still_restores() {
    let (_home, db, service) = takeover_fixture().await;
    seed_gemini_env_text(&db, "GEMINI_API_KEY=PROXY_MANAGED\n", "gemini-real-key");
    db.save_live_backup(
        "gemini",
        r#"{"env":{"GEMINI_API_KEY":"gemini-real-key","GOOGLE_GEMINI_BASE_URL":"https://gemini.example.com"}}"#,
    )
    .await
    .expect("seed old-format backup");

    service
        .restore_live_config_for_app_with_fallback(&AppType::Gemini)
        .await
        .expect("restore gemini");
    assert_eq!(
        gemini_env_text(),
        "GEMINI_API_KEY=gemini-real-key\nGOOGLE_GEMINI_BASE_URL=https://gemini.example.com"
    );
}

#[tokio::test]
#[serial]
async fn grokbuild_takeover_round_trip_restores_original_config() {
    let (_home, db, service) = takeover_fixture().await;
    let settings = grok_provider_config("https://grok.example.com/v1", "grok-real-key");
    let original = settings["config"].as_str().unwrap().to_string();
    let path = crate::grok_config::get_grok_config_path();
    std::fs::create_dir_all(path.parent().unwrap()).expect("grok dir");
    std::fs::write(&path, &original).expect("seed grok config");
    let provider = Provider::with_id("grok-a".to_string(), "Grok A".to_string(), settings, None);
    save_current(&db, AppType::GrokBuild, &provider);

    service
        .set_takeover_for_app("grokbuild", true)
        .await
        .expect("enable grok takeover");
    let live = std::fs::read_to_string(&path).expect("read grok live");
    let doc: toml::Value = toml::from_str(&live).expect("grok toml");
    let model = &doc["model"]["grok-4.5"];
    assert_eq!(
        model["base_url"].as_str(),
        Some(format!("{}/grokbuild/v1", proxy_origin(&service).await).as_str())
    );
    assert_eq!(
        model["api_key"].as_str(),
        Some(service.proxy_caller_token().as_str())
    );

    service
        .set_takeover_for_app("grokbuild", false)
        .await
        .expect("disable grok takeover");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert_takeover_cleared(&db, "grokbuild").await;
    let _ = service.stop().await;
}

#[tokio::test]
#[serial]
async fn quit_restore_keeps_takeover_state_and_other_apps_tuning() {
    let (_home, db, service) = takeover_fixture().await;
    let original = seed_claude(&db);
    // Distinct tuning on apps that are not taken over must survive the quit cleanup.
    let mut gemini_tuning = db.get_proxy_config_for_app("gemini").await.unwrap();
    gemini_tuning.max_retries = 9;
    gemini_tuning.non_streaming_timeout = 321;
    db.update_proxy_config_for_app((&gemini_tuning).into())
        .await
        .unwrap();
    let snapshot = |config: crate::proxy::types::AppProxyConfig| {
        serde_json::to_value(config).expect("serialize proxy config")
    };
    let gemini_before = snapshot(db.get_proxy_config_for_app("gemini").await.unwrap());
    let codex_before = snapshot(db.get_proxy_config_for_app("codex").await.unwrap());

    service
        .set_takeover_for_app("claude", true)
        .await
        .expect("enable claude takeover");
    let claude_before = snapshot(db.get_proxy_config_for_app("claude").await.unwrap());

    service
        .stop_with_restore_keep_state()
        .await
        .expect("quit restore");

    assert!(!service.is_running().await);
    assert_eq!(read_claude_live_file(), original, "live config restored");
    assert!(
        !db.has_any_live_backup().await.unwrap(),
        "backups are deleted after restore"
    );
    assert_eq!(
        snapshot(db.get_proxy_config_for_app("claude").await.unwrap()),
        claude_before,
        "claude keeps enabled=1 for the next launch"
    );
    assert_eq!(
        snapshot(db.get_proxy_config_for_app("gemini").await.unwrap()),
        gemini_before
    );
    assert_eq!(
        snapshot(db.get_proxy_config_for_app("codex").await.unwrap()),
        codex_before
    );
}

#[tokio::test]
#[serial]
async fn recover_from_crash_restores_a_valid_backup_and_deletes_it() {
    let (_home, db, service) = takeover_fixture().await;
    let original = seed_claude(&db);
    db.save_live_backup("claude", &original.to_string())
        .await
        .unwrap();
    // Live left taken over by a crashed session.
    let mut stale = original.clone();
    stale["env"]["ANTHROPIC_BASE_URL"] = json!("http://127.0.0.1:15721");
    stale["env"]["ANTHROPIC_AUTH_TOKEN"] = json!(PROXY_TOKEN_PLACEHOLDER);
    crate::config::write_json_file(&crate::config::get_claude_settings_path(), &stale).unwrap();
    assert!(service.detect_takeover_in_live_configs());

    service.recover_from_crash().await.expect("recover");

    assert_eq!(read_claude_live_file(), original);
    assert!(!db.has_any_live_backup().await.unwrap());
    assert!(!service.detect_takeover_in_live_configs());
}

#[tokio::test]
#[serial]
async fn recover_from_crash_with_corrupt_backup_surfaces_the_error_and_keeps_it() {
    let (_home, db, service) = takeover_fixture().await;
    seed_claude(&db);
    db.save_live_backup("claude", "{not json").await.unwrap();

    let error = service
        .recover_from_crash()
        .await
        .expect_err("a corrupt backup cannot be restored");

    assert!(error.contains("claude"), "{error}");
    let kept = db
        .get_live_backup("claude")
        .await
        .unwrap()
        .expect("the backup is kept for a later attempt");
    assert_eq!(kept.original_config, "{not json");
}
