use std::collections::HashMap;
use std::fs;

use serde_json::json;

use cc_switch_lib::{
    get_claude_mcp_path, get_claude_settings_path, import_default_config_test_hook,
    update_settings, AppError, AppSettings, AppType, McpApps, McpServer, McpService,
    MultiAppConfig,
};

#[path = "support.rs"]
mod support;
use support::{
    create_test_state, create_test_state_with_config, ensure_test_home, lock_test_mutex,
    reset_test_fs,
};

#[test]
fn import_default_config_claude_persists_provider() {
    let _guard = lock_test_mutex();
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

    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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

#[test]
fn import_mcp_from_claude_does_not_sync_existing_codex_enabled_server() {
    let _guard = lock_test_mutex();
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

    let _guard = lock_test_mutex();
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

    let _guard = lock_test_mutex();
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
fn set_mcp_enabled_for_codex_writes_live_config() {
    let _guard = lock_test_mutex();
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

    // v3.7.0: 使用 toggle_app 替代 set_enabled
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

    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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

    let _guard = lock_test_mutex();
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

    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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
    let _guard = lock_test_mutex();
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

    let state = create_test_state().expect("create test state");
    let imported = McpService::import_from_claude(&state).expect("import from Claude");
    assert_eq!(imported, 0, "missing custom profile should import nothing");
    assert!(
        !expected_mcp_path.exists(),
        "read-only MCP queries should not copy or create the custom profile"
    );
}

#[test]
fn sync_all_enabled_removes_known_disabled_but_preserves_unknown_live_entries() {
    let _guard = lock_test_mutex();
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

/// One unknown-type entry must not abort the rest of the Codex table, and the
/// skipped entry is reported with its reason instead of only being logged.
#[test]
fn codex_import_skips_only_the_unknown_type_entry_and_reports_it() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();

    let codex_dir = home.join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    // Keys iterate alphabetically: the bad entry comes first.
    fs::write(
        codex_dir.join("config.toml"),
        r#"[mcp_servers.aaa_bad]
type = "carrier-pigeon"
command = "coo"

[mcp_servers.bbb_stdio]
command = "echo"

[mcp_servers.ccc_remote]
url = "https://h/mcp"

[mcp_servers.ddd_streamable]
type = "streamable_http"
url = "https://s/mcp"
"#,
    )
    .expect("seed codex config");

    let state = create_test_state().expect("create test state");
    let report = McpService::import_from_all_apps_with_report(&state);

    assert_eq!(report.imported, 3, "{report:?}");
    assert_eq!(report.skipped.len(), 1, "{report:?}");
    assert_eq!(report.skipped[0].app, "codex");
    assert_eq!(report.skipped[0].id, "aaa_bad");
    assert!(report.skipped[0].reason.contains("carrier-pigeon"));
    assert!(report.failed_apps.is_empty());

    let servers = state.db.get_all_mcp_servers().expect("servers");
    assert!(!servers.contains_key("aaa_bad"));
    assert_eq!(servers["bbb_stdio"].server["type"], "stdio");
    assert_eq!(servers["ccc_remote"].server["type"], "http");
    assert_eq!(servers["ddd_streamable"].server["type"], "http");
}

/// Hermes `url:` and OpenCode `type: remote` servers are Streamable HTTP, so they
/// must import as `http` and reach Gemini as `httpUrl`, not as legacy SSE `url`.
#[test]
fn hermes_and_opencode_remote_servers_import_as_http_and_project_to_gemini_http_url() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();

    let hermes_dir = home.join(".hermes");
    let _ = fs::remove_dir_all(&hermes_dir);
    fs::create_dir_all(&hermes_dir).expect("create hermes dir");
    fs::write(
        hermes_dir.join("config.yaml"),
        "mcp_servers:\n  hermes_remote:\n    url: https://hermes.example/mcp\n",
    )
    .expect("seed hermes config");

    let opencode_dir = home.join(".config").join("opencode");
    fs::create_dir_all(&opencode_dir).expect("create opencode dir");
    fs::write(
        opencode_dir.join("opencode.json"),
        r#"{ "mcp": { "oc_remote": { "type": "remote", "url": "https://oc.example/mcp" } } }"#,
    )
    .expect("seed opencode config");

    fs::create_dir_all(home.join(".gemini")).expect("create gemini dir");

    let state = create_test_state().expect("create test state");
    let report = McpService::import_from_all_apps_with_report(&state);
    assert!(report.failed_apps.is_empty(), "{report:?}");

    let servers = state.db.get_all_mcp_servers().expect("servers");
    for id in ["hermes_remote", "oc_remote"] {
        assert_eq!(servers[id].server["type"], "http", "{id}");
        McpService::toggle_app(&state, id, AppType::Gemini, true).expect("enable gemini");
    }

    let gemini: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(home.join(".gemini").join("settings.json")).expect("read gemini"),
    )
    .expect("parse gemini");
    assert_eq!(
        gemini["mcpServers"]["hermes_remote"]["httpUrl"],
        "https://hermes.example/mcp"
    );
    assert_eq!(
        gemini["mcpServers"]["oc_remote"]["httpUrl"],
        "https://oc.example/mcp"
    );
    assert!(gemini["mcpServers"]["oc_remote"].get("url").is_none());

    let _ = fs::remove_dir_all(&hermes_dir);
}

