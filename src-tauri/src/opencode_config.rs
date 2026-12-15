use crate::error::AppError;
use crate::jsonc_document::JsoncDocument;
use crate::provider::OpenCodeProviderConfig;
use crate::settings::get_opencode_override_dir;
use indexmap::IndexMap;
use serde_json::{json, Map, Value};
use std::path::PathBuf;

const STANDARD_OMO_PLUGIN_PREFIXES: [&str; 2] = ["oh-my-openagent", "oh-my-opencode"];
const SLIM_OMO_PLUGIN_PREFIXES: [&str; 1] = ["oh-my-opencode-slim"];

fn matches_plugin_prefix(plugin_name: &str, prefix: &str) -> bool {
    plugin_name == prefix
        || plugin_name
            .strip_prefix(prefix)
            .map(|suffix| suffix.starts_with('@'))
            .unwrap_or(false)
}

fn matches_any_plugin_prefix(plugin_name: &str, prefixes: &[&str]) -> bool {
    prefixes
        .iter()
        .any(|prefix| matches_plugin_prefix(plugin_name, prefix))
}

fn canonicalize_plugin_name(plugin_name: &str) -> String {
    if let Some(suffix) = plugin_name.strip_prefix("oh-my-opencode") {
        if suffix.is_empty() || suffix.starts_with('@') {
            return format!("oh-my-openagent{suffix}");
        }
    }
    plugin_name.to_string()
}

pub fn get_opencode_dir() -> PathBuf {
    if let Some(override_dir) = get_opencode_override_dir() {
        return override_dir;
    }

    crate::config::get_home_dir()
        .join(".config")
        .join("opencode")
}

pub fn get_opencode_config_path() -> PathBuf {
    get_opencode_dir().join("opencode.json")
}

/// 获取 OpenCode SQLite 数据库路径
/// 优先级: OPENCODE_DB 环境变量 > XDG_DATA_HOME > ~/.local/share/opencode
pub fn get_opencode_db_path() -> PathBuf {
    // 支持 OPENCODE_DB 环境变量覆盖（忽略空字符串）
    if let Ok(custom_path) = std::env::var("OPENCODE_DB") {
        if !custom_path.is_empty() {
            let path = PathBuf::from(&custom_path);
            if path.is_absolute() {
                return path;
            }
            // 相对路径基于数据目录
            return get_opencode_data_dir().join(path);
        }
    }

    get_opencode_data_dir().join("opencode.db")
}

fn get_opencode_data_dir() -> PathBuf {
    // 尊重 XDG_DATA_HOME（按 XDG 规范，空字符串视为未设置）
    if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
        if !xdg_data.is_empty() {
            return PathBuf::from(xdg_data).join("opencode");
        }
    }

    // OpenCode 使用 xdg-basedir，不遵守 macOS/Windows 平台约定，
    // 所有平台默认都落在 ~/.local/share/opencode
    crate::config::get_home_dir()
        .join(".local")
        .join("share")
        .join("opencode")
}

#[allow(dead_code)]
pub fn get_opencode_env_path() -> PathBuf {
    get_opencode_dir().join(".env")
}

pub fn read_opencode_config() -> Result<Value, AppError> {
    parse_opencode_config(read_opencode_config_text()?.as_deref())
}

/// Raw opencode.json text, `None` when the file does not exist.
pub(crate) fn read_opencode_config_text() -> Result<Option<String>, AppError> {
    let path = get_opencode_config_path();
    if !path.exists() {
        return Ok(None);
    }
    std::fs::read_to_string(&path)
        .map(Some)
        .map_err(|e| AppError::io(&path, e))
}

/// Parse opencode.json text read earlier (`None`: missing file → default config).
pub(crate) fn parse_opencode_config(text: Option<&str>) -> Result<Value, AppError> {
    let Some(content) = text else {
        return Ok(json!({
            "$schema": "https://opencode.ai/config.json"
        }));
    };
    json5::from_str(content).map_err(|e| {
        AppError::Config(format!(
            "Failed to parse OpenCode config: {}: {e}",
            get_opencode_config_path().display()
        ))
    })
}

