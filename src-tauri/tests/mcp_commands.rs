use std::collections::HashMap;
use std::fs;

use serde_json::json;

use cc_switch_lib::{
    get_claude_mcp_path, get_claude_settings_path, import_default_config_test_hook,
    remove_server_from_codex, remove_server_from_grokbuild, update_settings, AppError, AppSettings,
    AppType, McpApps, McpServer, McpService, MultiAppConfig,
};

#[path = "support.rs"]
mod support;
use support::{
    create_test_state, create_test_state_with_config, ensure_test_home, reset_test_fs, test_mutex,
};

#[test]
fn import_default_config_claude_persists_provider() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let settings_path = get_claude_settings_path();
    if let Some(parent) = settings_path.parent() {
        fs::create_dir_all(parent).expect("create claude settings dir");
    }
    let settings = json!({
        "env": {
            "ANTHROPIC_AUTH_TOKEN": "test-key",
            "ANTHROPIC_BASE_URL": "https://api.test"
        }
    });
    fs::write(
        &settings_path,
        serde_json::to_string_pretty(&settings).expect("serialize settings"),
    )
    .expect("seed claude settings.json");

    let mut config = MultiAppConfig::default();
    config.ensure_app(&AppType::Claude);
    let state = create_test_state_with_config(&config).expect("create test state");

    import_default_config_test_hook(&state, AppType::Claude)
        .expect("import default config succeeds");

    // 验证内存状态
    let providers = state
        .db
        .get_all_providers(AppType::Claude.as_str())
        .expect("get all providers");
    let current_id = state
        .db
        .get_current_provider(AppType::Claude.as_str())
        .expect("get current provider");
    assert_eq!(current_id.as_deref(), Some("default"));
    let default_provider = providers.get("default").expect("default provider");
    assert_eq!(
        default_provider.settings_config, settings,
        "default provider should capture live settings"
    );

    // 验证数据已持久化到数据库（v3.7.0+ 使用 SQLite 而非 config.json）
    let db_path = home.join(".cc-switch").join("cc-switch.db");
    assert!(
        db_path.exists(),
        "importing default config should persist to cc-switch.db"
    );
}

#[test]
fn import_default_config_without_live_file_returns_error() {
    use support::create_test_state;

    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let state = create_test_state().expect("create test state");

    let err = import_default_config_test_hook(&state, AppType::Claude)
        .expect_err("missing live file should error");
    match err {
        AppError::Localized { zh, .. } => assert!(
            zh.contains("Claude Code 配置文件不存在"),
            "unexpected error message: {zh}"
        ),
        AppError::Message(msg) => assert!(
            msg.contains("Claude Code 配置文件不存在"),
            "unexpected error message: {msg}"
        ),
        other => panic!("unexpected error variant: {other:?}"),
    }

    // 使用数据库架构，不再检查 config.json
    // 失败的导入不应该向数据库写入任何供应商
    let providers = state
        .db
        .get_all_providers(AppType::Claude.as_str())
        .expect("get all providers");
    assert!(
        providers.is_empty(),
        "failed import should not create any providers in database"
    );
}

#[test]
fn import_mcp_from_claude_creates_config_and_enables_servers() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let mcp_path = get_claude_mcp_path();
    let claude_json = json!({
        "mcpServers": {
            "echo": {
                "type": "stdio",
                "command": "echo"
            }
        }
    });
    fs::write(
        &mcp_path,
        serde_json::to_string_pretty(&claude_json).expect("serialize claude mcp"),
    )
    .expect("seed ~/.claude.json");

    let config = MultiAppConfig::default();
    let state = create_test_state_with_config(&config).expect("create test state");

    let changed = McpService::import_from_claude(&state).expect("import mcp from claude succeeds");
    assert!(
        changed > 0,
        "import should report inserted or normalized entries"
    );

    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    let entry = servers
        .get("echo")
        .expect("server imported into unified structure");
    assert!(
        entry.apps.claude,
        "imported server should have Claude app enabled"
    );

    // 验证数据已持久化到数据库
    let db_path = home.join(".cc-switch").join("cc-switch.db");
    assert!(
        db_path.exists(),
        "state.save should persist to cc-switch.db when changes detected"
    );
}

#[test]
fn import_mcp_from_codex_does_not_rewrite_codex_config() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let codex_dir = home.join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    let config_path = codex_dir.join("config.toml");
    let original = r#"# keep user formatting intact
model = "gpt-5"

[mcp.servers.legacy]
type = "stdio"
command = "echo"

[mcp_servers.echo]
type = "stdio"
command = "echo"
"#;
    fs::write(&config_path, original).expect("seed codex config");

    let state = create_test_state().expect("create test state");
    let changed = McpService::import_from_codex(&state).expect("import from codex");
    assert!(changed > 0, "should import servers from Codex config");

    let after = fs::read_to_string(&config_path).expect("read codex config");
    assert_eq!(
        after, original,
        "importing from Codex should not rewrite ~/.codex/config.toml"
    );
}

fn seed_codex_config(home: &std::path::Path, text: &str) -> std::path::PathBuf {
    let codex_dir = home.join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    let config_path = codex_dir.join("config.toml");
    fs::write(&config_path, text).expect("seed codex config");
    config_path
}

fn seed_grok_config(home: &std::path::Path, text: &str) -> std::path::PathBuf {
    let grok_dir = home.join(".grok");
    fs::create_dir_all(&grok_dir).expect("create grok dir");
    let config_path = grok_dir.join("config.toml");
    fs::write(&config_path, text).expect("seed grok config");
    config_path
}

fn test_mcp_server(id: &str, server: serde_json::Value, apps: McpApps) -> McpServer {
    McpServer {
        id: id.to_string(),
        name: id.to_string(),
        server,
        apps,
        description: None,
        homepage: None,
        docs: None,
        tags: Vec::new(),
    }
}

#[test]
fn import_mcp_from_codex_infers_http_for_url_only_server() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    seed_codex_config(
        home,
        r#"[mcp_servers.remote]
url = "https://x"
"#,
    );

    let state = create_test_state().expect("create test state");
    let imported = McpService::import_from_codex(&state).expect("import from codex");
    assert_eq!(imported, 1, "url-only Codex server should be imported");

    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    let remote = servers.get("remote").expect("remote server imported");
    assert_eq!(remote.server, json!({ "type": "http", "url": "https://x" }));
    assert!(remote.apps.codex, "imported server should enable Codex");
}

