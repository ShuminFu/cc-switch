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
        if let Err(e) = apply_directory_profile(&app_handle, dir, app).await {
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

/// FEAT-10：若 `dir` 命中目录规则，则在该应用所属分组应用对应项目
async fn apply_directory_profile(
    app_handle: &tauri::AppHandle,
    dir: &str,
    app: &str,
) -> Result<(), String> {
    use std::str::FromStr;
    use tauri::Manager;

    let rules = crate::settings::get_settings().profile_directory_rules;
    let Some(rule) = crate::services::profile::match_directory_rule(&rules, dir).cloned() else {
        return Ok(());
    };
    let app_type = crate::app_config::AppType::from_str(app).map_err(|e| e.to_string())?;
    let Some(scope) = crate::services::profile::ProfileScope::for_app(&app_type) else {
        return Ok(());
    };
    log::info!(
        "[Profile] 目录 {dir} 命中规则 {} → 应用项目 {}",
        rule.path,
        rule.profile_id
    );
    let state = app_handle.state::<crate::store::AppState>();
    crate::services::profile::record_directory_rule_match(
        &state.db,
        &crate::services::profile::DirectoryRuleMatch {
            rule_path: rule.path.clone(),
            profile_id: rule.profile_id.clone(),
            cwd: dir.to_string(),
        },
    );
    let (_warnings, should_stop_proxy) =
        crate::services::profile::ProfileService::apply(&state, &rule.profile_id, scope)
            .await
            .map_err(|e| e.to_string())?;
    if should_stop_proxy {
        if let Err(e) = state.proxy_service.stop().await {
            log::warn!("[Profile] 停止代理失败: {e}");
        }
    }
    crate::commands::emit_profile_apply_events(app_handle, &state, &rule.profile_id, scope);
    Ok(())
}

/// REF-06: this domain's commands, combined in `commands::invoke_handler`.
pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![
        list_sessions,
        get_session_messages,
        delete_session,
        delete_sessions,
        launch_session_terminal,
    ]
}
