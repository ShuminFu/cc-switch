#![allow(non_snake_case)]

use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;

/// 应用更新下载进度（通过 `update-download-progress` 事件发给前端）。
#[derive(Clone, serde::Serialize)]
struct UpdateDownloadProgress {
    downloaded: u64,
    total: Option<u64>,
}

fn merge_settings_for_save(
    mut incoming: crate::settings::AppSettings,
    existing: &crate::settings::AppSettings,
) -> crate::settings::AppSettings {
    match (&mut incoming.webdav_sync, &existing.webdav_sync) {
        // incoming 没有 webdav → 保留现有
        (None, _) => {
            incoming.webdav_sync = existing.webdav_sync.clone();
        }
        // incoming 有 webdav 但密码为空，且现有有密码 → 填回现有密码
        // （get_settings_for_frontend 总是清空密码，所以通过 save_settings
        //   传入的空密码意味着"保持现有"而非"用户主动清空"）
        (Some(incoming_sync), Some(existing_sync))
            if incoming_sync.password.is_empty() && !existing_sync.password.is_empty() =>
        {
            incoming_sync.password = existing_sync.password.clone();
        }
        _ => {}
    }
    match (&mut incoming.s3_sync, &existing.s3_sync) {
        // incoming 没有 s3 → 保留现有
        (None, _) => {
            incoming.s3_sync = existing.s3_sync.clone();
        }
        // incoming 有 s3 但密钥为空，且现有有密钥 → 填回现有密钥
        (Some(incoming_sync), Some(existing_sync))
            if incoming_sync.secret_access_key.is_empty()
                && !existing_sync.secret_access_key.is_empty() =>
        {
            incoming_sync.secret_access_key = existing_sync.secret_access_key.clone();
        }
        _ => {}
    }
    // local_migrations 是纯后端状态（迁移完成标记），前端没有合法的修改场景，
    // 无条件取现有值。若按 incoming 透传：后端清掉 marker（如关闭统一会话
    // 开关）后、前端 query 缓存刷新前的一次全量保存会把旧 marker 重放回来，
    // 重新开启时被"复活"的标记挡住而漏迁。
    incoming.local_migrations = existing.local_migrations.clone();
    // 当前供应商 ID 同样是后端状态（切换/热切换/故障转移写入，前端从不编辑）。
    // 透传会让过期的前端缓存把旧 ID 写回，导致后续回填覆盖错误供应商的凭据。
    incoming.current_provider_claude = existing.current_provider_claude.clone();
    incoming.current_provider_claude_desktop = existing.current_provider_claude_desktop.clone();
    incoming.current_provider_codex = existing.current_provider_codex.clone();
    incoming.current_provider_gemini = existing.current_provider_gemini.clone();
    incoming.current_provider_grokbuild = existing.current_provider_grokbuild.clone();
    incoming.current_provider_opencode = existing.current_provider_opencode.clone();
    incoming.current_provider_openclaw = existing.current_provider_openclaw.clone();
    incoming.current_provider_hermes = existing.current_provider_hermes.clone();
    // 同步状态（上次同步时间/错误）只由同步服务写入
    if let (Some(incoming_sync), Some(existing_sync)) =
        (incoming.webdav_sync.as_mut(), existing.webdav_sync.as_ref())
    {
        incoming_sync.status = existing_sync.status.clone();
    }
    if let (Some(incoming_sync), Some(existing_sync)) =
        (incoming.s3_sync.as_mut(), existing.s3_sync.as_ref())
    {
        incoming_sync.status = existing_sync.status.clone();
    }
    incoming
}

/// Overlay a settings patch (camelCase keys, as the frontend sends them) on
/// `existing`: keys present replace the current value, `null` resets the field
/// to its default, absent keys keep the current value. Backend-owned fields
/// and secrets are then restored by [`merge_settings_for_save`].
fn apply_settings_patch(
    existing: &crate::settings::AppSettings,
    patch: &serde_json::Map<String, serde_json::Value>,
) -> Result<crate::settings::AppSettings, crate::error::AppError> {
    let mut base = serde_json::to_value(existing)
        .map_err(|source| crate::error::AppError::JsonSerialize { source })?;
    let fields = base
        .as_object_mut()
        .ok_or_else(|| crate::error::AppError::Message("settings is not an object".into()))?;
    for (key, value) in patch {
        if value.is_null() {
            fields.remove(key);
        } else {
            fields.insert(key.clone(), value.clone());
        }
    }
    let incoming: crate::settings::AppSettings = serde_json::from_value(base)
        .map_err(|e| crate::error::AppError::Message(format!("无效的设置: {e}")))?;
    Ok(merge_settings_for_save(incoming, existing))
}

