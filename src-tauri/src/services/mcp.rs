use indexmap::IndexMap;
use std::collections::HashMap;

use crate::app_config::{AppType, McpServer};
use crate::error::AppError;
use crate::store::AppState;

/// MCP 相关业务逻辑（v3.7.0 统一结构）
pub struct McpService;

impl McpService {
    /// 获取所有 MCP 服务器（统一结构）
    pub fn get_all_servers(state: &AppState) -> Result<IndexMap<String, McpServer>, AppError> {
        state.db.get_all_mcp_servers()
    }

    /// 添加或更新 MCP 服务器
    ///
    /// FIX-34: the DB row is written first and then projected into the live
    /// files; when a projection fails the DB change is rolled back (and the
    /// live files are put back best-effort), so DB and live never disagree.
    pub fn upsert_server(state: &AppState, server: McpServer) -> Result<(), AppError> {
        // 读取旧状态：用于处理“编辑时取消勾选某个应用”的场景（需要从对应 live 配置中移除）
        let prev = state.db.get_all_mcp_servers()?.get(&server.id).cloned();
        let prev_apps = prev.as_ref().map(|s| s.apps.clone()).unwrap_or_default();

        state.db.save_mcp_server(&server)?;

        let projected = (|| {
            // 处理禁用：若旧版本启用但新版本取消，则需要从该应用的 live 配置移除
            for app in AppType::all() {
                if prev_apps.is_enabled_for(&app) && !server.apps.is_enabled_for(&app) {
                    Self::remove_server_from_app(state, &server.id, &app)?;
                }
            }
            // 同步到各个启用的应用
            Self::sync_server_to_apps(state, &server)
        })();
        if let Err(err) = projected {
            Self::rollback(state, &server.id, prev.as_ref(), Some(&server));
            return Err(err);
        }

        Ok(())
    }