#[test]
fn import_mcp_from_codex_skips_only_unknown_type_entries() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    // toml 表按键排序遍历：a_bad 会先于两个有效项被处理
    seed_codex_config(
        home,
        r#"[mcp_servers.a_bad]
type = "ws"
url = "wss://x"

[mcp_servers.b_stdio]
command = "echo"

[mcp_servers.c_http]
type = "http"
url = "https://example.com/mcp"
"#,
    );

    let state = create_test_state().expect("create test state");
    let imported = McpService::import_from_codex(&state).expect("import from codex");
    assert_eq!(
        imported, 2,
        "both valid entries after the unknown one import"
    );

    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    assert!(!servers.contains_key("a_bad"));
    assert!(servers.contains_key("b_stdio"));
    assert!(servers.contains_key("c_http"));
}

#[test]
fn import_mcp_from_codex_prefers_http_headers_over_legacy_headers() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    seed_codex_config(
        home,
        r#"[mcp_servers.remote]
type = "http"
url = "https://example.com/mcp"
http_headers = { A = "1" }
headers = { A = "2" }
"#,
    );

    let state = create_test_state().expect("create test state");
    McpService::import_from_codex(&state).expect("import from codex");

    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    let remote = servers.get("remote").expect("remote server imported");
    assert_eq!(remote.server["headers"], json!({ "A": "1" }));
    assert!(
        remote.server.get("http_headers").is_none(),
        "http_headers should be normalized into headers"
    );
}

#[test]
fn disabling_codex_mcp_with_unparseable_config_errors_without_writing() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let broken = "not = [valid";
    let config_path = seed_codex_config(home, broken);

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_mcp_server(&test_mcp_server(
            "codex-server",
            json!({ "type": "stdio", "command": "echo" }),
            McpApps {
                codex: true,
                ..Default::default()
            },
        ))
        .expect("seed codex-enabled server");

    let err = McpService::toggle_app(&state, "codex-server", AppType::Codex, false)
        .expect_err("unparseable config.toml must not be reported as removed");
    match err {
        AppError::McpValidation(msg) => assert!(
            msg.contains(&config_path.display().to_string()),
            "error should name the broken file, got: {msg}"
        ),
        other => panic!("unexpected error variant: {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(&config_path).expect("read codex config"),
        broken,
        "broken config.toml must be left untouched"
    );
}

#[test]
fn disabling_grokbuild_mcp_with_unparseable_config_errors_without_writing() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let broken = "not = [valid";
    let config_path = seed_grok_config(home, broken);

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_mcp_server(&test_mcp_server(
            "grok-server",
            json!({ "type": "stdio", "command": "echo" }),
            McpApps {
                grokbuild: true,
                ..Default::default()
            },
        ))
        .expect("seed grok-enabled server");

    let err = McpService::toggle_app(&state, "grok-server", AppType::GrokBuild, false)
        .expect_err("unparseable config.toml must not be reported as removed");
    match err {
        AppError::McpValidation(msg) => assert!(
            msg.contains(&config_path.display().to_string()),
            "error should name the broken file, got: {msg}"
        ),
        other => panic!("unexpected error variant: {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(&config_path).expect("read grok config"),
        broken,
        "broken config.toml must be left untouched"
    );
}

#[test]
fn deleting_mcp_server_still_cleans_other_apps_when_codex_config_is_unparseable() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let broken = "not = [valid";
    let codex_path = seed_codex_config(home, broken);
    // Codex 在 enabled_apps 中排在 Grok Build 之前：Codex 失败不得阻断 Grok 的清理
    let grok_path = seed_grok_config(
        home,
        r#"[mcp_servers.shared]
command = "echo"

[mcp_servers.keep]
command = "echo"
"#,
    );

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_mcp_server(&test_mcp_server(
            "shared",
            json!({ "type": "stdio", "command": "echo" }),
            McpApps {
                codex: true,
                grokbuild: true,
                ..Default::default()
            },
        ))
        .expect("seed server enabled for codex and grok");

    let err = McpService::delete_server(&state, "shared")
        .expect_err("broken Codex config.toml must be reported");
    assert!(
        matches!(err, AppError::McpValidation(_)),
        "single failure keeps its original error, got: {err:?}"
    );

    let grok_after = fs::read_to_string(&grok_path).expect("read grok config");
    let grok_root: toml::Table = toml::from_str(&grok_after).expect("grok config stays valid");
    let grok_servers = grok_root["mcp_servers"]
        .as_table()
        .expect("grok mcp_servers table");
    assert!(
        !grok_servers.contains_key("shared"),
        "Grok entry must be removed even though Codex removal failed"
    );
    assert!(grok_servers.contains_key("keep"));
    assert_eq!(
        fs::read_to_string(&codex_path).expect("read codex config"),
        broken,
        "broken config.toml must be left untouched"
    );
    assert!(
        !state
            .db
            .get_all_mcp_servers()
            .expect("get all mcp servers")
            .contains_key("shared"),
        "DB row is deleted"
    );
}

#[test]
fn removing_absent_mcp_server_leaves_codex_and_grok_configs_untouched() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let codex_original = r#"# user comment
model = "gpt-5"

[mcp_servers.keep]
command = "echo"

[mcp.servers.legacy_keep]
command = "echo"
"#;
    let grok_original = r#"# user comment
[mcp_servers.keep]
command = "echo"
"#;
    let codex_path = seed_codex_config(home, codex_original);
    let grok_path = seed_grok_config(home, grok_original);

    remove_server_from_codex("missing").expect("remove absent codex server");
    remove_server_from_grokbuild("missing").expect("remove absent grok server");

    assert_eq!(
        fs::read_to_string(&codex_path).expect("read codex config"),
        codex_original
    );
    assert_eq!(
        fs::read_to_string(&grok_path).expect("read grok config"),
        grok_original
    );
}

