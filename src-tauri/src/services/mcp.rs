use indexmap::IndexMap;
use std::collections::HashMap;

use crate::app_config::{AppType, McpServer};
use crate::error::AppError;
use crate::store::AppState;

/// Device-local settings flag: the one-time removal of unapproved servers
/// from live configs has run (CCS-903).
pub(crate) const UNAPPROVED_CLEANUP_KEY: &str = "mcp_unapproved_live_cleanup_v1";

/// MCP 相关业务逻辑（v3.7.0 统一结构）
pub struct McpService;

impl McpService {
    /// 获取所有 MCP 服务器（统一结构）
    pub fn get_all_servers(state: &AppState) -> Result<IndexMap<String, McpServer>, AppError> {
        state.db.get_all_mcp_servers()
    }

    /// 添加或更新 MCP 服务器
    pub fn upsert_server(state: &AppState, server: McpServer) -> Result<(), AppError> {
        // 读取旧状态：用于处理“编辑时取消勾选某个应用”的场景（需要从对应 live 配置中移除）
        let prev_apps = state
            .db
            .get_all_mcp_servers()?
            .get(&server.id)
            .map(|s| s.apps.clone())
            .unwrap_or_default();

        state.db.save_mcp_server(&server)?;
        Self::project_saved_server(&server, &prev_apps)
    }

    /// Brings the live configs in line with a server just saved, whose apps
    /// were `prev_apps` before.
    pub(crate) fn project_saved_server(
        server: &McpServer,
        prev_apps: &crate::app_config::McpApps,
    ) -> Result<(), AppError> {
        // 处理禁用：若旧版本启用但新版本取消，则需要从该应用的 live 配置移除
        for app in AppType::all() {
            if prev_apps.is_enabled_for(&app) && !server.apps.is_enabled_for(&app) {
                Self::remove_server_from_app(&server.id, &app)?;
            }
        }

        // 同步到各个启用的应用
        Self::sync_server_to_apps(server)
    }

    /// 删除 MCP 服务器
    pub fn delete_server(state: &AppState, id: &str) -> Result<bool, AppError> {
        let server = state.db.get_all_mcp_servers()?.shift_remove(id);

        if let Some(server) = server {
            state.db.delete_mcp_server(id)?;

            // 从所有应用的 live 配置中移除
            Self::remove_server_from_all_apps(id, &server)?;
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
            server.apps.set_enabled_for(&app, enabled);
            state.db.save_mcp_server(server)?;

            // 同步到对应应用
            if enabled {
                Self::sync_server_to_app(server, &app)?;
            } else {
                Self::remove_server_from_app(server_id, &app)?;
            }
        }

        Ok(())
    }

    /// 将 MCP 服务器同步到所有启用的应用
    fn sync_server_to_apps(server: &McpServer) -> Result<(), AppError> {
        for app in server.apps.enabled_apps() {
            Self::sync_server_to_app(server, &app)?;
        }
        Ok(())
    }

    /// 将 MCP 服务器同步到指定应用（不支持 MCP 同步的应用跳过）
    ///
    /// A server awaiting approval (deep link or team bundle, CCS-903) is not
    /// written: the CLI would run its command on its next start. Approving it
    /// removes the tag and projects it.
    fn sync_server_to_app(server: &McpServer, app: &AppType) -> Result<(), AppError> {
        if crate::services::mcp_health::is_unapproved(server) {
            log::info!(
                "MCP server '{}' awaits approval; not writing it to {}",
                server.id,
                app.as_str()
            );
            return Ok(());
        }
        match crate::services::provider::adapters::adapter_for(app).mcp() {
            Some(projection) => (projection.upsert)(&server.id, &server.server),
            None => {
                log::debug!("{app:?} does not use CC Switch MCP sync, skipping");
                Ok(())
            }
        }
    }

    /// 从所有曾启用过该服务器的应用中移除
    fn remove_server_from_all_apps(id: &str, server: &McpServer) -> Result<(), AppError> {
        for app in server.apps.enabled_apps() {
            Self::remove_server_from_app(id, &app)?;
        }
        Ok(())
    }

