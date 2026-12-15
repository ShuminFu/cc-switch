//! OpenCode MCP 同步和导入模块
//!
//! 本模块处理 CC Switch 统一 MCP 格式与 OpenCode 格式之间的转换。
//!
//! ## 格式差异
//!
//! | CC Switch 统一格式    | OpenCode 格式       |
//! |----------------------|---------------------|
//! | `type: "stdio"`      | `type: "local"`     |
//! | `command` + `args`   | `command: [cmd, ...args]` |
//! | `env`                | `environment`       |
//! | `type: "sse"/"http"` | `type: "remote"`    |
//! | `url`                | `url`               |

use serde_json::{json, Map, Value};
use std::collections::HashMap;

use crate::app_config::{AppType, McpServer, MultiAppConfig};
use crate::error::AppError;
use crate::opencode_config;

use super::target::{servers_from_import, McpLiveDoc, McpTarget};
use super::validation::validate_server_spec;
use super::ImportSkips;

// ============================================================================
// Helper Functions
// ============================================================================

/// Check if OpenCode MCP sync should proceed
fn should_sync_opencode_mcp() -> bool {
    // Skip if OpenCode config directory doesn't exist
    opencode_config::get_opencode_dir().exists()
}

// ============================================================================
// Format Conversion: CC Switch → OpenCode
// ============================================================================

/// Convert CC Switch unified format to OpenCode format
///
/// Conversion rules:
/// - `stdio` → `local`, command+args → command array, env → environment
/// - `sse`/`http` → `remote`, url preserved
pub fn convert_to_opencode_format(spec: &Value) -> Result<Value, AppError> {
    let obj = spec
        .as_object()
        .ok_or_else(|| AppError::McpValidation("MCP spec must be a JSON object".into()))?;

    let typ = obj.get("type").and_then(|v| v.as_str()).unwrap_or("stdio");

    let mut result = serde_json::Map::new();

    match typ {
        "stdio" => {
            // Convert to "local" type
            result.insert("type".into(), json!("local"));

            // Merge command and args into a single array
            let cmd = obj.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let mut command_arr = vec![json!(cmd)];

            if let Some(args) = obj.get("args").and_then(|v| v.as_array()) {
                for arg in args {
                    command_arr.push(arg.clone());
                }
            }
            result.insert("command".into(), Value::Array(command_arr));

            // Convert env → environment
            if let Some(env) = obj.get("env") {
                if env.is_object() && !env.as_object().map(|o| o.is_empty()).unwrap_or(true) {
                    result.insert("environment".into(), env.clone());
                }
            }

            // Add enabled flag (OpenCode expects this)
            result.insert("enabled".into(), json!(true));
        }
        "sse" | "http" => {
            // Convert to "remote" type
            result.insert("type".into(), json!("remote"));

            // Preserve url
            if let Some(url) = obj.get("url") {
                result.insert("url".into(), url.clone());
            }

            // Convert headers if present
            if let Some(headers) = obj.get("headers") {
                if headers.is_object() && !headers.as_object().map(|o| o.is_empty()).unwrap_or(true)
                {
                    result.insert("headers".into(), headers.clone());
                }
            }

            // Add enabled flag
            result.insert("enabled".into(), json!(true));
        }
        _ => {
            return Err(AppError::McpValidation(format!("Unknown MCP type: {typ}")));
        }
    }

    Ok(Value::Object(result))
}

// ============================================================================
// Format Conversion: OpenCode → CC Switch
// ============================================================================

