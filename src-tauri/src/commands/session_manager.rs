#![allow(non_snake_case)]

use crate::database::dao::session_annotations::SessionAnnotation;
use crate::error::AppError;
use crate::session_manager;
use crate::session_manager::cleanup;

#[tauri::command]
pub async fn list_sessions() -> Result<Vec<session_manager::SessionMeta>, AppError> {
    let sessions = tauri::async_runtime::spawn_blocking(session_manager::scan_sessions)
        .await
        .map_err(|e| format!("Failed to scan sessions: {e}"))?;
    // UX-11: bring the full-text index up to date in the background.
    session_manager::search::spawn_sync(sessions.clone());
    Ok(sessions)
}

#[tauri::command]
pub async fn get_session_messages(
    providerId: String,
    sourcePath: String,
) -> Result<Vec<session_manager::SessionMessage>, AppError> {
    let provider_id = providerId.clone();
    let source_path = sourcePath.clone();
    tauri::async_runtime::spawn_blocking(move || {
        session_manager::load_messages(&provider_id, &source_path)
    })
    .await
    .map_err(|e| format!("Failed to load session messages: {e}"))?
    .map_err(AppError::from)
}

#[tauri::command]
pub async fn launch_session_terminal(
    command: String,
    cwd: Option<String>,
    custom_config: Option<String>,
) -> Result<bool, AppError> {
    let command = command.clone();
    let cwd = cwd.clone();
    let custom_config = custom_config.clone();

    // Read preferred terminal from global settings
    let preferred = crate::settings::get_preferred_terminal();
    // Map global setting terminal names to session terminal names
    // Global uses "iterm2", session terminal uses "iterm"
    let target = match preferred.as_deref() {
        Some("iterm2") => "iterm".to_string(),
        Some(t) => t.to_string(),
        None => "terminal".to_string(), // Default to Terminal.app on macOS
    };

    tauri::async_runtime::spawn_blocking(move || {
        session_manager::terminal::launch_terminal(
            &target,
            &command,
            cwd.as_deref(),
            custom_config.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Failed to launch terminal: {e}"))??;

    Ok(true)
}

/// AG-09: resume a session with a chosen provider instead of the globally
/// active one (`services::launch`); the live config is not switched.
#[tauri::command]
pub async fn launch_session_with_provider(
    state: tauri::State<'_, crate::store::AppState>,
    app: String,
    providerId: String,
    command: String,
    cwd: Option<String>,
) -> Result<bool, AppError> {
    use std::str::FromStr;
    let app_type = crate::app_config::AppType::from_str(&app)?;
    let cwd = crate::commands::misc::resolve_terminal_cwd(cwd)?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::services::launch::resume_with_provider(
            &state,
            &app_type,
            &providerId,
            &command,
            cwd.as_deref(),
            &std::env::temp_dir(),
            crate::commands::misc::open_terminal_with_plan,
        )
    })
    .await
    .map_err(|e| AppError::Message(format!("Failed to launch terminal: {e}")))??;
    Ok(true)
}

#[tauri::command]
pub async fn delete_session(
    providerId: String,
    sessionId: String,
    sourcePath: String,
) -> Result<bool, AppError> {
    let provider_id = providerId.clone();
    let session_id = sessionId.clone();
    let source_path = sourcePath.clone();

    tauri::async_runtime::spawn_blocking(move || {
        session_manager::delete_session(&provider_id, &session_id, &source_path)
    })
    .await
    .map_err(|e| format!("Failed to delete session: {e}"))?
    .map_err(AppError::from)
}

#[tauri::command]
pub async fn delete_sessions(
    items: Vec<session_manager::DeleteSessionRequest>,
) -> Result<Vec<session_manager::DeleteSessionOutcome>, AppError> {
    tauri::async_runtime::spawn_blocking(move || session_manager::delete_sessions(&items))
        .await
        .map_err(|e| AppError::Message(format!("Failed to delete sessions: {e}")))
}

/// UX-11: full-text search across session messages.
#[tauri::command]
pub async fn search_sessions(
    state: tauri::State<'_, crate::store::AppState>,
    query: String,
    limit: Option<u32>,
) -> Result<session_manager::search::SessionSearchResult, AppError> {
    let db = state.db.clone();
    let limit = limit.unwrap_or(200).clamp(1, 1000) as usize;
    tauri::async_runtime::spawn_blocking(move || {
        session_manager::search::search(&db, &query, limit)
    })
    .await
    .map_err(|e| AppError::Message(e.to_string()))?
}

#[tauri::command]
pub async fn get_session_search_status(
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<session_manager::search::SessionSearchStatus, AppError> {
    session_manager::search::status(&state.db)
}

#[tauri::command]
pub async fn set_session_search_enabled(
    state: tauri::State<'_, crate::store::AppState>,
    enabled: bool,
) -> Result<session_manager::search::SessionSearchStatus, AppError> {
    let db = state.db.clone();
    let status = tauri::async_runtime::spawn_blocking(move || {
        session_manager::search::set_enabled(&db, enabled)
    })
    .await
    .map_err(|e| AppError::Message(e.to_string()))??;
    if enabled {
        // Index right away instead of waiting for the next session list.
        tauri::async_runtime::spawn_blocking(|| {
            session_manager::search::spawn_sync(session_manager::scan_sessions())
        });
    }
    Ok(status)
}

/// UX-13: tokens and cost per session, from usage rows linked to sessions
/// (see `services::session_cost` for the matching rules).
#[tauri::command]
pub async fn get_session_costs(
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<Vec<crate::services::session_cost::SessionCost>, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let sessions = session_manager::scan_sessions();
        crate::services::session_cost::session_costs(&db, &sessions)
    })
    .await
    .map_err(|e| AppError::Message(e.to_string()))?
}

