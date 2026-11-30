use indexmap::IndexMap;
use std::collections::HashMap;

use crate::app_config::{AppType, McpServer};
use crate::error::AppError;
use crate::mcp;
use crate::store::AppState;

/// 导入时发现的规格冲突（MCP-11）：同 id 的服务器在 live 与库中定义不同。
#[derive(Debug, Clone, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpImportConflict {
    pub id: String,
    pub app: String,
    pub existing: serde_json::Value,
    pub live: serde_json::Value,
}

static IMPORT_CONFLICTS: std::sync::Mutex<Vec<McpImportConflict>> =
    std::sync::Mutex::new(Vec::new());

/// 规范化后的规格副本，用于比较（推断 type、去掉空字段等差异不算冲突）。
fn normalized_spec(spec: &serde_json::Value) -> serde_json::Value {
    let mut copy = spec.clone();
    mcp::normalize_server_spec(&mut copy);
    copy
}

fn record_import_conflict(conflict: McpImportConflict) {
    if let Ok(mut list) = IMPORT_CONFLICTS.lock() {
        list.retain(|c| !(c.id == conflict.id && c.app == conflict.app));
        list.push(conflict);
    }
}

fn clear_import_conflicts() {
    if let Ok(mut list) = IMPORT_CONFLICTS.lock() {
        list.clear();
    }
}

/// 最近一次导入记录的冲突列表
pub fn last_import_conflicts() -> Vec<McpImportConflict> {
    IMPORT_CONFLICTS
        .lock()
        .map(|l| l.clone())
        .unwrap_or_default()
}

/// MCP 相关业务逻辑（v3.7.0 统一结构）
pub struct McpService;

impl McpService {
    /// 获取所有 MCP 服务器（统一结构）
    pub fn get_all_servers(state: &AppState) -> Result<IndexMap<String, McpServer>, AppError> {
        state.db.get_all_mcp_servers()
    }

    /// 添加或更新 MCP 服务器
    pub fn upsert_server(state: &AppState, mut server: McpServer) -> Result<(), AppError> {
        // 入库前规范化并校验（MCP-07）：前端校验可被绕过，深链接导入也走这里
        mcp::validate_server_id(&server.id)?;
        mcp::normalize_server_spec(&mut server.server);
        mcp::validate_server_spec(&server.server)?;

        // 读取旧状态：用于处理“编辑时取消勾选某个应用”的场景（需要从对应 live 配置中移除）
        let previous = state.db.get_all_mcp_servers()?.get(&server.id).cloned();

        state.db.save_mcp_server(&server)?;

        // 逐个应用投影，不在第一个错误处中止（MCP-08）；任一失败则回滚：
        // 恢复数据库旧行（新建则删除），并把各应用的 live 尽力恢复到旧状态
        let failures = Self::project_change(state, previous.as_ref(), &server);
        if failures.is_empty() {
            return Ok(());
        }

        match &previous {
            Some(prev) => state.db.save_mcp_server(prev)?,
            None => {
                state.db.delete_mcp_server(&server.id)?;
            }
        }
        let rollback_target = previous.clone().unwrap_or_else(|| {
            let mut gone = server.clone();
            gone.apps = Default::default();
            gone
        });
        for (app, err) in Self::project_change(state, Some(&server), &rollback_target) {
            log::error!(
                "回滚 MCP '{}' 在 {app:?} 的 live 配置失败: {err}",
                server.id
            );
        }

        Err(AppError::Message(format!(
            "MCP '{}' 同步失败，已回滚: {}",
            server.id,
            failures
                .iter()
                .map(|(app, err)| format!("{}: {err}", app.as_str()))
                .collect::<Vec<_>>()
                .join("; ")
        )))
    }

    /// 把 `prev → next` 的变化投影到各应用的 live 配置，返回失败的应用（不中途停止）。
    fn project_change(
        state: &AppState,
        prev: Option<&McpServer>,
        next: &McpServer,
    ) -> Vec<(AppType, AppError)> {
        let mut failures = Vec::new();
        for app in AppType::all() {
            if matches!(app, AppType::OpenClaw | AppType::ClaudeDesktop) {
                continue;
            }
            let was = prev.is_some_and(|p| p.apps.is_enabled_for(&app));
            let result = if next.apps.is_enabled_for(&app) {
                Self::sync_server_to_app(state, next, &app)
            } else if was {
                Self::remove_server_from_app(state, &next.id, &app)
            } else {
                Ok(())
            };
            if let Err(err) = result {
                failures.push((app, err));
            }
        }
        failures
    }

