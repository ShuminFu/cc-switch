//! Background work started at startup: sync workers, managed services, the
//! global HTTP client, crash recovery / proxy restore and periodic loops.

use std::sync::Arc;

use tauri::Manager;

use crate::database;
use crate::store::{self, AppState};

/// Codex 历史迁移（后台执行，不阻塞启动）
pub(crate) fn spawn_codex_history_migrations(db: Arc<database::Database>) {
    let db_for_codex_history_migration = db;
    tauri::async_runtime::spawn_blocking(move || {
        match crate::codex_history_migration::maybe_migrate_codex_third_party_history_provider_bucket(
            &db_for_codex_history_migration,
        ) {
            Ok(outcome) => {
                if outcome.failed_items > 0 {
                    log::warn!(
                        "✗ Codex history provider bucket migration skipped {} failing item(s) (will retry on next startup): {:?}",
                        outcome.failed_items,
                        outcome.failures
                    );
                } else if outcome.deferred_jsonl_files > 0 {
                    log::info!(
                        "○ Codex history provider bucket migration deferred {} active rollout file(s); will retry on next startup",
                        outcome.deferred_jsonl_files
                    );
                } else if let Some(reason) = outcome.skipped_reason {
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
                if !outcome.failed_provider_ids.is_empty() {
                    log::warn!(
                        "✗ Codex provider template bucket migration skipped provider(s) {:?}: {:?}",
                        outcome.failed_provider_ids,
                        outcome.failures
                    );
                } else if let Some(reason) = outcome.skipped_reason {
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
        match crate::codex_history_migration::maybe_migrate_codex_official_history_to_unified_bucket(
        ) {
            Ok(outcome) => {
                if outcome.failed_items > 0 {
                    log::warn!(
                        "✗ Codex official history unify migration skipped {} failing item(s) (will retry on next startup): {:?}",
                        outcome.failed_items,
                        outcome.failures
                    );
                } else if let Some(reason) = outcome.skipped_reason {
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

/// WebDAV / S3 自动同步后台任务
pub(crate) fn start_sync_workers(app: &tauri::App, app_state: &AppState) {
    crate::services::webdav_auto_sync::start_worker(app_state.db.clone(), app.handle().clone());
    crate::services::s3_auto_sync::start_worker(app_state.db.clone(), app.handle().clone());
}

/// 注入 SkillService、CopilotAuthManager、CodexOAuthManager
pub(crate) fn manage_services(app: &tauri::App) {
    let skill_service = crate::services::SkillService::new();
    app.manage(crate::commands::skill::SkillServiceState(Arc::new(
        skill_service,
    )));

    // 初始化 CopilotAuthManager
    {
        use crate::commands::CopilotAuthState;
        use crate::proxy::providers::copilot_auth::CopilotAuthManager;

        let app_config_dir = crate::config::get_app_config_dir();
        let copilot_auth_manager = CopilotAuthManager::new(app_config_dir);
        app.manage(CopilotAuthState(Arc::new(copilot_auth_manager)));
        log::info!("✓ CopilotAuthManager initialized");
    }

    // 初始化 CodexOAuthManager (ChatGPT Plus/Pro 反代)
    {
        use crate::commands::CodexOAuthState;
        use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;

        let app_config_dir = crate::config::get_app_config_dir();
        let codex_oauth_manager = CodexOAuthManager::new(app_config_dir);
        app.manage(CodexOAuthState(Arc::new(codex_oauth_manager)));
        log::info!("✓ CodexOAuthManager initialized");
    }
}

/// 初始化全局出站代理 HTTP 客户端
pub(crate) fn init_global_proxy_client(app: &tauri::App) {
    let db = &app.state::<AppState>().db;
    let proxy_url = db.get_global_proxy_url().ok().flatten();

    if let Err(e) = crate::proxy::http_client::init(proxy_url.as_deref()) {
        log::error!("[GlobalProxy] [GP-005] Failed to initialize with saved config: {e}");

        // 清除无效的代理配置
        if proxy_url.is_some() {
            log::warn!("[GlobalProxy] [GP-006] Clearing invalid proxy config from database");
            if let Err(clear_err) = db.set_global_proxy_url(None) {
                log::error!("[GlobalProxy] [GP-007] Failed to clear invalid config: {clear_err}");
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

/// 异常退出恢复 + 代理状态自动恢复 + 周期性任务（备份、会话用量同步）
pub(crate) fn spawn_startup_tasks(app_handle: tauri::AppHandle) {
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

        // Bring the OS autostart entry in line with launch_on_startup (CCS-175).
        tauri::async_runtime::spawn_blocking(crate::auto_launch::reconcile_with_settings);

        // Periodic backup + maintenance: on startup, then once per day. Each run
        // does file and DB work, so it goes to the blocking pool instead of
        // tying up an async worker that also serves the proxy (CCS-185).
        let db_for_timer = state.db.clone();
        tauri::async_runtime::spawn(async move {
            const PERIODIC_MAINTENANCE_INTERVAL_SECS: u64 = 24 * 60 * 60;
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(
                PERIODIC_MAINTENANCE_INTERVAL_SECS,
            ));
            loop {
                interval.tick().await; // first tick fires immediately (startup check)
                let db = db_for_timer.clone();
                let result =
                    tauri::async_runtime::spawn_blocking(move || db.periodic_backup_if_needed())
                        .await;
                match result {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => log::warn!("Periodic maintenance failed: {e}"),
                    Err(e) => log::warn!("Periodic maintenance task failed: {e}"),
                }
            }
        });

        // Session log usage sync: 启动时同步一次，之后每 60 秒检查。
        // 解析在阻塞线程上进行，不占用代理也在用的 tokio 工作线程；
        // 与手动同步共用 session_usage::sync_all 的单飞锁。
        let db_for_session_sync = state.db.clone();
        tauri::async_runtime::spawn(async move {
            const SESSION_SYNC_INTERVAL_SECS: u64 = 60;

            async fn run_sync(db: &std::sync::Arc<crate::database::Database>, label: &str) {
                let db = db.clone();
                let outcome = tauri::async_runtime::spawn_blocking(move || {
                    crate::services::session_usage::sync_all(&db)
                })
                .await;
                match outcome {
                    Ok(Some(Err(e))) => log::warn!("Session usage {label} sync failed: {e}"),
                    Ok(Some(Ok(result))) => {
                        for error in result.errors {
                            log::warn!("Session usage {label} sync: {error}");
                        }
                    }
                    Ok(None) => {}
                    Err(e) => log::warn!("Session usage {label} sync task failed: {e}"),
                }
            }

            // 首次同步
            {
                let db = db_for_session_sync.clone();
                let backfill =
                    tauri::async_runtime::spawn_blocking(move || db.backfill_missing_usage_costs())
                        .await;
                if let Ok(Err(e)) = backfill {
                    log::warn!("Usage cost startup backfill failed: {e}");
                }
            }
            run_sync(&db_for_session_sync, "initial").await;

            // 定期同步
            let mut interval =
                tokio::time::interval(std::time::Duration::from_secs(SESSION_SYNC_INTERVAL_SECS));
            interval.tick().await; // skip immediate first tick
            loop {
                interval.tick().await;
                run_sync(&db_for_session_sync, "periodic").await;
            }
        });
    });
}

/// 启动时根据 proxy_config 表中的代理状态自动恢复代理服务
///
/// 检查 `proxy_config.enabled` 字段，如果有任一应用的状态为 `true`，
/// 则自动启动代理服务并接管对应应用的 Live 配置。
const PROXY_STARTUP_APP_TYPES: [&str; 4] = ["claude", "codex", "gemini", "grokbuild"];

pub(crate) async fn enabled_proxy_apps_on_startup(db: &database::Database) -> Vec<&'static str> {
    let mut apps = Vec::new();
    for app_type in PROXY_STARTUP_APP_TYPES {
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

fn initialize_common_config_snippets(state: &store::AppState) {
    // Auto-extract common config snippets from clean live files when snippet is missing.
    // This must run before proxy takeover is restored on startup, otherwise we'd read
    // proxy-placeholder configs instead of the user's actual live settings.
    // OpenCode/OpenClaw/Hermes/Grok Build/Claude Desktop never apply a snippet;
    // extracting their full live file would only store credentials (CCS-191).
    let unused: Vec<crate::app_config::AppType> = crate::app_config::AppType::all()
        .filter(|app| {
            !crate::services::provider::ProviderService::applies_common_config_snippet(app)
        })
        .collect();
    let unused: Vec<&str> = unused.iter().map(|app| app.as_str()).collect();
    if let Err(e) = state.db.purge_unused_config_snippets_once(&unused) {
        log::warn!("✗ Failed to purge unused common config snippets: {e}");
    }

    for app_type in crate::app_config::AppType::all() {
        if !crate::services::provider::ProviderService::applies_common_config_snippet(&app_type) {
            continue;
        }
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
        for app_type in [
            crate::app_config::AppType::Claude,
            crate::app_config::AppType::Codex,
            crate::app_config::AppType::Gemini,
        ] {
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

#[cfg(test)]
mod tests {
    use super::enabled_proxy_apps_on_startup;
    use crate::database::Database;

    #[tokio::test]
    async fn startup_restore_includes_enabled_grokbuild_route() {
        let db = Database::memory().expect("initialize database");
        db.set_takeover_enabled("grokbuild", true)
            .expect("enable Grok Build proxy config");

        let apps = enabled_proxy_apps_on_startup(&db).await;

        assert_eq!(apps, vec!["grokbuild"]);
    }

    /// Crash window: the app died with a backup saved, the live config taken over and
    /// enabled=1. The next launch must restore from the backup, then take over again.
    #[tokio::test]
    #[serial_test::serial]
    async fn crash_recovery_then_startup_restore_retakes_over_from_the_original_live() {
        use crate::app_config::AppType;
        use serde_json::json;
        use std::sync::Arc;

        let _home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("initialize database"));
        let mut proxy_config = db.get_proxy_config().await.unwrap();
        proxy_config.listen_port = 0;
        db.update_proxy_config(proxy_config).await.unwrap();

        let original = json!({
            "env": {
                "ANTHROPIC_BASE_URL": "https://claude.example.com",
                "ANTHROPIC_AUTH_TOKEN": "sk-claude-real"
            }
        });
        let provider = crate::provider::Provider::with_id(
            "claude-a".to_string(),
            "Claude A".to_string(),
            original.clone(),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        db.set_current_provider("claude", "claude-a").unwrap();
        crate::settings::set_current_provider(&AppType::Claude, Some("claude-a")).unwrap();
        db.save_live_backup("claude", &original.to_string())
            .await
            .unwrap();
        db.set_takeover_enabled("claude", true).unwrap();
        let path = crate::config::get_claude_settings_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        crate::config::write_json_file(
            &path,
            &json!({"env": {
                "ANTHROPIC_BASE_URL": "http://127.0.0.1:15721",
                "ANTHROPIC_AUTH_TOKEN": crate::proxy::caller_auth::PROXY_TOKEN_PLACEHOLDER
            }}),
        )
        .unwrap();

        let state = crate::store::AppState::new(db.clone());
        assert!(state.proxy_service.detect_takeover_in_live_configs());
        state
            .proxy_service
            .recover_from_crash()
            .await
            .expect("recover from crash");
        let recovered: serde_json::Value = crate::config::read_json_file(&path).unwrap();
        assert_eq!(recovered, original, "crash recovery restores the backup");
        assert!(!db.has_any_live_backup().await.unwrap());

        super::restore_proxy_state_on_startup(&state).await;

        let status = state.proxy_service.get_status().await.unwrap();
        assert!(status.running, "startup restore starts the proxy");
        let live: serde_json::Value = crate::config::read_json_file(&path).unwrap();
        assert_eq!(
            live["env"]["ANTHROPIC_BASE_URL"],
            json!(format!("http://127.0.0.1:{}", status.port))
        );
        let backup = db
            .get_live_backup("claude")
            .await
            .unwrap()
            .expect("a fresh backup is taken");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&backup.original_config).unwrap(),
            original,
            "the fresh backup is the original live, not the stale takeover"
        );
        assert!(db.get_proxy_config_for_app("claude").await.unwrap().enabled);

        state.proxy_service.stop_with_restore().await.unwrap();
        let restored: serde_json::Value = crate::config::read_json_file(&path).unwrap();
        assert_eq!(restored, original);
    }

    /// CCS-191: startup must not store OpenCode/OpenClaw live files (with every
    /// provider's apiKey) as snippets, and must purge ones stored before.
    #[test]
    #[serial_test::serial]
    fn startup_skips_and_purges_unused_app_snippets() {
        use serde_json::json;
        use std::sync::Arc;

        let _home = crate::test_support::TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let db = Arc::new(Database::memory().expect("memory db"));

        for (path, body) in [
            (
                crate::opencode_config::get_opencode_config_path(),
                json!({"provider": {"a": {"options": {"apiKey": "sk-a"}}}, "theme": "dark"}),
            ),
            (
                crate::openclaw_config::get_openclaw_config_path(),
                json!({"models": {"providers": {"p": {"apiKey": "sk-p"}}}}),
            ),
        ] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            crate::config::write_json_file(&path, &body).unwrap();
        }
        db.set_config_snippet("openclaw", Some(r#"{"apiKey":"sk-old"}"#.into()))
            .unwrap();
        db.set_config_snippet("claude", Some(r#"{"env":{"A":"1"}}"#.into()))
            .unwrap();

        let state = crate::store::AppState::new(db.clone());
        super::initialize_common_config_snippets(&state);

        assert_eq!(db.get_config_snippet("opencode").unwrap(), None);
        assert_eq!(db.get_config_snippet("openclaw").unwrap(), None);
        assert_eq!(
            db.get_config_snippet("claude").unwrap().as_deref(),
            Some(r#"{"env":{"A":"1"}}"#),
            "applied snippets are left alone"
        );

        // The purge runs once: a later value is not removed again.
        db.set_config_snippet("openclaw", Some("{}".into()))
            .unwrap();
        super::initialize_common_config_snippets(&state);
        assert_eq!(
            db.get_config_snippet("openclaw").unwrap().as_deref(),
            Some("{}")
        );
        assert_eq!(db.get_config_snippet("opencode").unwrap(), None);
    }
}