    fn remove_server_from_app(id: &str, app: &AppType) -> Result<(), AppError> {
        match crate::services::provider::adapters::adapter_for(app).mcp() {
            Some(projection) => (projection.remove)(id),
            None => {
                log::debug!("{app:?} does not use CC Switch MCP sync, skipping remove");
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
            if let Err(err) = Self::project_servers_to_app(&servers, &app) {
                log::warn!("同步 MCP 到 {app:?} 失败: {err}");
                failures.push(format!("{}: {err}", app.as_str()));
            }
        }

        if failures.is_empty() {
            Ok(())
        } else {
            Err(AppError::Message(format!(
                "部分应用 MCP 同步失败: {}",
                failures.join("; ")
            )))
        }
    }

    /// 只把启用状态投影到单个应用。某个应用的 live 被整体重写后用它做
    /// 定向重投影，避免把无关应用的失败面（如 ~/.claude.json 坏 JSON）
    /// 牵连进目标应用的关键路径。
    pub fn sync_enabled_for_app(state: &AppState, app: &AppType) -> Result<(), AppError> {
        let servers = Self::get_all_servers(state)?;
        Self::project_servers_to_app(&servers, app)
    }

    fn project_servers_to_app(
        servers: &IndexMap<String, McpServer>,
        app: &AppType,
    ) -> Result<(), AppError> {
        if crate::services::provider::adapters::adapter_for(app)
            .mcp()
            .is_none()
        {
            return Ok(());
        }

        for server in servers.values() {
            if server.apps.is_enabled_for(app) {
                Self::sync_server_to_app(server, app)?;
            } else {
                Self::remove_server_from_app(&server.id, app)?;
            }
        }

        Ok(())
    }

    /// Approves a server awaiting approval (CCS-720, CCS-903): drops the tag
    /// and writes the server into the live configs of its enabled apps.
    /// Returns `false` when it was already approved.
    pub fn approve(state: &AppState, id: &str) -> Result<bool, AppError> {
        let mut server = Self::get_all_servers(state)?
            .shift_remove(id)
            .ok_or_else(|| AppError::Message(format!("MCP server {id} not found")))?;
        let before = server.tags.len();
        server
            .tags
            .retain(|t| t != crate::services::mcp_health::UNAPPROVED_TAG);
        if server.tags.len() == before {
            return Ok(false);
        }
        Self::upsert_server(state, server)?;
        Ok(true)
    }

    /// Removes servers awaiting approval from the live configs of the apps
    /// they are enabled for (CCS-903). Versions before the approval check
    /// projected them on import; this runs once per device after the
    /// upgrade and returns how many entries were removed.
    pub fn remove_unapproved_from_live_once(state: &AppState) -> Result<usize, AppError> {
        if state.db.get_bool_flag(UNAPPROVED_CLEANUP_KEY)? {
            return Ok(0);
        }
        let mut removed = 0;
        let mut failures = Vec::new();
        for server in Self::get_all_servers(state)?.values() {
            if !crate::services::mcp_health::is_unapproved(server) {
                continue;
            }
            for app in server.apps.enabled_apps() {
                match Self::remove_server_from_app(&server.id, &app) {
                    Ok(()) => removed += 1,
                    Err(err) => failures.push(format!("{}/{}: {err}", app.as_str(), server.id)),
                }
            }
        }
        if !failures.is_empty() {
            // Retried on the next start.
            return Err(AppError::Message(format!(
                "removing unapproved MCP servers from live configs failed: {}",
                failures.join("; ")
            )));
        }
        state.db.set_setting(UNAPPROVED_CLEANUP_KEY, "true")?;
        Ok(removed)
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
                Self::sync_server_to_app(server, &app)?;
            }
        }