    /// 删除 MCP 服务器
    ///
    /// FIX-34: when removing it from a live file fails, the DB row is
    /// restored so the server stays visible (and deletable) in the UI.
    pub fn delete_server(state: &AppState, id: &str) -> Result<bool, AppError> {
        let server = state.db.get_all_mcp_servers()?.shift_remove(id);

        if let Some(server) = server {
            state.db.delete_mcp_server(id)?;

            // 从所有应用的 live 配置中移除
            if let Err(err) = Self::remove_server_from_all_apps(state, id, &server) {
                Self::rollback(state, id, Some(&server), None);
                return Err(err);
            }
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// 切换指定应用的启用状态
    pub fn toggle_app(
        state: &AppState,
        server_id: &str,
        app: AppType,
        enabled: bool,
    ) -> Result<(), AppError> {
        let mut servers = state.db.get_all_mcp_servers()?;

        if let Some(server) = servers.get_mut(server_id) {
            let prev = server.clone();
            server.apps.set_enabled_for(&app, enabled);
            state.db.save_mcp_server(server)?;

            // 同步到对应应用
            let projected = if enabled {
                Self::sync_server_to_app(state, server, &app)
            } else {
                Self::remove_server_from_app(state, server_id, &app)
            };
            if let Err(err) = projected {
                Self::rollback(state, server_id, Some(&prev), Some(server));
                return Err(err);
            }
        }

        Ok(())
    }

    /// FIX-34: undo a DB write whose live projection failed.
    ///
    /// Restores the previous row (`prev`, or deletes the row when there was
    /// none), then puts the previous state back into the live files of every
    /// app either version was enabled for. Live restoration is best-effort:
    /// the app whose file failed usually fails again, and the DB already
    /// matches what that file still holds.
    fn rollback(
        state: &AppState,
        id: &str,
        prev: Option<&McpServer>,
        attempted: Option<&McpServer>,
    ) {
        let restored = match prev {
            Some(prev) => state.db.save_mcp_server(prev),
            None => state.db.delete_mcp_server(id),
        };
        if let Err(e) = restored {
            log::error!("[MCP] 回滚数据库中的 MCP 服务器 {id} 失败: {e}");
        }
        for app in AppType::all() {
            let was = prev.is_some_and(|s| s.apps.is_enabled_for(&app));
            let tried = attempted.is_some_and(|s| s.apps.is_enabled_for(&app));
            if !was && !tried {
                continue;
            }
            let result = match prev {
                Some(prev) if was => Self::sync_server_to_app(state, prev, &app),
                _ => Self::remove_server_from_app(state, id, &app),
            };
            if let Err(e) = result {
                log::warn!("[MCP] 回滚 {id} 在 {} 的 live 配置失败: {e}", app.as_str());
            }
        }
    }

    /// 将 MCP 服务器同步到所有启用的应用
    fn sync_server_to_apps(_state: &AppState, server: &McpServer) -> Result<(), AppError> {
        for app in server.apps.enabled_apps() {
            Self::sync_server_to_app_no_config(server, &app)?;
        }

        Ok(())
    }

    /// 将 MCP 服务器同步到指定应用
    fn sync_server_to_app(
        _state: &AppState,
        server: &McpServer,
        app: &AppType,
    ) -> Result<(), AppError> {
        Self::sync_server_to_app_no_config(server, app)
    }

    fn sync_server_to_app_no_config(server: &McpServer, app: &AppType) -> Result<(), AppError> {
        // REF-01: the registry says how (and whether) each app projects MCP.
        match crate::services::app_registry::get(app).mcp() {
            Some(mcp) => (mcp.sync_server)(&Default::default(), &server.id, &server.server),
            None => {
                log::debug!("{} does not use CC Switch MCP sync, skipping", app.as_str());
                Ok(())
            }
        }
    }

    /// 从所有曾启用过该服务器的应用中移除
    fn remove_server_from_all_apps(
        state: &AppState,
        id: &str,
        server: &McpServer,
    ) -> Result<(), AppError> {
        // 从所有曾启用的应用中移除
        for app in server.apps.enabled_apps() {
            Self::remove_server_from_app(state, id, &app)?;
        }
        Ok(())
    }

    fn remove_server_from_app(_state: &AppState, id: &str, app: &AppType) -> Result<(), AppError> {
        match crate::services::app_registry::get(app).mcp() {
            Some(mcp) => (mcp.remove_server)(id),
            None => {
                log::debug!(
                    "{} does not use CC Switch MCP sync, skipping remove",
                    app.as_str()
                );
                Ok(())
            }
        }
    }

    /// 手动同步所有启用的 MCP 服务器到对应的应用。
    ///
    /// Best-effort：单个应用投影失败（如 ~/.claude.json 坏 JSON）不阻断
    /// 其余应用——各应用的 live 文件互相独立，一处损坏没有理由让其他
    /// 应用的 MCP 状态陈旧。全部跑完后若有失败，聚合成一个错误上报，
    /// 保留调用方的可见性。
    pub fn sync_all_enabled(state: &AppState) -> Result<(), AppError> {
        let servers = Self::get_all_servers(state)?;

        let mut failures: Vec<String> = Vec::new();
        for app in AppType::all() {
            if let Err(err) = Self::project_servers_to_app(state, &servers, &app) {
                log::warn!("同步 MCP 到 {app:?} 失败: {err}");
                failures.push(format!("{}: {err}", app.as_str()));
            }
        }

        if failures.is_empty() {
            Ok(())
        } else {
            Err(AppError::Message(crate::tr!(
                "mcp.partialSyncFailed",
                failures = failures.join("; ")
            )))
        }
    }

    /// 只把启用状态投影到单个应用。某个应用的 live 被整体重写后用它做
    /// 定向重投影，避免把无关应用的失败面（如 ~/.claude.json 坏 JSON）
    /// 牵连进目标应用的关键路径。
    pub fn sync_enabled_for_app(state: &AppState, app: &AppType) -> Result<(), AppError> {
        let servers = Self::get_all_servers(state)?;
        Self::project_servers_to_app(state, &servers, app)
    }

    fn project_servers_to_app(
        state: &AppState,
        servers: &IndexMap<String, McpServer>,
        app: &AppType,
    ) -> Result<(), AppError> {
        // REF-01: which apps take MCP servers is a registry capability.
        if !crate::services::app_registry::get(app).capabilities().mcp {
            return Ok(());
        }

        // FIX-34: one read + one write of the live file for the whole set
        // (`~/.claude.json` can be several MB) instead of one per server.
        if let Some(apply_batch) = crate::services::app_registry::get(app)
            .mcp()
            .and_then(|m| m.apply_batch)
        {
            let updates: Vec<(String, Option<serde_json::Value>)> = servers
                .values()
                .map(|s| {
                    let spec = s.apps.is_enabled_for(app).then(|| s.server.clone());
                    (s.id.clone(), spec)
                })
                .collect();
            return apply_batch(&updates);
        }

        for server in servers.values() {
            if server.apps.is_enabled_for(app) {
                Self::sync_server_to_app(state, server, app)?;
            } else {
                Self::remove_server_from_app(state, &server.id, app)?;
            }
        }

        Ok(())
    }

    // ========================================================================
    // 兼容层：支持旧的 v3.6.x 命令（已废弃，将在 v4.0 移除）
    // ========================================================================

    /// [已废弃] 获取指定应用的 MCP 服务器（兼容旧 API）
    #[deprecated(since = "3.7.0", note = "Use get_all_servers instead")]
    pub fn get_servers(
        state: &AppState,
        app: AppType,
    ) -> Result<HashMap<String, serde_json::Value>, AppError> {
        let all_servers = Self::get_all_servers(state)?;
        let mut result = HashMap::new();

        for (id, server) in all_servers {
            if server.apps.is_enabled_for(&app) {
                result.insert(id, server.server);
            }
        }

        Ok(result)
    }

    /// [已废弃] 设置 MCP 服务器在指定应用的启用状态（兼容旧 API）
    #[deprecated(since = "3.7.0", note = "Use toggle_app instead")]
    pub fn set_enabled(
        state: &AppState,
        app: AppType,
        id: &str,
        enabled: bool,
    ) -> Result<bool, AppError> {
        Self::toggle_app(state, id, app, enabled)?;
        Ok(true)
    }

    /// [已废弃] 同步启用的 MCP 到指定应用（兼容旧 API）
    #[deprecated(since = "3.7.0", note = "Use sync_all_enabled instead")]
    pub fn sync_enabled(state: &AppState, app: AppType) -> Result<(), AppError> {
        let servers = Self::get_all_servers(state)?;

        for server in servers.values() {
            if server.apps.is_enabled_for(&app) {
                Self::sync_server_to_app(state, server, &app)?;
            }
        }

        Ok(())
    }

    /// 从单个应用导入 MCP（v3.7.0 统一结构）。读取方式来自该应用的
    /// registry 条目（`McpProjection::import`）；不支持 MCP 的应用返回 0。
    pub fn import_from_app(state: &AppState, app: &AppType) -> Result<usize, AppError> {
        let Some(projection) = crate::services::app_registry::get(app).mcp() else {
            return Ok(0);
        };

        // 创建临时 MultiAppConfig 用于导入
        let mut temp_config = crate::app_config::MultiAppConfig::default();

        // 调用该应用的导入逻辑（mcp/<app>.rs）
        let count = (projection.import)(&mut temp_config)?;

        let mut new_count = 0;

        // 如果有导入的服务器，保存到数据库
        if count > 0 {
            if let Some(servers) = &temp_config.mcp.servers {
                let mut existing = state.db.get_all_mcp_servers()?;
                for server in servers.values() {
                    // 已存在：仅启用该应用，不覆盖其他字段（与导入模块语义保持一致）
                    let to_save = if let Some(existing_server) = existing.get(&server.id) {
                        let mut merged = existing_server.clone();
                        merged.apps.set_enabled_for(app, true);
                        merged
                    } else {
                        // 真正的新服务器
                        new_count += 1;
                        server.clone()
                    };

                    state.db.save_mcp_server(&to_save)?;
                    existing.insert(to_save.id.clone(), to_save.clone());

                    // 导入是读取已有配置，不应反向写回任何应用的 live 配置。
                    // 显式编辑、启用/禁用或手动同步时再执行写回。
                }
            }
        }

        Ok(new_count)
    }

    /// 从所有支持 MCP 的应用导入服务器，返回新导入的数量。
    ///
    /// Best-effort：单个应用导入失败（如坏 config.toml）不阻断其余应用；
    /// 全部跑完后若有失败，聚合成一个错误上报——历史实现逐应用
    /// `unwrap_or(0)` 吞错，坏文件只会表现为"导入成功 0 个"，用户
    /// 无从得知哪个应用出了问题。
    pub fn import_from_all_apps(state: &AppState) -> Result<usize, AppError> {
        let mut total = 0;
        let mut failures: Vec<String> = Vec::new();

        let mcp_apps =
            AppType::all().filter(|a| crate::services::app_registry::get(a).mcp().is_some());
        for app_type in mcp_apps {
            let app = app_type.as_str();
            match Self::import_from_app(state, &app_type) {
                Ok(count) => total += count,
                Err(err) => {
                    log::warn!("从 {app} 导入 MCP 失败: {err}");
                    failures.push(format!("{app}: {err}"));
                }
            }
        }

        if failures.is_empty() {
            Ok(total)
        } else {
            Err(AppError::Message(crate::tr!(
                "mcp.partialImportFailed",
                total,
                failures = failures.join("; ")
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::McpApps;
    use crate::database::Database;
    use serde_json::json;
    use serial_test::serial;
    use std::sync::Arc;

    /// Temp `CC_SWITCH_TEST_HOME` with an initialised `~/.codex` plus an
    /// in-memory database.
    struct Fixture {
        dir: tempfile::TempDir,
        old: Option<std::ffi::OsString>,
        state: AppState,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let old = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            std::fs::create_dir_all(dir.path().join(".codex")).unwrap();
            let state = AppState::new(Arc::new(Database::memory().expect("memory db")));
            Self { dir, old, state }
        }

        fn codex_config_path(&self) -> std::path::PathBuf {
            self.dir.path().join(".codex").join("config.toml")
        }

        fn codex_config(&self) -> String {
            std::fs::read_to_string(self.codex_config_path()).unwrap_or_default()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            match self.old.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn codex_server(id: &str, codex: bool) -> McpServer {
        McpServer {
            id: id.into(),
            name: id.into(),
            server: json!({"type": "stdio", "command": "npx", "args": [id]}),
            apps: McpApps {
                claude: false,
                codex,
                gemini: false,
                grokbuild: false,
                opencode: false,
                hermes: false,
                ..Default::default()
            },
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        }
    }

    /// FIX-34: projecting 20 servers into `~/.claude.json` reads and writes
    /// the file once, keeps the order of the servers already in it (and of
    /// the other top-level keys), and a second projection with nothing to
    /// change does not rewrite it at all.
    #[test]
    #[serial]
    fn claude_projection_writes_once_and_keeps_order() {
        let fx = Fixture::new();
        std::fs::create_dir_all(fx.dir.path().join(".claude")).unwrap();
        let claude_json = crate::config::get_claude_mcp_path();
        std::fs::write(
            &claude_json,
            r#"{"zeta": 1, "mcpServers": {"zz-old": {"command": "a"}, "aa-old": {"command": "b"}}, "alpha": 2}"#,
        )
        .unwrap();
        for i in 0..20 {
            let mut server = codex_server(&format!("srv-{i:02}"), false);
            server.apps.claude = true;
            fx.state.db.save_mcp_server(&server).unwrap();
        }

        crate::claude_mcp::MCP_MAP_WRITES.with(|w| w.set(0));
        McpService::sync_enabled_for_app(&fx.state, &AppType::Claude).unwrap();
        assert_eq!(crate::claude_mcp::MCP_MAP_WRITES.with(|w| w.get()), 1);

        let root: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&claude_json).unwrap()).unwrap();
        let top: Vec<&String> = root.as_object().unwrap().keys().collect();
        assert_eq!(top, ["zeta", "mcpServers", "alpha"]);
        let ids: Vec<&String> = root["mcpServers"].as_object().unwrap().keys().collect();
        assert_eq!(ids.len(), 22);
        assert_eq!(ids[0], "zz-old");
        assert_eq!(ids[1], "aa-old");
        let mut expected: Vec<String> = McpService::get_all_servers(&fx.state)
            .unwrap()
            .keys()
            .cloned()
            .collect();
        expected.retain(|id| id.starts_with("srv-"));
        let projected: Vec<String> = ids[2..].iter().map(|s| s.to_string()).collect();
        assert_eq!(projected, expected);

        crate::claude_mcp::MCP_MAP_WRITES.with(|w| w.set(0));
        McpService::sync_enabled_for_app(&fx.state, &AppType::Claude).unwrap();
        assert_eq!(crate::claude_mcp::MCP_MAP_WRITES.with(|w| w.get()), 0);
    }

    #[test]
    #[serial]
    fn upsert_syncs_enabled_app_and_unchecking_removes_it() {
        let fx = Fixture::new();
        McpService::upsert_server(&fx.state, codex_server("fs", true)).unwrap();
        assert!(fx.codex_config().contains("[mcp_servers.fs]"));
        assert!(McpService::get_all_servers(&fx.state)
            .unwrap()
            .contains_key("fs"));

        McpService::upsert_server(&fx.state, codex_server("fs", false)).unwrap();
        assert!(!fx.codex_config().contains("[mcp_servers.fs]"));
        assert!(
            !McpService::get_all_servers(&fx.state).unwrap()["fs"]
                .apps
                .codex
        );
    }

    #[test]
    #[serial]
    fn delete_removes_from_db_and_live_and_reports_missing() {
        let fx = Fixture::new();
        McpService::upsert_server(&fx.state, codex_server("fs", true)).unwrap();
        assert!(McpService::delete_server(&fx.state, "fs").unwrap());
        assert!(!fx.codex_config().contains("[mcp_servers.fs]"));
        assert!(McpService::get_all_servers(&fx.state).unwrap().is_empty());
        assert!(!McpService::delete_server(&fx.state, "fs").unwrap());
    }

    #[test]
    #[serial]
    fn toggle_app_writes_or_removes_and_ignores_unknown_ids() {
        let fx = Fixture::new();
        McpService::upsert_server(&fx.state, codex_server("fs", false)).unwrap();
        McpService::toggle_app(&fx.state, "fs", AppType::Codex, true).unwrap();
        assert!(fx.codex_config().contains("[mcp_servers.fs]"));
        assert!(
            McpService::get_all_servers(&fx.state).unwrap()["fs"]
                .apps
                .codex
        );

        McpService::toggle_app(&fx.state, "fs", AppType::Codex, false).unwrap();
        assert!(!fx.codex_config().contains("[mcp_servers.fs]"));

        McpService::toggle_app(&fx.state, "missing", AppType::Codex, true).unwrap();
        assert!(McpService::get_all_servers(&fx.state).unwrap().len() == 1);
    }

    #[test]
    #[serial]
    fn sync_enabled_for_app_projects_enabled_and_strips_disabled() {
        let fx = Fixture::new();
        fx.state
            .db
            .save_mcp_server(&codex_server("on", true))
            .unwrap();
        fx.state
            .db
            .save_mcp_server(&codex_server("off", false))
            .unwrap();
        std::fs::write(
            fx.codex_config_path(),
            "[mcp_servers.off]\ncommand = \"stale\"\n",
        )
        .unwrap();

        McpService::sync_enabled_for_app(&fx.state, &AppType::Codex).unwrap();
        let text = fx.codex_config();
        assert!(text.contains("[mcp_servers.on]"), "{text}");
        assert!(!text.contains("[mcp_servers.off]"), "{text}");

        // Apps without MCP support are a no-op.
        McpService::sync_enabled_for_app(&fx.state, &AppType::OpenClaw).unwrap();
        McpService::sync_enabled_for_app(&fx.state, &AppType::ClaudeDesktop).unwrap();
    }

    #[test]
    #[serial]
    fn upsert_surfaces_invalid_live_config_error() {
        let fx = Fixture::new();
        std::fs::write(fx.codex_config_path(), "not = = toml").unwrap();
        let err = McpService::upsert_server(&fx.state, codex_server("fs", true)).unwrap_err();
        assert!(matches!(err, AppError::McpValidation(_)), "{err:?}");
        // The broken live file is left untouched.
        assert_eq!(fx.codex_config(), "not = = toml");
        // FIX-34: and the DB write is rolled back, so DB and live agree.
        assert!(McpService::get_all_servers(&fx.state).unwrap().is_empty());
    }

    /// FIX-34: an edit whose projection fails leaves the previous DB row.
    #[test]
    #[serial]
    fn failed_projection_rolls_back_edit_toggle_and_delete() {
        let fx = Fixture::new();
        McpService::upsert_server(&fx.state, codex_server("fs", true)).unwrap();
        let good = fx.codex_config();
        assert!(good.contains("[mcp_servers.fs]"));

        std::fs::write(fx.codex_config_path(), "not = = toml").unwrap();

        // Edit: the args change is not kept.
        let mut edited = codex_server("fs", true);
        edited.server = json!({"type": "stdio", "command": "npx", "args": ["changed"]});
        assert!(McpService::upsert_server(&fx.state, edited).is_err());
        let stored = &McpService::get_all_servers(&fx.state).unwrap()["fs"];
        assert_eq!(stored.server["args"], json!(["fs"]));
        assert!(stored.apps.codex);

        // Removing tolerates a broken TOML (nothing to remove), so make the
        // file unreadable instead: a directory in its place.
        std::fs::remove_file(fx.codex_config_path()).unwrap();
        std::fs::create_dir(fx.codex_config_path()).unwrap();

        // Toggle off: the flag is not kept.
        assert!(McpService::toggle_app(&fx.state, "fs", AppType::Codex, false).is_err());
        assert!(
            McpService::get_all_servers(&fx.state).unwrap()["fs"]
                .apps
                .codex
        );

        // Delete: the row comes back.
        assert!(McpService::delete_server(&fx.state, "fs").is_err());
        assert!(McpService::get_all_servers(&fx.state)
            .unwrap()
            .contains_key("fs"));

        // Once the file is fixed, the same operations go through.
        std::fs::remove_dir(fx.codex_config_path()).unwrap();
        std::fs::write(fx.codex_config_path(), &good).unwrap();
        assert!(McpService::delete_server(&fx.state, "fs").unwrap());
        assert!(!fx.codex_config().contains("[mcp_servers.fs]"));
    }

    /// FIX-34: a failing app does not leave the apps that succeeded ahead of
    /// the DB: their live files are put back to the previous state.
    #[test]
    #[serial]
    fn rollback_restores_live_files_of_other_apps() {
        let fx = Fixture::new();
        std::fs::create_dir_all(fx.dir.path().join(".claude")).unwrap();
        let claude_json = crate::config::get_claude_mcp_path();
        std::fs::write(&claude_json, r#"{"mcpServers": {}}"#).unwrap();
        std::fs::write(fx.codex_config_path(), "not = = toml").unwrap();

        let mut server = codex_server("fs", true);
        server.apps.claude = true;
        assert!(McpService::upsert_server(&fx.state, server).is_err());
        assert!(McpService::get_all_servers(&fx.state).unwrap().is_empty());
        let root: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&claude_json).unwrap()).unwrap();
        assert!(
            root["mcpServers"].get("fs").is_none(),
            "claude kept a server the DB does not have: {root}"
        );
    }

    #[test]
    #[serial]
    fn import_from_codex_counts_only_new_servers_and_does_not_write_back() {
        let fx = Fixture::new();
        fx.state
            .db
            .save_mcp_server(&codex_server("existing", false))
            .unwrap();
        let live =
            "[mcp_servers.existing]\ncommand = \"npx\"\n\n[mcp_servers.fresh]\ncommand = \"uvx\"\n";
        std::fs::write(fx.codex_config_path(), live).unwrap();

        assert_eq!(
            McpService::import_from_app(&fx.state, &AppType::Codex).unwrap(),
            1
        );
        let servers = McpService::get_all_servers(&fx.state).unwrap();
        assert!(servers["existing"].apps.codex);
        // Existing definition is kept, not replaced by the live one.
        assert_eq!(servers["existing"].server["args"], json!(["existing"]));
        assert!(servers["fresh"].apps.codex);
        assert_eq!(fx.codex_config(), live);
    }

    #[test]
    #[serial]
    #[allow(deprecated)]
    fn legacy_get_servers_filters_by_app() {
        let fx = Fixture::new();
        fx.state
            .db
            .save_mcp_server(&codex_server("a", true))
            .unwrap();
        fx.state
            .db
            .save_mcp_server(&codex_server("b", false))
            .unwrap();
        let servers = McpService::get_servers(&fx.state, AppType::Codex).unwrap();
        assert_eq!(servers.len(), 1);
        assert!(servers.contains_key("a"));
        assert!(McpService::get_servers(&fx.state, AppType::Gemini)
            .unwrap()
            .is_empty());
    }
}
