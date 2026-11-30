//! Tray icon and its menu-refresh command (REF-06).

use crate::*;

/// 更新托盘菜单的Tauri命令
#[tauri::command]
pub(crate) async fn update_tray_menu(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<bool, String> {
    match tray::create_tray_menu(&app, state.inner()) {
        Ok(new_menu) => {
            if let Some(tray) = app.tray_by_id(tray::TRAY_ID) {
                tray.set_menu(Some(new_menu))
                    .map_err(|e| crate::tr!("tray.updateFailed", e))?;
                return Ok(true);
            }
            Ok(false)
        }
        Err(err) => {
            log::error!("创建托盘菜单失败: {err}");
            Ok(false)
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn macos_tray_icon() -> Option<Image<'static>> {
    const ICON_BYTES: &[u8] = include_bytes!("../../icons/tray/macos/statusbar_template_3x.png");

    match Image::from_bytes(ICON_BYTES) {
        Ok(icon) => Some(icon),
        Err(err) => {
            log::warn!("Failed to load macOS tray icon: {err}");
            None
        }
    }
}

/// 构建托盘图标与菜单（REF-06）
pub(crate) fn build_tray(
    app: &tauri::App,
    app_state: &AppState,
) -> Result<(), Box<dyn std::error::Error>> {
    // 创建动态托盘菜单
    let menu = tray::create_tray_menu(app.handle(), app_state)?;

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
    Ok(())
}

/// REF-06: the tray's own command, combined in `commands::invoke_handler`.
pub(crate) fn handlers() -> crate::commands::DomainHandlers {
    crate::commands::domain_handlers![update_tray_menu]
}