fn three_app_server(id: &str, command: &str) -> McpServer {
    McpServer {
        id: id.into(),
        name: id.into(),
        server: json!({ "type": "stdio", "command": command }),
        apps: McpApps {
            claude: true,
            gemini: true,
            opencode: true,
            ..Default::default()
        },
        description: None,
        homepage: None,
        docs: None,
        tags: Vec::new(),
    }
}

fn seed_claude_gemini_opencode_dirs(home: &std::path::Path) {
    fs::write(get_claude_mcp_path(), "{}").expect("seed ~/.claude.json");
    fs::create_dir_all(home.join(".gemini")).expect("create gemini dir");
    fs::create_dir_all(home.join(".config").join("opencode")).expect("create opencode dir");
}

fn read_json(path: &std::path::Path) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(path).expect("read json")).expect("parse json")
}

/// A broken Gemini file must not leave the other apps running a deleted server, nor
/// make the server vanish from CC Switch before every app was cleaned.
#[test]
fn delete_server_is_best_effort_per_app_and_keeps_row_for_failed_apps() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    seed_claude_gemini_opencode_dirs(home);

    let state = create_test_state().expect("create test state");
    McpService::upsert_server(&state, three_app_server("fs", "echo")).expect("seed server");

    let gemini_path = home.join(".gemini").join("settings.json");
    let opencode_path = home.join(".config").join("opencode").join("opencode.json");
    assert!(read_json(&opencode_path)["mcp"].get("fs").is_some());
    fs::write(&gemini_path, "{ broken").expect("break gemini settings");

    let err = McpService::delete_server(&state, "fs").expect_err("gemini failure surfaces");
    let message = err.to_string();
    assert!(message.contains("gemini"), "{message}");
    assert!(!message.contains("claude:"), "{message}");
    assert!(!message.contains("opencode:"), "{message}");

    assert!(read_json(&get_claude_mcp_path())["mcpServers"]
        .get("fs")
        .is_none());
    assert!(read_json(&opencode_path)["mcp"].get("fs").is_none());

    let servers = state.db.get_all_mcp_servers().expect("servers");
    let row = servers.get("fs").expect("row kept for retry");
    assert_eq!(
        row.apps,
        McpApps {
            gemini: true,
            ..Default::default()
        }
    );

    // After the Gemini file is fixed, deleting again finishes the job.
    fs::write(
        &gemini_path,
        r#"{ "mcpServers": { "fs": { "command": "echo" }, "keep": { "command": "k" } } }"#,
    )
    .expect("fix gemini settings");
    assert!(McpService::delete_server(&state, "fs").expect("delete again"));
    let gemini = read_json(&gemini_path);
    assert!(gemini["mcpServers"].get("fs").is_none());
    assert!(gemini["mcpServers"].get("keep").is_some());
    assert!(!state
        .db
        .get_all_mcp_servers()
        .expect("servers")
        .contains_key("fs"));
}

