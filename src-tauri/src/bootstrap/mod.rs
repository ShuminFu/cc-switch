//! 启动阶段的一次性导入与迁移（REF-15）
//!
//! 从 `lib.rs::run()` 的 setup 闭包拆出：默认 Skills 仓库、Skills SSOT 迁移、
//! live 配置导入与官方预设、累加模式应用同步、OMO、MCP 与提示词的首次导入。
//! 每一步独立判断、失败只记日志，不阻断启动。

pub(crate) mod deeplink;
pub(crate) mod handlers;
pub(crate) mod logging;
pub(crate) mod setup;
pub(crate) mod storage;
pub(crate) mod tray;

#[allow(unused_imports)]
use crate::*;

/// 按表独立判断的启动导入（各类数据独立检查，互不影响）
pub(crate) fn run_startup_imports(app_state: &AppState) {
    // ============================================================
    // 按表独立判断的导入逻辑（各类数据独立检查，互不影响）
    // ============================================================

    // 1. 初始化默认 Skills 仓库（已有内置检查：表非空则跳过）
    match app_state.db.init_default_skill_repos() {
        Ok(count) if count > 0 => {
            log::info!("✓ Initialized {count} default skill repositories");
        }
        Ok(_) => {} // 表非空，静默跳过
        Err(e) => log::warn!("✗ Failed to initialize default skill repos: {e}"),
    }

    // 1.1. Skills 统一管理迁移：当数据库迁移到 v3 结构后，自动从各应用目录导入到 SSOT
    // 触发条件由 schema 迁移设置 settings.skills_ssot_migration_pending = true 控制。
    match app_state.db.get_setting("skills_ssot_migration_pending") {
        Ok(Some(flag)) if flag == "true" || flag == "1" => {
            // 安全保护：如果用户已经有 v3 结构的 Skills 数据，就不要自动清空重建。
            let has_existing = app_state
                .db
                .get_all_installed_skills()
                .map(|skills| !skills.is_empty())
                .unwrap_or(false);

            if has_existing {
                log::info!(
                    "Detected skills_ssot_migration_pending but skills table not empty; skipping auto import."
                );
                let _ = app_state
                    .db
                    .set_setting("skills_ssot_migration_pending", "false");
            } else {
                match crate::services::skill::migrate_skills_to_ssot(&app_state.db) {
                    Ok(count) => {
                        log::info!("✓ Auto imported {count} skill(s) into SSOT");
                        if count > 0 {
                            crate::init_status::set_skills_migration_result(count);
                        }
                        let _ = app_state
                            .db
                            .set_setting("skills_ssot_migration_pending", "false");
                    }
                    Err(e) => {
                        log::warn!("✗ Failed to auto import legacy skills to SSOT: {e}");
                        crate::init_status::set_skills_migration_error(e.to_string());
                        // 保留 pending 标志，方便下次启动重试
                    }
                }
            }
        }
        Ok(_) => {} // 未开启迁移标志，静默跳过
        Err(e) => log::warn!("✗ Failed to read skills migration flag: {e}"),
    }

    // 1.5. 自动导入 live 配置 + seed 官方预设供应商（Claude / Codex / Gemini）
    //
    // 先 import 后 seed 是有意为之：先把用户手动配置的 settings.json / auth.json / .env
    // 落成 "default" provider 设为 current，再追加官方预设（is_current=false）。
    // 这样用户切到官方预设时，回填机制会保护原 live 配置不丢失。
    //
    // 捕获首次运行快照：所有全新装用户都会看到欢迎弹窗介绍 CC Switch 的工作方式。
    // 读失败时默认不弹，宁可漏弹也不要因为故障打扰用户。
    let first_run_already_confirmed = crate::settings::get_settings()
        .first_run_notice_confirmed
        .unwrap_or(false);
    let fresh_install_at_startup = app_state.db.is_providers_empty().unwrap_or(false);

    for app_type in crate::app_config::AppType::all().filter(|t| !t.is_additive_mode()) {
        if !crate::services::provider::should_import_default_config_on_startup(app_state, &app_type)
            .unwrap_or(false)
        {
            log::debug!(
                "○ {} already has providers; live import skipped",
                app_type.as_str()
            );
            continue;
        }

        match crate::services::provider::import_default_config(app_state, app_type.clone()) {
            Ok(true) => log::info!(
                "✓ Imported live config for {} as default provider",
                app_type.as_str()
            ),
            Ok(false) => log::debug!(
                "○ {} already has providers; live import skipped",
                app_type.as_str()
            ),
            Err(e) => log::debug!("○ No live config to import for {}: {e}", app_type.as_str()),
        }
    }

    match app_state.db.init_default_official_providers() {
        Ok(count) if count > 0 => {
            log::info!("✓ Seeded {count} official provider(s)");
        }
        Ok(_) => {}
        Err(e) => log::warn!("✗ Failed to seed official providers: {e}"),
    }

    {
        let db_for_codex_history_migration = app_state.db.clone();
        tauri::async_runtime::spawn_blocking(move || {
            match crate::codex_history_migration::maybe_migrate_codex_third_party_history_provider_bucket(
                &db_for_codex_history_migration,
            ) {
                Ok(outcome) => {
                    if let Some(reason) = outcome.skipped_reason {
                        log::debug!("○ Codex history provider bucket migration skipped: {reason}");
                    } else {
                        log::info!(
                            "✓ Codex history provider bucket migration completed: sources={}, jsonl_files={}, state_rows={}",
                            outcome.source_provider_ids.len(),
                            outcome.migrated_jsonl_files,
                            outcome.migrated_state_rows
                        );
                    }
                }
                Err(e) => {
                    log::warn!("✗ Codex history provider bucket migration failed: {e}");
                }
            }

            match crate::codex_history_migration::maybe_migrate_codex_provider_template_bucket(
                &db_for_codex_history_migration,
            ) {
                Ok(outcome) => {
                    if let Some(reason) = outcome.skipped_reason {
                        log::debug!("○ Codex provider template bucket migration skipped: {reason}");
                    } else if !outcome.migrated_provider_ids.is_empty() {
                        log::info!(
                            "✓ Codex provider template bucket migration completed: providers={}",
                            outcome.migrated_provider_ids.len()
                        );
                    }
                }
                Err(e) => {
                    log::warn!("✗ Codex provider template bucket migration failed: {e}");
                }
            }

            // 统一会话开关的官方历史迁移：开关开启但上次未完成（如文件被占用
            // 中途失败）时在启动期重试；函数内部自门控，开关关闭时直接跳过。
            match crate::codex_history_migration::maybe_migrate_codex_official_history_to_unified_bucket() {
                Ok(outcome) => {
                    if let Some(reason) = outcome.skipped_reason {
                        log::debug!("○ Codex official history unify migration skipped: {reason}");
                    } else {
                        log::info!(
                            "✓ Codex official history unify migration completed: jsonl_files={}, state_rows={}",
                            outcome.migrated_jsonl_files,
                            outcome.migrated_state_rows
                        );
                    }
                }
                Err(e) => {
                    log::warn!("✗ Codex official history unify migration failed: {e}");
                }
            }
        });
    }

    // 老用户 / 已确认的路径由 `fresh_install_at_startup` 自行拦截，这里不做写入。
    // 字段只由前端在用户点击"我知道了"时 save_settings 回写，语义是"用户显式确认过"。
    if !first_run_already_confirmed && fresh_install_at_startup {
        log::info!("✓ First-run welcome notice pending");
    }

    // 1.6. 自动同步 OpenCode / OpenClaw 的 live providers 到数据库
    //
    // additive 模式（OpenCode / OpenClaw）的 import 函数按 id 幂等——
    // 新 id 执行导入，已有 id 则更新 settings 和 display name，所以每次
    // 启动都跑是安全的：既保证新装用户开箱可见 live 中的供应商，也让外部
    // 修改的 live 文件能在重启后同步到数据库（与之前依赖前端"导入当前配置"
    // 按钮手动触发不同）。
    //
    // 底层 read_*_config 在文件不存在时返回默认空配置，因此新装且无
    // live 文件的用户走 Ok(0) 路径，不会产生错误日志噪音。
    match crate::services::provider::import_opencode_providers_from_live(app_state) {
        Ok(count) if count > 0 => {
            log::info!("✓ Synced {count} OpenCode provider(s) from live config");
        }
        Ok(_) => log::debug!("○ No OpenCode provider changes from live config"),
        Err(e) => log::warn!("✗ Failed to import OpenCode providers: {e}"),
    }
    match crate::services::provider::import_openclaw_providers_from_live(app_state) {
        Ok(count) if count > 0 => {
            log::info!("✓ Synced {count} OpenClaw provider(s) from live config");
        }
        Ok(_) => log::debug!("○ No OpenClaw provider changes from live config"),
        Err(e) => log::warn!("✗ Failed to import OpenClaw providers: {e}"),
    }
    match crate::services::provider::import_hermes_providers_from_live(app_state) {
        Ok(count) if count > 0 => {
            log::info!("✓ Synced {count} Hermes provider(s) from live config");
        }
        Ok(_) => log::debug!("○ No Hermes provider changes from live config"),
        Err(e) => log::warn!("✗ Failed to import Hermes providers: {e}"),
    }

    // 2. OMO 配置导入（当数据库中无 OMO provider 时，从本地文件导入）
    {
        let has_omo = app_state
            .db
            .get_all_providers("opencode")
            .map(|providers| {
                providers
                    .values()
                    .any(|p| p.category.as_deref() == Some("omo"))
            })
            .unwrap_or(false);
        if !has_omo {
            match crate::services::OmoService::import_from_local(
                app_state,
                &crate::services::omo::STANDARD,
            ) {
                Ok(provider) => {
                    log::info!(
                        "✓ Imported OMO config from local as provider '{}'",
                        provider.name
                    );
                }
                Err(AppError::OmoConfigNotFound) => {
                    log::debug!("○ No OMO config to import");
                }
                Err(e) => {
                    log::warn!("✗ Failed to import OMO config from local: {e}");
                }
            }
        }
    }

    // 2.3 OMO Slim config import (when no omo-slim provider in DB, import from local)
    {
        let has_omo_slim = app_state
            .db
            .get_all_providers("opencode")
            .map(|providers| {
                providers
                    .values()
                    .any(|p| p.category.as_deref() == Some("omo-slim"))
            })
            .unwrap_or(false);
        if !has_omo_slim {
            match crate::services::OmoService::import_from_local(
                app_state,
                &crate::services::omo::SLIM,
            ) {
                Ok(provider) => {
                    log::info!(
                        "✓ Imported OMO Slim config from local as provider '{}'",
                        provider.name
                    );
                }
                Err(AppError::OmoConfigNotFound) => {
                    log::debug!("○ No OMO Slim config to import");
                }
                Err(e) => {
                    log::warn!("✗ Failed to import OMO Slim config from local: {e}");
                }
            }
        }
    }

    // 3. 导入 MCP 服务器配置（表空时触发）
    if app_state.db.is_mcp_table_empty().unwrap_or(false) {
        log::info!("MCP table empty, importing from live configurations...");

        match crate::services::mcp::McpService::import_from_claude(app_state) {
            Ok(count) if count > 0 => {
                log::info!("✓ Imported {count} MCP server(s) from Claude");
            }
            Ok(_) => log::debug!("○ No Claude MCP servers found to import"),
            Err(e) => log::warn!("✗ Failed to import Claude MCP: {e}"),
        }

        match crate::services::mcp::McpService::import_from_codex(app_state) {
            Ok(count) if count > 0 => {
                log::info!("✓ Imported {count} MCP server(s) from Codex");
            }
            Ok(_) => log::debug!("○ No Codex MCP servers found to import"),
            Err(e) => log::warn!("✗ Failed to import Codex MCP: {e}"),
        }

        match crate::services::mcp::McpService::import_from_gemini(app_state) {
            Ok(count) if count > 0 => {
                log::info!("✓ Imported {count} MCP server(s) from Gemini");
            }
            Ok(_) => log::debug!("○ No Gemini MCP servers found to import"),
            Err(e) => log::warn!("✗ Failed to import Gemini MCP: {e}"),
        }

        match crate::services::mcp::McpService::import_from_grokbuild(app_state) {
            Ok(count) if count > 0 => {
                log::info!("✓ Imported {count} MCP server(s) from Grok Build");
            }
            Ok(_) => log::debug!("○ No Grok Build MCP servers found to import"),
            Err(e) => log::warn!("✗ Failed to import Grok Build MCP: {e}"),
        }

        match crate::services::mcp::McpService::import_from_opencode(app_state) {
            Ok(count) if count > 0 => {
                log::info!("✓ Imported {count} MCP server(s) from OpenCode");
            }
            Ok(_) => log::debug!("○ No OpenCode MCP servers found to import"),
            Err(e) => log::warn!("✗ Failed to import OpenCode MCP: {e}"),
        }

        match crate::services::mcp::McpService::import_from_hermes(app_state) {
            Ok(count) if count > 0 => {
                log::info!("✓ Imported {count} MCP server(s) from Hermes");
            }
            Ok(_) => log::debug!("○ No Hermes MCP servers found to import"),
            Err(e) => log::warn!("✗ Failed to import Hermes MCP: {e}"),
        }

        match crate::services::mcp::McpService::import_from_openclaw(app_state) {
            Ok(count) if count > 0 => {
                log::info!("✓ Imported {count} MCP server(s) from OpenClaw");
            }
            Ok(_) => log::debug!("○ No OpenClaw MCP servers found to import"),
            Err(e) => log::warn!("✗ Failed to import OpenClaw MCP: {e}"),
        }
    }

    // 4. 导入提示词文件（表空时触发）
    if app_state.db.is_prompts_table_empty().unwrap_or(false) {
        log::info!("Prompts table empty, importing from live configurations...");

        for app in [
            crate::app_config::AppType::Claude,
            crate::app_config::AppType::Codex,
            crate::app_config::AppType::Gemini,
            crate::app_config::AppType::GrokBuild,
            crate::app_config::AppType::OpenCode,
            crate::app_config::AppType::OpenClaw,
            crate::app_config::AppType::Hermes,
        ] {
            match crate::services::prompt::PromptService::import_from_file_on_first_launch(
                app_state,
                app.clone(),
            ) {
                Ok(count) if count > 0 => {
                    log::info!("✓ Imported {count} prompt(s) for {}", app.as_str());
                }
                Ok(_) => log::debug!("○ No prompt file found for {}", app.as_str()),
                Err(e) => log::warn!("✗ Failed to import prompt for {}: {e}", app.as_str()),
            }
        }
    }
}

