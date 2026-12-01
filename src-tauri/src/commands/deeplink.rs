use crate::deeplink::{
    import_mcp_from_deeplink, import_prompt_from_deeplink, import_provider_from_deeplink,
    import_skill_from_deeplink, parse_deeplink_url, DeepLinkImportRequest, McpImportError,
};
use crate::error::AppError;
use crate::store::AppState;
use tauri::State;

/// Parse a deep link URL and return the parsed request for frontend confirmation
#[tauri::command]
pub fn parse_deeplink(url: String) -> Result<DeepLinkImportRequest, AppError> {
    log::info!("Parsing deep link URL: {url}");
    parse_deeplink_url(&url)
}

/// Merge configuration from Base64/URL into a deep link request
/// This is used by the frontend to show the complete configuration in the confirmation dialog
#[tauri::command]
pub async fn merge_deeplink_config(
    request: DeepLinkImportRequest,
) -> Result<DeepLinkImportRequest, AppError> {
    log::info!("Merging config for deep link request: {:?}", request.name);
    let request = crate::deeplink::resolve_remote_config(&request).await?;
    crate::deeplink::parse_and_merge_config(&request)
}

/// Import a provider from a deep link request (legacy, kept for compatibility)
#[tauri::command]
pub fn import_from_deeplink(
    state: State<AppState>,
    request: DeepLinkImportRequest,
) -> Result<String, AppError> {
    log::info!(
        "Importing provider from deep link: {:?} for app {:?}",
        request.name,
        request.app
    );

    let provider_id = import_provider_from_deeplink(&state, request)?;

    log::info!("Successfully imported provider with ID: {provider_id}");

    Ok(provider_id)
}

/// Result of [`import_from_deeplink_unified`], tagged by resource `type`.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, serde::Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum DeepLinkImportResult {
    Provider {
        id: String,
    },
    Prompt {
        id: String,
    },
    #[serde(rename_all = "camelCase")]
    Mcp {
        #[cfg_attr(test, ts(type = "number"))]
        imported_count: usize,
        imported_ids: Vec<String>,
        failed: Vec<McpImportError>,
    },
    Skill {
        key: String,
    },
    Profile {
        #[cfg_attr(test, ts(type = "\"activate\" | \"import\""))]
        action: &'static str,
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[cfg_attr(test, ts(optional))]
        warnings: Option<Vec<String>>,
    },
}

/// Import resource from a deep link request (unified handler)
#[tauri::command]
pub async fn import_from_deeplink_unified(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    request: DeepLinkImportRequest,
) -> Result<DeepLinkImportResult, AppError> {
    log::info!("Importing {} resource from deep link", request.resource);

    match request.resource.as_str() {
        "provider" => {
            let request = crate::deeplink::resolve_remote_config(&request).await?;
            let provider_id = import_provider_from_deeplink(&state, request)?;
            Ok(DeepLinkImportResult::Provider { id: provider_id })
        }
        "prompt" => {
            let prompt_id = import_prompt_from_deeplink(&state, request)?;
            Ok(DeepLinkImportResult::Prompt { id: prompt_id })
        }
        "mcp" => {
            let result = import_mcp_from_deeplink(&state, request)?;
            Ok(DeepLinkImportResult::Mcp {
                imported_count: result.imported_count,
                imported_ids: result.imported_ids,
                failed: result.failed,
            })
        }
        "skill" => {
            let skill_key = import_skill_from_deeplink(&state, request)?;
            Ok(DeepLinkImportResult::Skill { key: skill_key })
        }
        "profile" => import_profile_from_deeplink(app, state.inner().clone(), request).await,
        _ => Err(AppError::from(format!(
            "Unsupported resource type: {}",
            request.resource
        ))),
    }
}

/// FEAT-09: activate or import a project profile (after the user confirmed
/// the deeplink dialog). Runs on a blocking thread because profile apply
/// switches providers synchronously.
async fn import_profile_from_deeplink(
    app: tauri::AppHandle,
    state: AppState,
    request: DeepLinkImportRequest,
) -> Result<DeepLinkImportResult, crate::error::AppError> {
    use crate::services::profile::ProfileScope;
    use crate::services::profile_link;

    tauri::async_runtime::spawn_blocking(move || match request.action.as_deref() {
        Some("import") => {
            let raw = request.config.as_deref().unwrap_or_default();
            let json = crate::deeplink::utils::decode_base64_param("config", raw)?;
            let text = String::from_utf8(json).map_err(|e| {
                crate::error::AppError::InvalidInput(format!("config is not UTF-8: {e}"))
            })?;
            let profile = profile_link::import_profile(&state, &text)?;
            Ok(DeepLinkImportResult::Profile {
                action: "import",
                id: profile.id,
                name: Some(profile.name),
                warnings: None,
            })
        }
        _ => {
            let scope = ProfileScope::parse(request.scope.as_deref().unwrap_or("claude"))?;
            let name = request.name.clone().unwrap_or_default();
            let (id, warnings) = profile_link::activate_by_name(&state, &name, scope)?;
            crate::commands::emit_profile_apply_events(&app, &state, &id, scope);
            Ok(DeepLinkImportResult::Profile {
                action: "activate",
                id,
                name: None,
                warnings: Some(warnings),
            })
        }
    })
    .await
    .map_err(|e| crate::error::AppError::Message(e.to_string()))?
}
