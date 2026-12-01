//! Application setup run once when the Tauri app starts (REF-11).
//!
//! Extracted from `lib.rs::run()` so the builder chain stays readable.

#[allow(unused_imports)]
use super::*;

/// Body of `tauri::Builder::setup`.
pub(crate) fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let _ = rustls::crypto::ring::default_provider().install_default();

    // Remove leftover per-launch settings files (may contain API keys).
    std::thread::spawn(|| {
        crate::commands::cleanup_stale_launch_files();
        let purged = crate::services::trash::purge_expired();
        if purged > 0 {
            log::info!("trash: purged {purged} expired item(s)");
        }
        // Restrict secret-bearing files created by older versions with
        // default (world-readable) permissions.
        let app_dir = crate::config::get_app_config_dir();
        for path in [
            crate::config::get_claude_settings_path(),
            crate::codex_config::get_codex_auth_path(),
            app_dir.join("cc-switch.db"),
            app_dir.join("settings.json"),
        ] {
            crate::config::tighten_secret_file_permissions(&path);
        }
    });

    // 预先刷新 Store 覆盖配置，确保后续路径读取正确（日志/数据库等）
    app_store::refresh_app_config_dir_override(app.handle());
    panic_hook::init_app_config_dir(crate::config::get_app_config_dir());
    #[cfg(target_os = "windows")]
    set_windows_app_user_model_id(app.handle());

    // 注册 Updater 插件（桌面端）
    #[cfg(desktop)]
    {
        if let Err(e) = app
            .handle()
            .plugin(tauri_plugin_updater::Builder::new().build())
        {
            // 若配置不完整（如缺少 pubkey），跳过 Updater 而不中断应用
            log::warn!("初始化 Updater 插件失败，已跳过：{e}");
        }
    }
    // 初始化日志（单文件输出到 <app_config_dir>/logs/cc-switch.log）
    {
        use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};

        let log_dir = panic_hook::get_log_dir();

        // 确保日志目录存在
        if let Err(e) = std::fs::create_dir_all(&log_dir) {
            eprintln!("创建日志目录失败: {e}");
        }

        // 启动时删除旧日志文件，实现单文件覆盖效果
        let log_file_path = log_dir.join("cc-switch.log");
        let _ = std::fs::remove_file(&log_file_path);

        app.handle().plugin(
            tauri_plugin_log::Builder::default()
                // 初始化为 Trace，允许后续通过 log::set_max_level() 动态调整级别
                .level(log::LevelFilter::Trace)
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::Folder {
                        path: log_dir,
                        file_name: Some("cc-switch".into()),
                    }),
                ])
                // 单文件模式：启动时删除旧文件，达到大小时轮转
                // 注意：KeepSome(n) 内部会做 n-2 运算，n=1 会导致 usize 下溢
                // KeepSome(2) 是最小安全值，表示不保留轮转文件
                .rotation_strategy(RotationStrategy::KeepSome(2))
                // 单文件大小限制 1GB
                .max_file_size(1024 * 1024 * 1024)
                .timezone_strategy(TimezoneStrategy::UseLocal)
                .build(),
        )?;
    }

    // 注入 AppHandle 给 usage_events，让无 AppHandle 持有的写日志路径
    // 也能向前端推送 `usage-log-recorded`。
    // 放在日志系统初始化之后，确保 init 的日志能正常输出。
    usage_events::init(app.handle().clone());

    // 初始化数据库
    let app_config_dir = crate::config::get_app_config_dir();
    let db_path = app_config_dir.join("cc-switch.db");
    let json_path = app_config_dir.join("config.json");

    // 检查是否需要从 config.json 迁移到 SQLite
    let has_json = json_path.exists();
    let has_db = db_path.exists();

    // 如果需要迁移，先验证 config.json 是否可以加载（在创建数据库之前）
    // 这样如果加载失败用户选择退出，数据库文件还没被创建，下次可以正常重试
    let migration_config = if !has_db && has_json {
        log::info!("检测到旧版配置文件，验证配置文件...");

        // 循环：支持用户重试加载配置文件
        loop {
            match crate::app_config::MultiAppConfig::load() {
                Ok(config) => {
                    log::info!("✓ 配置文件加载成功");
                    break Some(config);
                }
                Err(e) => {
                    log::error!("加载旧配置文件失败: {e}");
                    // 弹出系统对话框让用户选择
                    if !show_migration_error_dialog(app.handle(), &e.to_string()) {
                        // 用户选择退出（此时数据库还没创建，下次启动可以重试）
                        log::info!("用户选择退出程序");
                        std::process::exit(1);
                    }
                    // 用户选择重试，继续循环
                    log::info!("用户选择重试加载配置文件");
                }
            }
        }
    } else {
        None
    };

    // 现在创建数据库（包含 Schema 迁移）
    //
    // 说明：从 v3.8.* 升级的用户通常会走到这里的 SQLite schema 迁移，
    // 若迁移失败（数据库损坏/权限不足/user_version 过新等），需要给用户明确提示，
    // 否则表现可能只是“应用打不开/闪退”。
    //
    // 预检：数据库版本过新时，必须先于任何 schema 写操作（create_tables 内含
    // DROP/ALTER 等 DDL）进入恢复界面，避免旧应用对读不懂的更新版 DB 落写。
    match crate::database::Database::stored_user_version_exceeds_supported(&db_path) {
        Ok(Some(version)) => {
            log::warn!("数据库版本过新（v{version}），引导用户在应用内升级应用");
            crate::init_status::set_init_error(crate::init_status::InitErrorPayload {
                path: db_path.display().to_string(),
                error: format!(
                    "数据库版本过新（{version}），当前应用仅支持 {}，请升级应用后再尝试。",
                    crate::database::SCHEMA_VERSION
                ),
                kind: Some("db_version_too_new".to_string()),
                db_version: Some(version),
                supported_version: Some(crate::database::SCHEMA_VERSION),
            });
            // 主窗口默认 visible:false，恢复界面必须强制显示
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.set_focus();
            }
            return Ok(());
        }
        Ok(None) => {}
        Err(e) => {
            log::warn!("预检数据库版本失败，继续正常初始化流程: {e}");
        }
    }

    let db = loop {
        match crate::database::Database::init() {
            Ok(db) => {
                let db = Arc::new(db);
                // FEAT-08: refresh the signed catalog (daily, best-effort).
                if crate::settings::get_settings().catalog_auto_update != Some(false) {
                    let catalog_db = Arc::clone(&db);
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = crate::services::catalog::refresh(&catalog_db, false).await
                        {
                            log::info!("[catalog] refresh skipped: {e}");
                        }
                    });
                }
                // CO-07: background webhook deliveries need the database.
                crate::services::usage_controls::webhook::attach_db(Arc::clone(&db));
                // SR-03: team subscription keys also verify signed deep links.
                crate::deeplink::signature::attach_db(Arc::clone(&db));
                // FEAT-05: the session index persists in the database.
                crate::session_manager::index::attach_db(Arc::clone(&db));
                // UX-11: the session full-text index lives in the database too.
                crate::session_manager::search::attach_db(Arc::clone(&db));
                let maintenance_db = Arc::clone(&db);
                let integrity_handle = app.handle().clone();
                std::thread::spawn(move || {
                    // SR-05: background integrity check; the UI offers
                    // recovery when it fails.
                    match maintenance_db.integrity_report() {
                        Ok(report) => {
                            if !report.ok {
                                log::error!(
                                    "[db] quick_check found problems: {:?}",
                                    report.problems
                                );
                                use tauri::Emitter;
                                let _ = integrity_handle.emit("db-integrity-failed", &report);
                            }
                            crate::init_status::set_db_integrity(report);
                        }
                        Err(e) => log::warn!("[db] quick_check could not run: {e}"),
                    }
                    // FEAT-06: migrate plaintext secrets into the keychain.
                    match maintenance_db.protect_all_secrets() {
                        Ok(n) if n > 0 => {
                            log::info!("[secrets] moved {n} record(s) to the keychain")
                        }
                        Ok(_) => {}
                        Err(e) => log::warn!("[secrets] keychain migration failed: {e}"),
                    }
                    if crate::secrets::status().active() {
                        // Re-save settings.json so its secrets become references.
                        let _ = crate::settings::update_settings(crate::settings::get_settings());
                    }
                    maintenance_db.run_startup_maintenance()
                });
                break db;
            }
            Err(e) => {
                log::error!("Failed to init database: {e}");

                // SR-05: a damaged file gets recovery options first.
                let message = e.to_string();
                if crate::database::integrity::is_corruption_error(&message) {
                    let outcome =
                        match show_database_corruption_dialog(app.handle(), &db_path, &message) {
                            CorruptDbChoice::RestoreBackup => Some(
                                crate::database::integrity::restore_latest_backup_file(&db_path)
                                    .map(|b| format!("restored {}", b.display())),
                            ),
                            CorruptDbChoice::StartFresh => Some(
                                crate::database::integrity::start_fresh_file(&db_path)
                                    .map(|k| format!("kept damaged file at {}", k.display())),
                            ),
                            CorruptDbChoice::Other => None,
                        };
                    match outcome {
                        Some(Ok(what)) => {
                            log::info!("[db-recovery] {what}; retrying initialization");
                            continue;
                        }
                        Some(Err(err)) => log::error!("[db-recovery] recovery failed: {err}"),
                        None => {}
                    }
                }

                if !show_database_init_error_dialog(app.handle(), &db_path, &message) {
                    log::info!("用户选择退出程序");
                    std::process::exit(1);
                }

                log::info!("用户选择重试初始化数据库");
            }
        }
    };

    // 如果有预加载的配置，执行迁移
    if let Some(config) = migration_config {
        log::info!("开始执行数据迁移...");

        match db.migrate_from_json(&config) {
            Ok(_) => {
                log::info!("✓ 配置迁移成功");
                // 标记迁移成功，供前端显示 Toast
                crate::init_status::set_migration_success();
                // 归档旧配置文件（重命名而非删除，便于用户恢复）
                let archive_path = json_path.with_extension("json.migrated");
                if let Err(e) = std::fs::rename(&json_path, &archive_path) {
                    log::warn!("归档旧配置文件失败: {e}");
                } else {
                    log::info!("✓ 旧配置已归档为 config.json.migrated");
                }
            }
            Err(e) => {
                // 配置加载成功但迁移失败的情况极少（磁盘满等），仅记录日志
                log::error!("配置迁移失败: {e}，将从现有配置导入");
            }
        }
    }

    let app_state = AppState::new(db);

    // 设置 AppHandle 用于代理故障转移时的 UI 更新
    app_state.proxy_service.set_app_handle(app.handle().clone());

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
        if !crate::services::provider::should_import_default_config_on_startup(
            &app_state, &app_type,
        )
        .unwrap_or(false)
        {
            log::debug!(
                "○ {} already has providers; live import skipped",
                app_type.as_str()
            );
            continue;
        }

        match crate::services::provider::import_default_config(&app_state, app_type.clone()) {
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
    match crate::services::provider::import_opencode_providers_from_live(&app_state) {
        Ok(count) if count > 0 => {
            log::info!("✓ Synced {count} OpenCode provider(s) from live config");
        }
        Ok(_) => log::debug!("○ No OpenCode provider changes from live config"),
        Err(e) => log::warn!("✗ Failed to import OpenCode providers: {e}"),
    }
    match crate::services::provider::import_openclaw_providers_from_live(&app_state) {
        Ok(count) if count > 0 => {
            log::info!("✓ Synced {count} OpenClaw provider(s) from live config");
        }
        Ok(_) => log::debug!("○ No OpenClaw provider changes from live config"),
        Err(e) => log::warn!("✗ Failed to import OpenClaw providers: {e}"),
    }
    match crate::services::provider::import_hermes_providers_from_live(&app_state) {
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
                &app_state,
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
                &app_state,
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

        for target in crate::mcp::mcp_targets() {
            let app = target.app.as_str();
            match crate::services::mcp::McpService::import_from_app(&app_state, &target.app) {
                Ok(count) if count > 0 => {
                    log::info!("✓ Imported {count} MCP server(s) from {app}");
                }
                Ok(_) => log::debug!("○ No {app} MCP servers found to import"),
                Err(e) => log::warn!("✗ Failed to import {app} MCP: {e}"),
            }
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
                &app_state,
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

    // 迁移旧的 app_config_dir 配置到 Store
    if let Err(e) = app_store::migrate_app_config_dir_from_settings(app.handle()) {
        log::warn!("迁移 app_config_dir 失败: {e}");
    }

    // 启动阶段不再无条件保存,避免意外覆盖用户配置。

    // 注册 deep-link URL 处理器（使用正确的 DeepLinkExt API）
    log::info!("=== Registering deep-link URL handler ===");

    // Linux 和 Windows 调试模式需要显式注册
    #[cfg(any(target_os = "linux", all(debug_assertions, windows)))]
    {
        #[cfg(target_os = "linux")]
        {
            // Use Tauri's path API to get correct path (includes app identifier)
            // tauri-plugin-deep-link writes to: ~/.local/share/com.ccswitch.desktop/applications/cc-switch-handler.desktop
            // Only register if .desktop file doesn't exist to avoid overwriting user customizations
            let should_register = app
                .path()
                .data_dir()
                .map(|d| !d.join("applications/cc-switch-handler.desktop").exists())
                .unwrap_or(true);

            if should_register {
                if let Err(e) = app.deep_link().register_all() {
                    log::error!("✗ Failed to register deep link schemes: {}", e);
                } else {
                    log::info!("✓ Deep link schemes registered (Linux)");
                }
            } else {
                log::info!("⊘ Deep link handler already exists, skipping registration");
            }
        }

        #[cfg(all(debug_assertions, windows))]
        {
            if let Err(e) = app.deep_link().register_all() {
                log::error!("✗ Failed to register deep link schemes: {}", e);
            } else {
                log::info!("✓ Deep link schemes registered (Windows debug)");
            }
        }
    }

    // 注册 URL 处理回调（所有平台通用）
    app.deep_link().on_open_url({
        let app_handle = app.handle().clone();
        move |event| {
            log::info!("=== Deep Link Event Received (on_open_url) ===");
            let urls = event.urls();
            log::info!("Received {} URL(s)", urls.len());

            if crate::lightweight::is_lightweight_mode() {
                if let Err(e) = crate::lightweight::exit_lightweight_mode(&app_handle) {
                    log::error!("退出轻量模式重建窗口失败: {e}");
                }
            }

            for (i, url) in urls.iter().enumerate() {
                let url_str = url.as_str();
                log::debug!("  URL[{i}]: {}", redact_url_for_log(url_str));

                if handle_deeplink_url(&app_handle, url_str, true, "on_open_url") {
                    break; // Process only first ccswitch:// URL
                }
            }
        }
    });
    log::info!("✓ Deep-link URL handler registered");

    // 创建动态托盘菜单
    let menu = tray::create_tray_menu(app.handle(), &app_state)?;

    // 构建托盘
    let mut tray_builder = TrayIconBuilder::with_id(tray::TRAY_ID)
        .tooltip("CC Switch") // 鼠标悬停提示
        .on_tray_icon_event(|tray, event| match event {
            // 鼠标悬停/点击到托盘图标时，后台异步刷新用量缓存，
            // 让用户下一次（或快速打开菜单的那一刻）看到较新的数字。
            // refresh_all_usage_in_tray 内部有 10 秒防抖。
            TrayIconEvent::Enter { .. } | TrayIconEvent::Click { .. } => {
                let app = tray.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    crate::tray::refresh_all_usage_in_tray(&app).await;
                });
            }
            _ => log::debug!("unhandled event {event:?}"),
        })
        .menu(&menu)
        .on_menu_event(|app, event| {
            tray::handle_tray_menu_event(app, &event.id.0);
        })
        .show_menu_on_left_click(true);

    // 使用平台对应的托盘图标（macOS 使用模板图标适配深浅色）
    #[cfg(target_os = "macos")]
    {
        if let Some(icon) = macos_tray_icon() {
            tray_builder = tray_builder.icon(icon).icon_as_template(true);
        } else if let Some(icon) = app.default_window_icon() {
            log::warn!("Falling back to default window icon for tray");
            tray_builder = tray_builder.icon(icon.clone());
        } else {
            log::warn!("Failed to load macOS tray icon for tray");
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        if let Some(icon) = app.default_window_icon() {
            tray_builder = tray_builder.icon(icon.clone());
        } else {
            log::warn!("Failed to get default window icon for tray");
        }
    }

    let _tray = tray_builder.build(app)?;
    crate::services::webdav_auto_sync::start_worker(app_state.db.clone(), app.handle().clone());
    crate::services::s3_auto_sync::start_worker(app_state.db.clone(), app.handle().clone());
    crate::services::sync_folder::start_worker(app_state.db.clone(), app.handle().clone());
    crate::services::team_bundle::updates::start_worker(app_state.db.clone());
    // TS-02 / TS-04 / TS-06 background workers.
    crate::services::sync_poll::start_worker(app_state.db.clone(), app.handle().clone());
    crate::services::git_export::start_worker(app_state.db.clone());
    crate::services::scheduled_backup::start_worker(app_state.db.clone());
    // PL-02: local automation API (background; never blocks startup).
    crate::local_api::start(app_state.clone(), Arc::new(app.handle().clone()));
    // MO-04: dashboard actions run against the app's state and emit to the UI.
    crate::proxy::remote::set_action_context(crate::local_api::ApiContext {
        state: app_state.clone(),
        events: Arc::new(app.handle().clone()),
    });
    // 将同一个实例注入到全局状态，避免重复创建导致的不一致
    app.manage(app_state);

    // 从数据库加载日志配置并应用
    {
        let db = &app.state::<AppState>().db;
        if let Ok(log_config) = db.get_log_config() {
            log::set_max_level(log_config.to_level_filter());
            log::info!(
                "已加载日志配置: enabled={}, level={}",
                log_config.enabled,
                log_config.level
            );
        }
    }

    // 初始化 SkillService
    let skill_service = Arc::new(SkillService::new());
    app.manage(commands::skill::SkillServiceState(Arc::clone(
        &skill_service,
    )));
    // PL-10: delete files a Windows rollback could not remove while running.
    if let Some(target) = crate::services::rollback::detect() {
        std::thread::spawn(move || crate::services::rollback::cleanup_leftovers(&target));
    }
    // PL-13: daily skills update check (respects catalogAutoUpdate).
    crate::services::skill::update_check::spawn_periodic(
        app.handle().clone(),
        skill_service,
        Arc::clone(&app.state::<AppState>().db),
    );

    // 初始化 CopilotAuthManager
    {
        use crate::proxy::providers::copilot_auth::CopilotAuthManager;
        use commands::CopilotAuthState;
        use tokio::sync::RwLock;

        let app_config_dir = crate::config::get_app_config_dir();
        let copilot_auth_manager = CopilotAuthManager::new(app_config_dir);
        app.manage(CopilotAuthState(Arc::new(RwLock::new(
            copilot_auth_manager,
        ))));
        log::info!("✓ CopilotAuthManager initialized");
    }

    // 初始化 CodexOAuthManager (ChatGPT Plus/Pro 反代)
    {
        use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;
        use commands::CodexOAuthState;
        use tokio::sync::RwLock;

        let app_config_dir = crate::config::get_app_config_dir();
        let codex_oauth_manager = CodexOAuthManager::new(app_config_dir);
        app.manage(CodexOAuthState(Arc::new(RwLock::new(codex_oauth_manager))));
        log::info!("✓ CodexOAuthManager initialized");
    }

    // 初始化全局出站代理 HTTP 客户端
    {
        let db = &app.state::<AppState>().db;
        let proxy_url = db.get_global_proxy_url().ok().flatten();

        if let Err(e) = crate::proxy::http_client::init(proxy_url.as_deref()) {
            log::error!("[GlobalProxy] [GP-005] Failed to initialize with saved config: {e}");

            // 清除无效的代理配置
            if proxy_url.is_some() {
                log::warn!("[GlobalProxy] [GP-006] Clearing invalid proxy config from database");
                if let Err(clear_err) = db.set_global_proxy_url(None) {
                    log::error!(
                        "[GlobalProxy] [GP-007] Failed to clear invalid config: {clear_err}"
                    );
                }
            }

            // 使用直连模式重新初始化
            if let Err(fallback_err) = crate::proxy::http_client::init(None) {
                log::error!(
                    "[GlobalProxy] [GP-008] Failed to initialize direct connection: {fallback_err}"
                );
            }
        }
    }

    // 异常退出恢复 + 代理状态自动恢复
    let app_handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        let state = app_handle.state::<AppState>();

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

        // Periodic backup check (on startup)
        if let Err(e) = state.db.periodic_backup_if_needed() {
            log::warn!("Periodic backup failed on startup: {e}");
        }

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

        // Cost controls (CO-01/08/09/10): budgets, digest, anomalies and the
        // daily retention pass. Blocking DB work runs off the async workers.
        let db_for_usage_controls = state.db.clone();
        tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(
                crate::services::usage_controls::PERIODIC_INTERVAL_SECS,
            ));
            interval.tick().await; // startup maintenance already applied retention
                                   // OB-04 / QA-07: fill the latency day cache once at start-up, in
                                   // the background, so the first latency report reads the cache.
            let db = db_for_usage_controls.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                if let Err(e) = db.warm_latency_day_cache() {
                    log::warn!("Warming the latency day cache failed: {e}");
                }
            })
            .await;
            loop {
                interval.tick().await;
                let db = db_for_usage_controls.clone();
                let _ = tauri::async_runtime::spawn_blocking(move || {
                    crate::services::usage_controls::run_periodic(&db, chrono::Local::now())
                })
                .await;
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

    // Linux: 禁用 WebKitGTK 硬件加速，防止 EGL 初始化失败导致白屏
    #[cfg(target_os = "linux")]
    {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.with_webview(|webview| {
                use webkit2gtk::{HardwareAccelerationPolicy, SettingsExt, WebViewExt};
                let wk_webview = webview.inner();
                if let Some(settings) = WebViewExt::settings(&wk_webview) {
                    SettingsExt::set_hardware_acceleration_policy(
                        &settings,
                        HardwareAccelerationPolicy::Never,
                    );
                    log::info!("已禁用 WebKitGTK 硬件加速");
                }
            });
        }
    }

    // 静默启动：根据设置决定是否显示主窗口
    let settings = crate::settings::get_settings();
    if let Some(window) = app.get_webview_window("main") {
        // 在窗口首次显示前同步装饰状态，避免前端加载后再切换导致标题栏闪烁
        // 仅 Linux 生效：解决 Wayland 下系统窗口按钮不可用的问题
        #[cfg(target_os = "linux")]
        let _ = window.set_decorations(!settings.use_app_window_controls);
        if settings.silent_startup {
            // 静默启动模式：保持窗口隐藏
            let _ = window.hide();
            #[cfg(target_os = "windows")]
            let _ = window.set_skip_taskbar(true);
            #[cfg(target_os = "macos")]
            tray::apply_tray_policy(app.handle(), false);
            log::info!("静默启动模式：主窗口已隐藏");
        } else {
            // 正常启动模式：显示窗口
            let _ = window.show();
            log::info!("正常启动模式：主窗口已显示");

            // Linux: 解决首次启动 UI 无响应问题（Tauri #10746 + wry #637）。
            // 启动时 webview 未获取焦点 + surface 尺寸协商失败，导致点击无效。
            // 这里做 set_focus + 伪 resize，等价于无视觉版本的"最大化-还原"。
            #[cfg(target_os = "linux")]
            {
                linux_fix::nudge_main_window(window.clone());
            }
        }
    }

    // UX-08: watch live configs for edits made outside CC Switch.
    crate::services::live_watch::start(app.handle().clone());
    // AX-03: the saved palette shortcut (off unless the user set one).
    crate::palette_hotkey::register_saved(&crate::palette_hotkey::PluginBackend(app.handle()));

    Ok(())
}
