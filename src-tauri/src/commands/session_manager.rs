#![allow(non_snake_case)]

use crate::session_manager;

#[tauri::command]
pub async fn list_sessions() -> Result<Vec<session_manager::SessionMeta>, String> {
    let sessions = tauri::async_runtime::spawn_blocking(session_manager::scan_sessions)
        .await
        .map_err(|e| format!("Failed to scan sessions: {e}"))?;
    Ok(sessions)
}

#[tauri::command]
pub async fn get_session_messages(
    providerId: String,
    sourcePath: String,
) -> Result<Vec<session_manager::SessionMessage>, String> {
    let provider_id = providerId.clone();
    let source_path = sourcePath.clone();
    tauri::async_runtime::spawn_blocking(move || {
        session_manager::load_messages(&provider_id, &source_path)
    })
    .await
    .map_err(|e| format!("Failed to load session messages: {e}"))?
}

/// UX-07: full-text search over session message content.
#[tauri::command]
pub async fn search_session_contents(
    query: String,
    limit: Option<usize>,
) -> Result<Vec<crate::services::session_search::SessionSearchHit>, String> {
    let limit = limit.unwrap_or(200).min(1000);
    tauri::async_runtime::spawn_blocking(move || {
        let sessions = session_manager::scan_sessions();
        crate::services::session_search::search_sessions(
            &sessions,
            &query,
            limit,
            session_manager::load_messages,
            crate::services::session_search::read_raw_source,
        )
    })
    .await
    .map_err(|e| format!("Failed to search sessions: {e}"))
}

/// FEAT-16: export a session (redacted) as Markdown or JSON via a save dialog.
/// Returns the written path, or `None` when the dialog was cancelled.
#[tauri::command]
pub async fn export_session_to_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    meta: crate::services::session_export::SessionExportMeta,
    sourcePath: String,
    format: crate::services::session_export::SessionExportFormat,
) -> Result<Option<String>, String> {
    use crate::services::session_export;
    use tauri_plugin_dialog::DialogExt;

    let file_name = session_export::default_file_name(&meta, format);
    let ext = format.extension();
    let Some(path) = app
        .dialog()
        .file()
        .add_filter(ext.to_uppercase(), &[ext])
        .set_file_name(&file_name)
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = path.to_string();
    let out_path = path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Same root check as delete: only the app's own sessions.
        let messages = session_manager::load_messages_for_export(&meta.provider_id, &sourcePath)?;
        let text = session_export::render(&meta, &messages, format);
        session_export::write_export_file(std::path::Path::new(&out_path), &text)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Failed to export session: {e}"))??;
    Ok(Some(path))
}

#[tauri::command]
pub async fn launch_session_terminal(
    app_handle: tauri::AppHandle,
    command: String,
    cwd: Option<String>,
    custom_config: Option<String>,
    app: Option<String>,
) -> Result<bool, String> {
    // FEAT-10：工作目录匹配目录规则时，先应用对应项目再启动终端
    if let (Some(dir), Some(app)) = (cwd.as_deref(), app.as_deref()) {
        if let Err(e) =
            crate::commands::apply_directory_profile_and_notify(&app_handle, dir, app).await
        {
            log::warn!("[Profile] 按目录规则应用项目失败（继续启动终端）: {e}");
        }
    }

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

#[tauri::command]
pub async fn delete_session(
    providerId: String,
    sessionId: String,
    sourcePath: String,
) -> Result<bool, String> {
    let provider_id = providerId.clone();
    let session_id = sessionId.clone();
    let source_path = sourcePath.clone();

    tauri::async_runtime::spawn_blocking(move || {
        session_manager::delete_session(&provider_id, &session_id, &source_path)
    })
    .await
    .map_err(|e| format!("Failed to delete session: {e}"))?
}

#[tauri::command]
pub async fn delete_sessions(
    items: Vec<session_manager::DeleteSessionRequest>,
) -> Result<Vec<session_manager::DeleteSessionOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || session_manager::delete_sessions(&items))
        .await
        .map_err(|e| format!("Failed to delete sessions: {e}"))
}

/// REF-06: this domain's commands, combined in `commands::invoke_handler`.
pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![
        list_sessions,
        get_session_messages,
        search_session_contents,
        export_session_to_file,
        delete_session,
        delete_sessions,
        launch_session_terminal,
    ]
}
