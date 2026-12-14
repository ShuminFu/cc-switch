//! MCP server import from deep link
//!
//! Handles batch import of MCP server configurations via ccswitch:// URLs.

use super::utils::decode_base64_param;
use super::DeepLinkImportRequest;
use crate::app_config::{McpApps, McpServer};
use crate::error::AppError;
use crate::services::McpService;
use crate::store::AppState;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// MCP import result
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpImportResult {
    /// Number of successfully imported MCP servers
    pub imported_count: usize,
    /// IDs of successfully imported MCP servers
    pub imported_ids: Vec<String>,
    /// Failed imports with error messages
    pub failed: Vec<McpImportError>,
    /// Servers not imported because an existing server with the same ID has a
    /// different configuration (the existing one is left untouched)
    #[serde(default)]
    pub conflicts: Vec<McpImportError>,
}

/// MCP import error
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpImportError {
    /// MCP server ID
    pub id: String,
    /// Error message
    pub error: String,
}

/// One server parsed from an MCP deep link, for the confirmation dialog.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpDeeplinkPreviewServer {
    pub id: String,
    /// The spec carried by the link (ignored on import when `existing`).
    pub server: Value,
    /// A server with this id is already installed: only app flags change.
    pub existing: bool,
    /// The installed server with this id has a different config: the link's
    /// server will not be imported and the installed one is left untouched.
    #[serde(default)]
    pub conflict: bool,
}

/// Backend-parsed preview of an MCP deep link. Uses the same decoder as the
/// import so the confirmation shows exactly what would be written.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpDeeplinkPreview {
    pub servers: Vec<McpDeeplinkPreviewServer>,
    pub target_apps: Vec<String>,
    /// Whether the import syncs into live CLI configs (only with `enabled=true`).
    pub writes_live_config: bool,
}

/// Whether an MCP deep-link import may write live CLI configs. Only an explicit
/// `enabled=true` does; otherwise servers are saved disabled.
fn writes_live_config(request: &DeepLinkImportRequest) -> bool {
    request.enabled == Some(true)
}

/// Decode and validate an MCP deep link: target apps and the `mcpServers` map.
fn parse_mcp_deeplink(
    request: &DeepLinkImportRequest,
) -> Result<(McpApps, serde_json::Map<String, Value>), AppError> {
    // Verify this is an MCP request
    if request.resource != "mcp" {
        return Err(AppError::InvalidInput(format!(
            "Expected mcp resource, got '{}'",
            request.resource
        )));
    }

    // Extract and validate apps parameter
    let apps_str = request
        .apps
        .as_ref()
        .ok_or_else(|| AppError::InvalidInput("Missing 'apps' parameter for MCP".to_string()))?;

    // Parse apps into McpApps struct
    let target_apps = parse_mcp_apps(apps_str)?;

    // Extract config
    let config_b64 = request
        .config
        .as_ref()
        .ok_or_else(|| AppError::InvalidInput("Missing 'config' parameter for MCP".to_string()))?;

    // Decode Base64 config
    let decoded = decode_base64_param("config", config_b64)?;

    let config_str = String::from_utf8(decoded)
        .map_err(|e| AppError::InvalidInput(format!("Invalid UTF-8 in config: {e}")))?;

    // Parse JSON
    let config_json: Value = serde_json::from_str(&config_str)
        .map_err(|e| AppError::InvalidInput(format!("Invalid JSON in MCP config: {e}")))?;

    // Extract mcpServers object
    let mcp_servers = config_json
        .get("mcpServers")
        .and_then(|v| v.as_object())
        .ok_or_else(|| {
            AppError::InvalidInput("MCP config must contain 'mcpServers' object".to_string())
        })?;

    if mcp_servers.is_empty() {
        return Err(AppError::InvalidInput(
            "No MCP servers found in config".to_string(),
        ));
    }

    Ok((target_apps, mcp_servers.clone()))
}

/// Parse an MCP deep link for the confirmation dialog without changing anything.
pub fn preview_mcp_deeplink(
    state: &AppState,
    request: &DeepLinkImportRequest,
) -> Result<McpDeeplinkPreview, AppError> {
    let (target_apps, mcp_servers) = parse_mcp_deeplink(request)?;
    let existing_servers = state.db.get_all_mcp_servers()?;
    Ok(McpDeeplinkPreview {
        servers: mcp_servers
            .into_iter()
            .map(|(id, server)| {
                let installed = existing_servers.get(&id);
                McpDeeplinkPreviewServer {
                    existing: installed.is_some(),
                    conflict: installed
                        .is_some_and(|e| !crate::mcp::specs_equivalent(&e.server, &server)),
                    id,
                    server,
                }
            })
            .collect(),
        target_apps: target_apps
            .enabled_apps()
            .iter()
            .map(|a| a.as_str().to_string())
            .collect(),
        writes_live_config: writes_live_config(request),
    })
}