/// Merge `patch` into the settings under the settings write lock and persist.
/// Returns `(previous, saved)`.
pub(crate) fn save_settings_patch(
    patch: &serde_json::Map<String, serde_json::Value>,
) -> Result<(crate::settings::AppSettings, crate::settings::AppSettings), crate::error::AppError> {
    crate::settings::replace_settings_with(|current| apply_settings_patch(current, patch))
}

/// Undo one patch: every key it touched goes back to its value in `previous`,
/// other fields (changed concurrently by the backend) are kept.
fn revert_settings_patch(
    patch: &serde_json::Map<String, serde_json::Value>,
    previous: &crate::settings::AppSettings,
) -> Result<(), crate::error::AppError> {
    let previous = serde_json::to_value(previous)
        .map_err(|source| crate::error::AppError::JsonSerialize { source })?;
    let restore: serde_json::Map<String, serde_json::Value> = patch
        .keys()
        .map(|key| {
            let value = previous
                .get(key)
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            (key.clone(), value)
        })
        .collect();
    crate::settings::replace_settings_with(|current| apply_settings_patch(current, &restore))
        .map(|_| ())
}

/// 获取设置
#[tauri::command]
pub async fn get_settings() -> Result<crate::settings::AppSettings, String> {
    Ok(crate::settings::get_settings_for_frontend())
}

