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

/// Exec line the deep-link plugin writes for this launch.
#[cfg(target_os = "linux")]
fn linux_expected_handler_exec(app: &tauri::App) -> Option<(String, String)> {
    let bin = tauri::utils::platform::current_exe().ok()?;
    let file_name = format!("{}-handler.desktop", bin.file_name()?.to_string_lossy());
    let exec = app
        .env()
        .appimage
        .unwrap_or_else(|| bin.into_os_string())
        .to_string_lossy()
        .to_string();
    Some((file_name, format!("\"{exec}\" %u")))
}

#[cfg(target_os = "linux")]
fn linux_handler_needs_register(app: &tauri::App) -> bool {
    let Some((file_name, expected_exec)) = linux_expected_handler_exec(app) else {
        return true;
    };
    let Ok(data_dir) = app.path().data_dir() else {
        return true;
    };
    let path = data_dir.join("applications").join(file_name);
    let current = std::fs::read_to_string(&path).ok();
    handler_exec_differs(current.as_deref(), &expected_exec)
}

/// Whether a handler `.desktop` file (None = missing) launches something other
/// than `expected_exec`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn handler_exec_differs(contents: Option<&str>, expected_exec: &str) -> bool {
    let Some(contents) = contents else {
        return true;
    };
    let mut in_entry = false;
    for line in contents.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry {
            if let Some(exec) = line.strip_prefix("Exec=") {
                return exec.trim() != expected_exec;
            }
        }
    }
    true
}

/// 注册 deep-link URL 处理器（使用正确的 DeepLinkExt API）
pub(crate) fn register_handlers(app: &tauri::App) {
    log::info!("=== Registering deep-link URL handler ===");

    // Linux 和 Windows 调试模式需要显式注册
    #[cfg(any(target_os = "linux", all(debug_assertions, windows)))]
    {
        #[cfg(target_os = "linux")]
        {
            // tauri-plugin-deep-link writes ~/.local/share/applications/<bin>-handler.desktop
            // with Exec="<$APPIMAGE or binary>" %u. Re-register only when that Exec no
            // longer matches (e.g. the AppImage moved, CCS-175): register_all() also runs
            // update-desktop-database and `xdg-mime default`, which would override the
            // user's chosen handler on every launch.
            let should_register = linux_handler_needs_register(app);

            if should_register {
                if let Err(e) = app.deep_link().register_all() {
                    log::error!("✗ Failed to register deep link schemes: {}", e);
                } else {
                    log::info!("✓ Deep link schemes registered (Linux)");
                }
            } else {
                log::info!("⊘ Deep link handler is up to date, skipping registration");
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

#[cfg(test)]
mod tests {
    use super::handler_exec_differs;

    /// CCS-175: a handler written for an AppImage that has since moved is
    /// re-registered; an up-to-date one is left alone.
    #[test]
    fn handler_is_reregistered_only_when_exec_changed() {
        let file = "[Desktop Entry]\nName=CC Switch\nExec=\"/old/CC Switch.AppImage\" %u\nMimeType=x-scheme-handler/ccswitch;\n";
        assert!(handler_exec_differs(
            Some(file),
            "\"/new/CC Switch.AppImage\" %u"
        ));
        assert!(!handler_exec_differs(
            Some(file),
            "\"/old/CC Switch.AppImage\" %u"
        ));
        assert!(handler_exec_differs(None, "\"/x\" %u"));
        assert!(handler_exec_differs(
            Some("[Desktop Entry]\nName=x\n"),
            "\"/x\" %u"
        ));
    }
}
