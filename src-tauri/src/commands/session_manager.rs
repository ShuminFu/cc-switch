#![allow(non_snake_case)]
use crate::error::AppError;

use crate::database::SessionAnnotation;
use crate::session_manager;
use crate::store::AppState;
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn list_sessions() -> Result<Vec<session_manager::SessionMeta>, AppError> {
    let sessions = tauri::async_runtime::spawn_blocking(session_manager::scan_sessions)
        .await
        .map_err(|e| format!("Failed to scan sessions: {e}"))?;
    Ok(sessions)
}

/// 各来源会话的磁盘占用（FEAT-04）
#[tauri::command]
#[specta::specta]
pub async fn get_session_disk_usage() -> Result<Vec<session_manager::SessionDiskUsage>, AppError> {
    (tauri::async_runtime::spawn_blocking(|| {
        session_manager::summarize_disk_usage(&session_manager::scan_sessions())
    })
    .await
    .map_err(|e| format!("Failed to compute session disk usage: {e}")))
    .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_session_messages(
    providerId: String,
    sourcePath: String,
    mask: Option<bool>,
) -> Result<Vec<session_manager::SessionMessage>, AppError> {
    let provider_id = providerId.clone();
    let source_path = sourcePath.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // 超长消息（大段工具输出、粘贴的日志）截断后再经 IPC 返回，
        // 200 MB 的会话也能快速显示；需要时按索引取完整内容（SESS-04）
        let mut messages = session_manager::load_messages(&provider_id, &source_path)?;
        // 屏幕脱敏（FEAT-03）：截图/录屏时遮盖密钥与邮箱；先脱敏再截断
        if mask.unwrap_or(false) {
            for message in &mut messages {
                message.content = session_manager::redact::redact_secrets(&message.content);
            }
        }
        session_manager::truncate_messages(
            &mut messages,
            session_manager::MAX_MESSAGE_PREVIEW_BYTES,
        );
        Ok(messages)
    })
    .await
    .map_err(|e| format!("Failed to load session messages: {e}"))?
}

/// 分页读取会话消息（SESS-04）：超大会话先显示第一页，滚动到底部再加载后续页。
#[tauri::command]
#[specta::specta]
pub async fn get_session_messages_page(
    providerId: String,
    sourcePath: String,
    offset: usize,
    limit: usize,
    mask: Option<bool>,
) -> Result<session_manager::SessionMessagesPage, AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut page =
            session_manager::load_messages_page(&providerId, &sourcePath, offset, limit.min(5000))?;
        if mask.unwrap_or(false) {
            for message in &mut page.messages {
                message.content = session_manager::redact::redact_secrets(&message.content);
            }
        }
        session_manager::truncate_messages(
            &mut page.messages,
            session_manager::MAX_MESSAGE_PREVIEW_BYTES,
        );
        Ok(page)
    })
    .await
    .map_err(|e| format!("Failed to load session messages: {e}"))?
}

/// 导出会话（FEAT-03）：Markdown 或 JSONL，默认脱敏。
///
/// 传入 `filePath` 时写入该文件（0600）并返回路径；否则返回文本（用于复制到剪贴板）。
#[tauri::command]
#[specta::specta]
pub async fn export_session(
    providerId: String,
    sourcePath: String,
    format: String,
    mask: Option<bool>,
    title: Option<String>,
    filePath: Option<String>,
) -> Result<String, AppError> {
    let format = session_manager::redact::ExportFormat::parse(&format)
        .ok_or_else(|| format!("Unsupported export format: {format}"))?;
    let mask = mask.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let messages = session_manager::load_messages(&providerId, &sourcePath)?;
        let text =
            session_manager::redact::render_export(&messages, format, mask, title.as_deref());
        match filePath {
            Some(path) => {
                let path = std::path::PathBuf::from(path);
                crate::config::atomic_write_secret(&path, text.as_bytes())
                    .map_err(|e| e.to_string())?;
                Ok(path.to_string_lossy().to_string())
            }
            None => Ok(text),
        }
    })
    .await
    .map_err(|e| format!("Failed to export session: {e}"))?
}

/// 批量导出的输入项（FEAT-03）
#[derive(Debug, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExportSessionItem {
    pub provider_id: String,
    pub session_id: String,
    pub source_path: String,
    pub title: Option<String>,
}