/// 保存设置
#[tauri::command]
pub async fn save_settings(
    state: tauri::State<'_, crate::store::AppState>,
    settings: serde_json::Value,
) -> Result<bool, String> {
    // 前端发送的是补丁（只含要修改的字段）；在设置写锁内与当前值合并，
    // 后端拥有的字段（当前供应商、迁移标记、同步状态、密钥）始终取现有值。
    let serde_json::Value::Object(patch) = settings else {
        return Err("settings must be a JSON object".to_string());
    };
    let (existing, merged) = save_settings_patch(&patch).map_err(|e| e.to_string())?;
    let unify_codex_changed =
        merged.unify_codex_session_history != existing.unify_codex_session_history;
    let unify_codex_enabled = merged.unify_codex_session_history;

    // 统一会话开关变更时立即重写当前官方 Codex 供应商的 live 配置，
    // 不必等下一次切换才生效。
    if unify_codex_changed {
        // live 重写失败时回滚设置并把保存整体报失败：若设置保持已切换状态，
        // live 仍跑旧桶，后续的历史迁移/还原会让会话再次分裂（开启=历史
        // 迁走而新会话仍写 openai 桶；关闭=会话还原而 live 仍写 custom）。
        // 报错让前端 saved=false 短路还原；回滚是整次保存的事务语义
        // （本开关的保存只携带开关相关字段）。
        if let Err(err) =
            crate::services::provider::reapply_current_codex_official_live(state.inner())
        {
            log::warn!("统一 Codex 会话历史开关变更后重写 live 配置失败，回滚设置: {err}");
            if let Err(rollback_err) = revert_settings_patch(&patch, &existing) {
                log::error!("回滚统一会话开关设置失败: {rollback_err}");
            }
            return Err(format!(
                "统一 Codex 会话历史开关未生效（live 配置重写失败）: {err}"
            ));
        }

        if unify_codex_enabled {
            // 后台执行存量迁移（openai 桶 → custom 桶；仅当用户勾选了迁入既有
            // 会话，函数内部自门控）。大会话目录可能要读数秒，不能阻塞设置保存；
            // 失败时不写完成标记，下次启动自动重试。
            tauri::async_runtime::spawn_blocking(|| {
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
        } else {
            // 清除标记与迁移意愿，让重新开启并再次勾选时能补迁
            // 关闭期间落入 openai 桶的官方会话。
            if let Err(err) = crate::settings::clear_codex_official_history_unify_migration() {
                log::warn!("清除统一会话迁移标记失败: {err}");
            }
            if let Err(err) = crate::settings::clear_codex_unify_migrate_existing() {
                log::warn!("清除统一会话迁移意愿失败: {err}");
            }
        }
    }
    Ok(true)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodexUnifyHistoryRestoreResult {
    pub restored_jsonl_files: usize,
    pub restored_state_rows: usize,
    /// 还原被跳过的原因（如当前目录没有账本），前端据此提示而非报"成功 0 项"。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_reason: Option<String>,
}

/// 是否存在统一会话开关的迁移备份（决定关闭弹窗里是否显示"恢复备份"勾选）。
#[tauri::command]
pub async fn has_codex_unify_history_backup() -> Result<bool, String> {
    Ok(crate::codex_history_migration::has_codex_official_history_unify_backup())
}

/// 按迁移备份账本把当时迁入共享桶的官方会话还原回 "openai" 桶。
/// 由关闭统一会话开关的确认弹窗触发；幂等，可安全重试。
#[tauri::command]
pub async fn restore_codex_unified_history() -> Result<CodexUnifyHistoryRestoreResult, String> {
    let outcome = tauri::async_runtime::spawn_blocking(|| {
        crate::codex_history_migration::restore_codex_official_history_from_backups()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;

    if let Some(reason) = &outcome.skipped_reason {
        log::debug!("○ Codex official history restore skipped: {reason}");
    } else {
        log::info!(
            "✓ Codex official history restored from backups: jsonl_files={}, state_rows={}",
            outcome.restored_jsonl_files,
            outcome.restored_state_rows
        );
    }

    Ok(CodexUnifyHistoryRestoreResult {
        restored_jsonl_files: outcome.restored_jsonl_files,
        restored_state_rows: outcome.restored_state_rows,
        skipped_reason: outcome.skipped_reason,
    })
}

/// 以给定退出码退出应用。
///
/// 前端 `exitApp` 在 plugin-process 的 `exit` 被拒绝时使用它作为后备：
/// `app.exit(code)` 发出带退出码的 ExitRequested，走与托盘“退出”相同的清理流程，
/// 不受 `minimize_to_tray_on_close` 影响（关闭窗口只会隐藏到托盘）。
#[tauri::command]
pub fn exit_app(app: AppHandle, code: i32) {
    log::info!("前端请求退出应用 (code={code})");
    app.exit(code);
}

/// 重启应用程序（当 app_config_dir 变更后使用）
#[tauri::command]
pub async fn restart_app(app: AppHandle) -> Result<bool, String> {
    crate::save_window_state_before_exit(&app);

    // 在后台延迟重启，让函数有时间返回响应
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        // app.restart() 走 RESTART_EXIT_CODE 路径，ExitRequested 处理器会直接
        // 放行给 Tauri 默认 re-exec，不执行代理/Live 清理。但本命令用于
        // app_config_dir 变更后的重启：新实例会切到新数据库，拿不到旧库里的
        // Live 备份，无法恢复被接管的 Live 配置。因此必须趁旧实例的事件循环
        // 仍存活，在这里同步完成恢复（保留代理状态，新实例启动时自动重新接管）。
        crate::cleanup_before_exit(&app).await;
        app.restart();
    });
    Ok(true)
}

/// 下载并安装应用更新，然后由后端直接重启应用。
///
/// macOS 更新会原地替换 `.app` bundle。如果先返回前端、再让旧 WebView 调
/// `process.relaunch()`，旧进程可能已经处在 bundle 被替换后的不稳定窗口期。
/// 这里把退出清理、安装和重启串在同一个后端流程中，避免依赖旧前端继续执行。
#[tauri::command]
pub async fn install_update_and_restart(app: AppHandle) -> Result<bool, String> {
    let updater = app
        .updater_builder()
        .build()
        .map_err(|e| format!("初始化更新器失败: {e}"))?;

    let Some(update) = updater
        .check()
        .await
        .map_err(|e| format!("检查更新失败: {e}"))?
    else {
        return Ok(false);
    };

    log::info!("开始下载应用更新: {}", update.version);
    let progress_handle = app.clone();
    let mut downloaded: u64 = 0;
    let bytes = update
        .download(
            move |chunk_len, content_len| {
                downloaded = downloaded.saturating_add(chunk_len as u64);
                let _ = progress_handle.emit(
                    "update-download-progress",
                    UpdateDownloadProgress {
                        downloaded,
                        total: content_len,
                    },
                );
            },
            || {},
        )
        .await
        .map_err(|e| format!("下载更新失败: {e}"))?;

    log::info!("开始安装应用更新: {}", update.version);

    #[cfg(target_os = "windows")]
    {
        // Windows updater 会在 install() 内启动安装器并直接退出当前进程
        // （插件内部 std::process::exit(0)，绕过 TrayIcon::drop、不发
        // NIM_DELETE，会残留死图标——与托盘"退出"路径相同的问题）。
        // 因此清理只能放在 install 前执行，且必须显式移除托盘图标。
        crate::save_window_state_before_exit(&app);
        crate::cleanup_before_exit(&app).await;
        crate::remove_tray_icon_before_exit(&app);
        crate::destroy_single_instance_lock(&app);
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        update.install(bytes).map_err(|e| {
            format!(
                "Windows 更新安装失败: {e}。已执行退出前清理，代理或 Live 接管可能已暂停；请重启应用或重新开启代理后再试。"
            )
        })?;
        Ok(true)
    }

    #[cfg(not(target_os = "windows"))]
    {
        // macOS/Linux install() 会返回；先安装，避免安装失败时误停代理/撤回接管。
        update
            .install(bytes)
            .map_err(|e| format!("安装更新失败: {e}"))?;

        crate::save_window_state_before_exit(&app);
        crate::cleanup_before_exit(&app).await;

        log::info!("应用更新安装完成，正在重启应用");
        tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        crate::restart_process(&app);
    }
}

/// 检查是否有可用的应用更新，返回可用的新版本号（无更新时返回 None）。
///
/// 数据库版本过新的恢复界面用它判断：升级应用能否解决问题。若返回 None，说明
/// 已是最新版本，但数据库仍不兼容（通常由第三方客户端或更高版本创建），应提示用户
/// 升级无法解决，而不是让其反复尝试。
#[tauri::command]
pub async fn check_app_update_available(app: AppHandle) -> Result<Option<String>, String> {
    let updater = app
        .updater_builder()
        .build()
        .map_err(|e| format!("初始化更新器失败: {e}"))?;
    let update = updater
        .check()
        .await
        .map_err(|e| format!("检查更新失败: {e}"))?;
    Ok(update.map(|u| u.version))
}

/// 获取 app_config_dir 覆盖配置 (从 Store)
///
/// 返回 Store 中配置的目录（即使当前不存在），只读，不改变本次会话生效的目录。
/// 目录缺失时仍返回配置值，避免前端保存时把它当作“未配置”而删除。
#[tauri::command]
pub async fn get_app_config_dir_override(app: AppHandle) -> Result<Option<String>, String> {
    Ok(crate::app_store::read_configured_override(&app)
        .configured_path()
        .map(|p| p.to_string_lossy().to_string()))
}

/// The configured app config dir next to the one this session uses (CCS-293).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfigDirInfo {
    /// The override saved in the Store (even if the folder is missing), if any.
    pub configured: Option<String>,
    /// The folder this session uses, fixed at startup.
    pub effective: String,
    /// Whether the configured folder exists (true when none is configured).
    pub exists: bool,
    /// Whether a restart would switch to a different folder than `effective`.
    pub requires_restart: bool,
}

/// 获取 app_config_dir 的配置值与本次会话实际使用的目录
#[tauri::command]
pub async fn get_app_config_dir_info(app: AppHandle) -> Result<AppConfigDirInfo, String> {
    let configured = crate::app_store::read_configured_override(&app);
    Ok(app_config_dir_info(
        &configured,
        &crate::config::get_app_config_dir(),
    ))
}

fn app_config_dir_info(
    configured: &crate::app_store::ConfiguredOverride,
    effective: &std::path::Path,
) -> AppConfigDirInfo {
    // A launch uses the configured folder if it exists by then, else the default.
    let next_launch = crate::config::app_config_dir_for(configured.effective());
    AppConfigDirInfo {
        configured: configured
            .configured_path()
            .map(|p| p.to_string_lossy().to_string()),
        effective: effective.to_string_lossy().to_string(),
        exists: !matches!(configured, crate::app_store::ConfiguredOverride::Missing(_)),
        requires_restart: next_launch != effective,
    }
}

/// 设置 app_config_dir 覆盖配置 (到 Store)，重启后生效
#[tauri::command]
pub async fn set_app_config_dir_override(
    app: AppHandle,
    path: Option<String>,
) -> Result<bool, String> {
    crate::app_store::set_app_config_dir_to_store(&app, path.as_deref())?;
    Ok(true)
}

/// 设置开机自启
#[tauri::command]
pub async fn set_auto_launch(enabled: bool) -> Result<bool, String> {
    // The OS entry is the source of truth (CCS-175): change it first and only
    // then record the setting; the frontend reverts its toggle on error.
    tauri::async_runtime::spawn_blocking(move || apply_auto_launch(enabled))
        .await
        .map_err(|e| format!("设置开机自启失败: {e}"))?
}

fn apply_auto_launch(enabled: bool) -> Result<bool, String> {
    let result = if enabled {
        crate::auto_launch::enable_auto_launch().map_err(|e| format!("启用开机自启失败: {e}"))
    } else {
        crate::auto_launch::disable_auto_launch().map_err(|e| format!("禁用开机自启失败: {e}"))
    };
    if let Err(err) = result {
        // Keep the setting in line with whatever the OS now has.
        if let Ok(actual) = crate::auto_launch::is_auto_launch_enabled() {
            crate::auto_launch::persist_launch_on_startup(actual);
        }
        return Err(err);
    }
    crate::settings::set_launch_on_startup(enabled).map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::merge_settings_for_save;
    use crate::settings::{
        AppSettings, CodexOfficialHistoryUnifyMigration, CodexProviderTemplateMigration,
        CodexThirdPartyHistoryProviderBucketMigration, LocalMigrations, S3SyncSettings,
        WebDavSyncSettings,
    };

    #[test]
    fn save_settings_should_preserve_existing_webdav_when_payload_omits_it() {
        let existing = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "secret".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings::default();
        let merged = merge_settings_for_save(incoming, &existing);

        assert!(merged.webdav_sync.is_some());
        assert_eq!(
            merged.webdav_sync.as_ref().map(|v| v.base_url.as_str()),
            Some("https://dav.example.com")
        );
    }

    #[test]
    fn save_settings_should_keep_incoming_webdav_when_present() {
        let existing = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.old.example.com".to_string(),
                username: "old".to_string(),
                password: "old-pass".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.new.example.com".to_string(),
                username: "new".to_string(),
                password: "new-pass".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let merged = merge_settings_for_save(incoming, &existing);

        assert_eq!(
            merged.webdav_sync.as_ref().map(|v| v.base_url.as_str()),
            Some("https://dav.new.example.com")
        );
    }

    /// Regression test: frontend always receives empty password from
    /// get_settings_for_frontend(). If a component accidentally spreads
    /// the full settings object into save_settings, the empty password
    /// must NOT overwrite the existing one.
    #[test]
    fn save_settings_should_preserve_password_when_incoming_has_empty_password() {
        let existing = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "secret".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        // Simulate frontend sending settings with cleared password
        let incoming = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let merged = merge_settings_for_save(incoming, &existing);

        assert_eq!(
            merged.webdav_sync.as_ref().map(|v| v.password.as_str()),
            Some("secret"),
            "empty password from frontend must not overwrite existing password"
        );
    }

    /// When both incoming and existing have no password, merge should
    /// work without panicking and keep the empty state.
    #[test]
    fn save_settings_should_handle_both_empty_passwords() {
        let existing = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings {
            webdav_sync: Some(WebDavSyncSettings {
                base_url: "https://dav.example.com".to_string(),
                username: "alice".to_string(),
                password: "".to_string(),
                ..WebDavSyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let merged = merge_settings_for_save(incoming, &existing);

        assert_eq!(
            merged.webdav_sync.as_ref().map(|v| v.password.as_str()),
            Some("")
        );
    }

    #[test]
    fn save_settings_should_preserve_existing_s3_when_payload_omits_it() {
        let existing = AppSettings {
            s3_sync: Some(S3SyncSettings {
                bucket: "bucket".to_string(),
                access_key_id: "ak".to_string(),
                secret_access_key: "secret".to_string(),
                ..S3SyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings::default();
        let merged = merge_settings_for_save(incoming, &existing);

        assert!(merged.s3_sync.is_some());
        assert_eq!(
            merged
                .s3_sync
                .as_ref()
                .map(|v| v.secret_access_key.as_str()),
            Some("secret")
        );
    }

    #[test]
    fn save_settings_should_preserve_s3_secret_when_incoming_has_empty_secret() {
        let existing = AppSettings {
            s3_sync: Some(S3SyncSettings {
                bucket: "bucket".to_string(),
                access_key_id: "ak".to_string(),
                secret_access_key: "secret".to_string(),
                ..S3SyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings {
            s3_sync: Some(S3SyncSettings {
                bucket: "bucket".to_string(),
                access_key_id: "ak".to_string(),
                secret_access_key: "".to_string(),
                ..S3SyncSettings::default()
            }),
            ..AppSettings::default()
        };

        let merged = merge_settings_for_save(incoming, &existing);

        assert_eq!(
            merged
                .s3_sync
                .as_ref()
                .map(|v| v.secret_access_key.as_str()),
            Some("secret")
        );
    }

    #[test]
    fn save_settings_should_preserve_local_migrations_when_payload_omits_it() {
        let existing = AppSettings {
            local_migrations: Some(LocalMigrations {
                codex_third_party_history_provider_bucket_v1: Some(
                    CodexThirdPartyHistoryProviderBucketMigration {
                        completed_at: "2026-05-20T00:00:00Z".to_string(),
                        target_provider_id: "custom".to_string(),
                        source_provider_ids: vec!["rightcode".to_string()],
                        migrated_jsonl_files: 2,
                        migrated_state_rows: 3,
                        scanned_history_files: true,
                    },
                ),
                codex_provider_template_v1: Some(CodexProviderTemplateMigration {
                    completed_at: "2026-05-20T00:01:00Z".to_string(),
                    migrated_provider_ids: vec!["legacy".to_string()],
                }),
                codex_official_history_unify_v1: Some(CodexOfficialHistoryUnifyMigration {
                    completed_at: "2026-06-12T00:00:00Z".to_string(),
                    target_provider_id: "custom".to_string(),
                    migrated_jsonl_files: 5,
                    migrated_state_rows: 7,
                    codex_config_dir: None,
                }),
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings::default();
        let merged = merge_settings_for_save(incoming, &existing);

        let migration = merged
            .local_migrations
            .as_ref()
            .and_then(|migrations| {
                migrations
                    .codex_third_party_history_provider_bucket_v1
                    .as_ref()
            })
            .expect("local migration marker should be preserved");
        assert_eq!(migration.target_provider_id, "custom");
        assert_eq!(migration.migrated_jsonl_files, 2);
        assert_eq!(migration.migrated_state_rows, 3);

        let template_migration = merged
            .local_migrations
            .as_ref()
            .and_then(|migrations| migrations.codex_provider_template_v1.as_ref())
            .expect("template migration marker should be preserved");
        assert_eq!(
            template_migration.migrated_provider_ids,
            vec!["legacy".to_string()]
        );

        let unify_migration = merged
            .local_migrations
            .as_ref()
            .and_then(|migrations| migrations.codex_official_history_unify_v1.as_ref())
            .expect("official unify migration marker should be preserved");
        assert_eq!(unify_migration.migrated_jsonl_files, 5);
        assert_eq!(unify_migration.migrated_state_rows, 7);
    }

    /// incoming 带有 local_migrations（哪怕是空的）也不能覆盖后端维护的标记。
    #[test]
    fn save_settings_should_keep_backend_migration_markers_over_incoming() {
        let existing = AppSettings {
            local_migrations: Some(LocalMigrations {
                codex_third_party_history_provider_bucket_v1: None,
                codex_provider_template_v1: None,
                codex_official_history_unify_v1: Some(CodexOfficialHistoryUnifyMigration {
                    completed_at: "2026-06-12T00:00:00Z".to_string(),
                    target_provider_id: "custom".to_string(),
                    migrated_jsonl_files: 1,
                    migrated_state_rows: 2,
                    codex_config_dir: None,
                }),
            }),
            ..AppSettings::default()
        };

        let incoming = AppSettings {
            local_migrations: Some(LocalMigrations::default()),
            ..AppSettings::default()
        };
        let merged = merge_settings_for_save(incoming, &existing);

        assert!(merged
            .local_migrations
            .as_ref()
            .and_then(|migrations| migrations.codex_official_history_unify_v1.as_ref())
            .is_some());
    }

    /// 后端清掉 marker 后（如关闭统一会话开关）、前端缓存刷新前的全量保存
    /// 会携带旧 marker；merge 必须忽略它，否则被"复活"的标记会让重新开启
    /// 时误判已迁移而漏迁。
    #[test]
    fn save_settings_should_ignore_stale_incoming_migration_markers() {
        let existing = AppSettings::default();

        let incoming = AppSettings {
            local_migrations: Some(LocalMigrations {
                codex_official_history_unify_v1: Some(CodexOfficialHistoryUnifyMigration {
                    completed_at: "2026-06-12T00:00:00Z".to_string(),
                    target_provider_id: "custom".to_string(),
                    migrated_jsonl_files: 1,
                    migrated_state_rows: 2,
                    codex_config_dir: None,
                }),
                ..LocalMigrations::default()
            }),
            ..AppSettings::default()
        };
        let merged = merge_settings_for_save(incoming, &existing);

        assert!(merged.local_migrations.is_none());
    }

    fn all_current_providers(id: &str) -> AppSettings {
        let id = Some(id.to_string());
        AppSettings {
            current_provider_claude: id.clone(),
            current_provider_claude_desktop: id.clone(),
            current_provider_codex: id.clone(),
            current_provider_gemini: id.clone(),
            current_provider_grokbuild: id.clone(),
            current_provider_opencode: id.clone(),
            current_provider_openclaw: id.clone(),
            current_provider_hermes: id,
            ..AppSettings::default()
        }
    }

    fn current_providers(s: &AppSettings) -> [Option<String>; 8] {
        [
            s.current_provider_claude.clone(),
            s.current_provider_claude_desktop.clone(),
            s.current_provider_codex.clone(),
            s.current_provider_gemini.clone(),
            s.current_provider_grokbuild.clone(),
            s.current_provider_opencode.clone(),
            s.current_provider_openclaw.clone(),
            s.current_provider_hermes.clone(),
        ]
    }

    #[test]
    fn merge_keeps_existing_current_provider_for_every_app() {
        let existing = all_current_providers("B");
        let incoming = all_current_providers("A");
        let merged = merge_settings_for_save(incoming, &existing);
        assert_eq!(
            current_providers(&merged),
            std::array::from_fn(|_| Some("B".to_string()))
        );

        // A stale payload without the fields must not clear them either.
        let merged = merge_settings_for_save(AppSettings::default(), &existing);
        assert_eq!(
            current_providers(&merged),
            std::array::from_fn(|_| Some("B".to_string()))
        );
    }

    #[test]
    fn merge_keeps_backend_sync_status() {
        let mut existing_webdav = WebDavSyncSettings {
            base_url: "https://dav.example.com".to_string(),
            username: "alice".to_string(),
            password: "secret".to_string(),
            ..WebDavSyncSettings::default()
        };
        existing_webdav.status.last_error = Some("fresh".to_string());
        let mut existing_s3 = S3SyncSettings {
            bucket: "b".to_string(),
            ..S3SyncSettings::default()
        };
        existing_s3.status.last_error = Some("fresh-s3".to_string());
        let existing = AppSettings {
            webdav_sync: Some(existing_webdav.clone()),
            s3_sync: Some(existing_s3.clone()),
            ..AppSettings::default()
        };

        let mut stale_webdav = existing_webdav;
        stale_webdav.status.last_error = Some("stale".to_string());
        let mut stale_s3 = existing_s3;
        stale_s3.status.last_error = Some("stale".to_string());
        let incoming = AppSettings {
            webdav_sync: Some(stale_webdav),
            s3_sync: Some(stale_s3),
            ..AppSettings::default()
        };

        let merged = merge_settings_for_save(incoming, &existing);
        assert_eq!(
            merged.webdav_sync.unwrap().status.last_error.as_deref(),
            Some("fresh")
        );
        assert_eq!(
            merged.s3_sync.unwrap().status.last_error.as_deref(),
            Some("fresh-s3")
        );
    }

    #[test]
    fn patch_changes_only_given_keys_and_null_resets() {
        let existing = AppSettings {
            show_in_tray: true,
            claude_config_dir: Some("/custom/claude".to_string()),
            codex_config_dir: Some("/custom/codex".to_string()),
            ..all_current_providers("B")
        };
        let patch = serde_json::json!({
            "showInTray": false,
            "codexConfigDir": null,
            "currentProviderClaude": "A"
        });
        let merged = super::apply_settings_patch(&existing, patch.as_object().unwrap()).unwrap();

        assert!(!merged.show_in_tray);
        assert_eq!(merged.claude_config_dir.as_deref(), Some("/custom/claude"));
        assert_eq!(merged.codex_config_dir, None);
        assert_eq!(merged.current_provider_claude.as_deref(), Some("B"));
    }

    #[test]
    #[serial_test::serial]
    fn concurrent_save_and_set_current_provider_keep_file_and_memory_in_sync() {
        use crate::app_config::AppType;

        let _home = crate::test_support::TestHome::new();
        crate::settings::update_settings(AppSettings::default()).unwrap();

        const ROUNDS: usize = 60;
        let saver = std::thread::spawn(|| {
            for i in 0..ROUNDS {
                let patch = serde_json::json!({ "showInTray": i % 2 == 0 });
                super::save_settings_patch(patch.as_object().unwrap()).unwrap();
            }
        });
        let switcher = std::thread::spawn(|| {
            for i in 0..ROUNDS {
                let id = format!("p{i}");
                crate::settings::set_current_provider(&AppType::Claude, Some(&id)).unwrap();
            }
        });
        saver.join().unwrap();
        switcher.join().unwrap();

        let memory = crate::settings::get_settings();
        let path = crate::config::get_home_dir()
            .join(".cc-switch")
            .join("settings.json");
        let file: AppSettings =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let last = format!("p{}", ROUNDS - 1);
        assert_eq!(
            memory.current_provider_claude.as_deref(),
            Some(last.as_str())
        );
        assert_eq!(
            serde_json::to_value(&file).unwrap(),
            serde_json::to_value(&memory).unwrap()
        );
    }

    /// CCS-281: while settings.json failed to load, toggling autostart
    /// returns what the OS entry now is and the setting follows it in memory;
    /// the corrupt file is left alone.
    #[cfg(target_os = "linux")]
    #[test]
    #[serial_test::serial]
    fn auto_launch_toggle_matches_the_os_during_a_settings_load_failure() {
        use crate::auto_launch::is_auto_launch_enabled;
        use crate::settings::get_settings;

        let home = crate::test_support::TestHome::new();
        let mut env = crate::test_support::EnvVarGuard::new();
        env.set("APPIMAGE", "/home/u/CC Switch.AppImage");
        let settings_path = home.path().join(".cc-switch").join("settings.json");
        std::fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
        std::fs::write(&settings_path, "{broken").unwrap();
        crate::settings::reload_settings().unwrap();
        assert!(crate::settings::get_settings_load_failure().is_some());

        assert_eq!(super::apply_auto_launch(true), Ok(true));
        assert!(is_auto_launch_enabled().unwrap());
        assert!(get_settings().launch_on_startup);

        assert_eq!(super::apply_auto_launch(false), Ok(true));
        assert!(!is_auto_launch_enabled().unwrap());
        assert!(!get_settings().launch_on_startup);

        // The OS refuses: an error, and the setting still matches the OS.
        let autostart_dir = home.path().join(".config").join("autostart");
        std::fs::remove_dir_all(&autostart_dir).unwrap();
        std::fs::write(&autostart_dir, "not a directory").unwrap();
        assert!(super::apply_auto_launch(true).is_err());
        assert!(!is_auto_launch_enabled().unwrap());
        assert!(!get_settings().launch_on_startup);

        assert_eq!(std::fs::read(&settings_path).unwrap(), b"{broken");
        std::fs::remove_file(&settings_path).unwrap();
        crate::settings::reload_settings().unwrap();
    }

    /// CCS-293: the info names the folder in use and whether a restart
    /// would move to the configured one.
    #[test]
    #[serial_test::serial]
    fn app_config_dir_info_reports_the_effective_dir_and_pending_restarts() {
        use super::{app_config_dir_info, AppConfigDirInfo};
        use crate::app_store::ConfiguredOverride;

        let home = crate::test_support::TestHome::new();
        let default_dir = home.path().join(".cc-switch");
        let custom = home.path().join("synced");
        std::fs::create_dir_all(&custom).unwrap();
        let unmounted = home.path().join("unmounted");
        let text = |p: &std::path::Path| p.to_string_lossy().to_string();
        let info = |configured: Option<&std::path::Path>,
                    effective: &std::path::Path,
                    exists: bool,
                    requires_restart: bool| AppConfigDirInfo {
            configured: configured.map(text),
            effective: text(effective),
            exists,
            requires_restart,
        };

        // Nothing configured, the default in use.
        assert_eq!(
            app_config_dir_info(&ConfiguredOverride::None, &default_dir),
            info(None, &default_dir, true, false)
        );
        // The override in use.
        let present = ConfiguredOverride::Present(custom.clone());
        assert_eq!(
            app_config_dir_info(&present, &custom),
            info(Some(&custom), &custom, true, false)
        );
        // An override saved while the default is in use, and the reverse.
        assert_eq!(
            app_config_dir_info(&present, &default_dir),
            info(Some(&custom), &default_dir, true, true)
        );
        assert_eq!(
            app_config_dir_info(&ConfiguredOverride::None, &custom),
            info(None, &custom, true, true)
        );
        // A missing folder: the default stays in use; a restart alone changes nothing.
        let missing = ConfiguredOverride::Missing(unmounted.clone());
        assert_eq!(
            app_config_dir_info(&missing, &default_dir),
            info(Some(&unmounted), &default_dir, false, false)
        );
        assert_eq!(
            app_config_dir_info(&missing, &custom),
            info(Some(&unmounted), &custom, false, true)
        );
    }
}

/// 获取开机自启状态
#[tauri::command]
pub async fn get_auto_launch_status() -> Result<bool, String> {
    crate::auto_launch::is_auto_launch_enabled().map_err(|e| format!("获取开机自启状态失败: {e}"))
}

/// 获取整流器配置
#[tauri::command]
pub async fn get_rectifier_config(
    state: tauri::State<'_, crate::AppState>,
) -> Result<crate::proxy::types::RectifierConfig, String> {
    state.db.get_rectifier_config().map_err(|e| e.to_string())
}

/// 设置整流器配置
#[tauri::command]
pub async fn set_rectifier_config(
    state: tauri::State<'_, crate::AppState>,
    config: crate::proxy::types::RectifierConfig,
) -> Result<bool, String> {
    state
        .db
        .set_rectifier_config(&config)
        .map_err(|e| e.to_string())?;
    Ok(true)
}

/// 获取优化器配置
#[tauri::command]
pub async fn get_optimizer_config(
    state: tauri::State<'_, crate::AppState>,
) -> Result<crate::proxy::types::OptimizerConfig, String> {
    state.db.get_optimizer_config().map_err(|e| e.to_string())
}

/// 设置优化器配置
#[tauri::command]
pub async fn set_optimizer_config(
    state: tauri::State<'_, crate::AppState>,
    config: crate::proxy::types::OptimizerConfig,
) -> Result<bool, String> {
    state
        .db
        .set_optimizer_config(&config)
        .map_err(|e| e.to_string())?;
    Ok(true)
}

/// 获取 Copilot 优化器配置
#[tauri::command]
pub async fn get_copilot_optimizer_config(
    state: tauri::State<'_, crate::AppState>,
) -> Result<crate::proxy::types::CopilotOptimizerConfig, String> {
    state
        .db
        .get_copilot_optimizer_config()
        .map_err(|e| e.to_string())
}

/// 设置 Copilot 优化器配置
#[tauri::command]
pub async fn set_copilot_optimizer_config(
    state: tauri::State<'_, crate::AppState>,
    config: crate::proxy::types::CopilotOptimizerConfig,
) -> Result<bool, String> {
    state
        .db
        .set_copilot_optimizer_config(&config)
        .map_err(|e| e.to_string())?;
    Ok(true)
}

/// 获取日志配置
#[tauri::command]
pub async fn get_log_config(
    state: tauri::State<'_, crate::AppState>,
) -> Result<crate::proxy::types::LogConfig, String> {
    state.db.get_log_config().map_err(|e| e.to_string())
}

/// 设置日志配置
#[tauri::command]
pub async fn set_log_config(
    state: tauri::State<'_, crate::AppState>,
    config: crate::proxy::types::LogConfig,
) -> Result<bool, String> {
    state
        .db
        .set_log_config(&config)
        .map_err(|e| e.to_string())?;
    log::set_max_level(config.to_level_filter());
    log::info!(
        "日志配置已更新: enabled={}, level={}",
        config.enabled,
        config.level
    );
    Ok(true)
}
