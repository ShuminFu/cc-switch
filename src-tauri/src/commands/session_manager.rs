#![allow(non_snake_case)]

use crate::session_manager;

/// Keys of the configured providers are masked in transcripts and in the
/// search index by exact match (CCS-915).
fn refresh_masking(state: &tauri::State<'_, crate::store::AppState>) -> impl FnOnce() {
    let db = state.db.clone();
    move || crate::auth::redact::refresh_known_secrets(&db)
}

#[tauri::command]
pub async fn list_sessions(
    state: tauri::State<'_, crate::store::AppState>,
) -> Result<Vec<session_manager::SessionMeta>, String> {
    let refresh = refresh_masking(&state);
    let sessions = tauri::async_runtime::spawn_blocking(move || {
        refresh();
        session_manager::scan_sessions()
    })
    .await
    .map_err(|e| format!("Failed to scan sessions: {e}"))?;
    Ok(sessions)
}

/// Per-provider status (session count, error, duration) of the most recent
/// `list_sessions` scan, so the UI can show which data sources failed.
#[tauri::command]
pub async fn get_session_scan_status() -> Result<Vec<session_manager::ProviderScanResult>, String> {
    Ok(session_manager::last_scan_status())
}

/// Paginated transcript loading (CCS-305).
#[tauri::command]
pub async fn get_session_messages_page(
    state: tauri::State<'_, crate::store::AppState>,
    providerId: String,
    sourcePath: String,
    offset: Option<usize>,
    limit: Option<usize>,
) -> Result<session_manager::MessagePage, String> {
    let refresh = refresh_masking(&state);
    tauri::async_runtime::spawn_blocking(move || {
        refresh();
        session_manager::load_messages_page(
            &providerId,
            &sourcePath,
            offset.unwrap_or(0),
            limit.unwrap_or(200),
        )
    })
    .await
    .map_err(|e| format!("Failed to load session messages: {e}"))?
}

/// Backend full-text search over session titles, directories and
/// transcripts (CCS-305). Returns hits ordered by relevance.
#[tauri::command]
pub async fn search_sessions(
    query: String,
    providerId: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<session_manager::index::SessionSearchHit>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        session_manager::index::search(
            &query,
            providerId.as_deref(),
            limit.unwrap_or(200).clamp(1, 1000),
        )
        .ok_or_else(|| "Session index is unavailable".to_string())
    })
    .await
    .map_err(|e| format!("Failed to search sessions: {e}"))?
}

#[tauri::command]
pub async fn get_session_messages(
    state: tauri::State<'_, crate::store::AppState>,
    providerId: String,
    sourcePath: String,
) -> Result<Vec<session_manager::SessionMessage>, String> {
    let provider_id = providerId.clone();
    let source_path = sourcePath.clone();
    let refresh = refresh_masking(&state);
    tauri::async_runtime::spawn_blocking(move || {
        refresh();
        session_manager::load_messages(&provider_id, &source_path)
    })
    .await
    .map_err(|e| format!("Failed to load session messages: {e}"))?
}

