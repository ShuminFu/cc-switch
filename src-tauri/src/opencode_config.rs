use crate::config::write_json_file;
use crate::error::AppError;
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
    let path = get_opencode_config_path();

    if !path.exists() {
        return Ok(json!({
            "$schema": "https://opencode.ai/config.json"
        }));
    }

    let content = std::fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?;
    json5::from_str(&content).map_err(|e| {
        AppError::Config(format!(
            "Failed to parse OpenCode config: {}: {e}",
            path.display()
        ))
    })
}

pub fn write_opencode_config(config: &Value) -> Result<(), AppError> {
    let path = get_opencode_config_path();
    write_json_file(&path, config)?;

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

pub fn get_mcp_servers() -> Result<Map<String, Value>, AppError> {
    let config = read_opencode_config()?;
    Ok(config
        .get("mcp")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default())
}

pub fn set_mcp_server(id: &str, config: Value) -> Result<(), AppError> {
    let mut full_config = read_opencode_config()?;

    if full_config.get("mcp").is_none() {
        full_config["mcp"] = json!({});
    }

    if let Some(mcp) = full_config.get_mut("mcp").and_then(|v| v.as_object_mut()) {
        mcp.insert(id.to_string(), config);
    }

    write_opencode_config(&full_config)
}

pub fn remove_mcp_server(id: &str) -> Result<(), AppError> {
    let mut config = read_opencode_config()?;

    if let Some(mcp) = config.get_mut("mcp").and_then(|v| v.as_object_mut()) {
        mcp.remove(id);
    }

    write_opencode_config(&config)
}

pub fn add_plugin(plugin_name: &str) -> Result<(), AppError> {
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

    /// Points HOME / USERPROFILE / CC_SWITCH_TEST_HOME at a temp dir.
    struct TestHome {
        dir: tempfile::TempDir,
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    }

    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut saved = Vec::new();
            for key in ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"] {
                saved.push((key, std::env::var_os(key)));
                std::env::set_var(key, dir.path());
            }
            Self { dir, saved }
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            for (key, value) in self.saved.drain(..) {
                match value {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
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
            canonicalize_plugin_name("oh-my-opencode"),
            "oh-my-openagent"
        );
        assert_eq!(
            canonicalize_plugin_name("oh-my-opencode@2.0.0"),
            "oh-my-openagent@2.0.0"
        );
        assert_eq!(
            canonicalize_plugin_name("oh-my-opencode-slim"),
            "oh-my-opencode-slim"
        );
    }

    #[test]
    #[serial_test::serial]
    fn missing_config_reads_as_schema_stub() {
        let _home = TestHome::new();
        let config = read_opencode_config().unwrap();
        assert_eq!(config["$schema"], "https://opencode.ai/config.json");
        assert!(get_providers().unwrap().is_empty());
        assert!(get_mcp_servers().unwrap().is_empty());
    }

    #[test]
    #[serial_test::serial]
    fn provider_and_mcp_round_trip_preserves_other_keys() {
        let home = TestHome::new();
        let path = get_opencode_config_path();
        assert!(path.starts_with(home.dir.path()));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        // JSON5: comments and trailing commas are accepted.
        std::fs::write(
            &path,
            "{\n  // user comment\n  \"theme\": \"dark\",\n  \"provider\": {\"keep\": {\"npm\": \"x\"},},\n}\n",
        )
        .unwrap();

        set_provider(
            "mine",
            json!({"npm": "@ai-sdk/openai-compatible", "options": {"baseURL": "https://h"}}),
        )
        .unwrap();
        set_mcp_server("fs", json!({"type": "local", "command": ["npx", "fs"]})).unwrap();
        let providers = get_providers().unwrap();
        assert!(providers.contains_key("keep"));
        assert_eq!(providers["mine"]["options"]["baseURL"], "https://h");
        assert_eq!(get_mcp_servers().unwrap()["fs"]["type"], "local");
        assert_eq!(read_opencode_config().unwrap()["theme"], "dark");

        remove_provider("mine").unwrap();
        remove_mcp_server("fs").unwrap();
        assert!(!get_providers().unwrap().contains_key("mine"));
        assert!(get_mcp_servers().unwrap().is_empty());
        assert_eq!(read_opencode_config().unwrap()["theme"], "dark");
    }

    #[test]
    #[serial_test::serial]
    fn invalid_config_is_an_error_not_overwritten() {
        let _home = TestHome::new();
        let path = get_opencode_config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ not json").unwrap();
        let err = read_opencode_config().unwrap_err();
        assert!(err.to_string().contains("Failed to parse OpenCode config"));
        assert!(set_provider("x", json!({})).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
    }

    #[test]
    #[serial_test::serial]
    fn typed_providers_skip_unparseable_entries() {
        let _home = TestHome::new();
        set_provider("bad", json!("not an object")).unwrap();
        set_provider(
            "good",
            json!({"npm": "@ai-sdk/openai-compatible", "options": {"baseURL": "https://h", "apiKey": "k"}, "models": {}}),
        )
        .unwrap();
        let typed = get_typed_providers().unwrap();
        assert!(typed.contains_key("good"));
        assert!(!typed.contains_key("bad"));
    }

    #[test]
    #[serial_test::serial]
    fn omo_plugins_are_mutually_exclusive() {
        let _home = TestHome::new();
        add_plugin("other-plugin").unwrap();
        add_plugin("oh-my-opencode@1.0.0").unwrap();
        let plugins = read_opencode_config().unwrap()["plugin"].clone();
        assert_eq!(plugins, json!(["other-plugin", "oh-my-openagent@1.0.0"]));

        // Slim replaces standard; adding twice does not duplicate.
        add_plugin("oh-my-opencode-slim").unwrap();
        add_plugin("oh-my-opencode-slim").unwrap();
        let plugins = read_opencode_config().unwrap()["plugin"].clone();
        assert_eq!(plugins, json!(["other-plugin", "oh-my-opencode-slim"]));

        remove_plugins_by_prefixes(&["other-plugin", "oh-my-opencode-slim"]).unwrap();
        assert!(read_opencode_config().unwrap().get("plugin").is_none());
    }

    #[test]
    #[serial_test::serial]
    fn db_path_honours_opencode_db_and_xdg_data_home() {
        let home = TestHome::new();
        let saved: Vec<_> = ["OPENCODE_DB", "XDG_DATA_HOME"]
            .iter()
            .map(|k| (*k, std::env::var_os(k)))
            .collect();
        std::env::remove_var("OPENCODE_DB");
        std::env::remove_var("XDG_DATA_HOME");
        assert_eq!(
            get_opencode_db_path(),
            home.dir.path().join(".local/share/opencode/opencode.db")
        );
        let xdg = home.dir.path().join("xdg");
        std::env::set_var("XDG_DATA_HOME", &xdg);
        assert_eq!(get_opencode_db_path(), xdg.join("opencode/opencode.db"));
        std::env::set_var("OPENCODE_DB", "custom.db");
        assert_eq!(get_opencode_db_path(), xdg.join("opencode/custom.db"));
        let abs = home.dir.path().join("abs.db");
        std::env::set_var("OPENCODE_DB", &abs);
        assert_eq!(get_opencode_db_path(), abs);
        std::env::set_var("OPENCODE_DB", "");
        assert_eq!(get_opencode_db_path(), xdg.join("opencode/opencode.db"));
        for (k, v) in saved {
            match v {
                Some(v) => std::env::set_var(k, v),
                None => std::env::remove_var(k),
            }
        }
    }
}