/// Write opencode.json as a JSONC document: only top-level keys whose value
/// changed are rewritten, so comments and key order elsewhere are preserved.
pub fn write_opencode_config(config: &Value) -> Result<(), AppError> {
    let _guard = lock_opencode_config();
    write_opencode_config_over(read_opencode_config_text()?, config).map(|_| ())
}

/// The opencode.json lock shared with MCP sync (CCS-251). Every
/// read-modify-write below holds it from the read through the write.
fn lock_opencode_config() -> crate::config::ConfigFileGuard {
    crate::config::lock_config_file(&get_opencode_config_path())
}

/// Like [`write_opencode_config`], editing `original` (the text read earlier,
/// `None` for a missing file) instead of re-reading the file. Returns whether
/// a write happened.
pub(crate) fn write_opencode_config_over(
    original: Option<String>,
    config: &Value,
) -> Result<bool, AppError> {
    let path = get_opencode_config_path();
    let _guard = crate::config::lock_config_file(&path);
    let Some(root) = config.as_object() else {
        return Err(AppError::Config(
            "OpenCode config root must be a JSON object".to_string(),
        ));
    };
    let mut doc = JsoncDocument::from_source(&path, original, "{}")?;
    doc.replace_root(root)?;
    let written = doc.save()?;

    log::debug!("OpenCode config written to {path:?}");
    Ok(written)
}

pub fn get_providers() -> Result<Map<String, Value>, AppError> {
    let config = read_opencode_config()?;
    Ok(config
        .get("provider")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default())
}

pub fn set_provider(id: &str, config: Value) -> Result<(), AppError> {
    let _guard = lock_opencode_config();
    let mut full_config = read_opencode_config()?;

    if full_config.get("provider").is_none() {
        full_config["provider"] = json!({});
    }

    if let Some(providers) = full_config
        .get_mut("provider")
        .and_then(|v| v.as_object_mut())
    {
        providers.insert(id.to_string(), config);
    }

    write_opencode_config(&full_config)
}

pub fn remove_provider(id: &str) -> Result<(), AppError> {
    let _guard = lock_opencode_config();
    let mut config = read_opencode_config()?;

    if let Some(providers) = config.get_mut("provider").and_then(|v| v.as_object_mut()) {
        providers.remove(id);
    }

    write_opencode_config(&config)
}

pub fn get_typed_providers() -> Result<IndexMap<String, OpenCodeProviderConfig>, AppError> {
    let providers = get_providers()?;
    let mut result = IndexMap::new();

    for (id, value) in providers {
        match serde_json::from_value::<OpenCodeProviderConfig>(value.clone()) {
            Ok(config) => {
                result.insert(id, config);
            }
            Err(e) => {
                log::warn!("Failed to parse provider '{id}': {e}");
            }
        }
    }

    Ok(result)
}

pub fn set_typed_provider(id: &str, config: &OpenCodeProviderConfig) -> Result<(), AppError> {
    let value = serde_json::to_value(config).map_err(|e| AppError::JsonSerialize { source: e })?;
    set_provider(id, value)
}

#[cfg(test)]
pub(crate) fn get_mcp_servers() -> Result<Map<String, Value>, AppError> {
    let config = read_opencode_config()?;
    Ok(config
        .get("mcp")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default())
}

#[cfg(test)]
pub(crate) fn set_mcp_server(id: &str, config: Value) -> Result<(), AppError> {
    let _guard = lock_opencode_config();
    let mut full_config = read_opencode_config()?;

    if full_config.get("mcp").is_none() {
        full_config["mcp"] = json!({});
    }

    if let Some(mcp) = full_config.get_mut("mcp").and_then(|v| v.as_object_mut()) {
        mcp.insert(id.to_string(), config);
    }

    write_opencode_config(&full_config)
}

#[cfg(test)]
pub(crate) fn remove_mcp_server(id: &str) -> Result<(), AppError> {
    let _guard = lock_opencode_config();
    let mut config = read_opencode_config()?;

    if let Some(mcp) = config.get_mut("mcp").and_then(|v| v.as_object_mut()) {
        mcp.remove(id);
    }

    write_opencode_config(&config)
}

