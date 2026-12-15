use indexmap::IndexMap;
use serde::Serialize;

use crate::app_config::{AppType, McpApps, McpServer};
use crate::error::AppError;
use crate::mcp::{self, McpLiveDoc, McpTarget};
use crate::store::AppState;

/// 导入时无法处理的一项（或整体失败的一个应用，此时 `id` 为空）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpImportIssue {
    pub app: String,
    pub id: String,
    pub reason: String,
}

/// "从应用导入" 的结果，供 UI 展示被跳过的条目及原因。
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpImportReport {
    /// 新建的服务器数量
    pub imported: usize,
    /// 被跳过的 live 条目（无效/未知类型等）
    pub skipped: Vec<McpImportIssue>,
    /// 与数据库中同 id 服务器定义不同、因而未为该应用启用的条目
    pub conflicts: Vec<McpImportIssue>,
    /// 整个配置文件无法读取的应用
    pub failed_apps: Vec<McpImportIssue>,
}

/// Emitted with a `Vec<McpImportIssue>` when servers enabled for an app could
/// not be written to its live config because their stored spec is invalid.
pub const EVENT_MCP_PROJECTION_SKIPPED: &str = "mcp-projection-skipped";

/// Result of [`McpService::import_unmanaged_live_servers`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnmanagedLiveImport {
    /// Live servers now stored (or enabled) in the database for the app.
    pub imported: Vec<String>,
    /// Live servers the switch will remove: invalid, or a different definition
    /// of an id the database already holds.
    pub dropped: Vec<String>,
}

/// MCP 相关业务逻辑（v3.7.0 统一结构）
pub struct McpService;

impl McpService {
    /// 获取所有 MCP 服务器（统一结构）
    pub fn get_all_servers(state: &AppState) -> Result<IndexMap<String, McpServer>, AppError> {
        state.db.get_all_mcp_servers()
    }

    /// 添加或更新 MCP 服务器
    ///
    /// Best-effort per app: one app's broken live file does not stop the new spec
    /// from reaching the others. Failures are aggregated into one error that
    /// names only the failing apps.
    pub fn upsert_server(state: &AppState, mut server: McpServer) -> Result<(), AppError> {
        // 先校验并规范化：无效定义既不进数据库，也不写任何 live 文件
        server.server = mcp::normalize_and_validate(&server.server)?;

        // 读取旧状态：用于处理“编辑时取消勾选某个应用”的场景（需要从对应 live 配置中移除）
        let prev_apps = state
            .db
            .get_all_mcp_servers()?
            .get(&server.id)
            .map(|s| s.apps.clone())
            .unwrap_or_default();

        state.db.save_mcp_server(&server)?;

        let mut failures = Vec::new();

        // 处理禁用：若旧版本启用但新版本取消，则需要从该应用的 live 配置移除
        for app in prev_apps.enabled_apps() {
            if !server.apps.is_enabled_for(&app) {
                if let Err(err) = Self::disable_server_in_app(state, &server.id, &app) {
                    failures.push((app, err));
                }
            }
        }

        // 同步到各个启用的应用
        failures.extend(Self::sync_server_to_apps(state, &server));

        Self::per_app_result(&server.id, failures)
    }

    /// 删除 MCP 服务器
    ///
    /// 先从每个启用的应用移除（逐应用 best-effort），全部成功才删除数据库行。
    /// 有应用失败时保留该行、只保留失败的应用为启用，并返回点名这些应用的
    /// 错误：服务器仍在列表里，用户修好文件后可以再次删除重试。
    pub fn delete_server(state: &AppState, id: &str) -> Result<bool, AppError> {
        let Some(server) = state.db.get_all_mcp_servers()?.shift_remove(id) else {
            return Ok(false);
        };

        let failures = Self::remove_server_from_all_apps(state, id, &server);
        if failures.is_empty() {
            state.db.delete_mcp_server(id)?;
            return Ok(true);
        }

        let mut narrowed = server.clone();
        narrowed.apps = McpApps::default();
        for (app, _) in &failures {
            narrowed.apps.set_enabled_for(app, true);
        }
        state.db.save_mcp_server(&narrowed)?;
        Self::per_app_result(id, failures).map(|_| false)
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
            if enabled {
                // 旧数据可能是在校验加入之前保存的：启用前先校验，避免写出坏条目
                server.server = mcp::normalize_and_validate(&server.server)?;
            }
            server.apps.set_enabled_for(&app, enabled);
            state.db.save_mcp_server(server)?;

            // 同步到对应应用
            let result = if enabled {
                Self::sync_server_to_app(state, server, &app)
            } else {
                Self::disable_server_in_app(state, server_id, &app)
            };
            if let Err(err) = result {
                return Self::per_app_result(server_id, vec![(app, err)]);
            }
        }