/// UX-12: export a session as Markdown or self-contained HTML. Asks for the
/// destination; `None` when the dialog is cancelled.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn export_session<R: tauri::Runtime>(
    handle: tauri::AppHandle<R>,
    provider_id: String,
    session_id: String,
    source_path: String,
    title: Option<String>,
    project_dir: Option<String>,
    format: session_manager::export::ExportFormat,
    mask: bool,
) -> Result<Option<String>, AppError> {
    use tauri_plugin_dialog::DialogExt;
    let header = session_manager::export::ExportHeader {
        title: title
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| session_id.clone()),
        provider_id,
        session_id,
        project_dir,
        exported_at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    };
    let (filter, ext) = match format {
        session_manager::export::ExportFormat::Markdown => ("Markdown", "md"),
        session_manager::export::ExportFormat::Html => ("HTML", "html"),
    };
    let picked = handle
        .dialog()
        .file()
        .add_filter(filter, &[ext])
        .set_file_name(session_manager::export::suggested_file_name(
            &header, format,
        ))
        .blocking_save_file();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| AppError::Message(format!("invalid path: {e}")))?;
    let dest = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        session_manager::export::export_to_file(&source_path, &header, format, mask, &dest)
    })
    .await
    .map_err(|e| AppError::Message(e.to_string()))??;
    Ok(Some(path.display().to_string()))
}

/// AG-11: pins, notes and tags of sessions.
#[tauri::command]
pub async fn list_session_annotations(
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<Vec<SessionAnnotation>, AppError> {
    state.db.list_session_annotations()
}

#[tauri::command]
pub async fn set_session_annotation(
    state: tauri::State<'_, crate::store::AppState>,
    annotation: SessionAnnotation,
) -> Result<SessionAnnotation, AppError> {
    state.db.save_session_annotation(&annotation)
}

/// AG-12: dry run of a cleanup (nothing is moved).
#[tauri::command]
pub async fn plan_session_cleanup(
    state: tauri::State<'_, crate::store::AppState>,
    filter: cleanup::CleanupFilter,
) -> Result<cleanup::CleanupPlan, AppError> {
    let annotations = state.db.list_session_annotations()?;
    tauri::async_runtime::spawn_blocking(move || {
        let sessions = session_manager::scan_sessions();
        let now = chrono::Utc::now().timestamp_millis();
        cleanup::plan(&sessions, &annotations, &filter, now)
    })
    .await
    .map_err(|e| AppError::Message(e.to_string()))
}

/// AG-12: move the chosen sessions to the trash (pinned ones are refused).
#[tauri::command]
pub async fn run_session_cleanup(
    state: tauri::State<'_, crate::store::AppState>,
    targets: Vec<cleanup::CleanupTarget>,
) -> Result<cleanup::CleanupResult, AppError> {
    let annotations = state.db.list_session_annotations()?;
    tauri::async_runtime::spawn_blocking(move || cleanup::execute(&annotations, &targets))
        .await
        .map_err(|e| AppError::Message(e.to_string()))
}