pub fn add_plugin(plugin_name: &str) -> Result<(), AppError> {
    let _guard = lock_opencode_config();
    let mut config = read_opencode_config()?;
    let normalized_plugin_name = canonicalize_plugin_name(plugin_name);

    let plugins = config.get_mut("plugin").and_then(|v| v.as_array_mut());

    match plugins {
        Some(arr) => {
            // Mutual exclusion: standard OMO and OMO Slim cannot coexist as plugins
            if matches_any_plugin_prefix(&normalized_plugin_name, &STANDARD_OMO_PLUGIN_PREFIXES) {
                arr.retain(|v| {
                    v.as_str()
                        .map(|s| {
                            !matches_any_plugin_prefix(s, &STANDARD_OMO_PLUGIN_PREFIXES)
                                && !matches_any_plugin_prefix(s, &SLIM_OMO_PLUGIN_PREFIXES)
                        })
                        .unwrap_or(true)
                });
            } else if matches_any_plugin_prefix(&normalized_plugin_name, &SLIM_OMO_PLUGIN_PREFIXES)
            {
                arr.retain(|v| {
                    v.as_str()
                        .map(|s| {
                            !matches_any_plugin_prefix(s, &STANDARD_OMO_PLUGIN_PREFIXES)
                                && !matches_any_plugin_prefix(s, &SLIM_OMO_PLUGIN_PREFIXES)
                        })
                        .unwrap_or(true)
                });
            }

            let already_exists = arr
                .iter()
                .any(|v| v.as_str() == Some(normalized_plugin_name.as_str()));
            if !already_exists {
                arr.push(Value::String(normalized_plugin_name));
            }
        }
        None => {
            config["plugin"] = json!([normalized_plugin_name]);
        }
    }

    write_opencode_config(&config)
}

pub fn remove_plugins_by_prefixes(prefixes: &[&str]) -> Result<(), AppError> {
    let _guard = lock_opencode_config();
    let mut config = read_opencode_config()?;

    if let Some(arr) = config.get_mut("plugin").and_then(|v| v.as_array_mut()) {
        arr.retain(|v| {
            v.as_str()
                .map(|s| !matches_any_plugin_prefix(s, prefixes))
                .unwrap_or(true)
        });

        if arr.is_empty() {
            config.as_object_mut().map(|obj| obj.remove("plugin"));
        }
    }

    write_opencode_config(&config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn mcp_sync_keeps_comments_and_key_order_in_opencode_json() {
        let _home = crate::test_support::TestHome::new();
        let path = get_opencode_config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let original = r#"{
  "$schema": "https://opencode.ai/config.json",
  // my favourite model
  "model": "anthropic/claude-sonnet-4",
  "mcp": {
    "existing": { "type": "local", "command": ["node", "a.js"] }
  },
  /* keep this block comment */
  "theme": "opencode"
}
"#;
        std::fs::write(&path, original).unwrap();

        set_mcp_server(
            "fetch",
            json!({ "type": "local", "command": ["uvx", "mcp-server-fetch"] }),
        )
        .expect("sync MCP server into opencode.json");

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("// my favourite model"), "{text}");
        assert!(text.contains("/* keep this block comment */"), "{text}");
        let schema = text.find("\"$schema\"").unwrap();
        let model = text.find("\"model\"").unwrap();
        let mcp = text.find("\"mcp\"").unwrap();
        let theme = text.find("\"theme\"").unwrap();
        assert!(schema < model && model < mcp && mcp < theme, "{text}");

        let servers = get_mcp_servers().unwrap();
        assert!(servers.contains_key("existing"));
        assert_eq!(servers["fetch"]["command"][0], "uvx");

        remove_mcp_server("fetch").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("// my favourite model"), "{text}");
        assert!(!get_mcp_servers().unwrap().contains_key("fetch"));
    }

    #[cfg(unix)]
    #[test]
    #[serial_test::serial]
    fn provider_write_produces_owner_only_file() {
        use std::os::unix::fs::PermissionsExt;
        let _home = crate::test_support::TestHome::new();
        let path = get_opencode_config_path();
        set_provider(
            "p1",
            serde_json::json!({ "npm": "@ai-sdk/openai-compatible", "options": { "apiKey": "sk-secret" } }),
        )
        .unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        set_provider(
            "p2",
            serde_json::json!({ "options": { "apiKey": "sk-other" } }),
        )
        .unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