/// Editing a server (e.g. rotating a secret) must reach every healthy app even if one
/// app's live file is broken; the error names only the broken app.
#[test]
fn upsert_server_writes_other_apps_when_one_app_fails() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    seed_claude_gemini_opencode_dirs(home);

    let state = create_test_state().expect("create test state");
    McpService::upsert_server(&state, three_app_server("gh", "old-cmd")).expect("seed server");

    let gemini_path = home.join(".gemini").join("settings.json");
    fs::write(&gemini_path, "{ broken").expect("break gemini settings");

    let err = McpService::upsert_server(&state, three_app_server("gh", "new-cmd"))
        .expect_err("gemini failure surfaces");
    let message = err.to_string();
    assert!(message.contains("gemini"), "{message}");
    assert!(!message.contains("claude:"), "{message}");
    assert!(!message.contains("opencode:"), "{message}");

    assert_eq!(
        read_json(&get_claude_mcp_path())["mcpServers"]["gh"]["command"],
        "new-cmd"
    );
    let opencode = read_json(&home.join(".config").join("opencode").join("opencode.json"));
    assert_eq!(opencode["mcp"]["gh"]["command"][0], "new-cmd");
    assert_eq!(fs::read_to_string(&gemini_path).unwrap(), "{ broken");
}

fn seed_hermes_config(home: &std::path::Path, yaml: &str) -> std::path::PathBuf {
    let hermes_dir = home.join(".hermes");
    let _ = fs::remove_dir_all(&hermes_dir);
    fs::create_dir_all(&hermes_dir).expect("create hermes dir");
    let path = hermes_dir.join("config.yaml");
    fs::write(&path, yaml).expect("seed hermes config");
    path
}

fn read_yaml_servers(path: &std::path::Path) -> serde_json::Value {
    let yaml: serde_norway::Value =
        serde_norway::from_str(&fs::read_to_string(path).expect("read yaml")).expect("parse yaml");
    serde_json::to_value(&yaml["mcp_servers"]).expect("yaml to json")
}

/// OpenCode-specific keys (timeout, oauth) belong to the live file and must survive
/// CC Switch rewriting the entry.
#[test]
fn opencode_sync_keeps_timeout_and_oauth() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();

    let opencode_dir = home.join(".config").join("opencode");
    fs::create_dir_all(&opencode_dir).expect("create opencode dir");
    let path = opencode_dir.join("opencode.json");
    fs::write(
        &path,
        r#"{ "mcp": { "remote": {
            "type": "remote", "url": "https://old/mcp", "enabled": true,
            "timeout": 9000, "oauth": { "clientId": "abc" }
        } } }"#,
    )
    .expect("seed opencode config");

    let state = create_test_state().expect("create test state");
    McpService::import_from_opencode(&state).expect("import");
    let mut server = state.db.get_all_mcp_servers().expect("servers")["remote"].clone();
    server.server["url"] = json!("https://new/mcp");
    McpService::upsert_server(&state, server).expect("sync");

    let entry = read_json(&path)["mcp"]["remote"].clone();
    assert_eq!(entry["url"], "https://new/mcp");
    assert_eq!(entry["timeout"], 9000);
    assert_eq!(entry["oauth"]["clientId"], "abc");
    assert_eq!(entry["enabled"], true);
}

/// A server the user turned off in OpenCode or Hermes imports as disabled, and the
/// next projection keeps the entry (and its other keys) instead of re-enabling or
/// deleting it.
#[test]
fn disabled_opencode_and_hermes_entries_import_disabled_and_stay_in_place() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();

    let opencode_dir = home.join(".config").join("opencode");
    fs::create_dir_all(&opencode_dir).expect("create opencode dir");
    let opencode_path = opencode_dir.join("opencode.json");
    fs::write(
        &opencode_path,
        r#"{ "mcp": { "oc_off": {
            "type": "local", "command": ["node", "a.js"], "enabled": false, "timeout": 7000
        } } }"#,
    )
    .expect("seed opencode config");
    let hermes_path = seed_hermes_config(
        home,
        "mcp_servers:\n  hermes_off:\n    url: https://h/mcp\n    enabled: false\n    auth: oauth\n    timeout: 120\n",
    );

    let state = create_test_state().expect("create test state");
    let report = McpService::import_from_all_apps_with_report(&state);
    assert!(report.failed_apps.is_empty(), "{report:?}");

    let servers = state.db.get_all_mcp_servers().expect("servers");
    assert!(!servers["oc_off"].apps.opencode);
    assert!(!servers["hermes_off"].apps.hermes);

    McpService::sync_all_enabled(&state).expect("project");

    let oc = read_json(&opencode_path)["mcp"]["oc_off"].clone();
    assert_eq!(oc["enabled"], false);
    assert_eq!(oc["timeout"], 7000);
    assert_eq!(oc["command"][0], "node");
    let hermes = read_yaml_servers(&hermes_path)["hermes_off"].clone();
    assert_eq!(hermes["enabled"], false);
    assert_eq!(hermes["auth"], "oauth");
    assert_eq!(hermes["timeout"], 120);
    assert_eq!(hermes["url"], "https://h/mcp");

    // Deleting the server still removes the (disabled) live entries.
    McpService::delete_server(&state, "oc_off").expect("delete oc_off");
    McpService::delete_server(&state, "hermes_off").expect("delete hermes_off");
    assert!(read_json(&opencode_path)["mcp"].get("oc_off").is_none());
    assert!(read_yaml_servers(&hermes_path).get("hermes_off").is_none());

    let _ = fs::remove_dir_all(home.join(".hermes"));
}