/// Import MCP servers from deep link request
///
/// This function handles batch import of MCP servers from standard MCP JSON format.
/// If a server already exists with an equivalent config, only the apps flags are
/// merged. If its config differs, nothing is changed and the server is reported
/// in `conflicts` instead of `imported_ids`.
///
/// Live CLI configs are only written when the link says `enabled=true`. Otherwise
/// new servers are saved with every app disabled and existing servers are left
/// untouched, so nothing reaches `~/.claude.json`, Codex `config.toml`, etc.
pub fn import_mcp_from_deeplink(
    state: &AppState,
    request: DeepLinkImportRequest,
) -> Result<McpImportResult, AppError> {
    let (target_apps, mcp_servers) = parse_mcp_deeplink(&request)?;
    let write_live = writes_live_config(&request);

    // Get existing servers to check for duplicates
    let existing_servers = state.db.get_all_mcp_servers()?;

    // Import each MCP server
    let mut imported_ids = Vec::new();
    let mut failed = Vec::new();
    let mut conflicts = Vec::new();

    for (id, raw_spec) in mcp_servers.iter() {
        // 无效定义（缺 command、非 http(s) url、非字符串参数……）直接报告失败，
        // 不写数据库，也不写任何 live 文件
        let server_spec = match crate::mcp::normalize_and_validate(raw_spec) {
            Ok(spec) => spec,
            Err(e) => {
                log::warn!("Invalid MCP server spec in deep link '{id}': {e}");
                failed.push(McpImportError {
                    id: id.clone(),
                    error: format!("{e}"),
                });
                continue;
            }
        };
        let server_spec = &server_spec;
        if let Some(existing) = existing_servers.get(id) {
            if !crate::mcp::specs_equivalent(&existing.server, server_spec) {
                // Different config under the same id: keeping the old spec and
                // reporting success would be a lie, overwriting silently is worse.
                log::warn!("MCP server '{id}' already exists with a different config");
                conflicts.push(McpImportError {
                    id: id.clone(),
                    error: "a different MCP server with this ID already exists".into(),
                });
                continue;
            }
        }

        if !write_live {
            if existing_servers.contains_key(id) {
                // Enabling apps would sync live configs; leave the server as is.
                log::info!("MCP server '{id}' already exists; link not enabled, nothing to change");
                imported_ids.push(id.clone());
                continue;
            }
            // Save only to the database, disabled for every app: no live sync.
            let server = McpServer {
                id: id.clone(),
                name: id.clone(),
                server: server_spec.clone(),
                apps: McpApps::default(),
                description: None,
                homepage: None,
                docs: None,
                tags: vec!["imported".to_string()],
            };
            match state.db.save_mcp_server(&server) {
                Ok(_) => imported_ids.push(id.clone()),
                Err(e) => failed.push(McpImportError {
                    id: id.clone(),
                    error: format!("{e}"),
                }),
            }
            continue;
        }

        // Check if server already exists
        let server = if let Some(existing) = existing_servers.get(id) {
            // Server exists - merge apps only, keep other fields unchanged
            log::info!("MCP server '{id}' already exists, merging apps only");

            let merged_apps = merge_mcp_apps(&existing.apps, &target_apps);

            McpServer {
                id: existing.id.clone(),
                name: existing.name.clone(),
                server: existing.server.clone(), // Keep existing server config
                apps: merged_apps,               // Merged apps
                description: existing.description.clone(),
                homepage: existing.homepage.clone(),
                docs: existing.docs.clone(),
                tags: existing.tags.clone(),
            }
        } else {
            // New server - create with provided config
            log::info!("Creating new MCP server: {id}");
            McpServer {
                id: id.clone(),
                name: id.clone(),
                server: server_spec.clone(),
                apps: target_apps.clone(),
                description: None,
                homepage: None,
                docs: None,
                tags: vec!["imported".to_string()],
            }
        };

        match McpService::upsert_server(state, server) {
            Ok(_) => {
                imported_ids.push(id.clone());
                log::info!("Successfully imported/updated MCP server: {id}");
            }
            Err(e) => {
                failed.push(McpImportError {
                    id: id.clone(),
                    error: format!("{e}"),
                });
                log::warn!("Failed to import MCP server '{id}': {e}");
            }
        }
    }

    Ok(McpImportResult {
        imported_count: imported_ids.len(),
        imported_ids,
        failed,
        conflicts,
    })
}

/// Parse apps string into McpApps struct
pub(crate) fn parse_mcp_apps(apps_str: &str) -> Result<McpApps, AppError> {
    let mut apps = McpApps {
        claude: false,
        codex: false,
        gemini: false,
        grokbuild: false,
        opencode: false,
        hermes: false,
    };

    for app in apps_str.split(',') {
        match app.trim() {
            "claude" => apps.claude = true,
            "codex" => apps.codex = true,
            "gemini" => apps.gemini = true,
            "grokbuild" | "grok" => apps.grokbuild = true,
            "opencode" => apps.opencode = true,
            "openclaw" => {
                // OpenClaw doesn't support MCP, ignore silently
                log::debug!("OpenClaw doesn't support MCP, ignoring in apps parameter");
            }
            "hermes" => apps.hermes = true,
            other => {
                return Err(AppError::InvalidInput(format!(
                    "Invalid app in 'apps': {other}"
                )))
            }
        }
    }

    if apps.is_empty() {
        return Err(AppError::InvalidInput(
            "At least one app must be specified in 'apps'".to_string(),
        ));
    }

    Ok(apps)
}

fn merge_mcp_apps(existing: &McpApps, target: &McpApps) -> McpApps {
    let mut merged = existing.clone();
    for app in target.enabled_apps() {
        merged.set_enabled_for(&app, true);
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabled_apps_merge_covers_every_supported_mcp_client() {
        let existing = McpApps {
            claude: true,
            ..McpApps::default()
        };
        let target = McpApps {
            codex: true,
            gemini: true,
            grokbuild: true,
            opencode: true,
            hermes: true,
            ..McpApps::default()
        };
        let merged = merge_mcp_apps(&existing, &target);

        assert!(merged.claude);
        assert!(merged.codex);
        assert!(merged.gemini);
        assert!(merged.grokbuild);
        assert!(merged.opencode);
        assert!(merged.hermes);
    }
}