#[test]
fn removing_mcp_server_from_codex_cleans_both_layouts() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let config_path = seed_codex_config(
        home,
        r#"model = "gpt-5"

[mcp_servers.target]
command = "echo"

[mcp_servers.keep]
command = "echo"

[mcp.servers.target]
command = "echo"
"#,
    );

    remove_server_from_codex("target").expect("remove codex server");

    let after = fs::read_to_string(&config_path).expect("read codex config");
    let root: toml::Table = toml::from_str(&after).expect("config stays valid");
    let servers = root["mcp_servers"].as_table().expect("mcp_servers table");
    assert!(!servers.contains_key("target"));
    assert!(servers.contains_key("keep"));
    let legacy_has_target = root
        .get("mcp")
        .and_then(|mcp| mcp.get("servers"))
        .and_then(|servers| servers.as_table())
        .is_some_and(|servers| servers.contains_key("target"));
    assert!(!legacy_has_target, "legacy [mcp.servers] entry is removed");
    assert_eq!(root["model"].as_str(), Some("gpt-5"));
}

#[test]
fn import_mcp_from_claude_does_not_sync_existing_codex_enabled_server() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let codex_dir = home.join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    let codex_config_path = codex_dir.join("config.toml");
    let codex_original = r#"[mcp.servers.keep_me]
type = "stdio"
command = "echo"
"#;
    fs::write(&codex_config_path, codex_original).expect("seed codex config");

    let claude_json = json!({
        "mcpServers": {
            "shared": {
                "type": "stdio",
                "command": "echo"
            }
        }
    });
    fs::write(
        get_claude_mcp_path(),
        serde_json::to_string_pretty(&claude_json).expect("serialize claude mcp"),
    )
    .expect("seed claude mcp");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_mcp_server(&McpServer {
            id: "shared".to_string(),
            name: "shared".to_string(),
            server: json!({
                "type": "stdio",
                "command": "echo"
            }),
            apps: McpApps {
                claude: false,
                codex: true,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        })
        .expect("seed existing mcp server");

    let changed = McpService::import_from_claude(&state).expect("import from claude");
    assert_eq!(changed, 0, "existing server should not count as new");

    let after = fs::read_to_string(&codex_config_path).expect("read codex config");
    assert_eq!(
        after, codex_original,
        "importing from Claude should not sync an existing Codex-enabled server"
    );

    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    let shared = servers.get("shared").expect("shared server exists");
    assert!(
        shared.apps.claude,
        "import should enable Claude in database"
    );
    assert!(shared.apps.codex, "existing Codex flag should be preserved");
}

#[test]
fn import_mcp_from_claude_invalid_json_preserves_state() {
    use support::create_test_state;

    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let mcp_path = get_claude_mcp_path();
    fs::write(&mcp_path, "{\"mcpServers\":") // 不完整 JSON
        .expect("seed invalid ~/.claude.json");

    let state = create_test_state().expect("create test state");

    let err =
        McpService::import_from_claude(&state).expect_err("invalid json should bubble up error");
    match err {
        AppError::McpValidation(msg) => assert!(
            msg.contains("解析 ~/.claude.json 失败"),
            "unexpected error message: {msg}"
        ),
        other => panic!("unexpected error variant: {other:?}"),
    }

    // 使用数据库架构，检查 MCP 服务器未被写入
    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    assert!(
        servers.is_empty(),
        "failed import should not persist any MCP servers to database"
    );
}

/// "从应用导入"是 best-effort：单个应用的坏配置文件不阻断其余应用的
/// 导入，但失败必须聚合上报——历史实现逐应用 `unwrap_or(0)` 吞错，
/// 坏 config.toml 只会表现为"导入成功 0 个"，用户无从得知出了什么问题。
#[test]
fn import_from_all_apps_reports_broken_app_but_imports_the_rest() {
    use support::create_test_state;

    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    // 好的 ~/.claude.json：应正常导入
    let claude_json = json!({
        "mcpServers": {
            "alpha": { "type": "stdio", "command": "echo" }
        }
    });
    fs::write(
        get_claude_mcp_path(),
        serde_json::to_string_pretty(&claude_json).expect("serialize claude mcp"),
    )
    .expect("seed ~/.claude.json");

    // 坏的 ~/.codex/config.toml：解析必然失败
    let codex_dir = home.join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    fs::write(codex_dir.join("config.toml"), "not = = valid toml")
        .expect("seed broken codex config");

    let state = create_test_state().expect("create test state");

    let err = McpService::import_from_all_apps(&state)
        .expect_err("broken codex config must surface, not be swallowed as zero imports");
    let message = err.to_string();
    assert!(
        message.contains("codex"),
        "aggregated error should name the failing app, got: {message}"
    );

    // Codex 的失败不阻断 Claude：alpha 应已入库并启用 Claude
    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    let entry = servers
        .get("alpha")
        .expect("claude server imported despite codex failure");
    assert!(
        entry.apps.claude,
        "imported server should have Claude app enabled"
    );
}

#[test]
fn toggle_app_for_codex_writes_live_config() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    // 创建 Codex 配置目录和文件
    let codex_dir = home.join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    fs::write(
        codex_dir.join("auth.json"),
        r#"{"OPENAI_API_KEY":"test-key"}"#,
    )
    .expect("create auth.json");
    fs::write(codex_dir.join("config.toml"), "").expect("create empty config.toml");

    let mut config = MultiAppConfig::default();
    config.ensure_app(&AppType::Codex);

    // v3.7.0: 使用统一结构
    config.mcp.servers = Some(HashMap::new());
    config.mcp.servers.as_mut().unwrap().insert(
        "codex-server".into(),
        McpServer {
            id: "codex-server".to_string(),
            name: "Codex Server".to_string(),
            server: json!({
                "type": "stdio",
                "command": "echo"
            }),
            apps: McpApps {
                claude: false,
                codex: false, // 初始未启用
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        },
    );

    let state = create_test_state_with_config(&config).expect("create test state");

    McpService::toggle_app(&state, "codex-server", AppType::Codex, true)
        .expect("toggle_app should succeed");

    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    let entry = servers.get("codex-server").expect("codex server exists");
    assert!(
        entry.apps.codex,
        "server should have Codex app enabled after toggle"
    );

    let toml_path = cc_switch_lib::get_codex_config_path();
    assert!(
        toml_path.exists(),
        "enabling server should trigger sync to ~/.codex/config.toml"
    );
    let toml_text = fs::read_to_string(&toml_path).expect("read codex config");
    assert!(
        toml_text.contains("codex-server"),
        "codex config should include the enabled server definition"
    );
}