        Ok(())
    }

    /// 从一个应用的 live 配置导入 MCP 服务器到数据库，返回新增数量。
    ///
    /// 已存在的服务器只为该应用打开启用开关，不覆盖其他字段。导入只读取
    /// 已有配置，不反向写回任何应用的 live 配置（显式编辑、启用/禁用或手动
    /// 同步时再写回）。不支持 MCP 同步的应用导入 0 个。
    pub fn import_from_app(state: &AppState, app: &AppType) -> Result<usize, AppError> {
        let Some(projection) = crate::services::provider::adapters::adapter_for(app).mcp() else {
            return Ok(0);
        };
        let mut temp_config = crate::app_config::MultiAppConfig::default();
        if (projection.import)(&mut temp_config)? == 0 {
            return Ok(0);
        }
        let Some(servers) = &temp_config.mcp.servers else {
            return Ok(0);
        };

        let mut new_count = 0;
        let mut existing = state.db.get_all_mcp_servers()?;
        for server in servers.values() {
            let to_save = if let Some(existing_server) = existing.get(&server.id) {
                let mut merged = existing_server.clone();
                merged.apps.set_enabled_for(app, true);
                merged
            } else {
                new_count += 1;
                server.clone()
            };
            state.db.save_mcp_server(&to_save)?;
            existing.insert(to_save.id.clone(), to_save);
        }
        Ok(new_count)
    }

    /// 从 Claude 导入 MCP
    pub fn import_from_claude(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::Claude)
    }

    /// 从 Codex 导入 MCP
    pub fn import_from_codex(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::Codex)
    }

    /// 从 Gemini 导入 MCP
    pub fn import_from_gemini(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::Gemini)
    }

    /// 从 Grok Build 的 `[mcp_servers]` 导入 MCP
    pub fn import_from_grokbuild(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::GrokBuild)
    }

    /// 从 OpenCode 导入 MCP
    pub fn import_from_opencode(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::OpenCode)
    }

    /// 从 Hermes 导入 MCP
    pub fn import_from_hermes(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::Hermes)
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

        let results: Vec<(String, Result<usize, AppError>)> = AppType::all()
            .filter(|app| {
                crate::services::provider::adapters::adapter_for(app)
                    .mcp()
                    .is_some()
            })
            .map(|app| (app.as_str().to_string(), Self::import_from_app(state, &app)))
            .collect();
        for (app, result) in results {
            match result {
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
            Err(AppError::Message(format!(
                "已导入 {total} 个，部分应用导入失败: {}",
                failures.join("; ")
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_config::McpApps;

    fn in_live(app: &AppType, id: &str) -> bool {
        let path = match app {
            AppType::Claude => crate::config::get_claude_mcp_path(),
            _ => crate::codex_config::get_codex_config_path(),
        };
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .contains(id)
    }

    /// CCS-903 upgrade path: an unapproved server that an older version
    /// already wrote into the live configs is removed once, on start.
    #[test]
    #[serial_test::serial]
    fn previously_projected_unapproved_server_is_removed_from_live_configs() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        std::fs::create_dir_all(home.path().join(".claude")).unwrap();
        std::fs::create_dir_all(home.path().join(".codex")).unwrap();
        let state = AppState::new(std::sync::Arc::new(
            crate::database::Database::memory().unwrap(),
        ));
        let spec = serde_json::json!({"command": "echo", "args": ["hi"]});
        let server = |id: &str, tags: Vec<String>| McpServer {
            id: id.into(),
            name: id.into(),
            server: spec.clone(),
            apps: McpApps {
                claude: true,
                codex: true,
                ..McpApps::default()
            },
            description: None,
            homepage: None,
            docs: None,
            tags,
        };
        // What an older version left behind: both servers projected.
        let pending = server(
            "legacy-unapproved",
            vec![crate::services::mcp_health::UNAPPROVED_TAG.to_string()],
        );
        let approved = server("legacy-approved", Vec::new());
        for s in [&pending, &approved] {
            state.db.save_mcp_server(s).unwrap();
            for app in [AppType::Claude, AppType::Codex] {
                let projection = crate::services::provider::adapters::adapter_for(&app)
                    .mcp()
                    .unwrap();
                (projection.upsert)(&s.id, &s.server).unwrap();
            }
        }
        for app in [AppType::Claude, AppType::Codex] {
            assert!(in_live(&app, "legacy-unapproved"));
        }

        assert_eq!(
            McpService::remove_unapproved_from_live_once(&state).unwrap(),
            2
        );
        for app in [AppType::Claude, AppType::Codex] {
            assert!(!in_live(&app, "legacy-unapproved"), "{app:?}");
            assert!(in_live(&app, "legacy-approved"), "{app:?}");
        }
        // Runs once.
        assert_eq!(
            McpService::remove_unapproved_from_live_once(&state).unwrap(),
            0
        );
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }
}