#[tauri::command]
pub async fn launch_session_terminal(
    providerId: String,
    sessionId: String,
    cwd: Option<String>,
    customConfig: Option<String>,
) -> Result<bool, String> {
    let custom_config = customConfig;

    // Preferred terminal from global settings; empty = platform default
    // (Terminal.app / gnome-terminal & friends / cmd).
    let target = crate::settings::get_preferred_terminal().unwrap_or_default();

    tauri::async_runtime::spawn_blocking(move || {
        session_manager::terminal::launch_resume(
            &target,
            &providerId,
            &sessionId,
            cwd.as_deref(),
            custom_config.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Failed to launch terminal: {e}"))??;

    Ok(true)
}

/// Moves the session to the app trash (CCS-722) unless `permanent`.
#[tauri::command]
pub async fn delete_session(
    providerId: String,
    sessionId: String,
    sourcePath: String,
    permanent: Option<bool>,
) -> Result<bool, String> {
    let provider_id = providerId.clone();
    let session_id = sessionId.clone();
    let source_path = sourcePath.clone();

    tauri::async_runtime::spawn_blocking(move || {
        session_manager::delete_session_with(
            &provider_id,
            &session_id,
            &source_path,
            permanent.unwrap_or(false),
        )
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

/// Session manager preferences (resume templates, data dir overrides,
/// masking) plus the built-in default resume template per provider.
#[derive(serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct SessionManagerConfig {
    pub settings: crate::settings::SessionManagerSettings,
    pub default_templates: std::collections::HashMap<String, String>,
    pub provider_ids: Vec<String>,
}

#[tauri::command]
pub async fn get_session_manager_settings() -> Result<SessionManagerConfig, String> {
    let provider_ids: Vec<String> = session_manager::provider::registry()
        .iter()
        .map(|p| p.id().to_string())
        .collect();
    let default_templates = provider_ids
        .iter()
        .filter_map(|id| {
            session_manager::resume::default_resume_template(id)
                .map(|t| (id.clone(), t.to_string()))
        })
        .collect();
    Ok(SessionManagerConfig {
        settings: crate::settings::get_session_manager_settings(),
        default_templates,
        provider_ids,
    })
}

#[tauri::command]
pub async fn save_session_manager_settings(
    settings: crate::settings::SessionManagerSettings,
) -> Result<bool, String> {
    let settings = validate_session_manager_settings(settings)?;
    crate::settings::set_session_manager_settings(settings).map_err(|e| e.to_string())?;
    Ok(true)
}

fn validate_session_manager_settings(
    mut settings: crate::settings::SessionManagerSettings,
) -> Result<crate::settings::SessionManagerSettings, String> {
    let known = |id: &str| session_manager::provider::provider(id).is_ok();
    settings
        .resume_templates
        .retain(|_, template| !template.trim().is_empty());
    for (id, template) in settings.resume_templates.iter_mut() {
        if !known(id) {
            return Err(format!("Unknown session provider: {id}"));
        }
        session_manager::resume::validate_resume_template(template)
            .map_err(|e| format!("{id}: {e}"))?;
        *template = template.trim().to_string();
    }
    settings.data_dirs.retain(|_, dir| !dir.trim().is_empty());
    for (id, dir) in settings.data_dirs.iter_mut() {
        if !known(id) {
            return Err(format!("Unknown session provider: {id}"));
        }
        session_manager::paths::validate_data_dir(dir).map_err(|e| format!("{id}: {e}"))?;
        *dir = dir.trim().to_string();
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_rejects_bad_templates_and_unknown_providers() {
        let mut s = crate::settings::SessionManagerSettings::default();
        s.resume_templates
            .insert("claude".into(), "claude -r {session_id} {x}".into());
        assert!(validate_session_manager_settings(s).is_err());

        let mut s = crate::settings::SessionManagerSettings::default();
        s.resume_templates
            .insert("nope".into(), "nope {session_id}".into());
        assert!(validate_session_manager_settings(s).is_err());

        let mut s = crate::settings::SessionManagerSettings::default();
        s.resume_templates
            .insert("claude".into(), "  claude -r {session_id}  ".into());
        s.resume_templates.insert("codex".into(), "   ".into());
        let ok = validate_session_manager_settings(s).unwrap();
        assert_eq!(ok.resume_templates.len(), 1);
        assert_eq!(ok.resume_templates["claude"], "claude -r {session_id}");
    }
}

// ─── Trash and export (CCS-722) ─────────────────────────────

/// Trashed sessions, newest first (expired entries are purged first).
#[tauri::command]
pub async fn list_session_trash() -> Result<Vec<session_manager::trash::TrashEntry>, String> {
    tauri::async_runtime::spawn_blocking(session_manager::trash::list)
        .await
        .map_err(|e| e.to_string())
}

/// Put a trashed session back in its CLI directory.
#[tauri::command]
pub async fn restore_session_from_trash(
    id: String,
) -> Result<session_manager::trash::TrashEntry, String> {
    tauri::async_runtime::spawn_blocking(move || session_manager::trash::restore(&id))
        .await
        .map_err(|e| e.to_string())?
}

/// Permanently delete one trash entry, or all of them when `id` is absent.
#[tauri::command]
pub async fn purge_session_trash(id: Option<String>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || session_manager::trash::purge(id.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

/// Export a transcript as Markdown / HTML / JSON with secrets redacted.
/// Shows a save dialog; returns the written path, or `None` if cancelled.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn export_session<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    providerId: String,
    sessionId: String,
    sourcePath: String,
    format: String,
    title: Option<String>,
    projectDir: Option<String>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let format = session_manager::export::ExportFormat::parse(&format)?;
    let safe_id: String = sessionId
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(64)
        .collect();
    let default_name = format!("session-{safe_id}.{}", format.extension());
    let Some(target) = app
        .dialog()
        .file()
        .add_filter(format.extension(), &[format.extension()])
        .set_file_name(&default_name)
        .blocking_save_file()
        .and_then(|p| p.into_path().ok())
    else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let messages =
            session_manager::provider::provider(&providerId)?.load_messages(&sourcePath)?;
        let meta = session_manager::export::ExportMeta {
            provider_id: providerId,
            session_id: sessionId,
            title,
            project_dir: projectDir,
        };
        let content = session_manager::export::render(&meta, &messages, format);
        std::fs::write(&target, content)
            .map_err(|e| format!("Failed to write {}: {e}", target.display()))?;
        Ok(Some(target.display().to_string()))
    })
    .await
    .map_err(|e| e.to_string())?
}
