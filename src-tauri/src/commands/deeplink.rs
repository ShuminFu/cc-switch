use crate::deeplink::{
    import_mcp_from_deeplink, import_prompt_from_deeplink, import_provider_from_deeplink,
    import_skill_from_deeplink, parse_deeplink_url, DeepLinkImportRequest,
};
use crate::store::AppState;
use tauri::State;

/// Parse a deep link URL and return the parsed request for frontend confirmation
#[tauri::command]
pub fn parse_deeplink(url: String) -> Result<DeepLinkImportRequest, String> {
    log::info!("Parsing deep link URL: {url}");
    parse_deeplink_url(&url).map_err(|e| e.to_string())
}

/// Merge configuration from Base64/URL into a deep link request
/// This is used by the frontend to show the complete configuration in the confirmation dialog
///
/// FEAT-04：若只提供了 `configUrl`，先在 SSRF 防护下下载远程配置并内联为 base64，
/// 之后的预览与导入都使用内联内容（远程地址仍保留用于在确认对话框中展示来源）。
#[tauri::command]
pub async fn merge_deeplink_config(
    request: DeepLinkImportRequest,
) -> Result<DeepLinkImportRequest, String> {
    log::info!("Merging config for deep link request: {:?}", request.name);
    let mut request = request;
    if request.config.is_none() {
        if let Some(config_url) = request.config_url.clone() {
            let content = crate::deeplink::remote_config::fetch_remote_config(&config_url)
                .await
                .map_err(|e| e.to_string())?;
            use base64::Engine as _;
            request.config = Some(base64::engine::general_purpose::STANDARD.encode(content));
        }
    }
    crate::deeplink::parse_and_merge_config(&request).map_err(|e| e.to_string())
}

/// Import resource from a deep link request (unified handler)
#[tauri::command]
pub async fn import_from_deeplink_unified(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    request: DeepLinkImportRequest,
) -> Result<serde_json::Value, String> {
    log::info!("Importing {} resource from deep link", request.resource);

    match request.resource.as_str() {
        "provider" => {
            // FIX-05：导入并启用供应商可能走 ProviderService::switch（内部 block_on 等待切换锁），
            // 不能直接在 tokio worker 上执行，放到阻塞线程池。
            let provider_id = tokio::task::spawn_blocking(move || {
                use tauri::Manager;
                let state = app.state::<AppState>();
                import_provider_from_deeplink(&state, request).map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| format!("导入任务异常: {e}"))??;
            Ok(serde_json::json!({
                "type": "provider",
                "id": provider_id
            }))
        }
        "prompt" => {
            let prompt_id =
                import_prompt_from_deeplink(&state, request).map_err(|e| e.to_string())?;
            Ok(serde_json::json!({
                "type": "prompt",
                "id": prompt_id
            }))
        }
        "mcp" => {
            let result = import_mcp_from_deeplink(&state, request).map_err(|e| e.to_string())?;
            // Add type field to the result
            Ok(serde_json::json!({
                "type": "mcp",
                "importedCount": result.imported_count,
                "importedIds": result.imported_ids,
                "failed": result.failed,
                "skippedExisting": result.skipped_existing
            }))
        }
        "skill" => {
            let skill_key =
                import_skill_from_deeplink(&state, request).map_err(|e| e.to_string())?;
            Ok(serde_json::json!({
                "type": "skill",
                "key": skill_key
            }))
        }
        _ => Err(format!("Unsupported resource type: {}", request.resource)),
    }
}