#[test]
fn enabling_codex_mcp_skips_when_codex_dir_missing() {
    use support::create_test_state;

    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    // 确认 Codex 配置目录不存在（模拟“未安装/未运行过 Codex CLI”）
    assert!(
        !home.join(".codex").exists(),
        "~/.codex should not exist in fresh test environment"
    );

    let state = create_test_state().expect("create test state");

    // 先插入一个未启用 Codex 的 MCP 服务器（避免 upsert 触发同步）
    McpService::upsert_server(
        &state,
        McpServer {
            id: "codex-server".to_string(),
            name: "Codex Server".to_string(),
            server: json!({
                "type": "stdio",
                "command": "echo"
            }),
            apps: McpApps {
                claude: false,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        },
    )
    .expect("insert server without syncing");

    // 启用 Codex：目录缺失时应跳过写入（不创建 ~/.codex/config.toml）
    McpService::toggle_app(&state, "codex-server", AppType::Codex, true)
        .expect("toggle codex should succeed even when ~/.codex is missing");

    assert!(
        !home.join(".codex").exists(),
        "~/.codex should still not exist after skipped sync"
    );
}

#[test]
fn upsert_mcp_server_disabling_app_removes_from_claude_live_config() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    // 模拟 Claude 已安装/已初始化：存在 ~/.claude 目录
    fs::create_dir_all(home.join(".claude")).expect("create ~/.claude dir");

    // 先创建一个启用 Claude 的 MCP 服务器
    let state = support::create_test_state().expect("create test state");
    McpService::upsert_server(
        &state,
        McpServer {
            id: "echo".to_string(),
            name: "echo".to_string(),
            server: json!({
                "type": "stdio",
                "command": "echo"
            }),
            apps: McpApps {
                claude: true,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        },
    )
    .expect("upsert should sync to Claude live config");

    // 确认已写入 ~/.claude.json
    let mcp_path = get_claude_mcp_path();
    let text = fs::read_to_string(&mcp_path).expect("read ~/.claude.json");
    let v: serde_json::Value = serde_json::from_str(&text).expect("parse ~/.claude.json");
    assert!(
        v.pointer("/mcpServers/echo").is_some(),
        "echo should exist in Claude live config after enabling"
    );

    // 再次 upsert：取消勾选 Claude（apps.claude=false），应从 Claude live 配置中移除
    McpService::upsert_server(
        &state,
        McpServer {
            id: "echo".to_string(),
            name: "echo".to_string(),
            server: json!({
                "type": "stdio",
                "command": "echo"
            }),
            apps: McpApps {
                claude: false,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        },
    )
    .expect("upsert disabling app should remove from Claude live config");

    let text = fs::read_to_string(&mcp_path).expect("read ~/.claude.json after disable");
    let v: serde_json::Value = serde_json::from_str(&text).expect("parse ~/.claude.json");
    assert!(
        v.pointer("/mcpServers/echo").is_none(),
        "echo should be removed from Claude live config after disabling"
    );
}

#[test]
fn import_mcp_from_multiple_apps_merges_enabled_flags() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    // 1) Claude: ~/.claude.json
    let mcp_path = get_claude_mcp_path();
    let claude_json = json!({
        "mcpServers": {
            "shared": {
                "type": "stdio",
                "command": "echo"
            }
        }
    });
    fs::write(
        &mcp_path,
        serde_json::to_string_pretty(&claude_json).expect("serialize claude mcp"),
    )
    .expect("seed ~/.claude.json");

    // 2) Codex: ~/.codex/config.toml
    let codex_dir = home.join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    fs::write(
        codex_dir.join("config.toml"),
        r#"[mcp_servers.shared]
type = "stdio"
command = "echo"
"#,
    )
    .expect("seed ~/.codex/config.toml");

    let state = support::create_test_state().expect("create test state");

    McpService::import_from_claude(&state).expect("import from claude");
    McpService::import_from_codex(&state).expect("import from codex");

    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    let entry = servers.get("shared").expect("shared server exists");
    assert!(entry.apps.claude, "shared should enable Claude");
    assert!(entry.apps.codex, "shared should enable Codex");
}

#[test]
fn import_mcp_from_gemini_sse_url_only_is_valid() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    // Gemini MCP 位于 ~/.gemini/settings.json
    let gemini_dir = home.join(".gemini");
    fs::create_dir_all(&gemini_dir).expect("create gemini dir");
    let settings_path = gemini_dir.join("settings.json");

    // Gemini SSE：只包含 url（Gemini 不使用 type 字段）
    let gemini_settings = json!({
        "mcpServers": {
            "sse-server": {
                "url": "https://example.com/sse"
            }
        }
    });
    fs::write(
        &settings_path,
        serde_json::to_string_pretty(&gemini_settings).expect("serialize gemini settings"),
    )
    .expect("seed ~/.gemini/settings.json");

    let state = support::create_test_state().expect("create test state");
    let changed = McpService::import_from_gemini(&state).expect("import from gemini");
    assert!(changed > 0, "should import at least 1 server");

    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    let entry = servers.get("sse-server").expect("sse-server exists");
    assert!(entry.apps.gemini, "imported server should enable Gemini");
    assert_eq!(
        entry.server.get("type").and_then(|v| v.as_str()),
        Some("sse"),
        "Gemini url-only server should be normalized to type=sse in unified structure"
    );
}

