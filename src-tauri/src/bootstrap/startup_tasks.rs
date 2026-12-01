//! Background startup work (REF-06): crash recovery, proxy restore,
//! periodic maintenance and usage sync timers, and the startup imports.

use crate::*;

/// 异常退出恢复 + 代理状态自动恢复（REF-06：从 `run()` 的 setup 闭包中拆出）
pub(crate) fn spawn_startup_proxy_recovery(app_handle: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app_handle.state::<AppState>();

        // FIX-23: drop temp files left by writes interrupted more than an hour ago.
        let _ =
            tauri::async_runtime::spawn_blocking(crate::config::sweep_stale_temp_files_at_startup)
                .await;

        // 检查是否有 Live 备份（表示上次异常退出时可能处于接管状态）
        let has_backups = match state.db.has_any_live_backup().await {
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

        // FIX-11: the startup backup check and maintenance run on the delayed
        // `Database::spawn_startup_maintenance` path, never synchronously here.

        // Periodic maintenance timer: run once per day while the app is running
        let db_for_timer = state.db.clone();
        tauri::async_runtime::spawn(async move {
            const PERIODIC_MAINTENANCE_INTERVAL_SECS: u64 = 24 * 60 * 60;
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(
                PERIODIC_MAINTENANCE_INTERVAL_SECS,
            ));
            interval.tick().await; // skip immediate first tick (startup maintenance covers it)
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

            // 定期同步
            let mut interval =
                tokio::time::interval(std::time::Duration::from_secs(SESSION_SYNC_INTERVAL_SECS));
            interval.tick().await; // skip immediate first tick
            loop {
                interval.tick().await;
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
            }
        });
    });
}

/// 启动时的数据导入（REF-06：从 `run()` 的 setup 闭包中拆出）
///
/// 按表独立判断：默认 Skills 仓库、Skills SSOT 迁移、live 配置导入与官方预设、
/// OpenCode/OpenClaw/Hermes live 同步、OMO 配置、MCP 服务器与提示词文件。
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

        let mcp_apps = crate::app_config::AppType::all()
            .filter(|app| crate::services::app_registry::get(app).mcp().is_some());
        for app in mcp_apps {
            let name = app.display_name();
            match crate::services::mcp::McpService::import_from_app(app_state, &app) {
                Ok(count) if count > 0 => {
                    log::info!("✓ Imported {count} MCP server(s) from {name}");
                }
                Ok(_) => log::debug!("○ No {name} MCP servers found to import"),
                Err(e) => log::warn!("✗ Failed to import {name} MCP: {e}"),
            }
        }
    }

    // 4. 导入提示词文件（表空时触发）
    if app_state.db.is_prompts_table_empty().unwrap_or(false) {
        log::info!("Prompts table empty, importing from live configurations...");

        let prompt_apps = crate::app_config::AppType::all().filter(|app| {
            crate::services::app_registry::get(app)
                .capabilities()
                .prompts
        });
        for app in prompt_apps {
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

/// Apps whose proxy takeover state is restored at startup: every app the
/// proxy can take over, in registry order.
pub(crate) fn proxy_startup_app_types() -> impl Iterator<Item = &'static str> {
    crate::app_config::AppType::ALL
        .iter()
        .filter(|app| crate::services::app_registry::get(app).takeover().is_some())
        .map(|app| app.entry().id)
}

pub(crate) async fn enabled_proxy_apps_on_startup(db: &database::Database) -> Vec<&'static str> {
    let mut apps = Vec::new();
    for app_type in proxy_startup_app_types() {
        if db
            .get_proxy_config_for_app(app_type)
            .await
            .is_ok_and(|config| config.enabled)
        {
            apps.push(app_type);
        }
    }
    apps
}

/// 启动时根据 proxy_config 表中的代理状态自动恢复代理服务
///
/// 检查 `proxy_config.enabled` 字段，如果有任一应用的状态为 `true`，
/// 则自动启动代理服务并接管对应应用的 Live 配置。
pub(crate) async fn restore_proxy_state_on_startup(state: &store::AppState) {
    // 收集需要恢复接管的应用列表（从 proxy_config.enabled 读取）
    let apps_to_restore = enabled_proxy_apps_on_startup(&state.db).await;

    if apps_to_restore.is_empty() {
        log::debug!("启动时无需恢复代理状态");
        return;
    }

    log::info!("检测到上次代理状态需要恢复，应用列表: {apps_to_restore:?}");

    // 逐个恢复接管状态
    for app_type in apps_to_restore {
        match state
            .proxy_service
            .set_takeover_for_app(app_type, true)
            .await
        {
            Ok(()) => {
                log::info!("✓ 已恢复 {app_type} 的代理接管状态");
            }
            Err(e) => {
                log::error!("✗ 恢复 {app_type} 的代理接管状态失败: {e}");
                // 失败时清除该应用的状态，避免下次启动再次尝试
                if let Err(clear_err) = state
                    .proxy_service
                    .set_takeover_for_app(app_type, false)
                    .await
                {
                    log::error!("清除 {app_type} 代理状态失败: {clear_err}");
                }
            }
        }
    }
}