/// Toggling a Hermes server off and on must not lose its auth, tools or timeout.
#[test]
fn hermes_toggle_off_and_on_keeps_extra_fields() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();

    let hermes_path = seed_hermes_config(
        home,
        "mcp_servers:\n  gh:\n    url: https://gh/mcp\n    enabled: true\n    auth: oauth\n    timeout: 90\n    tools:\n      include: [search]\n",
    );

    let state = create_test_state().expect("create test state");
    McpService::import_from_hermes(&state).expect("import");
    assert!(
        state.db.get_all_mcp_servers().expect("servers")["gh"]
            .apps
            .hermes
    );

    McpService::toggle_app(&state, "gh", AppType::Hermes, false).expect("toggle off");
    let entry = read_yaml_servers(&hermes_path)["gh"].clone();
    assert_eq!(entry["enabled"], false);
    assert_eq!(entry["auth"], "oauth");

    McpService::toggle_app(&state, "gh", AppType::Hermes, true).expect("toggle on");
    let entry = read_yaml_servers(&hermes_path)["gh"].clone();
    assert_eq!(entry["enabled"], true);
    assert_eq!(entry["auth"], "oauth");
    assert_eq!(entry["timeout"], 90);
    assert_eq!(entry["tools"]["include"][0], "search");
    assert_eq!(entry["url"], "https://gh/mcp");

    let _ = fs::remove_dir_all(home.join(".hermes"));
}

/// Same id, different definitions in Claude and Gemini: the Gemini entry must not
/// be replaced by Claude's definition on the next projection, and the conflict is
/// reported.
#[test]
fn import_conflict_keeps_gemini_entry_and_is_reported() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();

    fs::write(
        get_claude_mcp_path(),
        r#"{ "mcpServers": { "filesystem": { "type": "stdio", "command": "npx", "args": ["fs", "/work/a"] } } }"#,
    )
    .expect("seed claude");
    let gemini_dir = home.join(".gemini");
    fs::create_dir_all(&gemini_dir).expect("create gemini dir");
    let gemini_path = gemini_dir.join("settings.json");
    fs::write(
        &gemini_path,
        r#"{ "mcpServers": { "filesystem": { "command": "npx", "args": ["fs", "/work/b"], "timeout": 300000 } } }"#,
    )
    .expect("seed gemini");

    let state = create_test_state().expect("create test state");
    let report = McpService::import_from_all_apps_with_report(&state);
    assert_eq!(report.conflicts.len(), 1, "{report:?}");
    assert_eq!(report.conflicts[0].app, "gemini");
    assert_eq!(report.conflicts[0].id, "filesystem");

    let server = state.db.get_all_mcp_servers().expect("servers")["filesystem"].clone();
    assert!(server.apps.claude);
    assert!(!server.apps.gemini);

    McpService::sync_all_enabled(&state).expect("sync all");
    let gemini = read_json(&gemini_path);
    assert_eq!(
        gemini["mcpServers"]["filesystem"],
        json!({ "command": "npx", "args": ["fs", "/work/b"], "timeout": 300000 })
    );
}

fn codex_server(id: &str, command: &str) -> McpServer {
    McpServer {
        id: id.into(),
        name: id.into(),
        server: json!({ "type": "stdio", "command": command }),
        apps: McpApps {
            codex: true,
            ..Default::default()
        },
        description: None,
        homepage: None,
        docs: None,
        tags: Vec::new(),
    }
}

fn seed_codex_config(home: &std::path::Path, text: &str) -> std::path::PathBuf {
    let codex_dir = home.join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    let path = codex_dir.join("config.toml");
    fs::write(&path, text).expect("seed config.toml");
    path
}