/// Convert OpenCode format to CC Switch unified format
///
/// Conversion rules:
/// - `local` → `stdio`, command array → command+args, environment → env
/// - `remote` → `http` (Streamable HTTP), url preserved
pub fn convert_from_opencode_format(spec: &Value) -> Result<Value, AppError> {
    let obj = spec
        .as_object()
        .ok_or_else(|| AppError::McpValidation("OpenCode MCP spec must be a JSON object".into()))?;

    let typ = obj.get("type").and_then(|v| v.as_str()).unwrap_or("local");

    let mut result = serde_json::Map::new();

    match typ {
        "local" => {
            // Convert to "stdio" type
            result.insert("type".into(), json!("stdio"));

            // Split command array into command and args
            if let Some(cmd_arr) = obj.get("command").and_then(|v| v.as_array()) {
                if !cmd_arr.is_empty() {
                    // First element is the command
                    if let Some(cmd) = cmd_arr.first().and_then(|v| v.as_str()) {
                        result.insert("command".into(), json!(cmd));
                    }

                    // Rest are args
                    if cmd_arr.len() > 1 {
                        let args: Vec<Value> = cmd_arr[1..].to_vec();
                        result.insert("args".into(), Value::Array(args));
                    }
                }
            }

            // Convert environment → env
            if let Some(env) = obj.get("environment") {
                if env.is_object() && !env.as_object().map(|o| o.is_empty()).unwrap_or(true) {
                    result.insert("env".into(), env.clone());
                }
            }
        }
        "remote" => {
            // OpenCode remote servers speak Streamable HTTP (with SSE fallback);
            // importing them as legacy SSE breaks HTTP-only endpoints elsewhere.
            result.insert("type".into(), json!("http"));

            // Preserve url
            if let Some(url) = obj.get("url") {
                result.insert("url".into(), url.clone());
            }

            // Preserve headers
            if let Some(headers) = obj.get("headers") {
                if headers.is_object() && !headers.as_object().map(|o| o.is_empty()).unwrap_or(true)
                {
                    result.insert("headers".into(), headers.clone());
                }
            }
        }
        _ => {
            return Err(AppError::McpValidation(format!(
                "Unknown OpenCode MCP type: {typ}"
            )));
        }
    }

    Ok(Value::Object(result))
}

// ============================================================================
// Public API: Sync Functions
// ============================================================================

/// Keys CC Switch owns in an OpenCode MCP entry. Everything else (`timeout`,
/// `oauth`, future fields) belongs to the live file and survives a sync.
const OPENCODE_CORE_FIELDS: &[&str] = &["type", "command", "environment", "url", "headers"];

/// Merge a freshly converted OpenCode spec into the existing live entry: core
/// fields come from `new_spec`, every other existing key is kept, and the entry
/// is marked `enabled: true` (CC Switch enables it for OpenCode).
fn merge_opencode_spec(existing: Option<&Value>, new_spec: Value) -> Value {
    let Some(existing_obj) = existing.and_then(|v| v.as_object()) else {
        return new_spec;
    };
    let mut result = existing_obj.clone();
    for key in OPENCODE_CORE_FIELDS {
        result.remove(*key);
    }
    if let Value::Object(new_obj) = new_spec {
        for (key, val) in new_obj {
            result.insert(key, val);
        }
    }
    result.insert("enabled".into(), json!(true));
    Value::Object(result)
}

// ============================================================================
// McpTarget
// ============================================================================

pub(crate) struct OpenCodeTarget;

impl McpTarget for OpenCodeTarget {
    fn app(&self) -> AppType {
        AppType::OpenCode
    }

    fn should_sync(&self) -> bool {
        should_sync_opencode_mcp()
    }

    fn keeps_disabled_entries(&self) -> bool {
        true
    }

    fn config_path(&self) -> std::path::PathBuf {
        opencode_config::get_opencode_config_path()
    }

    fn load(&self) -> Result<Box<dyn McpLiveDoc>, AppError> {
        let raw = opencode_config::read_opencode_config_text()?;
        let config = opencode_config::parse_opencode_config(raw.as_deref())?;
        let original = config
            .get("mcp")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        Ok(Box::new(OpenCodeDoc {
            raw,
            config,
            mcp: original.clone(),
            original,
        }))
    }
}

/// opencode.json; `mcp` holds OpenCode-native entries.
struct OpenCodeDoc {
    raw: Option<String>,
    config: Value,
    original: Map<String, Value>,
    mcp: Map<String, Value>,
}

impl McpLiveDoc for OpenCodeDoc {
    fn read_servers(&self, skips: &mut ImportSkips) -> Result<Vec<McpServer>, AppError> {
        servers_from_import(|cfg| import_opencode_map(self.original.clone(), cfg, skips))
    }

    fn upsert(&mut self, id: &str, spec: &Value) -> Result<(), AppError> {
        let opencode_spec = convert_to_opencode_format(spec)?;
        let merged = merge_opencode_spec(self.mcp.get(id), opencode_spec);
        self.mcp.insert(id.to_string(), merged);
        Ok(())
    }

    fn disable(&mut self, id: &str) -> Result<(), AppError> {
        if let Some(Value::Object(entry)) = self.mcp.get_mut(id) {
            entry.insert("enabled".into(), json!(false));
        }
        Ok(())
    }

    fn remove(&mut self, id: &str) -> Result<(), AppError> {
        self.mcp.remove(id);
        Ok(())
    }

