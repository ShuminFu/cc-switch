use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::app_config::{AppType, McpApps, McpServer};
use crate::error::AppError;
use crate::mcp;
use crate::store::AppState;

/// Largest pasted JSON text accepted by [`McpService::import_from_json_text`].
pub const MAX_MCP_JSON_IMPORT_BYTES: usize = 256 * 1024;

/// Most servers a single pasted JSON block may contain.
pub const MAX_MCP_JSON_IMPORT_SERVERS: usize = 100;

/// Outcome of a batch MCP import (deep link or pasted JSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpImportResult {
    /// Number of successfully imported MCP servers
    pub imported_count: usize,
    /// IDs of successfully imported MCP servers
    pub imported_ids: Vec<String>,
    /// Failed imports with error messages
    pub failed: Vec<McpImportError>,
}

/// A single server that could not be imported.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpImportError {
    /// MCP server ID
    pub id: String,
    /// Error message
    pub error: String,
}

/// Extracts the `{id: spec}` server map from pasted JSON text.
///
/// Accepted shapes:
/// - `{"mcpServers": {...}}` (Claude Desktop / Cursor / `.mcp.json`; other top-level keys are ignored);
/// - a bare `{id: spec}` map whose values all look like server specs (object with `command`, `url` or `type`);
/// - one or more `"id": {...}` fragments without the surrounding braces.
pub fn parse_mcp_servers_json(text: &str) -> Result<Map<String, Value>, AppError> {
    if text.len() > MAX_MCP_JSON_IMPORT_BYTES {
        return Err(AppError::InvalidInput(format!(
            "MCP JSON is too large ({} bytes, max {MAX_MCP_JSON_IMPORT_BYTES})",
            text.len()
        )));
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(AppError::InvalidInput("MCP JSON is empty".to_string()));
    }

    let parsed: Value = if trimmed.starts_with('"') {
        let fragment = trimmed.strip_suffix(',').unwrap_or(trimmed);
        serde_json::from_str(&format!("{{{fragment}}}"))
    } else {
        serde_json::from_str(trimmed)
    }
    .map_err(|e| AppError::InvalidInput(format!("Invalid MCP JSON: {e}")))?;

    let root = parsed.as_object().ok_or_else(|| {
        AppError::InvalidInput("MCP JSON must be an object of MCP servers".to_string())
    })?;

    let servers = match root.get("mcpServers") {
        Some(value) => value.as_object().cloned().ok_or_else(|| {
            AppError::InvalidInput("'mcpServers' must be a JSON object".to_string())
        })?,
        None if root.values().all(looks_like_server_spec) => root.clone(),
        None => {
            return Err(AppError::InvalidInput(
                "No MCP servers found: expected {\"mcpServers\": {...}} or {\"<id>\": {\"command\" | \"url\": ...}}"
                    .to_string(),
            ))
        }
    };

    if servers.is_empty() {
        return Err(AppError::InvalidInput(
            "No MCP servers found in JSON".to_string(),
        ));
    }
    if servers.len() > MAX_MCP_JSON_IMPORT_SERVERS {
        return Err(AppError::InvalidInput(format!(
            "Too many MCP servers ({}, max {MAX_MCP_JSON_IMPORT_SERVERS})",
            servers.len()
        )));
    }
    Ok(servers)
}

fn looks_like_server_spec(value: &Value) -> bool {
    value.as_object().is_some_and(|spec| {
        spec.contains_key("command") || spec.contains_key("url") || spec.contains_key("type")
    })
}

