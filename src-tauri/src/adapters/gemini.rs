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

/// settings.json paths a Gemini provider can own (review B19, CCS-079).
///
/// Everything else in the file (`ui.*`, `general.*` preferences, `tools`, ...)
/// belongs to the user and is never stored on a provider: storing it made
/// switching back to that provider revert preferences changed under another
/// one. `model` and `security.auth.selectedType` are provider settings; the
/// `general.*` entries are the ones a bundled preset sets explicitly.
/// `mcpServers` is owned by the `mcp_servers` table.
const PROVIDER_OWNED_PATHS: &[&[&str]] = &[
    &["model"],
    &["security", "auth", "selectedType"],
    &["general", "previewFeatures"],
    &["general", "sessionRetention"],
];

fn lookup<'a>(config: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(config, |value, key| value.get(*key))
}

fn insert_path(target: &mut serde_json::Map<String, Value>, path: &[&str], value: Value) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut current = target;
    for key in parents {
        let entry = current
            .entry((*key).to_string())
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(serde_json::Map::new());
        }
        current = entry.as_object_mut().expect("just made an object");
    }
    current.insert((*last).to_string(), value);
}

/// The provider-owned part of `live_config`, limited to the owned paths for
/// which `include(path)` returns true.
fn owned_config(live_config: &Value, include: impl Fn(&[&str]) -> bool) -> Value {
    let mut owned = serde_json::Map::new();
    for path in PROVIDER_OWNED_PATHS {
        if !include(path) {
            continue;
        }
        if let Some(value) = lookup(live_config, path) {
            insert_path(&mut owned, path, value.clone());
        }
    }
    Value::Object(owned)
}

/// Replace `snapshot.config` with its provider-owned part.
fn keep_owned_config(snapshot: &mut Value, include: impl Fn(&[&str]) -> bool) {
    if let Some(obj) = snapshot.as_object_mut() {
        let live_config = obj.remove("config").unwrap_or(Value::Null);
        obj.insert("config".to_string(), owned_config(&live_config, include));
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
        // Only provider settings are imported; the rest of settings.json
        // (theme, UI and other preferences) stays the user's.
        keep_owned_config(&mut snapshot, |_| true);
        Ok(snapshot)
    }

    /// CCS-079: what is stored for the outgoing provider on switch-away.
    ///
    /// - `mcpServers` is a projection of the `mcp_servers` table (McpService
    ///   re-projects it); storing it made servers deleted in the app come
    ///   back when switching back to this provider.
    /// - Only [`PROVIDER_OWNED_PATHS`] the provider already stores are kept,
    ///   with their current live values. Ownership is never derived from
    ///   whatever else the row contains (review B19): rows imported before
    ///   this fix may hold `ui.theme` and other preferences, and keeping
    ///   them made switching back revert preferences changed under another
    ///   provider. Such keys are dropped here, on the next switch-away.
    fn backfill(&self, provider: &Provider, live: Value) -> Value {
        let stored = provider
            .settings_config
            .get("config")
            .cloned()
            .unwrap_or(Value::Null);
        let mut snapshot = live;
        keep_owned_config(&mut snapshot, |path| lookup(&stored, path).is_some());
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

    /// Review B19: the imported default keeps provider settings only.
    #[test]
    fn owned_config_keeps_only_provider_paths() {
        let live = json!({
            "model": { "name": "gemini-2.5-pro" },
            "ui": { "theme": "Dark" },
            "general": { "vimMode": true, "previewFeatures": true },
            "security": { "auth": { "selectedType": "gemini-api-key" }, "folderTrust": { "enabled": true } },
            "mcpServers": { "x": {} }
        });
        assert_eq!(
            owned_config(&live, |_| true),
            json!({
                "model": { "name": "gemini-2.5-pro" },
                "general": { "previewFeatures": true },
                "security": { "auth": { "selectedType": "gemini-api-key" } }
            })
        );
        assert_eq!(owned_config(&Value::Null, |_| true), json!({}));
    }

    /// Review B19: a row that stored user preferences (imported before the
    /// allowlist) loses them on switch-away; they are not provider-owned.
    #[test]
    fn backfill_drops_preferences_stored_by_old_rows() {
        let provider = Provider::with_id(
            "default".to_string(),
            "default".to_string(),
            json!({
                "env": { "GEMINI_API_KEY": "k" },
                "config": { "ui": { "theme": "Dark" }, "general": { "vimMode": true } }
            }),
            None,
        );
        let live = json!({
            "env": { "GEMINI_API_KEY": "k" },
            "config": { "ui": { "theme": "Light" }, "general": { "vimMode": false } }
        });
        let stored = GeminiAdapter.backfill(&provider, live);
        assert_eq!(stored["config"], json!({}));
    }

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
