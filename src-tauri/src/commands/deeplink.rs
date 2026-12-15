use crate::deeplink::{
    import_mcp_from_deeplink_with_consent, import_prompt_from_deeplink,
    import_provider_from_deeplink_with_consent, import_skill_from_deeplink, parse_deeplink_url,
    preview_mcp_deeplink as preview_mcp, preview_provider_deeplink as preview_provider,
    DeepLinkImportRequest, DeepLinkMcpConsent, DeepLinkProviderConsent, McpDeeplinkPreview,
    PendingDeeplink, PendingDeeplinks, ProviderDeeplinkPreview,
};
use crate::error::CommandError;
use crate::store::AppState;
use crate::url_redact::redact_url_for_log;
use tauri::State;

/// Parse a deep link URL and return the parsed request for frontend confirmation
#[tauri::command]
pub fn parse_deeplink(url: String) -> Result<DeepLinkImportRequest, String> {
    log::info!("Parsing deep link URL: {}", redact_url_for_log(&url));
    parse_deeplink_url(&url).map_err(|e| e.to_string())
}

/// Take every deep-link request queued since the last call (oldest first).
/// The import dialog calls this on mount and on each `deeplink-import` /
/// `deeplink-error` hint, so links that arrived before it listened are shown.
#[tauri::command]
pub fn take_pending_deeplinks(pending: State<'_, PendingDeeplinks>) -> Vec<PendingDeeplink> {
    pending.take_all()
}

/// Merge configuration from Base64/URL into a deep link request
/// This is used by the frontend to show the complete configuration in the confirmation dialog
#[tauri::command]
pub fn merge_deeplink_config(
    request: DeepLinkImportRequest,
) -> Result<DeepLinkImportRequest, String> {
    log::info!("Merging config for deep link request: {:?}", request.name);
    crate::deeplink::parse_and_merge_config(&request).map_err(|e| e.to_string())
}

/// Parse an MCP deep link with the same decoder as the import, for the
/// confirmation dialog (servers, target apps, whether live configs are written).
#[tauri::command]
pub async fn preview_mcp_deeplink(
    state: State<'_, AppState>,
    request: DeepLinkImportRequest,
) -> Result<McpDeeplinkPreview, CommandError> {
    preview_mcp(&state, &request).map_err(CommandError::from)
}

/// What a provider deep link writes, built by the import code with the
/// consent given so far (CCS-201): the complete Codex config.toml or Gemini
/// env, and the Codex entries that read local env and need confirmation.
#[tauri::command]
pub async fn preview_provider_deeplink(
    request: DeepLinkImportRequest,
    consent: Option<DeepLinkProviderConsent>,
) -> Result<ProviderDeeplinkPreview, String> {
    preview_provider(&request, &consent.unwrap_or_default()).map_err(|e| e.to_string())
}

/// Import resource from a deep link request (unified handler)
#[tauri::command]
pub async fn import_from_deeplink_unified(
    state: State<'_, AppState>,
    request: DeepLinkImportRequest,
    consent: Option<DeepLinkProviderConsent>,
    mcp_consent: Option<DeepLinkMcpConsent>,
) -> Result<serde_json::Value, CommandError> {
    log::info!("Importing {} resource from deep link", request.resource);

    match request.resource.as_str() {
        "provider" => {
            let provider_id = import_provider_from_deeplink_with_consent(
                &state,
                request,
                &consent.unwrap_or_default(),
            )
            .map_err(CommandError::from)?;
            Ok(serde_json::json!({
                "type": "provider",
                "id": provider_id
            }))
        }
        "prompt" => {
            let prompt_id =
                import_prompt_from_deeplink(&state, request).map_err(CommandError::from)?;
            Ok(serde_json::json!({
                "type": "prompt",
                "id": prompt_id
            }))
        }
        "mcp" => {
            let result = import_mcp_from_deeplink_with_consent(
                &state,
                request,
                &mcp_consent.unwrap_or_default(),
            )
            .map_err(CommandError::from)?;
            // Add type field to the result
            Ok(serde_json::json!({
                "type": "mcp",
                "importedCount": result.imported_count,
                "importedIds": result.imported_ids,
                "failed": result.failed,
                "conflicts": result.conflicts
            }))
        }
        "skill" => {
            let skill_key =
                import_skill_from_deeplink(&state, request).map_err(CommandError::from)?;
            Ok(serde_json::json!({
                "type": "skill",
                "key": skill_key
            }))
        }
        _ => Err(CommandError::from(format!(
            "Unsupported resource type: {}",
            request.resource
        ))),
    }
}
