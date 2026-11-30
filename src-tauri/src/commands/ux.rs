//! Commands for the N5 UX tickets: change review (UX-07), bulk provider
//! actions (UX-05), tags (UX-06), provider status (UX-04), onboarding
//! import/detection (UX-02, TS-08) and live-config drift (UX-08).

use std::path::PathBuf;
use std::str::FromStr;

use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::importers::{self, DetectedCli, ImportApplyResult, ImportCandidate};
use crate::services::live_watch::{self, DriftAction, LiveDrift};
use crate::services::provider::{BulkDeleteResult, BulkFailure, LiveChangePreview};
use crate::services::provider_status::{self, ProviderRuntimeStatus};
use crate::services::resource_tags::{self, ResourceTags};
use crate::services::ProviderService;
use crate::store::AppState;

async fn blocking<T, F>(state: &AppState, f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce(&AppState) -> Result<T, AppError> + Send + 'static,
{
    let state = state.clone();
    tauri::async_runtime::spawn_blocking(move || f(&state))
        .await
        .map_err(|e| AppError::Message(format!("background task failed: {e}")))?
}

// ---- UX-07 --------------------------------------------------------------------

/// Dry-run a provider switch: per-file before/after with secrets masked.
#[tauri::command]
pub async fn preview_provider_switch(
    state: State<'_, AppState>,
    app: String,
    id: String,
) -> Result<LiveChangePreview, AppError> {
    let app_type = AppType::from_str(&app)?;
    blocking(state.inner(), move |s| {
        ProviderService::preview_switch(s, app_type, &id)
    })
    .await
}

// ---- UX-05 --------------------------------------------------------------------

#[tauri::command]
pub async fn delete_providers_bulk(
    state: State<'_, AppState>,
    app: String,
    ids: Vec<String>,
) -> Result<BulkDeleteResult, AppError> {
    let app_type = AppType::from_str(&app)?;
    blocking(state.inner(), move |s| {
        ProviderService::delete_many(s, app_type, &ids)
    })
    .await
}

/// Restore several trash entries at once (undo of a bulk delete).
#[tauri::command]
pub async fn restore_trash_items(
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<Vec<BulkFailure>, AppError> {
    blocking(state.inner(), move |s| {
        Ok(crate::services::trash::restore_many(s, &ids)
            .into_iter()
            .map(|(id, error)| BulkFailure { id, error })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn set_providers_failover(
    state: State<'_, AppState>,
    app: String,
    ids: Vec<String>,
    in_queue: bool,
) -> Result<Vec<BulkFailure>, AppError> {
    let app_type = AppType::from_str(&app)?;
    let failed = blocking(state.inner(), move |s| {
        ProviderService::set_failover_membership(s, app_type, &ids, in_queue)
    })
    .await?;
    crate::usage_events::notify_proxy_state_changed();
    Ok(failed)
}

/// Export the selected providers to a JSON file chosen by the user.
/// Returns the path, or `None` when the dialog was cancelled.
#[tauri::command]
pub async fn export_providers<R: tauri::Runtime>(
    handle: tauri::AppHandle<R>,
    state: State<'_, AppState>,
    app: String,
    ids: Vec<String>,
) -> Result<Option<String>, AppError> {
    let app_type = AppType::from_str(&app)?;
    let doc = blocking(state.inner(), move |s| {
        ProviderService::export_many(s, app_type, &ids)
    })
    .await?;
    let file_name = format!(
        "cc-switch-{app}-providers-{}.json",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    let picked = handle
        .dialog()
        .file()
        .add_filter("JSON", &["json"])
        .set_file_name(&file_name)
        .blocking_save_file();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| AppError::Message(format!("invalid path: {e}")))?;
    let bytes = serde_json::to_vec_pretty(&doc)
        .map_err(|e| AppError::Message(format!("serialize export: {e}")))?;
    crate::config::atomic_write(&path, &bytes)?;
    Ok(Some(path.display().to_string()))
}

// ---- UX-06 --------------------------------------------------------------------

#[tauri::command]
pub async fn update_provider_tags(
    state: State<'_, AppState>,
    app: String,
    ids: Vec<String>,
    add: Vec<String>,
    remove: Vec<String>,
) -> Result<Vec<BulkFailure>, AppError> {
    let app_type = AppType::from_str(&app)?;
    blocking(state.inner(), move |s| {
        ProviderService::update_tags(s, app_type, &ids, &add, &remove)
    })
    .await
}

#[tauri::command]
pub async fn get_resource_tags(state: State<'_, AppState>) -> Result<ResourceTags, AppError> {
    resource_tags::load(&state.db)
}

#[tauri::command]
pub async fn set_resource_tags(
    state: State<'_, AppState>,
    kind: String,
    id: String,
    tags: Vec<String>,
) -> Result<ResourceTags, AppError> {
    resource_tags::set(&state.db, &kind, &id, &tags)
}

// ---- UX-04 --------------------------------------------------------------------

#[tauri::command]
pub async fn get_provider_statuses(
    state: State<'_, AppState>,
    app_type: String,
) -> Result<Vec<ProviderRuntimeStatus>, AppError> {
    provider_status::statuses_for_app(&state.db, &state.proxy_service, &app_type).await
}

// ---- UX-02 / TS-08 ----------------------------------------------------------

fn paths(files: Option<Vec<String>>) -> Vec<PathBuf> {
    files
        .unwrap_or_default()
        .into_iter()
        .filter(|f| !f.trim().is_empty())
        .map(PathBuf::from)
        .collect()
}

#[tauri::command]
pub async fn scan_import_candidates(
    state: State<'_, AppState>,
    env_files: Option<Vec<String>>,
) -> Result<Vec<ImportCandidate>, AppError> {
    let files = paths(env_files);
    blocking(state.inner(), move |s| importers::scan(s, &files)).await
}

#[tauri::command]
pub async fn apply_import_candidates(
    state: State<'_, AppState>,
    keys: Vec<String>,
    env_files: Option<Vec<String>>,
) -> Result<ImportApplyResult, AppError> {
    let files = paths(env_files);
    let result = blocking(state.inner(), move |s| importers::apply(s, &files, &keys)).await?;
    Ok(result)
}

#[tauri::command]
pub async fn detect_installed_clis(
    state: State<'_, AppState>,
) -> Result<Vec<DetectedCli>, AppError> {
    blocking(state.inner(), |s| Ok(importers::detect_clis(s))).await
}

// ---- UX-08 --------------------------------------------------------------------

#[tauri::command]
pub async fn get_live_config_drift() -> Result<Vec<LiveDrift>, AppError> {
    Ok(live_watch::pending())
}

/// `action`: `keep` (import the edited live config into the current
/// provider), `restore` (rewrite it from the provider) or `dismiss`.
#[tauri::command]
pub async fn resolve_live_config_drift(
    state: State<'_, AppState>,
    app: String,
    action: String,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app)?;
    let action = DriftAction::from_str(&action)?;
    blocking(state.inner(), move |s| {
        live_watch::resolve(s, app_type, action)
    })
    .await
}
