use crate::deeplink::{
    import_mcp_from_deeplink, import_prompt_from_deeplink, import_provider_from_deeplink,
    import_skill_from_deeplink, parse_deeplink_url, DeepLinkImportRequest,
};
use crate::store::AppState;
use tauri::State;

/// Parse a deep link URL and return the parsed request for frontend confirmation
#[tauri::command]
pub fn parse_deeplink(url: String) -> Result<DeepLinkImportRequest, String> {
    // SEC-06: never log the raw URL (it can carry an apiKey).
    log::info!(
        "Parsing deep link URL: {}",
        crate::bootstrap::deeplink::redact_url_for_log(&url)
    );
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
    state: State<'_, AppState>,
    request: DeepLinkImportRequest,
) -> Result<serde_json::Value, String> {
    log::info!("Importing {} resource from deep link", request.resource);

    match request.resource.as_str() {
        "provider" => {
            // FIX-05：导入并启用供应商可能走 ProviderService::switch，异步等待切换锁。
            let provider_id = import_provider_from_deeplink(&state, request)
                .await
                .map_err(|e| e.to_string())?;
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

/// The deep link the app was launched with (cold start), taken once by the
/// import dialog when it mounts.
#[tauri::command]
pub fn take_pending_deeplink() -> Option<crate::bootstrap::deeplink::PendingDeepLink> {
    crate::bootstrap::deeplink::take_pending_deeplink()
}

/// FEAT-13: a `ccswitch://` link for one provider. Secrets are left out
/// unless `includeSecrets` is set.
#[tauri::command]
#[allow(non_snake_case)]
pub async fn build_provider_share_link(
    state: State<'_, AppState>,
    app: String,
    providerId: String,
    includeSecrets: bool,
) -> Result<String, String> {
    super::run_blocking(|| {
        let provider = find_provider(&state, &app, &providerId)?;
        crate::services::provider_share::build_share_link(&app, &provider, includeSecrets)
            .map_err(|e| e.to_string())
    })
}

/// FEAT-13: copy a provider to another app. Base URL, key, model and the
/// display fields are mapped through the deep-link importer of the target
/// app (the same path a shared link takes). Returns the new provider id.
#[tauri::command]
#[allow(non_snake_case)]
pub async fn copy_provider_to_app(
    state: State<'_, AppState>,
    fromApp: String,
    providerId: String,
    toApp: String,
) -> Result<String, String> {
    let request = super::run_blocking(|| {
        let provider = find_provider(&state, &fromApp, &providerId)?;
        let link = crate::services::provider_share::build_share_link(&fromApp, &provider, true)
            .map_err(|e| e.to_string())?;
        let parsed = parse_deeplink_url(&link).map_err(|e| e.to_string())?;
        let mut merged =
            crate::deeplink::parse_and_merge_config(&parsed).map_err(|e| e.to_string())?;
        // Rebuild for the target app from the mapped fields only.
        merged.app = Some(toApp.clone());
        merged.config = None;
        merged.config_format = None;
        merged.enabled = Some(false);
        Ok::<_, String>(merged)
    })?;
    import_provider_from_deeplink(&state, request)
        .await
        .map_err(|e| e.to_string())
}

fn find_provider(
    state: &AppState,
    app: &str,
    provider_id: &str,
) -> Result<crate::provider::Provider, String> {
    use std::str::FromStr;
    let app_type = crate::app_config::AppType::from_str(app).map_err(|e| e.to_string())?;
    let providers = crate::services::provider::ProviderService::list(state, app_type)
        .map_err(|e| e.to_string())?;
    providers
        .get(provider_id)
        .cloned()
        .ok_or_else(|| crate::tr!("deeplink.share.providerNotFound", id = provider_id))
}

/// REF-06: this domain's commands, combined in `commands::invoke_handler`.
pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![
        parse_deeplink,
        merge_deeplink_config,
        import_from_deeplink_unified,
        take_pending_deeplink,
        build_provider_share_link,
        copy_provider_to_app,
    ]
}