fn merge_mcp_apps(existing: &McpApps, target: &McpApps) -> McpApps {
    let mut merged = existing.clone();
    for app in target.enabled_apps() {
        merged.set_enabled_for(&app, true);
    }
    merged
}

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

        // 处理禁用：若旧版本启用但新版本取消，则需要从该应用的 live 配置移除
        if prev_apps.claude && !server.apps.claude {
            Self::remove_server_from_app(state, &server.id, &AppType::Claude)?;
        }
        if prev_apps.codex && !server.apps.codex {
            Self::remove_server_from_app(state, &server.id, &AppType::Codex)?;
        }
        if prev_apps.gemini && !server.apps.gemini {
            Self::remove_server_from_app(state, &server.id, &AppType::Gemini)?;
        }
        if prev_apps.grokbuild && !server.apps.grokbuild {
            Self::remove_server_from_app(state, &server.id, &AppType::GrokBuild)?;
        }
        if prev_apps.opencode && !server.apps.opencode {
            Self::remove_server_from_app(state, &server.id, &AppType::OpenCode)?;
        }
        if prev_apps.hermes && !server.apps.hermes {
            Self::remove_server_from_app(state, &server.id, &AppType::Hermes)?;
        }

        // 同步到各个启用的应用
        Self::sync_server_to_apps(state, &server)?;

        Ok(())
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
            server.apps.set_enabled_for(&app, enabled);
            state.db.save_mcp_server(server)?;

            // 同步到对应应用
            if enabled {
                Self::sync_server_to_app(state, server, &app)?;
            } else {
                Self::remove_server_from_app(state, server_id, &app)?;
            }
        }

        Ok(())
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
        // Best-effort：各应用 live 文件互相独立。调用方已删除 DB 行，若在
        // 某个应用（如坏 config.toml）处短路，排在后面的应用会残留一个再也
        // 无法从 UI 管理、也不会被重投影清理的孤儿条目。全部尝试后再上报。
        let mut failures: Vec<(AppType, AppError)> = Vec::new();
        for app in server.apps.enabled_apps() {
            if let Err(err) = Self::remove_server_from_app(state, id, &app) {
                log::warn!("从 {app:?} 移除 MCP 服务器 '{id}' 失败: {err}");
                failures.push((app, err));
            }
        }

        if failures.len() <= 1 {
            return failures.pop().map_or(Ok(()), |(_, err)| Err(err));
        }
        Err(AppError::Message(format!(
            "部分应用移除 MCP 服务器 '{id}' 失败: {}",
            failures
                .iter()
                .map(|(app, err)| format!("{}: {err}", app.as_str()))
                .collect::<Vec<_>>()
                .join("; ")
        )))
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

        for server in servers.values() {
            if server.apps.is_enabled_for(app) {
                Self::sync_server_to_app(state, server, app)?;
            } else {
                Self::remove_server_from_app(state, &server.id, app)?;
            }
        }

        Ok(())
    }

    /// 从 Claude 导入 MCP（v3.7.0 已更新为统一结构）
    pub fn import_from_claude(state: &AppState) -> Result<usize, AppError> {
        // 创建临时 MultiAppConfig 用于导入
        let mut temp_config = crate::app_config::MultiAppConfig::default();

        // 调用原有的导入逻辑（从 mcp.rs）
        let count = crate::mcp::import_from_claude(&mut temp_config)?;

        let mut new_count = 0;

        // 如果有导入的服务器，保存到数据库
        if count > 0 {
            if let Some(servers) = &temp_config.mcp.servers {
                let mut existing = state.db.get_all_mcp_servers()?;
                for server in servers.values() {
                    // 已存在：仅启用 Claude，不覆盖其他字段（与导入模块语义保持一致）
                    let to_save = if let Some(existing_server) = existing.get(&server.id) {
                        let mut merged = existing_server.clone();
                        merged.apps.claude = true;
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

    /// 从 Codex 导入 MCP（v3.7.0 已更新为统一结构）
    pub fn import_from_codex(state: &AppState) -> Result<usize, AppError> {
        // 创建临时 MultiAppConfig 用于导入
        let mut temp_config = crate::app_config::MultiAppConfig::default();

        // 调用原有的导入逻辑（从 mcp.rs）
        let count = crate::mcp::import_from_codex(&mut temp_config)?;

        let mut new_count = 0;

        // 如果有导入的服务器，保存到数据库
        if count > 0 {
            if let Some(servers) = &temp_config.mcp.servers {
                let mut existing = state.db.get_all_mcp_servers()?;
                for server in servers.values() {
                    // 已存在：仅启用 Codex，不覆盖其他字段（与导入模块语义保持一致）
                    let to_save = if let Some(existing_server) = existing.get(&server.id) {
                        let mut merged = existing_server.clone();
                        merged.apps.codex = true;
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

    /// 从 Gemini 导入 MCP（v3.7.0 已更新为统一结构）
    pub fn import_from_gemini(state: &AppState) -> Result<usize, AppError> {
        // 创建临时 MultiAppConfig 用于导入
        let mut temp_config = crate::app_config::MultiAppConfig::default();

        // 调用原有的导入逻辑（从 mcp.rs）
        let count = crate::mcp::import_from_gemini(&mut temp_config)?;

        let mut new_count = 0;

        // 如果有导入的服务器，保存到数据库
        if count > 0 {
            if let Some(servers) = &temp_config.mcp.servers {
                let mut existing = state.db.get_all_mcp_servers()?;
                for server in servers.values() {
                    // 已存在：仅启用 Gemini，不覆盖其他字段（与导入模块语义保持一致）
                    let to_save = if let Some(existing_server) = existing.get(&server.id) {
                        let mut merged = existing_server.clone();
                        merged.apps.gemini = true;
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

    /// 从 Grok Build 的 `[mcp_servers]` 导入 MCP。
    pub fn import_from_grokbuild(state: &AppState) -> Result<usize, AppError> {
        let mut temp_config = crate::app_config::MultiAppConfig::default();
        let count = crate::mcp::import_from_grokbuild(&mut temp_config)?;
        let mut new_count = 0;

        if count > 0 {
            if let Some(servers) = &temp_config.mcp.servers {
                let mut existing = state.db.get_all_mcp_servers()?;
                for server in servers.values() {
                    let to_save = if let Some(existing_server) = existing.get(&server.id) {
                        let mut merged = existing_server.clone();
                        merged.apps.grokbuild = true;
                        merged
                    } else {
                        new_count += 1;
                        server.clone()
                    };
                    state.db.save_mcp_server(&to_save)?;
                    existing.insert(to_save.id.clone(), to_save);
                }
            }
        }
        Ok(new_count)
    }

    /// 从 OpenCode 导入 MCP（v3.9.2+ 新增）
    pub fn import_from_opencode(state: &AppState) -> Result<usize, AppError> {
        // 创建临时 MultiAppConfig 用于导入
        let mut temp_config = crate::app_config::MultiAppConfig::default();

        // 调用原有的导入逻辑（从 mcp/opencode.rs）
        let count = crate::mcp::import_from_opencode(&mut temp_config)?;

        let mut new_count = 0;

        // 如果有导入的服务器，保存到数据库
        if count > 0 {
            if let Some(servers) = &temp_config.mcp.servers {
                let mut existing = state.db.get_all_mcp_servers()?;
                for server in servers.values() {
                    // 已存在：仅启用 OpenCode，不覆盖其他字段（与导入模块语义保持一致）
                    let to_save = if let Some(existing_server) = existing.get(&server.id) {
                        let mut merged = existing_server.clone();
                        merged.apps.opencode = true;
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

    /// 从 Hermes 导入 MCP
    pub fn import_from_hermes(state: &AppState) -> Result<usize, AppError> {
        // 创建临时 MultiAppConfig 用于导入
        let mut temp_config = crate::app_config::MultiAppConfig::default();

        // 调用导入逻辑（从 mcp/hermes.rs）
        let count = crate::mcp::import_from_hermes(&mut temp_config)?;

        let mut new_count = 0;

        // 如果有导入的服务器，保存到数据库
        if count > 0 {
            if let Some(servers) = &temp_config.mcp.servers {
                let mut existing = state.db.get_all_mcp_servers()?;
                for server in servers.values() {
                    // 已存在：仅启用 Hermes，不覆盖其他字段（与导入模块语义保持一致）
                    let to_save = if let Some(existing_server) = existing.get(&server.id) {
                        let mut merged = existing_server.clone();
                        merged.apps.hermes = true;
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

    /// Imports a `{id: spec}` map of MCP servers for `target_apps`.
    ///
    /// An id that already exists keeps its stored spec and only gains the
    /// target app flags. A new id is validated first and inserted with the
    /// `imported` tag. Each entry succeeds or fails on its own; failures are
    /// reported in [`McpImportResult::failed`] instead of aborting the batch.
    pub fn import_servers_from_map(
        state: &AppState,
        servers: &Map<String, Value>,
        target_apps: &McpApps,
    ) -> Result<McpImportResult, AppError> {
        let existing_servers = state.db.get_all_mcp_servers()?;

        let mut imported_ids = Vec::new();
        let mut failed = Vec::new();

        for (id, server_spec) in servers {
            let server = if let Some(existing) = existing_servers.get(id) {
                log::info!("MCP server '{id}' already exists, merging apps only");
                McpServer {
                    apps: merge_mcp_apps(&existing.apps, target_apps),
                    ..existing.clone()
                }
            } else {
                let validation = if id.trim().is_empty() {
                    Err(AppError::InvalidInput(
                        "MCP server id must not be empty".to_string(),
                    ))
                } else {
                    mcp::validate_server_spec(server_spec)
                };
                if let Err(e) = validation {
                    log::warn!("Skipping invalid MCP server '{id}': {e}");
                    failed.push(McpImportError {
                        id: id.clone(),
                        error: e.to_string(),
                    });
                    continue;
                }
                log::info!("Creating new MCP server: {id}");
                McpServer {
                    id: id.clone(),
                    name: id.clone(),
                    server: server_spec.clone(),
                    apps: target_apps.clone(),
                    description: None,
                    homepage: None,
                    docs: None,
                    tags: vec!["imported".to_string()],
                }
            };

            match Self::upsert_server(state, server) {
                Ok(()) => {
                    log::info!("Successfully imported/updated MCP server: {id}");
                    imported_ids.push(id.clone());
                }
                Err(e) => {
                    log::warn!("Failed to import MCP server '{id}': {e}");
                    failed.push(McpImportError {
                        id: id.clone(),
                        error: e.to_string(),
                    });
                }
            }
        }

        Ok(McpImportResult {
            imported_count: imported_ids.len(),
            imported_ids,
            failed,
        })
    }

    /// Imports the MCP servers contained in pasted JSON text (see
    /// [`parse_mcp_servers_json`] for the accepted shapes) for `target_apps`.
    pub fn import_from_json_text(
        state: &AppState,
        text: &str,
        target_apps: &McpApps,
    ) -> Result<McpImportResult, AppError> {
        let servers = parse_mcp_servers_json(text)?;
        Self::import_servers_from_map(state, &servers, target_apps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ids(map: &Map<String, Value>) -> Vec<&str> {
        map.keys().map(String::as_str).collect()
    }

    #[test]
    fn enabled_apps_merge_covers_every_supported_mcp_client() {
        let existing = McpApps {
            claude: true,
            ..McpApps::default()
        };
        let target = McpApps {
            codex: true,
            gemini: true,
            grokbuild: true,
            opencode: true,
            hermes: true,
            ..McpApps::default()
        };
        let merged = merge_mcp_apps(&existing, &target);

        assert!(merged.claude);
        assert!(merged.codex);
        assert!(merged.gemini);
        assert!(merged.grokbuild);
        assert!(merged.opencode);
        assert!(merged.hermes);
    }

    #[test]
    fn parses_mcp_servers_block_ignoring_other_keys() {
        let text = r#"{"globalShortcut": "x", "mcpServers": {"a": {"command": "npx"}, "b": {"type": "http", "url": "https://x"}}}"#;
        let servers = parse_mcp_servers_json(text).expect("parse");
        assert_eq!(ids(&servers), vec!["a", "b"]);
    }

    #[test]
    fn parses_bare_server_map() {
        let servers =
            parse_mcp_servers_json(r#"{"a": {"command": "uvx"}, "b": {"url": "https://x"}}"#)
                .expect("parse");
        assert_eq!(ids(&servers), vec!["a", "b"]);
    }

    #[test]
    fn parses_fragment_with_trailing_comma() {
        let text = "  \"fetch\": {\"command\": \"uvx\", \"args\": [\"mcp-server-fetch\"]},\n";
        let servers = parse_mcp_servers_json(text).expect("parse");
        assert_eq!(ids(&servers), vec!["fetch"]);
        assert_eq!(
            servers["fetch"],
            json!({"command": "uvx", "args": ["mcp-server-fetch"]})
        );
    }

    #[test]
    fn rejects_empty_invalid_and_non_server_json() {
        for text in [
            "",
            "   ",
            "{not json",
            "[1, 2]",
            r#"{"command": "npx", "args": []}"#,
            r#"{"a": {"foo": 1}}"#,
            "{}",
            r#"{"mcpServers": {}}"#,
            r#"{"mcpServers": []}"#,
        ] {
            let err = parse_mcp_servers_json(text).expect_err(text);
            assert!(matches!(err, AppError::InvalidInput(_)), "{text}: {err:?}");
        }
    }

    #[test]
    fn rejects_oversized_text_and_too_many_servers() {
        let oversized = format!(
            r#"{{"a": {{"command": "x", "pad": "{}"}}}}"#,
            "x".repeat(MAX_MCP_JSON_IMPORT_BYTES)
        );
        let err = parse_mcp_servers_json(&oversized).expect_err("oversized");
        assert!(err.to_string().contains("too large"), "{err}");

        let mut many = Map::new();
        for i in 0..=MAX_MCP_JSON_IMPORT_SERVERS {
            many.insert(format!("s{i}"), json!({"command": "x"}));
        }
        let text = json!({ "mcpServers": many }).to_string();
        let err = parse_mcp_servers_json(&text).expect_err("too many");
        assert!(err.to_string().contains("Too many"), "{err}");

        many.remove("s0");
        let text = json!({ "mcpServers": many }).to_string();
        assert_eq!(
            parse_mcp_servers_json(&text).expect("at limit").len(),
            MAX_MCP_JSON_IMPORT_SERVERS
        );
    }
}
