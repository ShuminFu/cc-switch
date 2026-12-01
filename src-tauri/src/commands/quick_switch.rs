//! Tray / mini switcher quick switching (CCS-729).

use tauri::{AppHandle, State};

use crate::app_config::AppType;
use crate::services::quick_switch::QuickSwitchEntry;
use crate::store::AppState;

/// Providers of one app in quick-switch order.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct QuickSwitchApp {
    pub app_type: String,
    pub entries: Vec<QuickSwitchEntry>,
}

/// The tray's provider lists (visible tray apps, pinned and recent first,
/// health dots while the proxy runs).
#[tauri::command]
pub async fn get_quick_switch_entries(
    state: State<'_, AppState>,
) -> Result<Vec<QuickSwitchApp>, String> {
    let lists = crate::tray::quick_switch_lists(state.inner())
        .await
        .map_err(|e| e.to_string())?;
    Ok(lists
        .into_iter()
        .map(|(app, entries)| QuickSwitchApp {
            app_type: app.as_str().to_string(),
            entries,
        })
        .collect())
}

/// Switches like a tray click (turns auto-failover off for the app, emits
/// the same events, refreshes the tray).
#[tauri::command]
pub async fn quick_switch_provider(
    app_handle: AppHandle,
    app: AppType,
    provider_id: String,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::tray::switch_from_quick_switcher(&app_handle, &app, &provider_id)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// Pins or unpins a provider in the tray / mini switcher.
#[tauri::command]
pub fn set_provider_pinned(
    app_handle: AppHandle,
    state: State<'_, AppState>,
    app: AppType,
    provider_id: String,
    pinned: bool,
) -> Result<Vec<String>, String> {
    let list = crate::services::quick_switch::set_pinned(&state.db, &app, &provider_id, pinned)
        .map_err(|e| e.to_string())?;
    crate::tray::refresh_tray_menu(&app_handle);
    Ok(list)
}

/// Applies a profile to every app group it has a snapshot for ("switch all
/// apps to profile X"). Returns warnings.
#[tauri::command]
pub async fn apply_profile_to_all_apps(
    app_handle: AppHandle,
    profile_id: String,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::tray::apply_profile_to_all_apps(&app_handle, &profile_id)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// Sets (or with `None` clears) the mini switcher's global hotkey. Refused
/// hotkeys come back as a JSON conflict (`{"kind": …}`).
#[tauri::command]
pub fn set_mini_switcher_hotkey(
    app_handle: AppHandle,
    hotkey: Option<String>,
) -> Result<Option<String>, String> {
    crate::mini_switcher::set_hotkey(&app_handle, hotkey.as_deref()).map_err(|e| match e {
        crate::error::AppError::InvalidInput(message) => message,
        other => other.to_string(),
    })
}

/// Async: creating a window from a synchronous command deadlocks on Windows.
#[tauri::command]
pub async fn show_mini_switcher(app_handle: AppHandle) -> Result<(), String> {
    crate::mini_switcher::show_window(&app_handle).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn hide_mini_switcher(app_handle: AppHandle) {
    crate::mini_switcher::hide_window(&app_handle);
}
