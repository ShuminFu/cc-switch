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
    // 遵循 XDG 规范：OpenCode 读取 $XDG_CONFIG_HOME/opencode（LIVE-14）
    if let Some(xdg) = crate::config::cli_dir_from_env("XDG_CONFIG_HOME") {
        return xdg.join("opencode");
    }

    crate::config::get_home_dir()
        .join(".config")
        .join("opencode")
}

/// OpenCode 配置文件路径：存在 `opencode.jsonc` 时优先使用它（LIVE-10），
/// 否则为 `opencode.json`（不会另外创建一份 .json）。
pub fn get_opencode_config_path() -> PathBuf {
    let dir = get_opencode_dir();
    let jsonc = dir.join("opencode.jsonc");
    if jsonc.exists() {
        return jsonc;
    }
    dir.join("opencode.json")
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

    // 已有文件：只替换发生变化的根级键，保留用户的注释与格式（LIVE-10）
    if let Ok(source) = std::fs::read_to_string(&path) {
        if let (Ok(current), Some(next)) = (json5::from_str::<Value>(&source), config.as_object()) {
            let changed: Vec<(&str, &Value)> = next
                .iter()
                .filter(|(k, v)| current.get(k.as_str()) != Some(*v))
                .map(|(k, v)| (k.as_str(), v))
                .collect();
            let removed_keys = current
                .as_object()
                .map(|cur| cur.keys().any(|k| !next.contains_key(k)))
                .unwrap_or(false);
            if changed.is_empty() && !removed_keys {
                return Ok(());
            }
            if !removed_keys {
                match crate::openclaw_config::rewrite_json5_root_sections(&source, &changed) {
                    Ok(text) if json5::from_str::<Value>(&text).ok().as_ref() == Some(config) => {
                        crate::config::write_text_file(&path, &text)?;
                        log::debug!("OpenCode config updated in place at {path:?}");
                        return Ok(());
                    }
                    Ok(_) => log::warn!("OpenCode 保留格式写入结果校验不一致，回退为整体写入"),
                    Err(e) => log::warn!("OpenCode 保留格式写入失败，回退为整体写入: {e}"),
                }
            }
        }
    }

    write_json_file(&path, config)?;
    log::debug!("OpenCode config written to {path:?}");
    Ok(())
}

/// 读取 OpenCode 配置文件原文；文件不存在时返回 `None`。
///
/// 代理接管（FEAT-09）按原文备份与恢复，释放接管后文件逐字节还原。
pub(crate) fn read_opencode_config_text() -> Result<Option<String>, AppError> {
    let path = get_opencode_config_path();
    if !path.exists() {
        return Ok(None);
    }
    std::fs::read_to_string(&path)
        .map(Some)
        .map_err(|e| AppError::io(&path, e))
}

/// 按原文写回 OpenCode 配置文件（不做任何格式处理）
pub(crate) fn write_opencode_config_text(text: &str) -> Result<(), AppError> {
    crate::config::write_live_file(&get_opencode_config_path(), text.as_bytes())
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
        let merged = match mcp.get(id) {
            Some(existing) => merge_opencode_mcp_entry(existing, config),
            None => config,
        };
        mcp.insert(id.to_string(), merged);
    }

    write_opencode_config(&full_config)
}

/// 对 `mcp` 段做一次读-改-写（MCP-09 批量投影）；段落无变化时不写文件。
pub fn update_mcp_servers(mutate: impl FnOnce(&mut Map<String, Value>)) -> Result<(), AppError> {
    let mut full_config = read_opencode_config()?;
    let mut mcp = full_config
        .get("mcp")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let before = mcp.clone();
    mutate(&mut mcp);
    if mcp == before && (full_config.get("mcp").is_some() || mcp.is_empty()) {
        return Ok(());
    }
    full_config["mcp"] = Value::Object(mcp);
    write_opencode_config(&full_config)
}

/// OpenCode 专有、CC Switch 统一结构不建模的字段：同步时保留用户在 OpenCode 中的设置（MCP-06）
const OPENCODE_MCP_PRESERVED_FIELDS: &[&str] = &["timeout", "oauth", "enabled"];

/// 合并：核心字段以 CC Switch 为准，OpenCode 专有字段（timeout、oauth、用户关闭的 enabled）保留现值
pub(crate) fn merge_opencode_mcp_entry(existing: &Value, mut incoming: Value) -> Value {
    if let (Some(existing_obj), Some(incoming_obj)) =
        (existing.as_object(), incoming.as_object_mut())
    {
        for field in OPENCODE_MCP_PRESERVED_FIELDS {
            if let Some(val) = existing_obj.get(*field) {
                incoming_obj.insert((*field).to_string(), val.clone());
            }
        }
    }
    incoming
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
mod mcp_merge_tests {
    use super::*;

    #[test]
    fn opencode_mcp_merge_keeps_opencode_only_fields() {
        let existing = json!({"type":"remote","url":"https://old","timeout":30000,"oauth":{"clientId":"x"},"enabled":false});
        let incoming = json!({"type":"remote","url":"https://new","enabled":true});
        let merged = merge_opencode_mcp_entry(&existing, incoming);
        assert_eq!(merged["url"], "https://new");
        assert_eq!(merged["timeout"], 30000);
        assert_eq!(merged["oauth"]["clientId"], "x");
        assert_eq!(merged["enabled"], false);
    }
}

#[cfg(test)]
mod jsonc_tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn commented_jsonc_keeps_comments_across_provider_add_and_remove() {
        let home = tempfile::tempdir().unwrap();
        let prev = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());

        let dir = get_opencode_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let jsonc = dir.join("opencode.jsonc");
        std::fs::write(
            &jsonc,
            "{\n  // my theme choice\n  \"theme\": \"dark\",\n  /* providers below */\n  \"provider\": {}\n}\n",
        )
        .unwrap();
        assert_eq!(get_opencode_config_path(), jsonc);

        set_provider(
            "demo",
            json!({"npm": "@ai-sdk/openai", "options": {"baseURL": "https://x"}}),
        )
        .unwrap();
        let text = std::fs::read_to_string(&jsonc).unwrap();
        assert!(text.contains("// my theme choice"), "{text}");
        assert!(text.contains("/* providers below */"), "{text}");
        assert!(text.contains("\"demo\""));

        remove_provider("demo").unwrap();
        let text = std::fs::read_to_string(&jsonc).unwrap();
        assert!(text.contains("// my theme choice"));
        assert!(!text.contains("\"demo\""));
        assert!(
            !dir.join("opencode.json").exists(),
            "no stray opencode.json"
        );

        match prev {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}
