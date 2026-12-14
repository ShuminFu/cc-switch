//! Main window: close-to-tray, startup visibility and platform fixes.

use tauri::Manager;
use tauri_plugin_window_state::StateFlags;

#[cfg(target_os = "windows")]
pub(crate) fn set_windows_app_user_model_id(app: &tauri::AppHandle) {
    let app_id = app.config().identifier.clone();
    let wide_app_id: Vec<u16> = app_id.encode_utf16().chain(std::iter::once(0)).collect();

    let result = unsafe {
        windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide_app_id.as_ptr())
    };

    if result < 0 {
        log::warn!("设置 Windows AppUserModelID 失败: 0x{result:08X}");
    } else {
        log::debug!("Windows AppUserModelID 已设置为 {app_id}");
    }
}

/// 拦截窗口关闭：根据设置决定是否最小化到托盘
pub(crate) fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        // 数据库版本过新的恢复模式下没有托盘可唤回，关闭即退出，避免应用隐身后台
        let in_db_recovery = crate::init_status::get_init_error()
            .map(|p| p.kind.as_deref() == Some("db_version_too_new"))
            .unwrap_or(false);
        if in_db_recovery {
            api.prevent_close();
            window.app_handle().exit(0);
            return;
        }

        let settings = crate::settings::get_settings();

        if settings.minimize_to_tray_on_close {
            api.prevent_close();
            let _ = window.hide();
            #[cfg(target_os = "windows")]
            {
                let _ = window.set_skip_taskbar(true);
            }
            #[cfg(target_os = "macos")]
            {
                crate::tray::apply_tray_policy(window.app_handle(), false);
            }
        } else {
            api.prevent_close();
            window.app_handle().exit(0);
        }
    }
}

/// 静默启动：根据设置决定是否显示主窗口（Linux 下先禁用 WebKitGTK 硬件加速）
pub(crate) fn show_on_startup(app: &tauri::App) {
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
            crate::tray::apply_tray_policy(app.handle(), false);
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
                crate::linux_fix::nudge_main_window(window.clone());
            }
        }
    }
}

/// window-state 插件保存/恢复的窗口状态。
pub(crate) fn window_state_flags() -> StateFlags {
    StateFlags::POSITION | StateFlags::SIZE | StateFlags::MAXIMIZED
}
