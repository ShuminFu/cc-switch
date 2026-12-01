use crate::error::AppError;
use indexmap::IndexMap;
use std::str::FromStr;

use tauri::State;

use crate::app_config::AppType;
use crate::prompt::Prompt;
use crate::services::PromptService;
use crate::store::AppState;

#[tauri::command]
#[specta::specta]
pub async fn get_prompts(
    app: String,
    state: State<'_, AppState>,
) -> Result<IndexMap<String, Prompt>, AppError> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    (PromptService::get_prompts(&state, app_type).map_err(|e| e.to_string()))
        .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn upsert_prompt(
    app: String,
    id: String,
    prompt: Prompt,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    (PromptService::upsert_prompt(&state, app_type, &id, prompt).map_err(|e| e.to_string()))
        .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_prompt(
    app: String,
    id: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    (PromptService::delete_prompt(&state, app_type, &id).map_err(|e| e.to_string()))
        .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn enable_prompt(
    app: String,
    id: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    (PromptService::enable_prompt(&state, app_type, &id).map_err(|e| e.to_string()))
        .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn import_prompt_from_file(
    app: String,
    state: State<'_, AppState>,
) -> Result<String, AppError> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    (PromptService::import_from_file(&state, app_type).map_err(|e| e.to_string()))
        .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_current_prompt_file_content(app: String) -> Result<Option<String>, AppError> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    (PromptService::get_current_file_content(app_type).map_err(|e| e.to_string()))
        .map_err(AppError::from)
}

/// 预览模板展开结果（PROMPT-F1）：`{{project}}`、`{{app}}`、`{{date}}`、`{{include:…}}`
#[tauri::command]
#[specta::specta]
pub async fn render_prompt_preview(
    app: String,
    content: String,
    state: State<'_, AppState>,
) -> Result<String, AppError> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    PromptService::rendered_content(&state, &app_type, &content)
}

/// 把提示词（展开后）写入项目目录下的 CLAUDE.md / AGENTS.md / GEMINI.md（PROMPT-F1）。
/// 目标文件已存在且内容不同时不写入，除非 `overwrite`（覆盖前先备份）。
#[tauri::command]
#[specta::specta]
pub async fn export_prompt_to_project(
    app: String,
    id: String,
    dir: String,
    overwrite: bool,
    state: State<'_, AppState>,
) -> Result<crate::services::prompt::PromptExportResult, AppError> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    PromptService::export_to_project(&state, app_type, &id, &dir, overwrite)
}
