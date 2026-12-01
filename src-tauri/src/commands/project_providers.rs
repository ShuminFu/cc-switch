//! Per-project provider bindings (CCS-717).

use tauri::State;

use crate::app_config::AppType;
use crate::services::project_providers;
use crate::settings::{ProjectBinding, ProjectBindingMode};
use crate::store::AppState;

#[tauri::command]
pub fn list_project_bindings() -> Vec<ProjectBinding> {
    project_providers::list()
}

/// Binds `path` to a provider of `app` (writing the project files in
/// project-local mode). `exclude_from_git`: consent to add the written file
/// to `.git/info/exclude` (CCS-908).
#[tauri::command]
pub fn bind_project_provider(
    state: State<'_, AppState>,
    path: String,
    app: AppType,
    provider_id: String,
    mode: ProjectBindingMode,
    exclude_from_git: Option<bool>,
) -> Result<ProjectBinding, String> {
    project_providers::bind(
        &state,
        &path,
        app,
        &provider_id,
        mode,
        exclude_from_git.unwrap_or(false),
    )
    .map_err(|e| e.to_string())
}

/// Removes a binding and the keys it wrote.
#[tauri::command]
pub fn unbind_project_provider(path: String, app: AppType) -> Result<bool, String> {
    project_providers::unbind(&path, app).map_err(|e| e.to_string())
}
