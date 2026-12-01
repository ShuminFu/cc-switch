//! App-level commands for `commands::misc` (REF-05): external links,
//! clipboard, update check, portable mode, init/migration results, window
//! theme and the health check.

use super::*;

/// 打开外部链接
#[tauri::command]
pub async fn open_external(app: AppHandle, url: String) -> Result<bool, String> {
    let url = if url.starts_with("http://") || url.starts_with("https://") {
        url
    } else {
        format!("https://{url}")
    };

    app.opener()
        .open_url(&url, None::<String>)
        .map_err(|e| crate::tr!("misc.openUrlFailed", e))?;

    Ok(true)
}

#[tauri::command]
pub async fn copy_text_to_clipboard(text: String) -> Result<bool, String> {
    // Use spawn_blocking to avoid blocking the async runtime
    // Clipboard access can block on some platforms and may have thread/loop constraints
    tokio::task::spawn_blocking(move || {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|e| crate::tr!("misc.clipboardAccessFailed", e))?;
        clipboard
            .set_text(text)
            .map_err(|e| crate::tr!("misc.clipboardWriteFailed", e))?;
        Ok(true)
    })
    .await
    .map_err(|e| crate::tr!("misc.clipboardTaskFailed", e))?
}

/// 检查更新
#[tauri::command]
pub async fn check_for_updates(handle: AppHandle) -> Result<bool, String> {
    handle
        .opener()
        .open_url(
            "https://github.com/farion1231/cc-switch/releases/latest",
            None::<String>,
        )
        .map_err(|e| crate::tr!("misc.openReleasePageFailed", e))?;

    Ok(true)
}

/// 判断是否为便携版（绿色版）运行
#[tauri::command]
pub async fn is_portable_mode() -> Result<bool, String> {
    let exe_path = std::env::current_exe().map_err(|e| crate::tr!("misc.exePathFailed", e))?;
    if let Some(dir) = exe_path.parent() {
        Ok(dir.join("portable.ini").is_file())
    } else {
        Ok(false)
    }
}

/// 获取应用启动阶段的初始化错误（若有）。
/// 用于前端在早期主动拉取，避免事件订阅竞态导致的提示缺失。
#[tauri::command]
pub async fn get_init_error() -> Result<Option<InitErrorPayload>, String> {
    Ok(crate::init_status::get_init_error())
}

/// 获取 JSON→SQLite 迁移结果（若有）。
/// 只返回一次 true，之后返回 false，用于前端显示一次性 Toast 通知。
#[tauri::command]
pub async fn get_migration_result() -> Result<bool, String> {
    Ok(crate::init_status::take_migration_success())
}

/// 获取 Skills 自动导入（SSOT）迁移结果（若有）。
/// 只返回一次 Some({count})，之后返回 None，用于前端显示一次性 Toast 通知。
#[tauri::command]
pub async fn get_skills_migration_result() -> Result<Option<SkillsMigrationPayload>, String> {
    Ok(crate::init_status::take_skills_migration_result())
}

/// 设置窗口主题（Windows/macOS 标题栏颜色）
/// theme: "dark" | "light" | "system"
#[tauri::command]
pub async fn set_window_theme(window: tauri::Window, theme: String) -> Result<(), String> {
    use tauri::Theme;

    let tauri_theme = match theme.as_str() {
        "dark" => Some(Theme::Dark),
        "light" => Some(Theme::Light),
        _ => None, // system default
    };

    window.set_theme(tauri_theme).map_err(|e| e.to_string())
}

/// FEAT-08：运行配置健康检查
#[tauri::command]
pub async fn run_health_check(
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<crate::services::health_check::HealthReport, String> {
    Ok(crate::services::health_check::run(&state).await)
}

/// FEAT-08：健康检查报告的纯文本（已脱敏），用于复制到问题反馈
#[tauri::command]
pub async fn get_health_report_text(
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<String, String> {
    Ok(crate::services::health_check::run(&state).await.to_text())
}

/// FEAT-12：导出诊断包（脱敏的健康报告 + 日志尾部 + 崩溃摘要 + 版本信息，zip）
#[tauri::command]
///
/// 先弹出保存对话框（.zip）；用户取消时返回 `None`。
pub async fn export_diagnostics(
    app: AppHandle,
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let default_name = format!(
        "cc-switch-diagnostics-{}.zip",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    let Some(picked) = app
        .dialog()
        .file()
        .add_filter("ZIP", &["zip"])
        .set_file_name(&default_name)
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let dest = picked.into_path().map_err(|e| e.to_string())?;
    let report = crate::services::health_check::run(&state).await.to_text();
    tokio::task::spawn_blocking(move || {
        crate::services::diagnostics::write_bundle(
            &dest,
            &report,
            &crate::services::diagnostics::DiagnosticsSources::current(),
        )
        .map(|()| Some(dest.display().to_string()))
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// FEAT-08：把含密钥的配置文件权限收紧为 0600
#[tauri::command]
pub async fn fix_secret_file_permissions() -> Result<usize, String> {
    crate::services::health_check::fix_permissions()
}
