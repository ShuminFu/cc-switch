//! Grok Build MCP synchronization and import.
//!
//! Grok Build uses the same top-level `[mcp_servers]` TOML layout as Codex,
//! stored alongside its model configuration in `~/.grok/config.toml`.

use serde_json::{json, Value};

use crate::app_config::{AppType, McpServer, MultiAppConfig};
use crate::error::AppError;

use super::codex::{json_server_to_toml_table, TomlConfigDoc};
use super::target::{edit_target as edit, servers_from_import, McpLiveDoc, McpTarget};
use super::validation::validate_server_spec;
use super::ImportSkips;

fn should_sync_grokbuild_mcp() -> bool {
    crate::grok_config::get_grok_config_dir().exists()
}

fn read_config_text() -> Result<String, AppError> {
    let path = crate::grok_config::get_grok_config_path();
    if !path.exists() {
        return Ok(String::new());
    }
    std::fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))
}

fn json_server_to_grokbuild_toml_table(server_spec: &Value) -> Result<toml_edit::Table, AppError> {
    let mut table = json_server_to_toml_table(server_spec)?;
    // Grok infers transport from `command` or `url` and uses `headers`, while
    // Codex writes an explicit `type` plus `http_headers`.
    table.remove("type");
    if let Some(headers) = table.remove("http_headers") {
        table.insert("headers", headers);
    }
    Ok(table)
}

fn toml_server_to_json(entry: &toml::value::Table) -> Value {
    fn convert(value: &toml::Value) -> Option<Value> {
        match value {
            toml::Value::String(value) => Some(json!(value)),
            toml::Value::Integer(value) => Some(json!(value)),
            toml::Value::Float(value) => Some(json!(value)),
            toml::Value::Boolean(value) => Some(json!(value)),
            toml::Value::Datetime(value) => Some(json!(value.to_string())),
            toml::Value::Array(values) => Some(Value::Array(
                values.iter().filter_map(convert).collect::<Vec<_>>(),
            )),
            toml::Value::Table(values) => Some(Value::Object(
                values
                    .iter()
                    .filter_map(|(key, value)| convert(value).map(|value| (key.clone(), value)))
                    .collect(),
            )),
        }
    }

    let mut spec = serde_json::Map::new();
    for (key, value) in entry {
        let output_key = if key == "http_headers" {
            "headers"
        } else {
            key
        };
        if let Some(value) = convert(value) {
            spec.insert(output_key.to_string(), value);
        }
    }
    let default_type = if spec.contains_key("url") {
        "http"
    } else {
        "stdio"
    };
    spec.entry("type".to_string())
        .or_insert_with(|| json!(default_type));
    Value::Object(spec)
}

pub fn import_from_grokbuild(config: &mut MultiAppConfig) -> Result<usize, AppError> {
    import_grokbuild_text(&read_config_text()?, config, &mut Vec::new())
}

/// Import `[mcp_servers]` from already-read ~/.grok/config.toml text.
fn import_grokbuild_text(
    text: &str,
    config: &mut MultiAppConfig,
    skips: &mut ImportSkips,
) -> Result<usize, AppError> {
    if text.trim().is_empty() {
        return Ok(0);
    }
    let root: toml::Table = toml::from_str(text)
        .map_err(|e| AppError::McpValidation(format!("解析 ~/.grok/config.toml 失败: {e}")))?;
    let Some(entries) = root.get("mcp_servers").and_then(toml::Value::as_table) else {
        return Ok(0);
    };

    let servers = config
        .mcp
        .servers
        .get_or_insert_with(std::collections::HashMap::new);
    let mut changed = 0;
    for (id, entry) in entries {
        let Some(entry) = entry.as_table() else {
            continue;
        };
        let spec = toml_server_to_json(entry);
        if let Err(error) = validate_server_spec(&spec) {
            log::warn!("跳过无效 Grok Build MCP 项 '{id}': {error}");
            skips.push((id.clone(), error.to_string()));
            continue;
        }

        if let Some(existing) = servers.get_mut(id) {
            if !existing.apps.grokbuild {
                existing.apps.grokbuild = true;
                changed += 1;
            }
        } else {
            servers.insert(
                id.clone(),
                McpServer::imported(id, spec, &AppType::GrokBuild),
            );
            changed += 1;
        }
    }
    Ok(changed)
}