#[test]
fn enabling_gemini_mcp_skips_when_gemini_dir_missing() {
    use support::create_test_state;

    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    // 确认 Gemini 配置目录不存在（模拟“未安装/未运行过 Gemini CLI”）
    assert!(
        !home.join(".gemini").exists(),
        "~/.gemini should not exist in fresh test environment"
    );

    let state = create_test_state().expect("create test state");

    // 先插入一个未启用 Gemini 的 MCP 服务器（避免 upsert 触发同步）
    McpService::upsert_server(
        &state,
        McpServer {
            id: "gemini-server".to_string(),
            name: "Gemini Server".to_string(),
            server: json!({
                "type": "sse",
                "url": "https://example.com/sse"
            }),
            apps: McpApps {
                claude: false,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        },
    )
    .expect("insert server without syncing");

    // 启用 Gemini：目录缺失时应跳过写入（不创建 ~/.gemini/settings.json）
    McpService::toggle_app(&state, "gemini-server", AppType::Gemini, true)
        .expect("toggle gemini should succeed even when ~/.gemini is missing");

    assert!(
        !home.join(".gemini").exists(),
        "~/.gemini should still not exist after skipped sync"
    );
}

#[test]
fn enabling_claude_mcp_skips_when_claude_config_absent() {
    use support::create_test_state;

    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    // 确认 Claude 相关目录/文件都不存在（模拟“未安装/未运行过 Claude”）
    assert!(
        !home.join(".claude").exists(),
        "~/.claude should not exist in fresh test environment"
    );
    assert!(
        !home.join(".claude.json").exists(),
        "~/.claude.json should not exist in fresh test environment"
    );

    let state = create_test_state().expect("create test state");

    // 先插入一个未启用 Claude 的 MCP 服务器（避免 upsert 触发同步）
    McpService::upsert_server(
        &state,
        McpServer {
            id: "claude-server".to_string(),
            name: "Claude Server".to_string(),
            server: json!({
                "type": "stdio",
                "command": "echo"
            }),
            apps: McpApps {
                claude: false,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        },
    )
    .expect("insert server without syncing");

    // 启用 Claude：配置缺失时应跳过写入（不创建 ~/.claude.json）
    McpService::toggle_app(&state, "claude-server", AppType::Claude, true)
        .expect("toggle claude should succeed even when ~/.claude is missing");

    assert!(
        !home.join(".claude.json").exists(),
        "~/.claude.json should still not exist after skipped sync"
    );
}

#[test]
fn explicit_default_claude_dir_keeps_default_split_mcp_path() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let claude_dir = home.join(".claude");
    fs::create_dir_all(&claude_dir).expect("create explicit default claude dir");

    update_settings(AppSettings {
        claude_config_dir: Some(claude_dir.to_string_lossy().to_string()),
        ..AppSettings::default()
    })
    .expect("set explicit default claude config dir");

    assert_eq!(
        get_claude_mcp_path(),
        home.join(".claude.json"),
        "explicit default Claude dir should keep Claude Code's split MCP path"
    );

    let state = create_test_state().expect("create test state");
    McpService::upsert_server(
        &state,
        McpServer {
            id: "claude-default".to_string(),
            name: "Claude Default".to_string(),
            server: json!({
                "type": "stdio",
                "command": "echo"
            }),
            apps: McpApps {
                claude: true,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        },
    )
    .expect("sync default Claude MCP");

    assert!(
        home.join(".claude.json").exists(),
        "default split MCP file should be written at home/.claude.json"
    );
    assert!(
        !claude_dir.join(".claude.json").exists(),
        "explicit default dir should not use nested .claude/.claude.json"
    );
}

#[test]
fn custom_claude_dir_writes_mcp_inside_config_dir() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let custom_dir = home.join("profiles").join(".claude");
    fs::create_dir_all(&custom_dir).expect("create custom claude dir");

    update_settings(AppSettings {
        claude_config_dir: Some(custom_dir.to_string_lossy().to_string()),
        ..AppSettings::default()
    })
    .expect("set custom claude config dir");

    let expected_mcp_path = custom_dir.join(".claude.json");
    assert_eq!(
        get_claude_mcp_path(),
        expected_mcp_path,
        "custom Claude dir should keep MCP state inside the config dir"
    );

    let state = create_test_state().expect("create test state");
    McpService::upsert_server(
        &state,
        McpServer {
            id: "claude-custom".to_string(),
            name: "Claude Custom".to_string(),
            server: json!({
                "type": "stdio",
                "command": "echo"
            }),
            apps: McpApps {
                claude: true,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        },
    )
    .expect("sync custom Claude MCP");

    assert!(
        expected_mcp_path.exists(),
        "custom Claude MCP file should be written inside custom dir"
    );
    assert!(
        !home.join("profiles").join(".claude.json").exists(),
        "custom Claude dir should not write sibling .claude.json"
    );
}

#[test]
fn custom_claude_dir_sync_does_not_copy_default_profile() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let home_mcp_path = home.join(".claude.json");
    let default_profile = json!({
        "hasCompletedOnboarding": true,
        "projects": {
            "/home-project": {
                "hasTrustDialogAccepted": true
            }
        },
        "mcpServers": {
            "home-only": {
                "type": "stdio",
                "command": "home-command"
            }
        },
        "profileSentinel": "home-profile"
    });
    let default_profile_text =
        serde_json::to_string_pretty(&default_profile).expect("serialize default profile");
    fs::write(&home_mcp_path, &default_profile_text).expect("seed default Claude profile");

    let custom_dir = home.join("profiles").join("work").join(".claude");
    fs::create_dir_all(&custom_dir).expect("create custom claude dir");
    update_settings(AppSettings {
        claude_config_dir: Some(custom_dir.to_string_lossy().to_string()),
        ..AppSettings::default()
    })
    .expect("set custom claude config dir");

    let expected_mcp_path = custom_dir.join(".claude.json");
    assert_eq!(
        get_claude_mcp_path(),
        expected_mcp_path,
        "custom Claude dir should use nested .claude.json"
    );
    assert!(
        !expected_mcp_path.exists(),
        "custom profile should start without a live MCP file"
    );

    let state = create_test_state().expect("create test state");
    McpService::upsert_server(
        &state,
        McpServer {
            id: "custom-only".to_string(),
            name: "Custom Only".to_string(),
            server: json!({
                "type": "stdio",
                "command": "custom-command"
            }),
            apps: McpApps {
                claude: true,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        },
    )
    .expect("sync custom Claude MCP");

    let text = fs::read_to_string(&expected_mcp_path).expect("read custom Claude MCP");
    let value: serde_json::Value = serde_json::from_str(&text).expect("parse custom Claude MCP");
    let servers = value
        .get("mcpServers")
        .and_then(|v| v.as_object())
        .expect("custom profile should contain mcpServers");
    assert!(
        servers.contains_key("custom-only"),
        "custom profile should contain DB-managed Claude server"
    );
    assert!(
        !servers.contains_key("home-only"),
        "custom profile should not inherit default profile MCP servers"
    );
    assert!(
        value.get("hasCompletedOnboarding").is_none(),
        "custom profile should not inherit onboarding state"
    );
    assert!(
        value.get("projects").is_none(),
        "custom profile should not inherit project trust state"
    );
    assert!(
        value.get("profileSentinel").is_none(),
        "custom profile should not inherit unrelated default profile fields"
    );
    assert_eq!(
        fs::read_to_string(&home_mcp_path).expect("reread default Claude profile"),
        default_profile_text,
        "default Claude profile should remain unchanged"
    );
}

#[test]
fn custom_claude_dir_read_only_mcp_queries_do_not_create_profile() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();
    let home_mcp_path = home.join(".claude.json");
    fs::write(
        &home_mcp_path,
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "home-only": {
                    "type": "stdio",
                    "command": "home-command"
                }
            },
            "profileSentinel": "home-profile"
        }))
        .expect("serialize default profile"),
    )
    .expect("seed default Claude profile");

    let custom_dir = home.join("profiles").join("work").join(".claude");
    fs::create_dir_all(&custom_dir).expect("create custom claude dir");
    update_settings(AppSettings {
        claude_config_dir: Some(custom_dir.to_string_lossy().to_string()),
        ..AppSettings::default()
    })
    .expect("set custom claude config dir");

    let expected_mcp_path = custom_dir.join(".claude.json");
    assert!(
        !expected_mcp_path.exists(),
        "custom profile should start without a live MCP file"
    );

    assert_eq!(
        get_claude_mcp_path(),
        expected_mcp_path,
        "custom Claude dir should resolve MCP state inside the config dir"
    );

    let state = create_test_state().expect("create test state");
    let imported = McpService::import_from_claude(&state).expect("import from Claude");
    assert_eq!(
        imported, 0,
        "missing custom profile should import nothing (not the default profile's servers)"
    );
    assert!(
        state
            .db
            .get_all_mcp_servers()
            .expect("get all mcp servers")
            .is_empty(),
        "default profile servers must not leak into the custom profile import"
    );
    assert!(
        !expected_mcp_path.exists(),
        "read-only MCP queries should not copy or create the custom profile"
    );
}