/// Formerly covered through the removed legacy `sync_enabled_to_codex`: writing an MCP
/// server through McpService must keep comments, top-level keys and unrelated tables.
#[test]
fn codex_mcp_upsert_preserves_comments_and_non_mcp_content() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    let path = seed_codex_config(
        home,
        r#"# top-comment
title = "keep-me"

[profile]
# profile-comment
mode = "dev"
"#,
    );

    let state = create_test_state().expect("create test state");
    McpService::upsert_server(&state, codex_server("echo", "echo")).expect("upsert server");

    let text = fs::read_to_string(&path).expect("read config.toml");
    assert!(text.contains("# top-comment"), "{text}");
    assert!(text.contains("# profile-comment"), "{text}");
    assert!(text.contains("title = \"keep-me\""), "{text}");
    assert!(text.contains("[profile]"), "{text}");
    assert!(text.contains("[mcp_servers.echo]"), "{text}");
    assert!(text.contains("command = \"echo\""), "{text}");
    assert!(!text.contains("[mcp.servers]"), "{text}");

    McpService::toggle_app(&state, "echo", AppType::Codex, false).expect("disable codex");
    let text = fs::read_to_string(&path).expect("reread config.toml");
    assert!(!text.contains("mcp_servers.echo"), "{text}");
    assert!(text.contains("# top-comment"), "{text}");
    assert!(text.contains("title = \"keep-me\""), "{text}");
}

#[test]
fn codex_mcp_upsert_migrates_erroneous_mcp_dot_servers_table() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    let path = seed_codex_config(
        home,
        r#"[mcp]
other = "keep"

[mcp.servers.stale]
command = "old"
"#,
    );

    let state = create_test_state().expect("create test state");
    McpService::upsert_server(&state, codex_server("echo", "echo")).expect("upsert server");

    let text = fs::read_to_string(&path).expect("read config.toml");
    assert!(text.contains("[mcp_servers.echo]"), "{text}");
    assert!(!text.contains("[mcp.servers"), "{text}");
    assert!(text.contains("other = \"keep\""), "{text}");
}

#[test]
fn codex_mcp_upsert_leaves_invalid_toml_untouched_and_reports_codex() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    let path = seed_codex_config(home, "invalid = [");

    let state = create_test_state().expect("create test state");
    let err = McpService::upsert_server(&state, codex_server("broken", "echo"))
        .expect_err("invalid TOML must surface");
    assert!(err.to_string().contains("codex"), "{err}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "invalid = [");
}

fn mcp_server(id: &str, spec: serde_json::Value, apps: McpApps) -> McpServer {
    McpServer {
        id: id.to_string(),
        name: id.to_string(),
        server: spec,
        apps,
        description: None,
        homepage: None,
        docs: None,
        tags: Vec::new(),
    }
}

fn apps(claude: bool, codex: bool) -> McpApps {
    McpApps {
        claude,
        codex,
        gemini: false,
        grokbuild: false,
        opencode: false,
        hermes: false,
    }
}

/// CCS-136: a Cursor/VS Code-style `{ "url": ... }` spec is stored as http and
/// never reaches an app as an empty stdio command.
#[test]
fn upsert_url_only_spec_is_stored_as_http() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    fs::create_dir_all(home.join(".claude")).expect("create ~/.claude");
    let codex_dir = home.join(".codex");
    fs::create_dir_all(&codex_dir).expect("create codex dir");
    fs::write(codex_dir.join("config.toml"), "").expect("seed codex config");

    let state = create_test_state().expect("create test state");
    McpService::upsert_server(
        &state,
        mcp_server(
            "remote",
            json!({ "url": "https://example.com/mcp" }),
            apps(true, true),
        ),
    )
    .expect("url-only spec is valid");

    let saved = state.db.get_all_mcp_servers().unwrap();
    assert_eq!(saved["remote"].server["type"], "http");

    let claude: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(get_claude_mcp_path()).unwrap()).unwrap();
    let entry = claude.pointer("/mcpServers/remote").expect("claude entry");
    assert_eq!(entry["url"], "https://example.com/mcp");
    assert!(entry.get("command").is_none(), "{entry}");

    let codex = fs::read_to_string(cc_switch_lib::get_codex_config_path()).unwrap();
    assert!(codex.contains("remote"), "{codex}");
    assert!(!codex.contains("command = \"\""), "{codex}");
}

