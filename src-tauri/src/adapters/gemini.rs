//! Gemini CLI: `~/.gemini/.env` (credentials) + `~/.gemini/settings.json`.

use std::path::PathBuf;

use serde_json::{json, Value};

use super::{AdapterCapabilities, AppAdapter, CommonConfigShape, McpProjector, WriteMode};
use crate::app_config::{AppType, MultiAppConfig};
use crate::error::AppError;
use crate::gemini_config::{
    env_to_json, get_gemini_env_path, get_gemini_settings_path, read_gemini_env,
};
use crate::provider::Provider;

pub(super) struct GeminiAdapter;

/// `{ "env": {...}, "config": {...} }` from the two live files.
fn read_snapshot(
    missing_key: &'static str,
    zh: &'static str,
    en: &'static str,
) -> Result<Value, AppError> {
    let env_path = get_gemini_env_path();
    if !env_path.exists() {
        return Err(super::missing_live_error(missing_key, zh, en));
    }

    let env_map = read_gemini_env()?;
    let env_json = env_to_json(&env_map);
    let env_obj = env_json.get("env").cloned().unwrap_or_else(|| json!({}));

    // settings.json (MCP config etc.); an unparsable file is an error
    let config_obj = crate::gemini_config::read_gemini_settings_value(&get_gemini_settings_path())?;

    Ok(json!({
        "env": env_obj,
        "config": config_obj
    }))
}

/// MCP servers are owned by the `mcp_servers` table, never by a provider.
fn strip_mcp_servers(snapshot: &mut Value) {
    if let Some(config) = snapshot.get_mut("config").and_then(Value::as_object_mut) {
        config.remove("mcpServers");
    }
}

impl AppAdapter for GeminiAdapter {
    fn app(&self) -> AppType {
        AppType::Gemini
    }

    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            mode: WriteMode::Exclusive,
            generic_live_read: true,
            mcp: true,
            proxy_takeover: true,
            common_config: CommonConfigShape::JsonEnvField,
        }
    }

    fn live_paths(&self) -> Vec<PathBuf> {
        vec![get_gemini_env_path(), get_gemini_settings_path()]
    }

    fn read_live(&self) -> Result<Value, AppError> {
        read_snapshot(
            "gemini.env.missing",
            "Gemini .env 文件不存在",
            "Gemini .env file not found",
        )
    }

    fn write_live(&self, provider: &Provider) -> Result<(), AppError> {
        crate::services::provider::write_gemini_live(provider)
    }

    fn import_live(&self) -> Result<Value, AppError> {
        let mut snapshot = read_snapshot(
            "gemini.live.missing",
            "Gemini 配置文件不存在",
            "Gemini configuration file is missing",
        )?;
        strip_mcp_servers(&mut snapshot);
        Ok(snapshot)
    }

    /// CCS-079: what is stored for the outgoing provider on switch-away.
    ///
    /// - `mcpServers` is a projection of the `mcp_servers` table (McpService
    ///   re-projects it); storing it made servers deleted in the app come
    ///   back when switching back to this provider.
    /// - Only the settings.json keys the provider already stores are kept,
    ///   with their current live values. The rest of the file (theme, UI and
    ///   other Gemini CLI preferences) belongs to the user; storing it made
    ///   switching back revert preferences changed under another provider.
    fn backfill(&self, provider: &Provider, live: Value) -> Value {
        let mut snapshot = live;
        let owned: Vec<String> = provider
            .settings_config
            .get("config")
            .and_then(Value::as_object)
            .map(|config| config.keys().cloned().collect())
            .unwrap_or_default();
        if let Some(obj) = snapshot.as_object_mut() {
            let live_config = obj
                .remove("config")
                .and_then(|config| match config {
                    Value::Object(map) => Some(map),
                    _ => None,
                })
                .unwrap_or_default();
            let kept: serde_json::Map<String, Value> = live_config
                .into_iter()
                .filter(|(key, _)| key != "mcpServers" && owned.contains(key))
                .collect();
            obj.insert("config".to_string(), Value::Object(kept));
        }
        strip_mcp_servers(&mut snapshot);
        snapshot
    }

    fn mcp(&self) -> Option<&dyn McpProjector> {
        Some(&GeminiMcp)
    }
}

struct GeminiMcp;

impl McpProjector for GeminiMcp {
    fn missing_config_dir(&self) -> Option<std::path::PathBuf> {
        let dir = crate::gemini_config::get_gemini_dir();
        (!dir.exists()).then_some(dir)
    }

    fn upsert_server(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        self.project(&[(id, spec)], &[])
    }

    fn remove_server(&self, id: &str) -> Result<(), AppError> {
        self.project(&[], &[id])
    }

    fn import_servers(&self, config: &mut MultiAppConfig) -> Result<usize, AppError> {
        crate::mcp::import_from_gemini(config)
    }

    /// One read-modify-write of the whole file per projection (CFG-41).
    fn project(&self, enabled: &[(&str, &Value)], disabled: &[&str]) -> Result<(), AppError> {
        crate::mcp::project_to_gemini(enabled, disabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CCS-079: the stored config keeps only the provider's own keys (with
    /// live values) and never `mcpServers`.
    #[test]
    fn backfill_drops_mcp_servers_and_user_preferences() {
        let provider = Provider::with_id(
            "a".to_string(),
            "A".to_string(),
            json!({
                "env": { "GEMINI_API_KEY": "k" },
                "config": { "model": { "name": "old" }, "mcpServers": { "x": {} } }
            }),
            None,
        );
        let live = json!({
            "env": { "GEMINI_API_KEY": "k" },
            "config": {
                "model": { "name": "new" },
                "ui": { "theme": "Dark" },
                "mcpServers": { "github": { "command": "gh" } }
            }
        });

        let stored = GeminiAdapter.backfill(&provider, live);

        assert_eq!(
            stored,
            json!({
                "env": { "GEMINI_API_KEY": "k" },
                "config": { "model": { "name": "new" } }
            })
        );
    }
}