    /// 删除 MCP 服务器
    pub fn delete_server(state: &AppState, id: &str) -> Result<bool, AppError> {
        let server = state.db.get_all_mcp_servers()?.shift_remove(id);

        if let Some(server) = server {
            state.db.delete_mcp_server(id)?;

            // 从所有应用的 live 配置中移除
            Self::remove_server_from_all_apps(state, id, &server)?;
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
            let previous = server.clone();
            server.apps.set_enabled_for(&app, enabled);
            state.db.save_mcp_server(server)?;

            // 同步到对应应用；失败则回滚数据库，保持库与 live 一致（MCP-08）
            let result = if enabled {
                Self::sync_server_to_app(state, server, &app)
            } else {
                Self::remove_server_from_app(state, server_id, &app)
            };
            if let Err(err) = result {
                state.db.save_mcp_server(&previous)?;
                return Err(err);
            }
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
        match app {
            AppType::Claude => {
                mcp::sync_single_server_to_claude(&Default::default(), &server.id, &server.server)?;
            }
            AppType::ClaudeDesktop => {
                log::debug!("Claude Desktop 3P profiles do not use CC Switch MCP sync, skipping");
            }
            AppType::Codex => {
                // Codex uses TOML format, must use the correct function
                mcp::sync_single_server_to_codex(&Default::default(), &server.id, &server.server)?;
            }
            AppType::Gemini => {
                mcp::sync_single_server_to_gemini(&Default::default(), &server.id, &server.server)?;
            }
            AppType::GrokBuild => {
                mcp::sync_single_server_to_grokbuild(
                    &Default::default(),
                    &server.id,
                    &server.server,
                )?;
            }
            AppType::OpenCode => {
                mcp::sync_single_server_to_opencode(
                    &Default::default(),
                    &server.id,
                    &server.server,
                )?;
            }
            AppType::OpenClaw => {
                // OpenClaw MCP support is still in development (Issue #4834)
                // Skip for now
                log::debug!("OpenClaw MCP support is still in development, skipping sync");
            }
            AppType::Hermes => {
                mcp::sync_single_server_to_hermes(&Default::default(), &server.id, &server.server)?;
            }
        }
        Ok(())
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
        match app {
            AppType::Claude => mcp::remove_server_from_claude(id)?,
            AppType::ClaudeDesktop => {
                log::debug!("Claude Desktop 3P profiles do not use CC Switch MCP sync, skipping");
            }
            AppType::Codex => mcp::remove_server_from_codex(id)?,
            AppType::Gemini => mcp::remove_server_from_gemini(id)?,
            AppType::GrokBuild => mcp::remove_server_from_grokbuild(id)?,
            AppType::OpenCode => {
                mcp::remove_server_from_opencode(id)?;
            }
            AppType::OpenClaw => {
                // OpenClaw MCP support is still in development
                log::debug!("OpenClaw MCP support is still in development, skipping remove");
            }
            AppType::Hermes => {
                mcp::remove_server_from_hermes(id)?;
            }
        }
        Ok(())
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
        Self::project_servers_to_app(state, &servers, app)
    }

    fn project_servers_to_app(
        state: &AppState,
        servers: &IndexMap<String, McpServer>,
        app: &AppType,
    ) -> Result<(), AppError> {
        if matches!(app, AppType::OpenClaw | AppType::ClaudeDesktop) {
            return Ok(());
        }

        // JSON map 型配置一次读写完成（MCP-09）：N 个服务器不再触发 N 次
        // ~/.claude.json 读→解析→写，也缩小与 Claude Code 并发写同一文件的竞争窗口。
        if matches!(app, AppType::Claude | AppType::Gemini | AppType::Codex) {
            let mut upserts = Vec::new();
            let mut removes = Vec::new();
            for server in servers.values() {
                if server.apps.is_enabled_for(app) {
                    upserts.push((server.id.as_str(), &server.server));
                } else {
                    removes.push(server.id.as_str());
                }
            }
            return match app {
                AppType::Claude => mcp::project_servers_to_claude(&upserts, &removes),
                AppType::Codex => mcp::project_servers_to_codex(&upserts, &removes),
                _ => mcp::project_servers_to_gemini(&upserts, &removes),
            };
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

    /// 通用导入流程（MCP-10）：用 `importer` 把某应用的 live MCP 读进临时配置，
    /// 再与数据库合并——新条目直接保存；已存在的条目只启用该应用，不覆盖其余字段。
    /// 已存在但 live 规格与库中不同的条目记为冲突（MCP-11），供界面提示用户处理。
    fn import_via(
        state: &AppState,
        app: AppType,
        importer: fn(&mut crate::app_config::MultiAppConfig) -> Result<usize, AppError>,
    ) -> Result<usize, AppError> {
        let mut temp_config = crate::app_config::MultiAppConfig::default();
        let count = importer(&mut temp_config)?;
        let mut new_count = 0;

        if count > 0 {
            if let Some(servers) = &temp_config.mcp.servers {
                let mut existing = state.db.get_all_mcp_servers()?;
                for server in servers.values() {
                    let to_save = if let Some(existing_server) = existing.get(&server.id) {
                        if normalized_spec(&existing_server.server)
                            != normalized_spec(&server.server)
                        {
                            record_import_conflict(McpImportConflict {
                                id: server.id.clone(),
                                app: app.as_str().to_string(),
                                existing: existing_server.server.clone(),
                                live: server.server.clone(),
                            });
                        }
                        let mut merged = existing_server.clone();
                        merged.apps.set_enabled_for(&app, true);
                        merged
                    } else {
                        new_count += 1;
                        server.clone()
                    };

                    state.db.save_mcp_server(&to_save)?;
                    existing.insert(to_save.id.clone(), to_save.clone());
                    // 导入是读取已有配置，不应反向写回任何应用的 live 配置。
                }
            }
        }

        Ok(new_count)
    }

    /// 从 Claude 导入 MCP（v3.7.0 已更新为统一结构）
    pub fn import_from_claude(state: &AppState) -> Result<usize, AppError> {
        Self::import_via(state, AppType::Claude, crate::mcp::import_from_claude)
    }

    /// 从 Codex 导入 MCP（v3.7.0 已更新为统一结构）
    pub fn import_from_codex(state: &AppState) -> Result<usize, AppError> {
        Self::import_via(state, AppType::Codex, crate::mcp::import_from_codex)
    }

    /// 从 Gemini 导入 MCP
    pub fn import_from_gemini(state: &AppState) -> Result<usize, AppError> {
        Self::import_via(state, AppType::Gemini, crate::mcp::import_from_gemini)
    }

    /// 从 Grok Build 导入 MCP
    pub fn import_from_grokbuild(state: &AppState) -> Result<usize, AppError> {
        Self::import_via(state, AppType::GrokBuild, crate::mcp::import_from_grokbuild)
    }

    /// 从 OpenCode 导入 MCP
    pub fn import_from_opencode(state: &AppState) -> Result<usize, AppError> {
        Self::import_via(state, AppType::OpenCode, crate::mcp::import_from_opencode)
    }

    /// 从 Hermes 导入 MCP
    pub fn import_from_hermes(state: &AppState) -> Result<usize, AppError> {
        Self::import_via(state, AppType::Hermes, crate::mcp::import_from_hermes)
    }

    pub fn import_from_all_apps(state: &AppState) -> Result<usize, AppError> {
        clear_import_conflicts();
        let mut total = 0;
        let mut failures: Vec<String> = Vec::new();

        let results: [(&str, Result<usize, AppError>); 6] = [
            ("claude", Self::import_from_claude(state)),
            ("codex", Self::import_from_codex(state)),
            ("gemini", Self::import_from_gemini(state)),
            ("grokbuild", Self::import_from_grokbuild(state)),
            ("opencode", Self::import_from_opencode(state)),
            ("hermes", Self::import_from_hermes(state)),
        ];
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