pub(crate) fn initialize_common_config_snippets(state: &store::AppState) {
    // Auto-extract common config snippets from clean live files when snippet is missing.
    // This must run before proxy takeover is restored on startup, otherwise we'd read
    // proxy-placeholder configs instead of the user's actual live settings.
    for app_type in crate::app_config::AppType::all() {
        if !state
            .db
            .should_auto_extract_config_snippet(app_type.as_str())
            .unwrap_or(false)
        {
            continue;
        }

        let settings = match crate::services::provider::ProviderService::read_live_settings(
            app_type.clone(),
        ) {
            Ok(s) => s,
            Err(_) => continue,
        };

        match crate::services::provider::ProviderService::extract_common_config_snippet_from_settings(
            app_type.clone(),
            &settings,
        ) {
            Ok(snippet) if !snippet.is_empty() && snippet != "{}" => {
                match state.db.set_config_snippet(app_type.as_str(), Some(snippet)) {
                    Ok(()) => {
                        let _ = state.db.set_config_snippet_cleared(app_type.as_str(), false);
                        log::info!(
                            "✓ Auto-extracted common config snippet for {}",
                            app_type.as_str()
                        );
                    }
                    Err(e) => log::warn!(
                        "✗ Failed to save config snippet for {}: {e}",
                        app_type.as_str()
                    ),
                }
            }
            Ok(_) => log::debug!(
                "○ Live config for {} has no extractable common fields",
                app_type.as_str()
            ),
            Err(e) => log::warn!(
                "✗ Failed to extract config snippet for {}: {e}",
                app_type.as_str()
            ),
        }
    }

    let should_run_legacy_migration = state
        .db
        .is_legacy_common_config_migrated()
        .map(|done| !done)
        .unwrap_or(true);

    if should_run_legacy_migration {
        for app_type in
            crate::app_config::AppType::all().filter(|a| a.entry().legacy_common_config_usage)
        {
            if let Err(e) = crate::services::provider::ProviderService::migrate_legacy_common_config_usage_if_needed(
                state,
                app_type.clone(),
            ) {
                log::warn!(
                    "✗ Failed to migrate legacy common-config usage for {}: {e}",
                    app_type.as_str()
                );
            }
        }

        if let Err(e) = state.db.set_legacy_common_config_migrated(true) {
            log::warn!("✗ Failed to persist legacy common-config migration flag: {e}");
        }
    }
}

// QA-10: startup restore and import paths, including their error paths.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::test_upstream::TestHome;
    use serial_test::serial;
    use std::sync::Arc;

    async fn state_with_free_port() -> store::AppState {
        let db = Arc::new(database::Database::memory().expect("memory db"));
        let mut config = db.get_proxy_config().await.expect("proxy config");
        config.listen_port = 0;
        db.update_proxy_config(config).await.expect("save config");
        store::AppState::new(db)
    }

    #[test]
    fn startup_restore_covers_every_takeover_app() {
        let apps: Vec<_> = proxy_startup_app_types().collect();
        for app in ["claude", "codex", "gemini", "grokbuild"] {
            assert!(apps.contains(&app), "{app} missing from {apps:?}");
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial]
    async fn nothing_enabled_means_no_proxy_is_started() {
        let _home = TestHome::new();
        let state = state_with_free_port().await;
        restore_proxy_state_on_startup(&state).await;
        assert!(!state.proxy_service.is_running().await);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial]
    async fn a_failed_restore_clears_the_app_state_so_it_is_not_retried() {
        let _home = TestHome::new();
        let state = state_with_free_port().await;
        // Claude takeover was on, but its live config is gone: the restore
        // fails and the flag is cleared instead of retried on every start.
        let mut config = state.db.get_proxy_config_for_app("claude").await.unwrap();
        config.enabled = true;
        state.db.update_proxy_config_for_app(config).await.unwrap();

        restore_proxy_state_on_startup(&state).await;

        let config = state.db.get_proxy_config_for_app("claude").await.unwrap();
        assert!(!config.enabled);
        assert!(enabled_proxy_apps_on_startup(&state.db).await.is_empty());
        let _ = state.proxy_service.stop().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[serial]
    async fn startup_tolerates_corrupt_live_files() {
        let _home = TestHome::new();
        let claude_dir = crate::config::get_claude_config_dir();
        std::fs::create_dir_all(&claude_dir).unwrap();
        std::fs::write(claude_dir.join("settings.json"), "{ not json").unwrap();
        std::fs::write(crate::config::get_claude_mcp_path(), "{ not json").unwrap();
        let state = state_with_free_port().await;

        initialize_common_config_snippets(&state);
        run_startup_imports(&state);

        // Nothing was imported from the corrupt files, the one-time
        // migration is marked done, and the database is still usable.
        assert!(state.db.is_legacy_common_config_migrated().unwrap());
        assert!(state
            .db
            .get_all_mcp_servers()
            .unwrap()
            .values()
            .all(|s| !s.apps.claude));
        assert!(state.db.get_all_providers("claude").is_ok());
    }
}
