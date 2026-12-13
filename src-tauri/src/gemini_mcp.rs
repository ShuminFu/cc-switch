use serde_json::{Map, Value};
use std::path::PathBuf;

use crate::error::AppError;
use crate::gemini_config::{get_gemini_settings_path, read_gemini_settings};
use crate::jsonc_document::JsoncDocument;

/// 获取 Gemini MCP 配置文件路径（~/.gemini/settings.json）
fn user_config_path() -> PathBuf {
    get_gemini_settings_path()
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

    let root = read_gemini_settings()?;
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

/// 将统一格式的 MCP 规范转换为 Gemini settings.json 中的条目。
fn to_gemini_entry(id: &str, spec: &Value) -> Result<Value, AppError> {
    let mut obj = if let Some(map) = spec.as_object() {
        map.clone()
    } else {
        return Err(AppError::McpValidation(format!(
            "MCP 服务器 '{id}' 不是对象"
        )));
    };

    // 提取 server 字段（如果存在）
    if let Some(server_val) = obj.remove("server") {
        let server_obj = server_val.as_object().cloned().ok_or_else(|| {
            AppError::McpValidation(format!("MCP 服务器 '{id}' server 字段不是对象"))
        })?;
        obj = server_obj;
    }

    // Gemini CLI 格式转换：
    // - Gemini 不使用 "type" 字段（从字段名推断传输类型）
    // - HTTP 使用 "httpUrl" 字段，SSE 使用 "url" 字段
    let transport_type = obj.get("type").and_then(|v| v.as_str());
    if transport_type == Some("http") {
        // HTTP streaming: 将 "url" 重命名为 "httpUrl"
        if let Some(url_value) = obj.remove("url") {
            obj.insert("httpUrl".to_string(), url_value);
        }
    }
    // SSE 保持 "url" 字段不变

    // 移除 UI 辅助字段和 type 字段（Gemini 不需要）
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

    // Timeout 转换：Claude/Codex 使用 startup_timeout_*/tool_timeout_*，
    // Gemini CLI 只支持 timeout（单位 ms）。只在规范里真的带了这些键时
    // 才推导 timeout；否则保留已有的 timeout，缺省时不写（不合成默认值，
    // 让 Gemini CLI 使用它自己的默认超时）。
    fn take_ms(obj: &mut Map<String, Value>, sec_key: &str, ms_key: &str) -> Option<u64> {
        let as_ms = |val: Value, multiplier: u64| {
            val.as_u64()
                .map(|n| n.saturating_mul(multiplier))
                .or_else(|| val.as_f64().map(|f| (f * multiplier as f64) as u64))
        };
        let from_sec = obj.remove(sec_key).and_then(|v| as_ms(v, 1000));
        let from_ms = obj.remove(ms_key).and_then(|v| as_ms(v, 1));
        from_sec.or(from_ms)
    }
    let startup_ms = take_ms(&mut obj, "startup_timeout_sec", "startup_timeout_ms");
    let tool_ms = take_ms(&mut obj, "tool_timeout_sec", "tool_timeout_ms");
    if let Some(final_timeout) = startup_ms.into_iter().chain(tool_ms).max() {
        // 取最大值作为 Gemini timeout
        obj.insert("timeout".to_string(), Value::Number(final_timeout.into()));
    }

    Ok(Value::Object(obj))
}

/// 将给定的启用 MCP 服务器映射写入到 Gemini settings.json 的 mcpServers 字段
/// 仅覆盖 mcpServers，其他字段保持不变
pub fn set_mcp_servers_map(
    servers: &std::collections::HashMap<String, Value>,
) -> Result<(), AppError> {
    // JSONC-aware: comments and unrelated keys in settings.json survive the sync,
    // and an unparsable file is reported instead of being overwritten.
    let mut doc = JsoncDocument::load(&user_config_path())?;

    let mut out: Map<String, Value> = Map::new();
    for (id, spec) in servers.iter() {
        out.insert(id.clone(), to_gemini_entry(id, spec)?);
    }

    doc.set_root_entry("mcpServers", &Value::Object(out))?;
    doc.save()?;
    Ok(())
}

/// 在 settings.json 的 mcpServers 中逐条编辑，其余条目原样保留（不做任何格式转换）。
fn edit_mcp_servers(edit: impl FnOnce(&mut Map<String, Value>)) -> Result<(), AppError> {
    let mut doc = JsoncDocument::load(&user_config_path())?;
    let mut servers = doc
        .root()
        .get("mcpServers")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    edit(&mut servers);
    doc.set_root_entry("mcpServers", &Value::Object(servers))?;
    doc.save()?;
    Ok(())
}

/// 写入（新增或替换）单个 MCP 服务器；其他服务器条目原样保留。
pub fn upsert_mcp_server(id: &str, spec: &Value) -> Result<(), AppError> {
    let entry = to_gemini_entry(id, spec)?;
    edit_mcp_servers(|servers| {
        servers.insert(id.to_string(), entry);
    })
}

/// 移除单个 MCP 服务器；其他服务器条目原样保留。文件中没有该条目时不写盘。
pub fn remove_mcp_server(id: &str) -> Result<(), AppError> {
    let path = user_config_path();
    if !path.exists() {
        return Ok(());
    }
    let present = JsoncDocument::load(&path)?
        .root()
        .get("mcpServers")
        .and_then(|v| v.as_object())
        .is_some_and(|m| m.contains_key(id));
    if !present {
        return Ok(());
    }
    edit_mcp_servers(|servers| {
        servers.remove(id);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    #[serial_test::serial]
    fn mcp_sync_keeps_comments_in_jsonc_settings() {
        let _home = crate::test_support::TestHome::new();
        let path = user_config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            "{\n  // my theme\n  \"ui\": { \"theme\": \"GitHub\" },\n  \"mcpServers\": {\n    \"old\": { \"command\": \"node\" }\n  }\n}\n",
        )
        .unwrap();

        let existing = read_mcp_servers_map().expect("JSONC settings are readable");
        assert_eq!(existing["old"]["type"], "stdio");

        let mut servers = HashMap::new();
        servers.insert(
            "fetch".to_string(),
            serde_json::json!({ "type": "stdio", "command": "uvx", "args": ["mcp-server-fetch"] }),
        );
        set_mcp_servers_map(&servers).expect("sync into JSONC settings");

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("// my theme"), "{text}");
        let value: Value = json5::from_str(&text).unwrap();
        assert_eq!(value["ui"]["theme"], "GitHub");
        assert_eq!(value["mcpServers"]["fetch"]["command"], "uvx");
        assert!(value["mcpServers"].get("old").is_none());
    }

    #[test]
    #[serial_test::serial]
    fn mcp_sync_refuses_to_overwrite_unparsable_settings() {
        let _home = crate::test_support::TestHome::new();
        let path = user_config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{ broken").unwrap();

        assert!(set_mcp_servers_map(&HashMap::new()).is_err());
        assert!(read_mcp_servers_map().is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ broken");
    }

    fn seed_settings(text: &str) -> std::path::PathBuf {
        let path = user_config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn read_raw_servers(path: &std::path::Path) -> Value {
        let text = std::fs::read_to_string(path).unwrap();
        json5::from_str::<Value>(&text).unwrap()["mcpServers"].clone()
    }

    #[test]
    #[serial_test::serial]
    fn syncing_or_removing_another_server_keeps_user_timeout() {
        let _home = crate::test_support::TestHome::new();
        let path = seed_settings(
            r#"{ "mcpServers": {
                "slow": { "command": "build-tool", "timeout": 300000, "trust": true },
                "gone": { "command": "x" }
            } }"#,
        );

        upsert_mcp_server(
            "fetch",
            &serde_json::json!({ "type": "stdio", "command": "uvx" }),
        )
        .unwrap();
        let servers = read_raw_servers(&path);
        assert_eq!(servers["slow"]["timeout"], 300000);
        assert_eq!(servers["slow"]["trust"], true);
        assert!(servers["slow"].get("type").is_none());

        remove_mcp_server("gone").unwrap();
        let servers = read_raw_servers(&path);
        assert_eq!(servers["slow"]["timeout"], 300000);
        assert!(servers.get("gone").is_none());
        assert!(servers.get("fetch").is_some());
    }

    #[test]
    #[serial_test::serial]
    fn spec_without_timeout_keys_is_written_without_timeout() {
        let _home = crate::test_support::TestHome::new();
        let path = seed_settings("{}");

        upsert_mcp_server(
            "fetch",
            &serde_json::json!({ "type": "stdio", "command": "uvx" }),
        )
        .unwrap();
        let mut map = HashMap::new();
        map.insert(
            "other".to_string(),
            serde_json::json!({ "type": "stdio", "command": "node" }),
        );
        set_mcp_servers_map(&map).unwrap();
        upsert_mcp_server(
            "fetch",
            &serde_json::json!({ "type": "stdio", "command": "uvx" }),
        )
        .unwrap();

        let servers = read_raw_servers(&path);
        assert!(servers["fetch"].get("timeout").is_none(), "{servers}");
        assert!(servers["other"].get("timeout").is_none(), "{servers}");
    }

    #[test]
    fn timeout_keys_are_converted_to_gemini_ms() {
        let entry = to_gemini_entry(
            "t",
            &serde_json::json!({ "type": "stdio", "command": "x", "tool_timeout_sec": 120 }),
        )
        .unwrap();
        assert_eq!(entry["timeout"], 120000);
        assert!(entry.get("tool_timeout_sec").is_none());

        let entry = to_gemini_entry(
            "t",
            &serde_json::json!({
                "command": "x",
                "startup_timeout_ms": 5000,
                "tool_timeout_sec": 2
            }),
        )
        .unwrap();
        assert_eq!(entry["timeout"], 5000);

        // An explicit Gemini timeout already in the spec is kept as is.
        let entry = to_gemini_entry(
            "t",
            &serde_json::json!({ "command": "x", "timeout": 300000 }),
        )
        .unwrap();
        assert_eq!(entry["timeout"], 300000);
    }

    #[test]
    #[serial_test::serial]
    fn http_and_sse_transports_map_to_http_url_and_url() {
        let _home = crate::test_support::TestHome::new();
        let path = seed_settings(
            r#"{ "mcpServers": {
                "streamable": { "httpUrl": "https://h/mcp" },
                "legacy": { "url": "https://s/sse" }
            } }"#,
        );

        let read = read_mcp_servers_map().unwrap();
        assert_eq!(read["streamable"]["type"], "http");
        assert_eq!(read["streamable"]["url"], "https://h/mcp");
        assert_eq!(read["legacy"]["type"], "sse");
        assert_eq!(read["legacy"]["url"], "https://s/sse");

        upsert_mcp_server(
            "remote_http",
            &serde_json::json!({ "type": "http", "url": "https://new/mcp" }),
        )
        .unwrap();
        upsert_mcp_server(
            "remote_sse",
            &serde_json::json!({ "type": "sse", "url": "https://new/sse" }),
        )
        .unwrap();
        let servers = read_raw_servers(&path);
        assert_eq!(servers["remote_http"]["httpUrl"], "https://new/mcp");
        assert!(servers["remote_http"].get("url").is_none());
        assert_eq!(servers["remote_sse"]["url"], "https://new/sse");
        assert!(servers["remote_sse"].get("httpUrl").is_none());
        // Untouched entries keep their original shape.
        assert_eq!(servers["streamable"]["httpUrl"], "https://h/mcp");
        assert!(servers["streamable"].get("type").is_none());
    }
}