        Ok(())
    }

    /// 把逐应用收集到的失败聚合成一个点名失败应用的错误。
    fn per_app_result(id: &str, failures: Vec<(AppType, AppError)>) -> Result<(), AppError> {
        if failures.is_empty() {
            return Ok(());
        }
        for (app, err) in &failures {
            log::warn!("MCP 服务器 '{id}' 同步到 {} 失败: {err}", app.as_str());
        }
        let detail: Vec<String> = failures
            .iter()
            .map(|(app, err)| format!("{}: {err}", app.as_str()))
            .collect();
        Err(AppError::Message(format!(
            "MCP 服务器 '{id}' 在以下应用同步失败: {}",
            detail.join("; ")
        )))
    }

    /// 将 MCP 服务器同步到所有启用的应用（逐应用 best-effort），返回失败的应用
    fn sync_server_to_apps(state: &AppState, server: &McpServer) -> Vec<(AppType, AppError)> {
        server
            .apps
            .enabled_apps()
            .into_iter()
            .filter_map(|app| {
                Self::sync_server_to_app(state, server, &app)
                    .err()
                    .map(|err| (app, err))
            })
            .collect()
    }

    /// 将 MCP 服务器同步到指定应用（读一次、写至多一次）
    fn sync_server_to_app(
        _state: &AppState,
        server: &McpServer,
        app: &AppType,
    ) -> Result<(), AppError> {
        Self::edit_app(app, |doc| doc.upsert(&server.id, &server.server))
    }

    /// 在 `app` 的 live 配置上执行一组编辑：读取一次、保存一次（无变化不写盘）。
    /// 没有 MCP live 配置的应用（Claude Desktop、OpenClaw）或未安装的应用直接跳过。
    fn edit_app(
        app: &AppType,
        ops: impl FnOnce(&mut dyn McpLiveDoc) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        match mcp::target(app) {
            Some(target) => mcp::edit_target(target, ops).map(|_| ()),
            None => {
                log::debug!("{} 不使用 CC Switch MCP 同步，跳过", app.as_str());
                Ok(())
            }
        }
    }

    /// 从所有曾启用过该服务器的应用中移除（逐应用 best-effort），返回失败的应用。
    ///
    /// OpenCode / Hermes 停用时只写 `enabled: false` 而保留条目，所以即使该应用
    /// 未启用也要尝试移除；这些"顺带清理"的失败只记日志，不算失败的应用。
    fn remove_server_from_all_apps(
        state: &AppState,
        id: &str,
        server: &McpServer,
    ) -> Vec<(AppType, AppError)> {
        let mut failures = Vec::new();
        for app in server.apps.enabled_apps() {
            if let Err(err) = Self::remove_server_from_app(state, id, &app) {
                failures.push((app, err));
            }
        }
        let mut single = IndexMap::new();
        single.insert(id.to_string(), server.clone());
        for target in mcp::targets() {
            let app = target.app();
            if !target.keeps_disabled_entries() || server.apps.is_enabled_for(&app) {
                continue;
            }
            let result = Self::edit_app(&app, |doc| {
                // 用户自己的同 id 定义（导入冲突）不是 CC Switch 的，不删
                if Self::foreign_live_entries(doc, &app, &single).contains(id) {
                    return Ok(());
                }
                doc.remove(id)
            });
            if let Err(err) = result {
                log::warn!(
                    "清理 {} 中已停用的 MCP 服务器 '{id}' 失败: {err}",
                    app.as_str()
                );
            }
        }
        failures
    }

    /// 从该服务器曾启用的所有应用 live 配置中移除它（不改数据库）。
    /// 用于数据库被整体替换（如恢复备份）后清理已不存在于数据库中的服务器。
    pub(crate) fn remove_server_from_live(
        state: &AppState,
        server: &McpServer,
    ) -> Result<(), AppError> {
        let failures = Self::remove_server_from_all_apps(state, &server.id, server);
        Self::per_app_result(&server.id, failures)
    }

    /// 在某个应用中停用服务器（服务器本身仍存在）。
    ///
    /// 有原生 `enabled` 开关的应用（OpenCode、Hermes）写 `enabled: false` 并保留
    /// 条目及其应用专属字段（timeout、oauth/auth、tools…），重新启用时不丢配置。
    /// 其他应用没有该开关，从 live 中移除条目。
    fn disable_server_in_app(_state: &AppState, id: &str, app: &AppType) -> Result<(), AppError> {
        Self::edit_app(app, |doc| doc.disable(id))
    }

    /// 从某个应用的 live 配置中彻底移除服务器条目（删除服务器时使用）。
    fn remove_server_from_app(_state: &AppState, id: &str, app: &AppType) -> Result<(), AppError> {
        Self::edit_app(app, |doc| doc.remove(id))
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

    /// 数据库中未为 `app` 启用、但该应用 live 里存在同 id 且定义不同的条目
    /// （用户自己的定义，见导入冲突）。读取失败时返回空集，沿用原行为。
    fn foreign_live_entries(
        doc: &dyn McpLiveDoc,
        app: &AppType,
        servers: &IndexMap<String, McpServer>,
    ) -> std::collections::HashSet<String> {
        if !servers.values().any(|s| !s.apps.is_enabled_for(app)) {
            return Default::default();
        }
        let Ok(live) = doc.read_servers(&mut Vec::new()) else {
            return Default::default();
        };
        live.into_iter()
            .filter(|l| {
                servers.get(&l.id).is_some_and(|s| {
                    !s.apps.is_enabled_for(app) && !mcp::specs_equivalent(&s.server, &l.server)
                })
            })
            .map(|l| l.id)
            .collect()
    }

    fn project_servers_to_app(
        _state: &AppState,
        servers: &IndexMap<String, McpServer>,
        app: &AppType,
    ) -> Result<(), AppError> {
        match mcp::target(app) {
            Some(target) => Self::project_servers_to_target(target, servers).map(|_| ()),
            None => Ok(()),
        }
    }

    /// 把数据库中的启用状态投影到一个应用：live 文件读取一次，所有 upsert /
    /// 停用在内存中完成，最后至多写一次（无变化不写）。返回是否写盘。
    fn project_servers_to_target(
        target: &dyn McpTarget,
        servers: &IndexMap<String, McpServer>,
    ) -> Result<bool, AppError> {
        let mut skipped = Vec::new();
        let result = Self::project_servers_to_target_reporting(target, servers, &mut skipped);
        if !skipped.is_empty() {
            crate::usage_events::emit_app_event(EVENT_MCP_PROJECTION_SKIPPED, skipped);
        }
        result
    }

    /// [`Self::project_servers_to_target`] without the event: invalid servers
    /// that could not be written are appended to `skipped`.
    fn project_servers_to_target_reporting(
        target: &dyn McpTarget,
        servers: &IndexMap<String, McpServer>,
        skipped: &mut Vec<McpImportIssue>,
    ) -> Result<bool, AppError> {
        let app = target.app();
        mcp::edit_target(target, |doc| {
            let foreign = Self::foreign_live_entries(doc, &app, servers);
            for server in servers.values() {
                if server.apps.is_enabled_for(&app) {
                    // 单条无效定义（旧数据）只跳过自身，不阻断其余服务器的投影
                    match mcp::normalize_and_validate(&server.server) {
                        Ok(spec) => doc.upsert(&server.id, &spec)?,
                        Err(err) => {
                            log::warn!(
                                "跳过向 {} 投影无效的 MCP 服务器 '{}': {err}",
                                app.as_str(),
                                server.id
                            );
                            skipped.push(McpImportIssue {
                                app: app.as_str().to_string(),
                                id: server.id.clone(),
                                reason: err.to_string(),
                            });
                        }
                    }
                } else if foreign.contains(&server.id) {
                    // 该应用里同 id 的条目是用户自己的另一份定义（导入冲突），
                    // 不是 CC Switch 写的：不删除、不停用。
                    log::debug!(
                        "跳过 {} 中与数据库定义不同的 MCP 条目 '{}'",
                        app.as_str(),
                        server.id
                    );
                } else {
                    doc.disable(&server.id)?;
                }
            }
            Ok(())
        })
    }

    /// 从 Claude 导入 MCP（v3.7.0 已更新为统一结构）
    pub fn import_from_claude(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::Claude, &mut McpImportReport::default())
    }

    /// 从 Codex 导入 MCP（v3.7.0 已更新为统一结构）
    pub fn import_from_codex(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::Codex, &mut McpImportReport::default())
    }

    /// 从 Gemini 导入 MCP（v3.7.0 已更新为统一结构）
    pub fn import_from_gemini(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::Gemini, &mut McpImportReport::default())
    }

    /// 从 Grok Build 的 `[mcp_servers]` 导入 MCP。
    pub fn import_from_grokbuild(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::GrokBuild, &mut McpImportReport::default())
    }

    /// 从 OpenCode 导入 MCP（v3.9.2+ 新增）
    pub fn import_from_opencode(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::OpenCode, &mut McpImportReport::default())
    }

    /// 从 Hermes 导入 MCP
    pub fn import_from_hermes(state: &AppState) -> Result<usize, AppError> {
        Self::import_from_app(state, &AppType::Hermes, &mut McpImportReport::default())
    }

    /// 读取某应用 live 配置中的 MCP 服务器（统一格式），不改数据库。
    /// 无法导入的条目追加到 `skips`。
    fn read_live_servers(
        app: &AppType,
        skips: &mut mcp::ImportSkips,
    ) -> Result<Vec<McpServer>, AppError> {
        match mcp::target(app) {
            Some(target) => target.load()?.read_servers(skips),
            None => Ok(Vec::new()),
        }
    }

    /// 所有应用共用的导入循环：把 `app` live 配置中的服务器写入数据库，
    /// 返回新建的服务器数量；无法导入的条目记入 `report.skipped`。
    ///
    /// 已存在的服务器：仅启用该应用，不覆盖其他字段。
    /// 导入是读取已有配置，不应反向写回任何应用的 live 配置；
    /// 显式编辑、启用/禁用或手动同步时再执行写回。
    fn import_from_app(
        state: &AppState,
        app: &AppType,
        report: &mut McpImportReport,
    ) -> Result<usize, AppError> {
        let mut skips = Vec::new();
        let live_servers = Self::read_live_servers(app, &mut skips);
        // 解析整份文件失败时 skips 可能已有部分条目，照样上报
        for (id, reason) in skips {
            report.skipped.push(McpImportIssue {
                app: app.as_str().to_string(),
                id,
                reason,
            });
        }
        let live_servers = live_servers?;

        let mut new_count = 0;
        if live_servers.is_empty() {
            return Ok(0);
        }
        let mut existing = state.db.get_all_mcp_servers()?;
        for server in live_servers {
            let to_save = if let Some(existing_server) = existing.get(&server.id) {
                if !existing_server.apps.is_enabled_for(app)
                    && !mcp::specs_equivalent(&existing_server.server, &server.server)
                {
                    // 同 id 但定义不同（路径、令牌、传输方式…）：合并会让下一次
                    // 投影用已有定义覆盖该应用自己的条目。不启用，记为冲突。
                    log::warn!(
                        "MCP 服务器 '{}' 在 {} 中的定义与已有定义不同，未启用",
                        server.id,
                        app.as_str()
                    );
                    report.conflicts.push(McpImportIssue {
                        app: app.as_str().to_string(),
                        id: server.id.clone(),
                        reason: "a different server with the same id already exists".into(),
                    });
                    continue;
                }
                let mut merged = existing_server.clone();
                // live 里被用户关掉（OpenCode/Hermes 的 enabled: false）时不启用
                if server.apps.is_enabled_for(app) {
                    merged.apps.set_enabled_for(app, true);
                }
                merged
            } else {
                new_count += 1;
                server
            };

            state.db.save_mcp_server(&to_save)?;
            existing.insert(to_save.id.clone(), to_save);
        }

        Ok(new_count)
    }

    /// `app` live 配置中数据库不认识的 MCP 服务器 id（只读，不改数据库）。
    ///
    /// Codex / Grok Build 切换会整体重写 config.toml，之后只从数据库重投影
    /// `[mcp_servers]`：用户手写但从未导入的条目会随之消失。切换前用它
    /// 发出警告，提示用户先导入。
    pub fn unmanaged_live_server_ids(
        state: &AppState,
        app: &AppType,
    ) -> Result<Vec<String>, AppError> {
        let live_servers = Self::read_live_servers(app, &mut Vec::new())?;
        if live_servers.is_empty() {
            return Ok(Vec::new());
        }
        let existing = state.db.get_all_mcp_servers()?;
        Ok(live_servers
            .into_iter()
            .map(|s| s.id)
            .filter(|id| !existing.contains_key(id))
            .collect())
    }

    /// 切换前把 `app` live 配置中的 MCP 服务器并入数据库（为该应用启用）。
    ///
    /// Codex / Grok Build 切换会整体重写 config.toml 并只从数据库重投影
    /// `[mcp_servers]`，先导入才能让用户手写的条目随切换保留：
    /// - 数据库没有的 id：校验并规范化后导入；无效定义记为 `dropped`。
    /// - 同 id 且定义等价：确保为该应用启用（否则重投影会把它去掉）。
    /// - 同 id 但定义不同：数据库定义不被覆盖，live 里的这一份会随切换消失，
    ///   记为 `dropped` 告知用户。
    pub fn import_unmanaged_live_servers(
        state: &AppState,
        app: &AppType,
    ) -> Result<UnmanagedLiveImport, AppError> {
        let mut skips = Vec::new();
        let live_servers = Self::read_live_servers(app, &mut skips)?;
        let mut outcome = UnmanagedLiveImport {
            dropped: skips.into_iter().map(|(id, _)| id).collect(),
            ..Default::default()
        };
        if live_servers.is_empty() {
            return Ok(outcome);
        }
        let existing = state.db.get_all_mcp_servers()?;
        for mut server in live_servers {
            if let Some(known) = existing.get(&server.id) {
                if !mcp::specs_equivalent(&known.server, &server.server) {
                    outcome.dropped.push(server.id);
                } else if !known.apps.is_enabled_for(app) && server.apps.is_enabled_for(app) {
                    let mut merged = known.clone();
                    merged.apps.set_enabled_for(app, true);
                    state.db.save_mcp_server(&merged)?;
                    outcome.imported.push(server.id);
                }
                continue;
            }
            match mcp::normalize_and_validate(&server.server) {
                Ok(spec) => {
                    server.server = spec;
                    server.apps.set_enabled_for(app, true);
                    state.db.save_mcp_server(&server)?;
                    outcome.imported.push(server.id);
                }
                Err(err) => {
                    log::warn!(
                        "无法导入 {} 中的 MCP 服务器 '{}': {err}",
                        app.as_str(),
                        server.id
                    );
                    outcome.dropped.push(server.id);
                }
            }
        }
        Ok(outcome)
    }

    /// 从所有支持 MCP 的应用导入服务器，返回新导入的数量。
    ///
    /// Best-effort：单个应用导入失败（如坏 config.toml）不阻断其余应用；
    /// 全部跑完后若有失败，聚合成一个错误上报——历史实现逐应用
    /// `unwrap_or(0)` 吞错，坏文件只会表现为"导入成功 0 个"，用户
    /// 无从得知哪个应用出了问题。
    pub fn import_from_all_apps(state: &AppState) -> Result<usize, AppError> {
        let report = Self::import_from_all_apps_with_report(state);
        if report.failed_apps.is_empty() {
            Ok(report.imported)
        } else {
            let failures: Vec<String> = report
                .failed_apps
                .iter()
                .map(|f| format!("{}: {}", f.app, f.reason))
                .collect();
            Err(AppError::Message(format!(
                "已导入 {} 个，部分应用导入失败: {}",
                report.imported,
                failures.join("; ")
            )))
        }
    }

    /// 同 [`Self::import_from_all_apps`]，但返回完整报告：新导入数量、
    /// 被跳过的条目（含原因）以及整体失败的应用，供 UI 逐项展示。
    pub fn import_from_all_apps_with_report(state: &AppState) -> McpImportReport {
        let mut report = McpImportReport::default();
        for app in mcp::targets().iter().map(|t| t.app()) {
            match Self::import_from_app(state, &app, &mut report) {
                Ok(count) => report.imported += count,
                Err(err) => {
                    log::warn!("从 {} 导入 MCP 失败: {err}", app.as_str());
                    report.failed_apps.push(McpImportIssue {
                        app: app.as_str().to_string(),
                        id: String::new(),
                        reason: err.to_string(),
                    });
                }
            }
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    /// Shared state of an in-memory target that counts loads and actual writes.
    #[derive(Default)]
    struct Counters {
        live: Mutex<BTreeMap<String, Value>>,
        loads: AtomicUsize,
        writes: AtomicUsize,
    }

    #[derive(Default)]
    struct CountingTarget(Arc<Counters>);

    struct CountingDoc {
        counters: Arc<Counters>,
        original: BTreeMap<String, Value>,
        servers: BTreeMap<String, Value>,
    }

    impl McpTarget for CountingTarget {
        fn app(&self) -> AppType {
            AppType::Claude
        }
        fn should_sync(&self) -> bool {
            true
        }
        fn config_path(&self) -> std::path::PathBuf {
            std::env::temp_dir().join("cc-switch-counting-target.json")
        }
        fn load(&self) -> Result<Box<dyn McpLiveDoc>, AppError> {
            self.0.loads.fetch_add(1, Ordering::SeqCst);
            let original = self.0.live.lock().unwrap().clone();
            Ok(Box::new(CountingDoc {
                counters: Arc::clone(&self.0),
                servers: original.clone(),
                original,
            }))
        }
    }

    impl McpLiveDoc for CountingDoc {
        fn read_servers(&self, _skips: &mut mcp::ImportSkips) -> Result<Vec<McpServer>, AppError> {
            Ok(self
                .original
                .iter()
                .map(|(id, spec)| McpServer::imported(id, spec.clone(), &AppType::Claude))
                .collect())
        }
        fn upsert(&mut self, id: &str, spec: &Value) -> Result<(), AppError> {
            self.servers.insert(id.to_string(), spec.clone());
            Ok(())
        }
        fn remove(&mut self, id: &str) -> Result<(), AppError> {
            self.servers.remove(id);
            Ok(())
        }
        fn save(self: Box<Self>) -> Result<bool, AppError> {
            if self.servers == self.original {
                return Ok(false);
            }
            self.counters.writes.fetch_add(1, Ordering::SeqCst);
            *self.counters.live.lock().unwrap() = self.servers;
            Ok(true)
        }
    }

    fn servers(n: usize, enabled: impl Fn(usize) -> bool) -> IndexMap<String, McpServer> {
        (0..n)
            .map(|i| {
                let id = format!("srv-{i:02}");
                let mut server = McpServer::imported(
                    &id,
                    json!({"type": "stdio", "command": format!("cmd{i}")}),
                    &AppType::Claude,
                );
                server.apps.set_enabled_for(&AppType::Claude, enabled(i));
                (id, server)
            })
            .collect()
    }

    #[test]
    fn projection_loads_once_and_writes_at_most_once_per_target() {
        let target = CountingTarget::default();
        let counters = Arc::clone(&target.0);
        let all = servers(20, |i| i % 2 == 0);

        assert!(McpService::project_servers_to_target(&target, &all).unwrap());
        assert_eq!(counters.loads.load(Ordering::SeqCst), 1);
        assert_eq!(counters.writes.load(Ordering::SeqCst), 1);
        assert_eq!(counters.live.lock().unwrap().len(), 10);

        // Nothing changed: still one load, but no write.
        assert!(!McpService::project_servers_to_target(&target, &all).unwrap());
        assert_eq!(counters.loads.load(Ordering::SeqCst), 2);
        assert_eq!(counters.writes.load(Ordering::SeqCst), 1);

        // Disabling everything is again a single write.
        let none = servers(20, |_| false);
        assert!(McpService::project_servers_to_target(&target, &none).unwrap());
        assert_eq!(counters.writes.load(Ordering::SeqCst), 2);
        assert!(counters.live.lock().unwrap().is_empty());
    }

    #[test]
    fn projection_reports_invalid_servers_it_skipped() {
        let target = CountingTarget::default();
        let counters = Arc::clone(&target.0);
        let mut all = servers(3, |_| true);
        all.get_mut("srv-01").unwrap().server = json!({"type": "stdio", "command": " "});

        let mut skipped = Vec::new();
        assert!(
            McpService::project_servers_to_target_reporting(&target, &all, &mut skipped).unwrap()
        );
        assert_eq!(counters.live.lock().unwrap().len(), 2);
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].id, "srv-01");
        assert_eq!(skipped[0].app, "claude");
        assert!(!skipped[0].reason.is_empty());
    }

    #[cfg(unix)]
    fn inode(path: &std::path::Path) -> u64 {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).unwrap().ino()
    }

    #[cfg(unix)]
    #[test]
    #[serial_test::serial]
    fn real_targets_write_once_then_skip_unchanged_projection() {
        let home = crate::test_support::TestHome::new();
        std::fs::create_dir_all(home.path().join(".codex")).unwrap();
        std::fs::create_dir_all(home.path().join(".gemini")).unwrap();
        let codex_path = crate::codex_config::get_codex_config_path();
        std::fs::write(&codex_path, "# keep me\nmodel = \"x\"\n").unwrap();

        let mut all = servers(20, |_| false);
        for server in all.values_mut() {
            server.apps.set_enabled_for(&AppType::Codex, true);
            server.apps.set_enabled_for(&AppType::Gemini, true);
        }

        for app in [AppType::Codex, AppType::Gemini] {
            let target = mcp::target(&app).unwrap();
            assert!(McpService::project_servers_to_target(target, &all).unwrap());
        }
        let codex_text = std::fs::read_to_string(&codex_path).unwrap();
        assert!(codex_text.starts_with("# keep me"), "{codex_text}");
        assert_eq!(
            codex_text.matches("[mcp_servers.").count(),
            20,
            "{codex_text}"
        );
        let gemini_path = crate::gemini_mcp::user_config_path();
        let gemini: Value =
            serde_json::from_str(&std::fs::read_to_string(&gemini_path).unwrap()).unwrap();
        assert_eq!(gemini["mcpServers"].as_object().unwrap().len(), 20);

        // Re-projecting the same state does not touch either file.
        let before = (inode(&codex_path), inode(&gemini_path));
        for app in [AppType::Codex, AppType::Gemini] {
            let target = mcp::target(&app).unwrap();
            assert!(!McpService::project_servers_to_target(target, &all).unwrap());
        }
        assert_eq!((inode(&codex_path), inode(&gemini_path)), before);
    }
}