#[test]
fn sync_all_enabled_removes_known_disabled_but_preserves_unknown_live_entries() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();

    let mcp_path = get_claude_mcp_path();
    fs::write(
        &mcp_path,
        serde_json::to_string_pretty(&json!({
            "mcpServers": {
                "managed-disabled": {
                    "type": "stdio",
                    "command": "echo"
                },
                "external-only": {
                    "type": "stdio",
                    "command": "external"
                }
            }
        }))
        .expect("serialize claude mcp"),
    )
    .expect("seed claude mcp");

    let state = create_test_state().expect("create test state");

    state
        .db
        .save_mcp_server(&McpServer {
            id: "managed-disabled".to_string(),
            name: "Managed Disabled".to_string(),
            server: json!({
                "type": "stdio",
                "command": "echo"
            }),
            apps: McpApps {
                claude: false,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        })
        .expect("save disabled server");
    state
        .db
        .save_mcp_server(&McpServer {
            id: "managed-enabled".to_string(),
            name: "Managed Enabled".to_string(),
            server: json!({
                "type": "stdio",
                "command": "managed"
            }),
            apps: McpApps {
                claude: true,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        })
        .expect("save enabled server");

    McpService::sync_all_enabled(&state).expect("reconcile mcp");

    let text = fs::read_to_string(&mcp_path).expect("read claude mcp");
    let value: serde_json::Value = serde_json::from_str(&text).expect("parse claude mcp");
    let servers = value
        .get("mcpServers")
        .and_then(|entry| entry.as_object())
        .expect("mcpServers object");

    assert!(
        !servers.contains_key("managed-disabled"),
        "DB-known disabled server should be removed from live config"
    );
    assert!(
        servers.contains_key("managed-enabled"),
        "DB-known enabled server should be present in live config"
    );
    assert!(
        servers.contains_key("external-only"),
        "live entries unknown to DB should be preserved"
    );
}

#[test]
fn gemini_sync_preserves_native_timeout_and_injects_no_default() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let gemini_dir = home.join(".gemini");
    fs::create_dir_all(&gemini_dir).expect("create gemini dir");
    let settings_path = gemini_dir.join("settings.json");
    fs::write(
        &settings_path,
        serde_json::to_string_pretty(&json!({
            "theme": "x",
            "mcpServers": {
                "ext": { "command": "a", "timeout": 300000 }
            }
        }))
        .expect("serialize gemini settings"),
    )
    .expect("seed ~/.gemini/settings.json");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_mcp_server(&McpServer {
            id: "managed".to_string(),
            name: "Managed".to_string(),
            server: json!({ "type": "stdio", "command": "managed" }),
            apps: McpApps {
                claude: false,
                codex: false,
                gemini: true,
                grokbuild: false,
                opencode: false,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        })
        .expect("save gemini server");

    McpService::sync_all_enabled(&state).expect("sync all enabled");

    let text = fs::read_to_string(&settings_path).expect("read gemini settings");
    let value: serde_json::Value = serde_json::from_str(&text).expect("parse gemini settings");
    assert_eq!(value["theme"], json!("x"), "non-MCP settings must be kept");

    let servers = value["mcpServers"].as_object().expect("mcpServers object");
    assert_eq!(
        servers["ext"]["timeout"],
        json!(300000),
        "unmanaged entry keeps its native Gemini timeout"
    );
    let managed = servers.get("managed").expect("managed server projected");
    assert_eq!(managed["command"], json!("managed"));
    assert!(
        managed.get("timeout").is_none(),
        "no default timeout should be injected: {managed}"
    );
}

#[test]
fn opencode_sync_preserves_user_owned_fields_on_managed_server() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    let opencode_dir = home.join(".config").join("opencode");
    fs::create_dir_all(&opencode_dir).expect("create opencode dir");
    let config_path = opencode_dir.join("opencode.json");
    fs::write(
        &config_path,
        serde_json::to_string_pretty(&json!({
            "$schema": "https://opencode.ai/config.json",
            "mcp": {
                "srv": {
                    "type": "remote",
                    "url": "https://old.example.com/mcp",
                    "enabled": false,
                    "timeout": 9000,
                    "oauth": { "clientId": "c" }
                },
                "ext": {
                    "type": "remote",
                    "url": "https://ext.example.com/mcp",
                    "enabled": false,
                    "timeout": 7000,
                    "oauth": { "clientId": "e" }
                }
            }
        }))
        .expect("serialize opencode config"),
    )
    .expect("seed opencode.json");

    let state = create_test_state().expect("create test state");
    state
        .db
        .save_mcp_server(&McpServer {
            id: "srv".to_string(),
            name: "Server".to_string(),
            server: json!({ "type": "sse", "url": "https://new.example.com/mcp" }),
            apps: McpApps {
                claude: false,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: true,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        })
        .expect("save opencode server");
    state
        .db
        .save_mcp_server(&McpServer {
            id: "fresh".to_string(),
            name: "Fresh".to_string(),
            server: json!({ "type": "stdio", "command": "fresh-cmd" }),
            apps: McpApps {
                claude: false,
                codex: false,
                gemini: false,
                grokbuild: false,
                opencode: true,
                hermes: false,
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        })
        .expect("save fresh opencode server");

    McpService::sync_enabled_for_app(&state, &AppType::OpenCode).expect("sync opencode");

    let text = fs::read_to_string(&config_path).expect("read opencode config");
    let value: serde_json::Value = serde_json::from_str(&text).expect("parse opencode config");
    assert_eq!(
        value["mcp"]["srv"],
        json!({
            "type": "remote",
            "url": "https://new.example.com/mcp",
            "enabled": false,
            "timeout": 9000,
            "oauth": { "clientId": "c" }
        })
    );
    assert_eq!(
        value["mcp"]["fresh"],
        json!({ "type": "local", "command": ["fresh-cmd"], "enabled": true }),
        "a server new to opencode.json gets enabled:true and no timeout/oauth"
    );
    assert_eq!(
        value["mcp"]["ext"]["oauth"],
        json!({ "clientId": "e" }),
        "unmanaged live entries are left alone"
    );

    McpService::import_from_opencode(&state).expect("import from opencode");

    let stored = state.db.get_all_mcp_servers().expect("get all mcp servers");
    assert_eq!(
        stored["srv"].server,
        json!({ "type": "sse", "url": "https://new.example.com/mcp" }),
        "unified spec in DB must not gain OpenCode-only fields"
    );
    assert_eq!(
        stored["ext"].server,
        json!({ "type": "sse", "url": "https://ext.example.com/mcp" }),
        "imported unified spec must not carry enabled/timeout/oauth"
    );
}

fn object_keys(value: &serde_json::Value) -> Vec<String> {
    value.as_object().expect("object").keys().cloned().collect()
}

fn live_mcp_server_ids(path: &std::path::Path) -> Vec<String> {
    let value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(path).expect("read live file"))
            .expect("parse live file");
    object_keys(&value["mcpServers"])
}

/// Bytes plus inode: atomic_write always renames a fresh inode into place, so an
/// unchanged inode proves the file was not rewritten.
fn file_snapshot(path: &std::path::Path) -> (Vec<u8>, Option<u64>) {
    #[cfg(unix)]
    let ino = {
        use std::os::unix::fs::MetadataExt;
        Some(fs::metadata(path).expect("metadata").ino())
    };
    #[cfg(not(unix))]
    let ino = None;
    (fs::read(path).expect("read file"), ino)
}

#[test]
fn claude_and_gemini_mcp_projection_keeps_order_and_skips_noop_writes() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    fs::create_dir_all(home.join(".claude")).expect("create ~/.claude dir");
    let gemini_dir = home.join(".gemini");
    fs::create_dir_all(&gemini_dir).expect("create ~/.gemini dir");

    let manual = json!({ "command": "npx", "enabled": true, "description": "x" });
    let claude_path = get_claude_mcp_path();
    fs::write(
        &claude_path,
        serde_json::to_string_pretty(&json!({
            "numStartups": 1,
            "mcpServers": { "manual": manual.clone() },
            "projects": {}
        }))
        .unwrap(),
    )
    .expect("seed ~/.claude.json");
    let gemini_path = gemini_dir.join("settings.json");
    fs::write(
        &gemini_path,
        serde_json::to_string_pretty(&json!({
            "theme": "dark",
            "mcpServers": { "manual": manual.clone() }
        }))
        .unwrap(),
    )
    .expect("seed ~/.gemini/settings.json");

    let state = create_test_state().expect("create test state");
    let apps = McpApps {
        claude: true,
        gemini: true,
        ..McpApps::default()
    };
    let spec =
        |id: &str| json!({ "type": "stdio", "command": format!("{id}-cmd"), "args": ["--x"] });
    for id in ["zulu", "alpha", "mike"] {
        McpService::upsert_server(&state, test_mcp_server(id, spec(id), apps.clone()))
            .expect("upsert server");
    }
    for path in [&claude_path, &gemini_path] {
        assert_eq!(
            live_mcp_server_ids(path),
            ["manual", "zulu", "alpha", "mike"]
        );
    }

    for app in [AppType::Claude, AppType::Gemini] {
        McpService::toggle_app(&state, "alpha", app, false).expect("toggle off");
    }
    for path in [&claude_path, &gemini_path] {
        assert_eq!(live_mcp_server_ids(path), ["manual", "zulu", "mike"]);
    }

    for app in [AppType::Claude, AppType::Gemini] {
        McpService::toggle_app(&state, "alpha", app, true).expect("toggle on");
    }
    for path in [&claude_path, &gemini_path] {
        assert_eq!(
            live_mcp_server_ids(path),
            ["manual", "zulu", "mike", "alpha"]
        );
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(
            value["mcpServers"]["manual"], manual,
            "hand-written entries are never re-normalised"
        );
    }

    // Re-syncing an unchanged server and removing an absent one rewrite neither file.
    let claude_before = file_snapshot(&claude_path);
    let gemini_before = file_snapshot(&gemini_path);
    McpService::upsert_server(&state, test_mcp_server("zulu", spec("zulu"), apps.clone()))
        .expect("re-upsert unchanged server");
    cc_switch_lib::remove_server_from_claude("absent").expect("remove absent from claude");
    cc_switch_lib::remove_server_from_gemini("absent").expect("remove absent from gemini");
    assert_eq!(file_snapshot(&claude_path), claude_before);
    assert_eq!(file_snapshot(&gemini_path), gemini_before);
}