    fn save(self: Box<Self>) -> Result<bool, AppError> {
        let OpenCodeDoc {
            raw,
            mut config,
            original,
            mcp,
        } = *self;
        if mcp == original {
            return Ok(false);
        }
        let Some(root) = config.as_object_mut() else {
            return Err(AppError::Config(
                "OpenCode config root must be a JSON object".to_string(),
            ));
        };
        root.insert("mcp".into(), Value::Object(mcp));
        opencode_config::write_opencode_config_over(raw, &config)
    }
}

/// Import already-read OpenCode `mcp` entries.
fn import_opencode_map(
    mcp_map: Map<String, Value>,
    config: &mut MultiAppConfig,
    skips: &mut ImportSkips,
) -> Result<usize, AppError> {
    if mcp_map.is_empty() {
        return Ok(0);
    }

    // Ensure servers map exists
    let servers = config.mcp.servers.get_or_insert_with(HashMap::new);

    let mut changed = 0;
    let mut errors = Vec::new();

    for (id, spec) in mcp_map {
        // Convert from OpenCode format to unified format
        let unified_spec = match convert_from_opencode_format(&spec) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("Skip invalid OpenCode MCP server '{id}': {e}");
                errors.push(format!("{id}: {e}"));
                skips.push((id.clone(), e.to_string()));
                continue;
            }
        };

        // Validate the converted spec
        if let Err(e) = validate_server_spec(&unified_spec) {
            log::warn!("Skip invalid MCP server '{id}' after conversion: {e}");
            errors.push(format!("{id}: {e}"));
            skips.push((id.clone(), e.to_string()));
            continue;
        }

        // OpenCode's own `enabled: false` means the user turned the server off.
        let enabled = spec.get("enabled").and_then(|v| v.as_bool()) != Some(false);

        if let Some(existing) = servers.get_mut(&id) {
            // Existing server: just enable OpenCode app
            if enabled && !existing.apps.opencode {
                existing.apps.opencode = true;
                changed += 1;
                log::info!("MCP server '{id}' enabled for OpenCode");
            }
        } else {
            // New server: default to only OpenCode enabled
            let mut server = McpServer::imported(&id, unified_spec, &AppType::OpenCode);
            server.apps.set_enabled_for(&AppType::OpenCode, enabled);
            servers.insert(id.clone(), server);
            changed += 1;
            log::info!("Imported new MCP server '{id}' from OpenCode");
        }
    }

    if !errors.is_empty() {
        log::warn!(
            "Import completed with {} failures: {:?}",
            errors.len(),
            errors
        );
    }

    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_convert_stdio_to_local() {
        let spec = json!({
            "type": "stdio",
            "command": "npx",
            "args": ["-y", "@modelcontextprotocol/server-filesystem"],
            "env": { "HOME": "/Users/test" }
        });

        let result = convert_to_opencode_format(&spec).unwrap();
        assert_eq!(result["type"], "local");
        assert_eq!(result["command"][0], "npx");
        assert_eq!(result["command"][1], "-y");
        assert_eq!(
            result["command"][2],
            "@modelcontextprotocol/server-filesystem"
        );
        assert_eq!(result["environment"]["HOME"], "/Users/test");
        assert_eq!(result["enabled"], true);
    }

    #[test]
    fn test_convert_sse_to_remote() {
        let spec = json!({
            "type": "sse",
            "url": "https://example.com/mcp",
            "headers": { "Authorization": "Bearer xxx" }
        });

        let result = convert_to_opencode_format(&spec).unwrap();
        assert_eq!(result["type"], "remote");
        assert_eq!(result["url"], "https://example.com/mcp");
        assert_eq!(result["headers"]["Authorization"], "Bearer xxx");
        assert_eq!(result["enabled"], true);
    }

    #[test]
    fn test_convert_local_to_stdio() {
        let spec = json!({
            "type": "local",
            "command": ["npx", "-y", "@modelcontextprotocol/server-filesystem"],
            "environment": { "HOME": "/Users/test" }
        });

        let result = convert_from_opencode_format(&spec).unwrap();
        assert_eq!(result["type"], "stdio");
        assert_eq!(result["command"], "npx");
        assert_eq!(result["args"][0], "-y");
        assert_eq!(result["args"][1], "@modelcontextprotocol/server-filesystem");
        assert_eq!(result["env"]["HOME"], "/Users/test");
    }

    #[test]
    fn test_convert_remote_to_http() {
        let spec = json!({
            "type": "remote",
            "url": "https://example.com/mcp",
            "headers": { "Authorization": "Bearer xxx" }
        });

        let result = convert_from_opencode_format(&spec).unwrap();
        assert_eq!(result["type"], "http");
        assert_eq!(result["url"], "https://example.com/mcp");
        assert_eq!(result["headers"]["Authorization"], "Bearer xxx");
    }
}
