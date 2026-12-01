use crate::deeplink::{
    import_mcp_from_deeplink, import_prompt_from_deeplink, import_provider_from_deeplink,
    import_skill_from_deeplink, parse_deeplink_url, DeepLinkImportRequest,
};
use crate::error::AppError;
use crate::store::AppState;
use tauri::State;

/// Parse a deep link URL and return the parsed request for frontend confirmation
#[tauri::command]
#[specta::specta]
pub fn parse_deeplink(url: String) -> Result<DeepLinkImportRequest, AppError> {
    log::info!("Parsing deep link URL: {url}");
    (parse_deeplink_url(&url).map_err(|e| e.to_string())).map_err(AppError::from)
}

/// Merge configuration from Base64/URL into a deep link request
/// This is used by the frontend to show the complete configuration in the confirmation dialog
#[tauri::command]
#[specta::specta]
pub async fn merge_deeplink_config(
    request: DeepLinkImportRequest,
) -> Result<DeepLinkImportRequest, AppError> {
    log::info!("Merging config for deep link request: {:?}", request.name);
    // A remote config_url is fetched here (SSRF-guarded, FEAT-05) so the confirm
    // dialog shows the fetched content before anything is imported.
    let request = crate::deeplink::resolve_remote_config(&request).await?;
    (crate::deeplink::parse_and_merge_config(&request).map_err(|e| e.to_string()))
        .map_err(AppError::from)
}

/// Import a provider from a deep link request (legacy, kept for compatibility)
#[tauri::command]
#[specta::specta]
pub async fn import_from_deeplink(
    state: State<'_, AppState>,
    request: DeepLinkImportRequest,
) -> Result<String, AppError> {
    log::info!(
        "Importing provider from deep link: {:?} for app {:?}",
        request.name,
        request.app
    );

    let provider_id = import_provider_from_deeplink(&state, request)
        .await
        .map_err(|e| e.to_string())?;

    log::info!("Successfully imported provider with ID: {provider_id}");

    Ok(provider_id)
}

/// Result of [`import_from_deeplink_unified`], tagged by `type` (REF-02).
/// Only describes the TS type; the command still builds the JSON with `json!`.
#[derive(serde::Serialize, specta::Type)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename = "DeepLinkImportResult"
)]
#[allow(dead_code)]
pub enum DeepLinkImportResultShape {
    Provider {
        id: String,
    },
    Prompt {
        id: String,
    },
    #[serde(rename_all = "camelCase")]
    Mcp {
        imported_count: u32,
        imported_ids: Vec<String>,
        failed: Vec<McpImportErrorShape>,
    },
    Profile {
        result: crate::services::profile_bundle::BundleImportResult,
    },
    Skill {
        key: String,
    },
}

/// One failed server in an MCP deep-link import
#[derive(serde::Serialize, specta::Type)]
#[serde(rename = "McpImportError")]
#[allow(dead_code)]
pub struct McpImportErrorShape {
    id: String,
    error: String,
}

/// Import resource from a deep link request (unified handler)
#[tauri::command]
#[specta::specta]
pub async fn import_from_deeplink_unified(
    state: State<'_, AppState>,
    request: DeepLinkImportRequest,
) -> Result<crate::bindings::Shaped<DeepLinkImportResultShape>, AppError> {
    import_from_deeplink_unified_json(&state, request)
        .await
        .map(crate::bindings::Shaped::new)
}

async fn import_from_deeplink_unified_json(
    state: &State<'_, AppState>,
    request: DeepLinkImportRequest,
) -> Result<serde_json::Value, AppError> {
    log::info!("Importing {} resource from deep link", request.resource);

    match request.resource.as_str() {
        "provider" => {
            let provider_id = import_provider_from_deeplink(state, request)
                .await
                .map_err(|e| e.to_string())?;
            Ok(serde_json::json!({
                "type": "provider",
                "id": provider_id
            }))
        }
        "prompt" => {
            let prompt_id =
                import_prompt_from_deeplink(state, request).map_err(|e| e.to_string())?;
            Ok(serde_json::json!({
                "type": "prompt",
                "id": prompt_id
            }))
        }
        "mcp" => {
            let result = import_mcp_from_deeplink(state, request).map_err(|e| e.to_string())?;
            // Add type field to the result
            Ok(serde_json::json!({
                "type": "mcp",
                "importedCount": result.imported_count,
                "importedIds": result.imported_ids,
                "failed": result.failed
            }))
        }
        "profile" => {
            // FEAT-07：项目分享链接，与导入分享包文件走同一路径
            let raw = request
                .config
                .as_deref()
                .ok_or_else(|| AppError::InvalidInput("Missing profile bundle".to_string()))?;
            let bundle = crate::deeplink::decode_profile_bundle(raw)?;
            let result = crate::services::profile_bundle::import_bundle(state, bundle)?;
            Ok(serde_json::json!({
                "type": "profile",
                "result": result
            }))
        }
        "skill" => {
            let skill_key =
                import_skill_from_deeplink(state, request).map_err(|e| e.to_string())?;
            Ok(serde_json::json!({
                "type": "skill",
                "key": skill_key
            }))
        }
        _ => Err(AppError::from(format!(
            "Unsupported resource type: {}",
            request.resource
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::{DeepLinkImportResultShape, McpImportErrorShape};

    /// The declared TS shape serializes exactly like the `json!` the command returns (REF-02)
    #[test]
    fn import_result_shape_matches_runtime_json() {
        let shape = DeepLinkImportResultShape::Mcp {
            imported_count: 1,
            imported_ids: vec!["a".into()],
            failed: vec![McpImportErrorShape {
                id: "b".into(),
                error: "e".into(),
            }],
        };
        let runtime = serde_json::json!({
            "type": "mcp",
            "importedCount": 1,
            "importedIds": ["a"],
            "failed": [{"id": "b", "error": "e"}]
        });
        assert_eq!(
            serde_json::to_string(&shape).unwrap(),
            serde_json::to_string(&runtime).unwrap()
        );
        let provider = DeepLinkImportResultShape::Provider { id: "p".into() };
        assert_eq!(
            serde_json::to_string(&provider).unwrap(),
            r#"{"type":"provider","id":"p"}"#
        );
    }
}