/// CCS-136: an invalid spec changes neither the database nor any live file.
#[test]
fn upsert_invalid_spec_is_rejected_before_any_write() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    fs::create_dir_all(home.join(".claude")).expect("create ~/.claude");
    let mcp_path = get_claude_mcp_path();
    let original = "{\n  \"mcpServers\": {}\n}\n";
    fs::write(&mcp_path, original).expect("seed claude mcp");

    let state = create_test_state().expect("create test state");
    for spec in [
        json!({ "type": "stdio" }),
        json!({ "command": "srv", "args": ["--opt", { "nested": true }] }),
    ] {
        let err = McpService::upsert_server(&state, mcp_server("bad", spec, apps(true, false)))
            .expect_err("invalid spec must be rejected");
        // Form-fixable errors carry the form's i18n key (CCS-197).
        let keyed = matches!(&err, AppError::Localized { key, .. } if key.starts_with("mcp."));
        assert!(keyed || matches!(err, AppError::McpValidation(_)), "{err}");
    }
    assert!(state.db.get_all_mcp_servers().unwrap().is_empty());
    assert_eq!(fs::read_to_string(&mcp_path).unwrap(), original);

    // Numeric args are stringified, not dropped.
    McpService::upsert_server(
        &state,
        mcp_server(
            "num",
            json!({ "command": "srv", "args": ["--port", 8080] }),
            apps(false, false),
        ),
    )
    .expect("numeric args are coerced");
    assert_eq!(
        state.db.get_all_mcp_servers().unwrap()["num"].server["args"],
        json!(["--port", "8080"])
    );
}

/// CCS-136: one invalid stored row (saved before validation existed) is skipped
/// during projection instead of aborting the app's whole MCP sync.
#[test]
fn sync_all_enabled_skips_invalid_stored_spec_and_projects_the_rest() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    fs::create_dir_all(home.join(".claude")).expect("create ~/.claude");
    let mcp_path = get_claude_mcp_path();
    fs::write(&mcp_path, "{\n  \"mcpServers\": {}\n}\n").expect("seed claude mcp");

    let state = create_test_state().expect("create test state");
    // Bypass McpService to simulate legacy rows.
    state
        .db
        .save_mcp_server(&mcp_server("a-broken", json!(null), apps(true, false)))
        .unwrap();
    state
        .db
        .save_mcp_server(&mcp_server(
            "b-good",
            json!({ "command": "echo" }),
            apps(true, false),
        ))
        .unwrap();

    McpService::sync_all_enabled(&state).expect("projection continues past bad row");

    let claude: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&mcp_path).unwrap()).unwrap();
    assert!(claude.pointer("/mcpServers/b-good").is_some(), "{claude}");
    assert!(claude.pointer("/mcpServers/a-broken").is_none(), "{claude}");
}

#[test]
fn concurrent_toggles_for_one_app_keep_every_server_in_the_live_file() {
    let _guard = lock_test_mutex();
    reset_test_fs();
    let home = ensure_test_home();
    fs::create_dir_all(home.join(".claude")).expect("create ~/.claude dir");

    let state = create_test_state().expect("create test state");
    let ids: Vec<String> = (0..20).map(|i| format!("srv-{i:02}")).collect();
    for id in &ids {
        McpService::upsert_server(
            &state,
            McpServer {
                id: id.clone(),
                name: id.clone(),
                server: json!({ "type": "stdio", "command": "echo" }),
                apps: McpApps::default(),
                description: None,
                homepage: None,
                docs: None,
                tags: Vec::new(),
            },
        )
        .expect("insert server without syncing");
    }

    // Every toggle reads ~/.claude.json, adds its own id and writes it back.
    let start = std::sync::Barrier::new(ids.len());
    std::thread::scope(|scope| {
        for id in &ids {
            let (state, start) = (&state, &start);
            scope.spawn(move || {
                start.wait();
                McpService::toggle_app(state, id, AppType::Claude, true)
                    .expect("toggle_app should succeed");
            });
        }
    });

    let text = fs::read_to_string(get_claude_mcp_path()).expect("read ~/.claude.json");
    let live: serde_json::Value = serde_json::from_str(&text).expect("parse ~/.claude.json");
    let servers = live["mcpServers"].as_object().expect("mcpServers object");
    let missing: Vec<&String> = ids.iter().filter(|id| !servers.contains_key(*id)).collect();
    assert!(missing.is_empty(), "lost updates for {missing:?}");
}