/// 把多个会话导出到一个文件（FEAT-03）：默认脱敏，写入 `filePath`（0600）
#[tauri::command]
#[specta::specta]
pub async fn export_sessions(
    items: Vec<ExportSessionItem>,
    format: String,
    mask: Option<bool>,
    filePath: String,
) -> Result<usize, AppError> {
    let format = session_manager::redact::ExportFormat::parse(&format)
        .ok_or_else(|| format!("Unsupported export format: {format}"))?;
    let mask = mask.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let mut loaded = Vec::with_capacity(items.len());
        for item in &items {
            loaded.push(session_manager::load_messages(
                &item.provider_id,
                &item.source_path,
            )?);
        }
        let entries: Vec<session_manager::redact::BatchExportEntry<'_>> = items
            .iter()
            .zip(loaded.iter())
            .map(
                |(item, messages)| session_manager::redact::BatchExportEntry {
                    provider_id: &item.provider_id,
                    session_id: &item.session_id,
                    title: item.title.as_deref(),
                    messages,
                },
            )
            .collect();
        let text = session_manager::redact::render_batch_export(&entries, format, mask);
        crate::config::atomic_write_secret(&std::path::PathBuf::from(&filePath), text.as_bytes())
            .map_err(|e| e.to_string())?;
        Ok(items.len())
    })
    .await
    .map_err(|e| format!("Failed to export sessions: {e}"))?
}

/// 取单条消息的完整内容（SESS-04）
#[tauri::command]
#[specta::specta]
pub async fn get_session_message_full(
    providerId: String,
    sourcePath: String,
    index: usize,
    mask: Option<bool>,
) -> Result<String, AppError> {
    (tauri::async_runtime::spawn_blocking(move || {
        // 只读到第 index 条为止（Claude 流式读取，SESS-04）
        let page = session_manager::load_messages_page(&providerId, &sourcePath, index, 1)?;
        page.messages
            .into_iter()
            .next()
            .map(|m| {
                if mask.unwrap_or(false) {
                    session_manager::redact::redact_secrets(&m.content)
                } else {
                    m.content
                }
            })
            .ok_or_else(|| format!("Message index {index} out of range"))
    })
    .await
    .map_err(|e| format!("Failed to load session message: {e}"))?)
    .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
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

#[tauri::command]
#[specta::specta]
pub async fn delete_session(
    providerId: String,
    sessionId: String,
    sourcePath: String,
) -> Result<bool, AppError> {
    let provider_id = providerId.clone();
    let session_id = sessionId.clone();
    let source_path = sourcePath.clone();

    (tauri::async_runtime::spawn_blocking(move || {
        session_manager::delete_session(&provider_id, &session_id, &source_path)
    })
    .await
    .map_err(|e| format!("Failed to delete session: {e}"))?)
    .map_err(AppError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_sessions(
    items: Vec<session_manager::DeleteSessionRequest>,
) -> Result<Vec<session_manager::DeleteSessionOutcome>, AppError> {
    (tauri::async_runtime::spawn_blocking(move || session_manager::delete_sessions(&items))
        .await
        .map_err(|e| format!("Failed to delete sessions: {e}")))
    .map_err(AppError::from)
}

/// 最近一次会话扫描中失败的来源（SESS-07）
#[tauri::command]
#[specta::specta]
pub async fn get_session_scan_issues() -> Result<Vec<session_manager::ProviderScanIssue>, AppError>
{
    Ok(session_manager::last_scan_issues())
}

/// 全部会话注解（置顶 / 标签，FEAT-04）
#[tauri::command]
#[specta::specta]
pub async fn list_session_annotations(
    state: State<'_, AppState>,
) -> Result<Vec<SessionAnnotation>, AppError> {
    (state
        .db
        .list_session_annotations()
        .map_err(|e| e.to_string()))
    .map_err(AppError::from)
}

/// 设置会话的置顶与标签；两者都为空时清除注解，返回 None
#[tauri::command]
#[specta::specta]
pub async fn set_session_annotation(
    state: State<'_, AppState>,
    providerId: String,
    sourcePath: String,
    pinned: bool,
    tags: Vec<String>,
) -> Result<Option<SessionAnnotation>, AppError> {
    (state
        .db
        .set_session_annotation(&providerId, &sourcePath, pinned, &tags)
        .map_err(|e| e.to_string()))
    .map_err(AppError::from)
}