pub fn sync_single_server_to_grokbuild(
    _config: &MultiAppConfig,
    id: &str,
    server_spec: &Value,
) -> Result<(), AppError> {
    edit(&GrokBuildTarget, |doc| doc.upsert(id, server_spec)).map(|_| ())
}

pub fn remove_server_from_grokbuild(id: &str) -> Result<(), AppError> {
    edit(&GrokBuildTarget, |doc| doc.remove(id)).map(|_| ())
}

pub(crate) struct GrokBuildTarget;

impl McpTarget for GrokBuildTarget {
    fn app(&self) -> AppType {
        AppType::GrokBuild
    }

    fn should_sync(&self) -> bool {
        should_sync_grokbuild_mcp()
    }

    fn config_path(&self) -> std::path::PathBuf {
        crate::grok_config::get_grok_config_path()
    }

    fn load(&self) -> Result<Box<dyn McpLiveDoc>, AppError> {
        Ok(Box::new(GrokBuildDoc(TomlConfigDoc::load(
            crate::grok_config::get_grok_config_path(),
        )?)))
    }
}

struct GrokBuildDoc(TomlConfigDoc);

impl McpLiveDoc for GrokBuildDoc {
    fn read_servers(&self, skips: &mut ImportSkips) -> Result<Vec<McpServer>, AppError> {
        servers_from_import(|cfg| import_grokbuild_text(self.0.raw(), cfg, skips))
    }

    fn upsert(&mut self, id: &str, spec: &Value) -> Result<(), AppError> {
        let table = json_server_to_grokbuild_toml_table(spec)?;
        let doc = self.0.for_upsert("Grok Build config.toml")?;
        if !doc.contains_key("mcp_servers") {
            doc["mcp_servers"] = toml_edit::table();
        }
        doc["mcp_servers"][id] = toml_edit::Item::Table(table);
        Ok(())
    }

    fn remove(&mut self, id: &str) -> Result<(), AppError> {
        let Some(doc) = self.0.for_remove("Grok Build config.toml") else {
            return Ok(());
        };
        if let Some(servers) = doc
            .get_mut("mcp_servers")
            .and_then(toml_edit::Item::as_table_mut)
        {
            servers.remove(id);
        }
        Ok(())
    }

    fn save(self: Box<Self>) -> Result<bool, AppError> {
        self.0.save()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_http_headers_to_unified_headers() {
        let entry: toml::value::Table = toml::from_str(
            r#"type = "http"
url = "https://example.com/mcp"
http_headers = { Authorization = "Bearer token" }
"#,
        )
        .expect("parse table");
        let spec = toml_server_to_json(&entry);
        assert_eq!(spec["type"], "http");
        assert_eq!(spec["headers"]["Authorization"], "Bearer token");
    }

    /// The Grok Build rendering of a remote server with headers and extra
    /// fields must stay byte-for-byte the same (CCS-029 regression guard).
    #[test]
    fn grokbuild_remote_server_rendering_is_stable() {
        let table = json_server_to_grokbuild_toml_table(&json!({
            "type": "http",
            "url": "https://example.com/mcp",
            "headers": { "Authorization": "Bearer token", "X-Trace": "1" },
            "startup_timeout_sec": 20,
            "enabled_tools": ["a", "b"]
        }))
        .expect("convert server");
        let mut doc = toml_edit::DocumentMut::new();
        let mut servers = toml_edit::Table::new();
        servers.set_implicit(true);
        servers.insert("remote", toml_edit::Item::Table(table));
        doc.insert("mcp_servers", toml_edit::Item::Table(servers));
        assert_eq!(
            doc.to_string(),
            r#"[mcp_servers.remote]
url = "https://example.com/mcp"
startup_timeout_sec = 20
enabled_tools = ["a", "b"]

[mcp_servers.remote.headers]
Authorization = "Bearer token"
X-Trace = "1"
"#
        );
    }

    #[test]
    fn writes_grokbuild_remote_server_without_codex_only_fields() {
        let table = json_server_to_grokbuild_toml_table(&json!({
            "type": "http",
            "url": "https://example.com/mcp",
            "headers": { "Authorization": "Bearer token" }
        }))
        .expect("convert server");

        assert!(!table.contains_key("type"));
        assert!(!table.contains_key("http_headers"));
        assert_eq!(
            table
                .get("headers")
                .and_then(toml_edit::Item::as_table)
                .and_then(|headers| headers.get("Authorization"))
                .and_then(toml_edit::Item::as_str),
            Some("Bearer token")
        );
    }
}