/// 异常退出恢复 + 代理状态自动恢复 + 后台用量同步（REF-15，自 setup 闭包拆出）
pub(crate) fn spawn_startup_recovery(app_handle: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app_handle.state::<AppState>();

        // 检查是否有 Live 备份（表示上次异常退出时可能处于接管状态）
        let has_backups = match state.db.has_any_live_backup() {
            Ok(v) => v,
            Err(e) => {
                log::error!("检查 Live 备份失败: {e}");
                false
            }
        };
        // 检查 Live 配置是否仍处于被接管状态（包含占位符）
        let live_taken_over = state.proxy_service.detect_takeover_in_live_configs();

        if has_backups || live_taken_over {
            log::warn!("检测到上次异常退出（存在接管残留），正在恢复 Live 配置...");
            if let Err(e) = state.proxy_service.recover_from_crash().await {
                log::error!("恢复 Live 配置失败: {e}");
            } else {
                log::info!("Live 配置已恢复");
            }
        }

        initialize_common_config_snippets(&state);

        // 检查 settings 表中的代理状态，自动恢复代理服务
        restore_proxy_state_on_startup(&state).await;

        // Signed preset feed (FEAT-05): verified cache first (works offline), then
        // a daily refresh in the background.
        crate::services::preset_feed::init_from_cache(Some(&state.db));
        crate::services::preset_feed::spawn_daily_refresh(app_handle.clone(), state.db.clone());

        // Periodic backup check (on startup)
        if let Err(e) = state.db.periodic_backup_if_needed() {
            log::warn!("Periodic backup failed on startup: {e}");
        }

        // FEAT-12: with keychain mode on, scrub plaintext keys from old backups
        // and config.json.migrated once (recorded in settings; off = no-op).
        let db_for_scrub = state.db.clone();
        tauri::async_runtime::spawn_blocking(move || {
            db_for_scrub.scrub_backup_secrets_if_pending()
        });

        // Periodic maintenance timer: run once per day while the app is running
        let db_for_timer = state.db.clone();
        tauri::async_runtime::spawn(async move {
            const PERIODIC_MAINTENANCE_INTERVAL_SECS: u64 = 24 * 60 * 60;
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(
                PERIODIC_MAINTENANCE_INTERVAL_SECS,
            ));
            interval.tick().await; // skip immediate first tick (already checked above)
            loop {
                interval.tick().await;
                if let Err(e) = db_for_timer.periodic_backup_if_needed() {
                    log::warn!("Periodic maintenance timer failed: {e}");
                }
            }
        });

        // Session log usage sync: 启动时同步一次，之后每 60 秒检查
        let db_for_session_sync = state.db.clone();
        tauri::async_runtime::spawn(async move {
            const SESSION_SYNC_INTERVAL_SECS: u64 = 60;

            fn run_step<T>(name: &str, result: Result<T, crate::error::AppError>) {
                if let Err(e) = result {
                    log::warn!("{name} failed: {e}");
                }
            }

            let db = &db_for_session_sync;

            // 首次同步
            run_step(
                "Usage cost startup backfill",
                db.backfill_missing_usage_costs(),
            );
            run_step(
                "Session usage initial sync",
                crate::services::session_usage::sync_claude_session_logs(db),
            );
            run_step(
                "Codex usage initial sync",
                crate::services::session_usage_codex::sync_codex_usage(db),
            );
            run_step(
                "Gemini usage initial sync",
                crate::services::session_usage_gemini::sync_gemini_usage(db),
            );
            run_step(
                "OpenCode usage initial sync",
                crate::services::session_usage_opencode::sync_opencode_usage(db),
            );
            run_step(
                "Grok Build usage initial sync",
                crate::services::session_usage_grok::sync_grok_usage(db),
            );

            // 定期同步；会话目录监听器运行时（SESS-08）由文件变更驱动，轮询降为 5 分钟兜底
            // （OpenCode 的 SQLite 存储不在监听范围内，靠兜底轮询）（USE-06）
            const WATCHED_FALLBACK_INTERVAL_SECS: u64 = 300;
            const MIN_SYNC_SPACING: std::time::Duration = std::time::Duration::from_secs(5);
            let mut last_sync = std::time::Instant::now();
            loop {
                let interval_secs = if crate::session_manager::watcher::is_watching() {
                    WATCHED_FALLBACK_INTERVAL_SECS
                } else {
                    SESSION_SYNC_INTERVAL_SECS
                };
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_secs(interval_secs)) => {}
                    _ = crate::session_manager::watcher::changes().notified() => {
                        // 合并短时间内的连续变更
                        let since = last_sync.elapsed();
                        if since < MIN_SYNC_SPACING {
                            tokio::time::sleep(MIN_SYNC_SPACING - since).await;
                        }
                    }
                }
                last_sync = std::time::Instant::now();
                run_step(
                    "Session usage periodic sync",
                    crate::services::session_usage::sync_claude_session_logs(db),
                );
                run_step(
                    "Codex usage periodic sync",
                    crate::services::session_usage_codex::sync_codex_usage(db),
                );
                run_step(
                    "Gemini usage periodic sync",
                    crate::services::session_usage_gemini::sync_gemini_usage(db),
                );
                run_step(
                    "OpenCode usage periodic sync",
                    crate::services::session_usage_opencode::sync_opencode_usage(db),
                );
                run_step(
                    "Grok Build usage periodic sync",
                    crate::services::session_usage_grok::sync_grok_usage(db),
                );
            }
        });
    });
}
