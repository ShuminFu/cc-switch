//! Deep links: single-instance args, the on_open_url handler and the cold-start URL.

use tauri::{Emitter, Manager};
use tauri_plugin_deep_link::DeepLinkExt;

/// 统一处理 ccswitch:// 深链接 URL（所有来源共用：on_open_url（含 macOS
/// RunEvent::Opened）、single-instance 参数、冷启动 get_current）
///
/// - 解析并放入 `PendingDeeplinks` 队列（2 秒内相同 URL 去重），前端通过
///   `take_pending_deeplinks` 拉取，因此 UI 尚未监听时到达的链接不会丢失
/// - 向前端发射 `deeplink-import` / `deeplink-error` 提示事件（无 URL 载荷）
/// - 可选：在成功时聚焦主窗口
///
/// 返回值表示该参数是否为 ccswitch:// URL。
pub(crate) fn handle_deeplink_url(
    app: &tauri::AppHandle,
    url_str: &str,
    focus_main_window: bool,
    source: &str,
) -> bool {
    use crate::deeplink::{IntakeOutcome, PendingDeeplinks};

    let pending = app.state::<PendingDeeplinks>();
    let outcome = pending.intake(url_str, source, std::time::Instant::now());
    let event = match outcome {
        IntakeOutcome::NotDeeplink => return false,
        IntakeOutcome::Duplicate => return true,
        IntakeOutcome::Queued => "deeplink-import",
        IntakeOutcome::QueuedError => "deeplink-error",
    };

    if let Err(e) = app.emit(event, ()) {
        log::error!("✗ Failed to emit {event} event: {e}");
    }

    if focus_main_window && outcome == IntakeOutcome::Queued {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            #[cfg(target_os = "linux")]
            {
                crate::linux_fix::nudge_main_window(window.clone());
            }
            log::info!("✓ Window shown and focused");
        }
    }

    true
}

/// single-instance 回调：第二个实例启动时把参数里的深链接交给本实例并唤出主窗口。
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub(crate) fn on_second_instance(app: &tauri::AppHandle, args: Vec<String>, _cwd: String) {
    log::info!("=== Single Instance Callback Triggered ===");
    log::debug!("Args count: {}", args.len());
    for (i, arg) in args.iter().enumerate() {
        log::debug!("  arg[{i}]: {}", crate::url_redact::redact_url_for_log(arg));
    }

    if crate::lightweight::is_lightweight_mode() {
        if let Err(e) = crate::lightweight::exit_lightweight_mode(app) {
            log::error!("退出轻量模式重建窗口失败: {e}");
        }
    }

    // Check for deep link URL in args (mainly for Windows/Linux command line)
    let mut found_deeplink = false;
    for arg in &args {
        if handle_deeplink_url(app, arg, false, "single_instance args") {
            found_deeplink = true;
            break;
        }
    }

    if !found_deeplink {
        log::info!(
            "ℹ No deep link URL found in args (this is expected on macOS when launched via system)"
        );
    }

    // Show and focus window regardless
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        #[cfg(target_os = "linux")]
        {
            crate::linux_fix::nudge_main_window(window.clone());
        }
    }
}

/// 注册 deep-link URL 处理器（使用正确的 DeepLinkExt API）
pub(crate) fn register_handlers(app: &tauri::App) {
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
                log::debug!(
                    "  URL[{i}]: {}",
                    crate::url_redact::redact_url_for_log(url_str)
                );

                if handle_deeplink_url(&app_handle, url_str, true, "on_open_url") {
                    break; // Process only first ccswitch:// URL
                }
            }
        }
    });
    log::info!("✓ Deep-link URL handler registered");
}

/// 冷启动：插件在自身 setup 中处理启动参数并发出事件，那时 on_open_url
/// 尚未注册、前端也未监听。这里读取一次当前 URL 入队，前端挂载后拉取。
pub(crate) fn take_cold_start_url(app: &tauri::App) {
    match app.deep_link().get_current() {
        Ok(Some(urls)) => {
            for url in urls {
                if handle_deeplink_url(app.handle(), url.as_str(), true, "get_current") {
                    break;
                }
            }
        }
        Ok(None) => {}
        Err(e) => log::warn!("读取启动深链接失败: {e}"),
    }
}
