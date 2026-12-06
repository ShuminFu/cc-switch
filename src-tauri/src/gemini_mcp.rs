use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::atomic_write;
use crate::error::AppError;
use crate::gemini_config::get_gemini_settings_path;

/// 获取 Gemini MCP 配置文件路径（~/.gemini/settings.json）
fn user_config_path() -> PathBuf {
    get_gemini_settings_path()
}

fn read_json_value(path: &Path) -> Result<Value, AppError> {
    if !path.exists() {
        return Ok(serde_json::json!({}));
    }
    let content = fs::read_to_string(path).map_err(|e| AppError::io(path, e))?;
    let value: Value = serde_json::from_str(&content).map_err(|e| AppError::json(path, e))?;
    Ok(value)
}

fn write_json_value(path: &Path, value: &Value) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let json =
        serde_json::to_string_pretty(value).map_err(|e| AppError::JsonSerialize { source: e })?;
    atomic_write(path, json.as_bytes())
}

/// 读取 Gemini settings.json 中的 mcpServers 映射
///
/// 执行反向格式转换以保持与统一 MCP 结构的兼容性：
/// - httpUrl → url + type: "http"
/// - 仅有 url 字段 → 补齐 type: "sse"（Gemini 以字段名推断传输类型）
/// - 仅有 command 字段 → 补齐 type: "stdio"
pub fn read_mcp_servers_map() -> Result<std::collections::HashMap<String, Value>, AppError> {
    let path = user_config_path();
    if !path.exists() {
        return Ok(std::collections::HashMap::new());
    }

    let root = read_json_value(&path)?;
    let mut servers: std::collections::HashMap<String, Value> = root
        .get("mcpServers")
        .and_then(|v| v.as_object())
        .map(|obj| obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
        .unwrap_or_default();

    // 反向格式转换：Gemini 特有格式 → 统一 MCP 格式
    for (_, spec) in servers.iter_mut() {
        if let Some(obj) = spec.as_object_mut() {
            // httpUrl → url + type: "http"
            if let Some(http_url) = obj.remove("httpUrl") {
                obj.insert("url".to_string(), http_url);
                obj.insert("type".to_string(), Value::String("http".to_string()));
            }

            // Gemini CLI 不使用 type 字段：这里补齐成统一结构，便于校验与导入
            if obj.get("type").is_none() {
                if obj.contains_key("command") {
                    obj.insert("type".to_string(), Value::String("stdio".to_string()));
                } else if obj.contains_key("url") {
                    obj.insert("type".to_string(), Value::String("sse".to_string()));
                }
            }
        }
    }

    Ok(servers)
}

/// Claude/Codex 风格的超时字段及其换算到毫秒的倍数。Gemini CLI 只认 `timeout`（ms）。
const CROSS_APP_TIMEOUT_KEYS: &[(&str, u64)] = &[
    ("startup_timeout_sec", 1000),
    ("startup_timeout_ms", 1),
    ("tool_timeout_sec", 1000),
    ("tool_timeout_ms", 1),
];

fn timeout_to_ms(val: &Value, ms_per_unit: u64) -> Option<u64> {
    if let Some(n) = val.as_u64() {
        return Some(n.saturating_mul(ms_per_unit));
    }
    val.as_f64()
        .filter(|f| f.is_finite() && *f >= 0.0)
        .map(|f| (f * ms_per_unit as f64).round() as u64)
}

/// 将单个统一格式 MCP 条目转换为 Gemini settings.json 中的条目
///
/// - 解包 `server` 字段（如果存在）
/// - `type: "http"` 的 `url` 重命名为 `httpUrl`；Gemini 不使用 `type` 字段
/// - 移除 UI 辅助字段
/// - 超时：始终移除 Claude/Codex 风格的超时字段；已有数值型 `timeout`（Gemini 原生）
///   时保持不变，否则取这些字段换算成毫秒后的最大值；都没有时不写 `timeout`，
///   交由 Gemini CLI 使用自身默认值
fn to_gemini_spec(id: &str, spec: &Value) -> Result<Value, AppError> {
    let mut obj = spec
        .as_object()
        .cloned()
        .ok_or_else(|| AppError::McpValidation(format!("MCP 服务器 '{id}' 不是对象")))?;

    if let Some(server_val) = obj.remove("server") {
        obj = server_val.as_object().cloned().ok_or_else(|| {
            AppError::McpValidation(format!("MCP 服务器 '{id}' server 字段不是对象"))
        })?;
    }

    // Gemini 从字段名推断传输类型：HTTP 使用 "httpUrl"，SSE 使用 "url"
    if obj.get("type").and_then(|v| v.as_str()) == Some("http") {
        if let Some(url_value) = obj.remove("url") {
            obj.insert("httpUrl".to_string(), url_value);
        }
    }

    for key in [
        "type",
        "enabled",
        "source",
        "id",
        "name",
        "description",
        "tags",
        "homepage",
        "docs",
    ] {
        obj.remove(key);
    }

    let cross_app_ms = CROSS_APP_TIMEOUT_KEYS
        .iter()
        .filter_map(|(key, ms_per_unit)| {
            obj.remove(*key)
                .and_then(|val| timeout_to_ms(&val, *ms_per_unit))
        })
        .max();

    let has_native_timeout = obj.get("timeout").is_some_and(Value::is_number);
    if let Some(ms) = cross_app_ms.filter(|_| !has_native_timeout) {
        obj.insert("timeout".to_string(), Value::Number(ms.into()));
    }

    Ok(Value::Object(obj))
}

/// 将给定的启用 MCP 服务器映射写入到 Gemini settings.json 的 mcpServers 字段
/// 仅覆盖 mcpServers，其他字段保持不变
pub fn set_mcp_servers_map(
    servers: &std::collections::HashMap<String, Value>,
) -> Result<(), AppError> {
    let path = user_config_path();
    let mut root = if path.exists() {
        read_json_value(&path)?
    } else {
        serde_json::json!({})
    };

    let mut out: Map<String, Value> = Map::new();
    for (id, spec) in servers.iter() {
        out.insert(id.clone(), to_gemini_spec(id, spec)?);
    }

    {
        let obj = root
            .as_object_mut()
            .ok_or_else(|| AppError::Config("~/.gemini/settings.json 根必须是对象".into()))?;
        obj.insert("mcpServers".into(), Value::Object(out));
    }

    write_json_value(&path, &root)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn convert(spec: Value) -> Value {
        to_gemini_spec("srv", &spec).expect("convert spec")
    }

    fn assert_no_cross_app_keys(out: &Value) {
        for (key, _) in CROSS_APP_TIMEOUT_KEYS {
            assert!(out.get(key).is_none(), "{key} should be removed: {out}");
        }
    }

    #[test]
    fn native_timeout_is_kept() {
        let out = convert(json!({ "command": "x", "timeout": 300000 }));
        assert_eq!(out, json!({ "command": "x", "timeout": 300000 }));
    }

    #[test]
    fn no_timeout_is_written_without_any_timeout_input() {
        let out = convert(json!({ "command": "x" }));
        assert_eq!(out, json!({ "command": "x" }));
    }

    #[test]
    fn tool_timeout_sec_converts_to_ms() {
        let out = convert(json!({ "command": "x", "tool_timeout_sec": 120 }));
        assert_eq!(out["timeout"], json!(120000));
        assert_no_cross_app_keys(&out);
    }

    #[test]
    fn sec_and_ms_variants_are_both_removed() {
        let out = convert(json!({
            "command": "x",
            "startup_timeout_sec": 5,
            "startup_timeout_ms": 9000
        }));
        assert_no_cross_app_keys(&out);
        assert_eq!(out["timeout"], json!(9000));
    }

    #[test]
    fn largest_cross_app_value_wins() {
        let out = convert(json!({
            "command": "x",
            "startup_timeout_sec": 30,
            "tool_timeout_ms": 45000
        }));
        assert_eq!(out["timeout"], json!(45000));
        assert_no_cross_app_keys(&out);
    }

    #[test]
    fn native_timeout_wins_over_cross_app_values() {
        let out = convert(json!({ "command": "x", "timeout": 5000, "tool_timeout_sec": 120 }));
        assert_eq!(out, json!({ "command": "x", "timeout": 5000 }));
    }

    #[test]
    fn fractional_seconds_are_supported() {
        let out = convert(json!({ "command": "x", "tool_timeout_sec": 1.5 }));
        assert_eq!(out["timeout"], json!(1500));
        assert_no_cross_app_keys(&out);
    }

    #[test]
    fn http_url_becomes_http_url_without_type() {
        let out = convert(json!({
            "type": "http",
            "url": "https://example.com/mcp",
            "headers": { "Authorization": "Bearer t" }
        }));
        assert_eq!(
            out,
            json!({
                "httpUrl": "https://example.com/mcp",
                "headers": { "Authorization": "Bearer t" }
            })
        );
    }

    #[test]
    fn sse_keeps_url_without_type() {
        let out = convert(json!({ "type": "sse", "url": "https://example.com/sse" }));
        assert_eq!(out, json!({ "url": "https://example.com/sse" }));
    }

    #[test]
    fn ui_fields_are_stripped_and_server_is_unwrapped() {
        let out = convert(json!({
            "id": "srv",
            "name": "Server",
            "description": "d",
            "homepage": "https://example.com",
            "docs": "https://example.com/docs",
            "tags": ["a"],
            "enabled": true,
            "source": "x",
            "server": { "type": "stdio", "command": "x", "args": ["--flag"] }
        }));
        assert_eq!(out, json!({ "command": "x", "args": ["--flag"] }));

        let out = convert(json!({
            "type": "stdio",
            "command": "x",
            "homepage": "https://example.com",
            "docs": "https://example.com/docs",
            "tags": ["a"]
        }));
        assert_eq!(out, json!({ "command": "x" }));
    }

    #[test]
    fn invalid_specs_are_rejected() {
        assert!(to_gemini_spec("srv", &json!("nope")).is_err());
        assert!(to_gemini_spec("srv", &json!({ "server": 1 })).is_err());
    }
}
