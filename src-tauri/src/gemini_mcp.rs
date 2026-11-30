use serde_json::{Map, Value};

use crate::error::AppError;
use crate::gemini_config::{
    get_gemini_settings_path, parse_gemini_settings, read_gemini_settings_source,
    render_gemini_settings,
};

/// Parses `settings.json` the way Gemini CLI accepts it (JSON with comments).
/// A file that does not parse is an error (`gemini.settings.invalid`), never
/// silently replaced (CCS-411 / CCS-611).
fn parse_root(source: Option<&str>) -> Result<Value, AppError> {
    match source {
        Some(text) => parse_gemini_settings(text),
        None => Ok(Value::Object(Map::new())),
    }
}

/// 读取 Gemini settings.json 中的 mcpServers 映射
///
/// 执行反向格式转换以保持与统一 MCP 结构的兼容性：
/// - httpUrl → url + type: "http"
/// - 仅有 url 字段 → 补齐 type: "sse"（Gemini 以字段名推断传输类型）
/// - 仅有 command 字段 → 补齐 type: "stdio"
pub fn read_mcp_servers_map() -> Result<std::collections::HashMap<String, Value>, AppError> {
    let Some(source) = read_gemini_settings_source()? else {
        return Ok(std::collections::HashMap::new());
    };

    let root = parse_root(Some(&source))?;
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

/// 将给定的启用 MCP 服务器映射写入到 Gemini settings.json 的 mcpServers 字段
/// 仅覆盖 mcpServers，其他字段保持不变
pub fn set_mcp_servers_map(
    servers: &std::collections::HashMap<String, Value>,
) -> Result<(), AppError> {
    // 构建 mcpServers 对象：移除 UI 辅助字段（enabled/source），仅保留实际 MCP 规范
    let mut out: Map<String, Value> = Map::new();
    for (id, spec) in servers.iter() {
        let mut obj = if let Some(map) = spec.as_object() {
            map.clone()
        } else {
            return Err(AppError::coded(
                "mcp.spec_not_object",
                format!("MCP 服务器 '{id}' 不是对象"),
            ));
        };

        // 提取 server 字段（如果存在）
        if let Some(server_val) = obj.remove("server") {
            let server_obj = server_val.as_object().cloned().ok_or_else(|| {
                AppError::coded(
                    "mcp.entry_invalid",
                    format!("MCP 服务器 '{id}' server 字段不是对象"),
                )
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
        obj.remove("type");
        obj.remove("enabled");
        obj.remove("source");
        obj.remove("id");
        obj.remove("name");
        obj.remove("description");
        obj.remove("tags");
        obj.remove("homepage");
        obj.remove("docs");

        // Timeout 转换：Claude/Codex 使用 startup_timeout_sec/tool_timeout_sec
        // Gemini CLI 只支持 timeout（单位 ms）
        // 默认值：startup=10s, tool=60s
        const DEFAULT_STARTUP_MS: u64 = 10_000;
        const DEFAULT_TOOL_MS: u64 = 60_000;

        let extract_timeout =
            |obj: &mut Map<String, Value>, key: &str, multiplier: u64| -> Option<u64> {
                obj.remove(key).and_then(|val| {
                    val.as_u64()
                        .map(|n| n * multiplier)
                        .or_else(|| val.as_f64().map(|f| (f * multiplier as f64) as u64))
                })
            };

        // 分别收集 startup 和 tool timeout，未设置时使用默认值
        let startup_ms = extract_timeout(&mut obj, "startup_timeout_sec", 1000)
            .or_else(|| extract_timeout(&mut obj, "startup_timeout_ms", 1))
            .unwrap_or(DEFAULT_STARTUP_MS);
        let tool_ms = extract_timeout(&mut obj, "tool_timeout_sec", 1000)
            .or_else(|| extract_timeout(&mut obj, "tool_timeout_ms", 1))
            .unwrap_or(DEFAULT_TOOL_MS);

        // 取最大值作为 Gemini timeout
        let final_timeout = startup_ms.max(tool_ms);
        obj.insert("timeout".to_string(), Value::Number(final_timeout.into()));

        out.insert(id.clone(), Value::Object(obj));
    }

    // Through shared_file: Gemini CLI rewrites this file too, so a change it
    // makes between our read and our write is re-read and merged (CCS-611).
    // Comments, key order and untouched values survive (JSONC round-trip).
    let path = get_gemini_settings_path();
    let servers = Value::Object(out);
    crate::shared_file::update_text_file(&path, |current| {
        let mut root = parse_root(current)?;
        let obj = root
            .as_object_mut()
            .ok_or_else(|| AppError::Config("~/.gemini/settings.json 根必须是对象".into()))?;
        if current.is_some() && obj.get("mcpServers") == Some(&servers) {
            return Ok(None);
        }
        obj.insert("mcpServers".into(), servers.clone());
        render_gemini_settings(current, &root).map(Some)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use serial_test::serial;
    use std::collections::HashMap;
    use std::fs;

    struct TestHome(#[allow(dead_code)] tempfile::TempDir);
    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            fs::create_dir_all(dir.path().join(".gemini")).unwrap();
            Self(dir)
        }
    }
    impl Drop for TestHome {
        fn drop(&mut self) {
            std::env::remove_var("CC_SWITCH_TEST_HOME");
        }
    }

    fn one_server() -> HashMap<String, Value> {
        HashMap::from([(
            "fs".to_string(),
            json!({"type": "stdio", "command": "npx", "args": ["fs"]}),
        )])
    }

    #[test]
    #[serial]
    fn commented_settings_are_read_and_comments_survive_a_write() {
        let _home = TestHome::new();
        let path = get_gemini_settings_path();
        let source = "{\n  // my theme\n  \"ui\": { \"theme\": \"dark\" },\n  /* servers */\n  \"mcpServers\": {\n    \"old\": { \"command\": \"x\" }, // trailing\n  },\n}\n";
        fs::write(&path, source).unwrap();

        let servers = read_mcp_servers_map().expect("JSONC must be readable");
        assert_eq!(servers["old"]["type"], "stdio");

        set_mcp_servers_map(&one_server()).unwrap();
        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("// my theme"), "{written}");
        let value = crate::json5_doc::parse_value(&written).unwrap();
        assert_eq!(value["ui"]["theme"], "dark");
        assert_eq!(value["mcpServers"]["fs"]["command"], "npx");
        assert!(value["mcpServers"].get("old").is_none());
    }

    #[test]
    #[serial]
    fn unparseable_settings_are_refused_not_replaced() {
        let _home = TestHome::new();
        let path = get_gemini_settings_path();
        fs::write(&path, "{ \"mcpServers\": ").unwrap();
        let err = set_mcp_servers_map(&one_server()).unwrap_err();
        assert!(err.to_string().contains("gemini.settings.invalid"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ \"mcpServers\": ");
        assert!(read_mcp_servers_map().is_err());
    }

    #[test]
    #[serial]
    fn concurrent_gemini_cli_edit_is_merged() {
        let _home = TestHome::new();
        let path = get_gemini_settings_path();
        fs::write(&path, "{ \"ui\": { \"theme\": \"dark\" } }\n").unwrap();
        let _hook = crate::shared_file::test_hooks::set_before_commit(
            crate::shared_file::test_hooks::rewrite_once(
                "{ \"ui\": { \"theme\": \"light\" }, \"general\": { \"vimMode\": true } }\n"
                    .to_string(),
            ),
        );
        set_mcp_servers_map(&one_server()).unwrap();
        let value = crate::json5_doc::parse_value(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value["ui"]["theme"], "light", "concurrent edit kept");
        assert_eq!(value["general"]["vimMode"], true, "concurrent edit kept");
        assert_eq!(value["mcpServers"]["fs"]["command"], "npx");
    }
}
