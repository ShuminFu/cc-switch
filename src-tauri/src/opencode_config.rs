use crate::config::atomic_write;
use crate::error::AppError;
use crate::json5_doc::{parse_value, rewrite_preserving, KeyStyle};
use crate::provider::OpenCodeProviderConfig;
use crate::settings::get_opencode_override_dir;
use indexmap::IndexMap;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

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

/// `opencode.jsonc` when present (preferred, CCS-518), else `opencode.json`.
pub fn get_opencode_config_path() -> PathBuf {
    let dir = get_opencode_dir();
    let jsonc = dir.join("opencode.jsonc");
    if jsonc.exists() {
        return jsonc;
    }
    dir.join("opencode.json")
}

fn opencode_write_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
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

fn default_opencode_config() -> Value {
    json!({
        "$schema": "https://opencode.ai/config.json"
    })
}

fn parse_opencode_source(path: &std::path::Path, content: &str) -> Result<Value, AppError> {
    parse_value(content).map_err(|e| {
        AppError::Config(format!(
            "Failed to parse OpenCode config: {}: {e}",
            path.display()
        ))
    })
}

pub fn read_opencode_config() -> Result<Value, AppError> {
    let path = get_opencode_config_path();

    if !path.exists() {
        return Ok(default_opencode_config());
    }

    let content = std::fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?;
    parse_opencode_source(&path, &content)
}

/// Read-modify-write of the OpenCode config that keeps comments, key order
/// and untouched formatting (CCS-518): `mutate` edits the parsed value, and
/// only the difference is applied to the source text. The file must not have
/// changed on disk in between; the rewritten text is re-parsed before it is
/// written.
pub fn modify_opencode_config(
    mutate: impl FnOnce(&mut Value) -> Result<(), AppError>,
) -> Result<(), AppError> {
    let _guard = opencode_write_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let path = get_opencode_config_path();
    let original = if path.exists() {
        Some(std::fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?)
    } else {
        None
    };
    let current = match &original {
        Some(source) => parse_opencode_source(&path, source)?,
        None => default_opencode_config(),
    };
    let mut next = current.clone();
    mutate(&mut next)?;
    if next == current && original.is_some() {
        return Ok(());
    }

    let output = match &original {
        Some(source) => rewrite_preserving(source, &next, KeyStyle::Quoted)?,
        None => {
            let mut text = serde_json::to_string_pretty(&next)
                .map_err(|e| AppError::JsonSerialize { source: e })?;
            text.push('\n');
            text
        }
    };

    let on_disk = if path.exists() {
        Some(std::fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?)
    } else {
        None
    };
    if on_disk != original {
        return Err(AppError::Config(
            "OpenCode config changed on disk. Please reload and try again.".to_string(),
        ));
    }
    atomic_write(&path, output.as_bytes())?;

    log::debug!("OpenCode config written to {path:?}");
    Ok(())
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
    modify_opencode_config(|full_config| {
        if full_config.get("provider").is_none() {
            full_config["provider"] = json!({});
        }

        if let Some(providers) = full_config
            .get_mut("provider")
            .and_then(|v| v.as_object_mut())
        {
            providers.insert(id.to_string(), config);
        }
        Ok(())
    })
}

