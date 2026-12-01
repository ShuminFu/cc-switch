use crate::error::AppError;
use indexmap::IndexMap;
use std::str::FromStr;

use tauri::State;

use crate::app_config::AppType;
use crate::database::PromptVersion;
use crate::prompt::Prompt;
use crate::services::PromptService;
use crate::store::AppState;

#[tauri::command]
pub async fn get_prompts(
    app: String,
    state: State<'_, AppState>,
) -> Result<IndexMap<String, Prompt>, AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::list_for_app(&state, app_type)
}

#[tauri::command]
pub async fn upsert_prompt(
    app: String,
    id: String,
    prompt: Prompt,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::upsert_prompt(&state, app_type, &id, prompt)
}

#[tauri::command]
pub async fn delete_prompt(
    app: String,
    id: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::delete_prompt(&state, app_type, &id)
}

#[tauri::command]
pub async fn enable_prompt(
    app: String,
    id: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::enable_prompt(&state, app_type, &id)
}

#[tauri::command]
pub async fn import_prompt_from_file(
    app: String,
    state: State<'_, AppState>,
) -> Result<String, AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::import_from_file(&state, app_type)
}

/// PL-14: saved versions of a prompt, newest first.
#[tauri::command]
pub async fn list_prompt_versions(
    app: String,
    prompt_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<PromptVersion>, AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::list_versions(&state, app_type, &prompt_id)
}

/// PL-14: restore a saved version (rewrites the live file when active).
#[tauri::command]
pub async fn restore_prompt_version(
    app: String,
    prompt_id: String,
    version_id: i64,
    state: State<'_, AppState>,
) -> Result<Prompt, AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::restore_version(&state, app_type, &prompt_id, version_id)
}

#[tauri::command]
pub async fn get_current_prompt_file_content(app: String) -> Result<Option<String>, AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::get_current_file_content(app_type)
}

/// AG-13: enable / disable one prompt without touching the others.
#[tauri::command]
pub async fn set_prompt_enabled(
    app: String,
    id: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::set_enabled(&state, app_type, &id, enabled)
}

/// AG-13: order of the composed prompts.
#[tauri::command]
pub async fn reorder_prompts(
    app: String,
    ids: Vec<String>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::reorder(&state, app_type, &ids)
}

/// AG-13: composition mode on / off for an app.
#[tauri::command]
pub async fn set_prompt_compose(
    app: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::set_compose(&state, app_type, enabled)
}

#[tauri::command]
pub async fn get_prompt_settings(
    app: String,
    state: State<'_, AppState>,
) -> Result<crate::services::prompt::PromptSettings, AppError> {
    let app_type = AppType::from_str(&app)?;
    PromptService::settings(&state, app_type)
}

/// CA-13: global prompt variables.
#[tauri::command]
pub async fn set_prompt_variables(
    variables: std::collections::BTreeMap<String, String>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    PromptService::set_variables(&state, variables)
}