// ============================================================================
// Pasted JSON batch import
// ============================================================================

fn claude_only() -> McpApps {
    McpApps {
        claude: true,
        ..McpApps::default()
    }
}

fn read_claude_mcp_servers() -> serde_json::Value {
    let text = fs::read_to_string(get_claude_mcp_path()).expect("read ~/.claude.json");
    let value: serde_json::Value = serde_json::from_str(&text).expect("parse ~/.claude.json");
    value["mcpServers"].clone()
}

#[test]
fn import_mcp_json_block_creates_servers_and_syncs_live_configs() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let home = ensure_test_home();

    fs::write(get_claude_mcp_path(), "{}").expect("seed ~/.claude.json");
    let codex_config = seed_codex_config(home, "");
    let state = create_test_state().expect("create test state");

    let text = r#"{
        "mcpServers": {
            "fetch": { "command": "uvx", "args": ["mcp-server-fetch"] },
            "remote": { "type": "http", "url": "https://mcp.example.com/mcp" }
        }
    }"#;
    let apps = McpApps {
        claude: true,
        codex: true,
        ..McpApps::default()
    };
    let result = McpService::import_from_json_text(&state, text, &apps).expect("import json block");

    assert_eq!(result.imported_count, 2);
    assert_eq!(result.imported_ids, vec!["fetch", "remote"]);
    assert!(result.failed.is_empty(), "{:?}", result.failed);

    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    for id in ["fetch", "remote"] {
        let server = servers.get(id).expect("server saved");
        assert!(server.apps.claude && server.apps.codex, "{id} apps");
        assert!(!server.apps.gemini, "{id} must not enable unselected apps");
        assert_eq!(server.tags, vec!["imported".to_string()]);
    }

    let claude = read_claude_mcp_servers();
    assert_eq!(
        claude["fetch"],
        json!({ "command": "uvx", "args": ["mcp-server-fetch"] })
    );
    assert_eq!(
        claude["remote"]["url"],
        json!("https://mcp.example.com/mcp")
    );

    let codex_text = fs::read_to_string(codex_config).expect("read codex config");
    assert!(codex_text.contains("fetch"), "{codex_text}");
    assert!(codex_text.contains("remote"), "{codex_text}");
}