pub fn remove_provider(id: &str) -> Result<(), AppError> {
    modify_opencode_config(|config| {
        if let Some(providers) = config.get_mut("provider").and_then(|v| v.as_object_mut()) {
            providers.remove(id);
        }
        Ok(())
    })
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

pub fn get_mcp_servers() -> Result<Map<String, Value>, AppError> {
    let config = read_opencode_config()?;
    Ok(config
        .get("mcp")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default())
}

pub fn set_mcp_server(id: &str, config: Value) -> Result<(), AppError> {
    modify_opencode_config(|full_config| {
        if full_config.get("mcp").is_none() {
            full_config["mcp"] = json!({});
        }

        if let Some(mcp) = full_config.get_mut("mcp").and_then(|v| v.as_object_mut()) {
            mcp.insert(id.to_string(), config);
        }
        Ok(())
    })
}

pub fn remove_mcp_server(id: &str) -> Result<(), AppError> {
    modify_opencode_config(|config| {
        if let Some(mcp) = config.get_mut("mcp").and_then(|v| v.as_object_mut()) {
            mcp.remove(id);
        }
        Ok(())
    })
}

pub fn add_plugin(plugin_name: &str) -> Result<(), AppError> {
    modify_opencode_config(|config| {
        let normalized_plugin_name = canonicalize_plugin_name(plugin_name);

        let plugins = config.get_mut("plugin").and_then(|v| v.as_array_mut());

        match plugins {
            Some(arr) => {
                // Mutual exclusion: standard OMO and OMO Slim cannot coexist as plugins
                if matches_any_plugin_prefix(&normalized_plugin_name, &STANDARD_OMO_PLUGIN_PREFIXES)
                {
                    arr.retain(|v| {
                        v.as_str()
                            .map(|s| {
                                !matches_any_plugin_prefix(s, &STANDARD_OMO_PLUGIN_PREFIXES)
                                    && !matches_any_plugin_prefix(s, &SLIM_OMO_PLUGIN_PREFIXES)
                            })
                            .unwrap_or(true)
                    });
                } else if matches_any_plugin_prefix(
                    &normalized_plugin_name,
                    &SLIM_OMO_PLUGIN_PREFIXES,
                ) {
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

        Ok(())
    })
}

pub fn remove_plugins_by_prefixes(prefixes: &[&str]) -> Result<(), AppError> {
    modify_opencode_config(|config| {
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

        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestHome(#[allow(dead_code)] tempfile::TempDir);
    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self(dir)
        }
    }
    impl Drop for TestHome {
        fn drop(&mut self) {
            std::env::remove_var("CC_SWITCH_TEST_HOME");
        }
    }

    #[test]
    fn plugin_prefix_matching_and_canonical_names() {
        assert!(matches_plugin_prefix("oh-my-opencode", "oh-my-opencode"));
        assert!(matches_plugin_prefix(
            "oh-my-opencode@1.2.3",
            "oh-my-opencode"
        ));
        assert!(!matches_plugin_prefix(
            "oh-my-opencode-slim",
            "oh-my-opencode"
        ));
        assert_eq!(
            canonicalize_plugin_name("oh-my-opencode@2"),
            "oh-my-openagent@2"
        );
        assert_eq!(
            canonicalize_plugin_name("oh-my-opencode-slim"),
            "oh-my-opencode-slim"
        );
    }

    #[test]
    #[serial_test::serial]
    fn provider_mcp_and_plugin_round_trip() {
        if get_opencode_override_dir().is_some() {
            return; // environment-specific override; not this test's concern
        }
        let _home = TestHome::new();
        // Missing file: default document.
        assert!(get_providers().unwrap().is_empty());

        set_provider(
            "p1",
            serde_json::json!({"npm": "@ai-sdk/openai-compatible"}),
        )
        .unwrap();
        set_mcp_server(
            "m1",
            serde_json::json!({"type": "local", "command": ["npx"]}),
        )
        .unwrap();
        add_plugin("oh-my-opencode@1").unwrap();
        // Standard and slim OMO are mutually exclusive.
        add_plugin("oh-my-opencode-slim").unwrap();
        let config = read_opencode_config().unwrap();
        assert_eq!(config["plugin"], serde_json::json!(["oh-my-opencode-slim"]));
        assert!(get_providers().unwrap().contains_key("p1"));
        assert!(get_mcp_servers().unwrap().contains_key("m1"));

        remove_provider("p1").unwrap();
        remove_mcp_server("m1").unwrap();
        remove_plugins_by_prefixes(&SLIM_OMO_PLUGIN_PREFIXES).unwrap();
        let config = read_opencode_config().unwrap();
        assert!(config.get("plugin").is_none());
        assert!(get_providers().unwrap().is_empty());
    }

    #[test]
    #[serial_test::serial]
    fn invalid_config_file_is_reported_not_overwritten() {
        if get_opencode_override_dir().is_some() {
            return;
        }
        let _home = TestHome::new();
        let path = get_opencode_config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ not: json5 ,,, }").unwrap();
        assert!(read_opencode_config().is_err());
        assert!(set_provider("p", serde_json::json!({})).is_err());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{ not: json5 ,,, }"
        );
        // JSON5 comments/trailing commas are accepted.
        std::fs::write(&path, "{ // c\n provider: { a: {}, }, }").unwrap();
        assert!(get_providers().unwrap().contains_key("a"));
    }

    // ---- CCS-518 -----------------------------------------------------------

    const COMMENTED_OPENCODE: &str = r#"{
  // OpenCode config kept in dotfiles
  "$schema": "https://opencode.ai/config.json",
  "theme": "tokyonight", /* user theme */
  "provider": {
    // my local model
    "local": {
      "npm": "@ai-sdk/openai-compatible",
      "options": { "baseURL": "http://localhost:11434/v1" }
    }
  },
  "plugin": ["opencode-notify"]
}
"#;

    #[test]
    #[serial_test::serial]
    fn provider_writes_keep_comments_and_key_order_golden() {
        if get_opencode_override_dir().is_some() {
            return;
        }
        let _home = TestHome::new();
        let path = get_opencode_config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, COMMENTED_OPENCODE).unwrap();

        set_provider(
            "cc",
            serde_json::json!({"npm": "@ai-sdk/anthropic", "options": {"apiKey": "sk"}}),
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            r#"{
  // OpenCode config kept in dotfiles
  "$schema": "https://opencode.ai/config.json",
  "theme": "tokyonight", /* user theme */
  "provider": {
    // my local model
    "local": {
      "npm": "@ai-sdk/openai-compatible",
      "options": { "baseURL": "http://localhost:11434/v1" }
    },
    "cc": {
      "npm": "@ai-sdk/anthropic",
      "options": {
        "apiKey": "sk"
      }
    }
  },
  "plugin": ["opencode-notify"]
}
"#
        );

        remove_provider("cc").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), COMMENTED_OPENCODE);
    }

    #[test]
    #[serial_test::serial]
    fn jsonc_is_detected_and_preferred() {
        if get_opencode_override_dir().is_some() {
            return;
        }
        let _home = TestHome::new();
        let dir = get_opencode_dir();
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(get_opencode_config_path(), dir.join("opencode.json"));

        std::fs::write(dir.join("opencode.json"), "{}").unwrap();
        let jsonc = dir.join("opencode.jsonc");
        std::fs::write(&jsonc, "{\n  // jsonc wins\n  \"provider\": {}\n}\n").unwrap();
        assert_eq!(get_opencode_config_path(), jsonc);

        set_mcp_server("m", serde_json::json!({"type": "local", "command": ["x"]})).unwrap();
        let written = std::fs::read_to_string(&jsonc).unwrap();
        assert!(written.contains("// jsonc wins"), "{written}");
        assert!(get_mcp_servers().unwrap().contains_key("m"));
        assert_eq!(
            std::fs::read_to_string(dir.join("opencode.json")).unwrap(),
            "{}",
            "opencode.json is left alone when .jsonc is present"
        );
    }
}
