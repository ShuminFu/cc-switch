//! Claude Code hooks (AG-05), permission presets (AG-08) and Codex profiles
//! (AG-04).

use std::str::FromStr;

use tauri::State;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::claude_hooks::{self, HookRunResult, HooksOverview, LiveHook};
use crate::services::codex_profiles::{self, CodexProfileEntry};
use crate::services::live_overlay::ManagedHook;
use crate::services::permission_presets::{self, PresetStatus};
use crate::services::provider::LiveChangePreview;
use crate::store::AppState;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Message(e.to_string()))?
}

#[tauri::command]
pub async fn get_claude_hooks() -> Result<HooksOverview, AppError> {
    blocking(|| Ok(claude_hooks::overview())).await
}

#[tauri::command]
pub async fn upsert_claude_hook(hook: ManagedHook) -> Result<ManagedHook, AppError> {
    blocking(move || claude_hooks::upsert(hook)).await
}

#[tauri::command]
pub async fn set_claude_hook_enabled(id: String, enabled: bool) -> Result<(), AppError> {
    blocking(move || claude_hooks::set_enabled(&id, enabled)).await
}

#[tauri::command]
pub async fn delete_claude_hook(id: String) -> Result<(), AppError> {
    blocking(move || claude_hooks::delete(&id)).await
}

#[tauri::command]
pub async fn adopt_claude_hook(hook: LiveHook) -> Result<ManagedHook, AppError> {
    blocking(move || claude_hooks::adopt(hook)).await
}

#[tauri::command]
pub async fn test_claude_hook(
    event: String,
    matcher: Option<String>,
    command: String,
    timeout: Option<u64>,
) -> Result<HookRunResult, AppError> {
    blocking(move || claude_hooks::test_run(&event, matcher.as_deref(), &command, timeout)).await
}

/// OB-03: whether the CC Switch status line is installed in Claude Code.
#[tauri::command]
pub async fn get_claude_status_line(
) -> Result<crate::services::statusline::ClaudeStatusLineInfo, AppError> {
    blocking(|| Ok(crate::services::statusline::info())).await
}

/// OB-03: install / remove the status line (through the live overlay).
#[tauri::command]
pub async fn set_claude_status_line(
    enabled: bool,
) -> Result<crate::services::statusline::ClaudeStatusLineInfo, AppError> {
    use crate::services::statusline;
    blocking(move || {
        if enabled {
            statusline::install(&statusline::default_command())
        } else {
            statusline::uninstall()
        }
    })
    .await
}

#[tauri::command]
pub async fn get_permission_presets() -> Result<PresetStatus, AppError> {
    Ok(permission_presets::status())
}

#[tauri::command]
pub async fn preview_permission_preset(
    app: String,
    preset_id: Option<String>,
    project_dir: Option<String>,
) -> Result<LiveChangePreview, AppError> {
    let app = AppType::from_str(&app)?;
    blocking(move || {
        permission_presets::preview(&app, preset_id.as_deref(), project_dir.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn set_permission_preset(
    app: String,
    preset_id: Option<String>,
    project_dir: Option<String>,
) -> Result<(), AppError> {
    let app = AppType::from_str(&app)?;
    blocking(move || permission_presets::set(&app, preset_id.as_deref(), project_dir.as_deref()))
        .await
}

#[tauri::command]
pub async fn list_codex_profiles(
    state: State<'_, AppState>,
) -> Result<Vec<CodexProfileEntry>, AppError> {
    codex_profiles::list(&state)
}

#[tauri::command]
pub async fn set_codex_profile_exposed(
    state: State<'_, AppState>,
    provider_id: String,
    exposed: bool,
) -> Result<(), AppError> {
    codex_profiles::set_exposed(&state, &provider_id, exposed)
}