#[test]
fn import_mcp_json_accepts_bare_map_and_fragment() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();
    let state = create_test_state().expect("create test state");

    let bare = r#"{"a": {"command": "npx"}, "b": {"type": "sse", "url": "https://x/sse"}}"#;
    let result = McpService::import_from_json_text(&state, bare, &claude_only()).expect("bare map");
    assert_eq!(result.imported_ids, vec!["a", "b"]);

    let fragment = r#""c": {"command": "uvx", "args": ["c"]},"#;
    let result =
        McpService::import_from_json_text(&state, fragment, &claude_only()).expect("fragment");
    assert_eq!(result.imported_ids, vec!["c"]);

    let servers = state.db.get_all_mcp_servers().expect("get all mcp servers");
    assert_eq!(servers.len(), 3);
    assert_eq!(
        servers["c"].server,
        json!({"command": "uvx", "args": ["c"]})
    );
}

#[test]
fn import_mcp_json_existing_id_keeps_spec_and_merges_apps() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();
    let state = create_test_state().expect("create test state");

    let original = McpServer {
        description: Some("mine".to_string()),
        tags: vec!["custom".to_string()],
        ..test_mcp_server(
            "fetch",
            json!({ "command": "original-cmd" }),
            McpApps {
                gemini: true,
                ..McpApps::default()
            },
        )
    };
    state.db.save_mcp_server(&original).expect("seed server");

    let text = r#"{"mcpServers": {"fetch": {"command": "replacement-cmd"}}}"#;
    let apps = McpApps {
        claude: true,
        codex: true,
        ..McpApps::default()
    };
    let result = McpService::import_from_json_text(&state, text, &apps).expect("import existing");
    assert_eq!(result.imported_ids, vec!["fetch"]);

    let stored = &state.db.get_all_mcp_servers().expect("get servers")["fetch"];
    assert_eq!(stored.server, json!({ "command": "original-cmd" }));
    assert_eq!(stored.description.as_deref(), Some("mine"));
    assert_eq!(stored.tags, vec!["custom".to_string()]);
    assert!(stored.apps.gemini && stored.apps.claude && stored.apps.codex);
}

#[test]
fn import_mcp_json_reports_invalid_new_spec_and_imports_valid_sibling() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();
    fs::write(get_claude_mcp_path(), "{}").expect("seed ~/.claude.json");
    let state = create_test_state().expect("create test state");

    let text = r#"{"mcpServers": {
        "good": {"command": "uvx"},
        "no-command": {"type": "stdio", "args": ["x"]},
        "no-url": {"type": "http"}
    }}"#;
    let result = McpService::import_from_json_text(&state, text, &claude_only())
        .expect("import with failures");

    assert_eq!(result.imported_ids, vec!["good"]);
    let failed: Vec<&str> = result.failed.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(failed, vec!["no-command", "no-url"]);
    assert!(result.failed.iter().all(|f| !f.error.is_empty()));

    let servers = state.db.get_all_mcp_servers().expect("get servers");
    assert!(servers.contains_key("good"));
    assert!(!servers.contains_key("no-command"));
    assert!(!servers.contains_key("no-url"));

    let claude = read_claude_mcp_servers();
    assert!(claude.get("good").is_some());
    assert!(claude.get("no-command").is_none());
    assert!(claude.get("no-url").is_none());
}

#[test]
fn import_mcp_json_rejects_empty_oversized_too_many_and_non_server_input() {
    let _guard = test_mutex().lock().expect("acquire test mutex");
    reset_test_fs();
    let _home = ensure_test_home();
    let state = create_test_state().expect("create test state");

    let oversized = format!(
        r#"{{"mcpServers": {{"a": {{"command": "x", "pad": "{}"}}}}}}"#,
        "x".repeat(256 * 1024)
    );
    let too_many = json!({
        "mcpServers": (0..101)
            .map(|i| (format!("s{i}"), json!({ "command": "x" })))
            .collect::<serde_json::Map<_, _>>()
    })
    .to_string();

    for text in [
        "",
        "  \n ",
        oversized.as_str(),
        too_many.as_str(),
        "not json",
        r#"{"command": "npx"}"#,
        r#"{"mcpServers": {}}"#,
    ] {
        let err = McpService::import_from_json_text(&state, text, &claude_only())
            .expect_err("input must be rejected");
        assert!(
            matches!(err, AppError::InvalidInput(_)),
            "unexpected error: {err:?}"
        );
    }

    assert!(
        state
            .db
            .get_all_mcp_servers()
            .expect("get servers")
            .is_empty(),
        "rejected input must not save anything"
    );
}
