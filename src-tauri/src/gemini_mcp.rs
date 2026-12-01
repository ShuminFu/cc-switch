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
    crate::gemini_config::read_gemini_settings_value(path)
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

/// 将给定的启用 MCP 服务器映射写入到 Gemini settings.json 的 mcpServers 字段
/// 仅覆盖 mcpServers，其他字段保持不变
pub fn set_mcp_servers_map(
    servers: &std::collections::HashMap<String, Value>,
) -> Result<(), AppError> {
    let path = user_config_path();
    // FIX-22: comments / trailing commas are accepted (original kept as `.bak`)
    let mut root = crate::gemini_config::read_gemini_settings_for_update(&path)?;

    // 构建 mcpServers 对象：移除 UI 辅助字段（enabled/source），仅保留实际 MCP 规范
    let mut out: Map<String, Value> = Map::new();
    for (id, spec) in servers.iter() {
        let mut obj = if let Some(map) = spec.as_object() {
            map.clone()
        } else {
            return Err(AppError::McpValidation(crate::tr!(
                "mcp.serverNotObject",
                id
            )));
        };

        // 提取 server 字段（如果存在）
        if let Some(server_val) = obj.remove("server") {
            let server_obj = server_val.as_object().cloned().ok_or_else(|| {
                AppError::McpValidation(crate::tr!("mcp.serverFieldNotObject", id))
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

    {
        let obj = root
            .as_object_mut()
            .ok_or_else(|| AppError::Config(crate::tr!("mcp.geminiSettingsRootNotObject")))?;
        obj.insert("mcpServers".into(), Value::Object(out));
    }

    write_json_value(&path, &root)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    //! QA-06: Gemini settings.json MCP projection, happy and failure paths.
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    struct TestHome {
        _dir: tempfile::TempDir,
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
            crate::settings::reload_settings().expect("reload settings");
            Self { _dir: dir, saved }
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

    fn write_settings(text: &str) {
        let path = user_config_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        atomic_write(&path, text.as_bytes()).unwrap();
    }

    #[test]
    #[serial_test::serial]
    fn missing_settings_file_reads_as_no_servers() {
        let _home = TestHome::new();
        assert!(read_mcp_servers_map().unwrap().is_empty());
    }

    #[test]
    #[serial_test::serial]
    fn round_trip_converts_transport_fields_and_keeps_other_settings() {
        let _home = TestHome::new();
        write_settings(r#"{"theme":"dark","mcpServers":{"old":{"command":"x"}}}"#);

        let mut servers = HashMap::new();
        servers.insert(
            "web".to_string(),
            json!({"type":"http","url":"https://h/mcp","enabled":true,"name":"Web"}),
        );
        servers.insert(
            "local".to_string(),
            json!({"server":{"type":"stdio","command":"npx","args":["a"]},"startup_timeout_sec":30}),
        );
        set_mcp_servers_map(&servers).unwrap();

        let root: Value =
            serde_json::from_str(&fs::read_to_string(user_config_path()).unwrap()).unwrap();
        assert_eq!(root["theme"], "dark", "other settings are kept");
        let web = &root["mcpServers"]["web"];
        assert_eq!(web["httpUrl"], "https://h/mcp");
        assert!(web.get("url").is_none() && web.get("type").is_none());
        assert!(web.get("enabled").is_none() && web.get("name").is_none());
        assert_eq!(root["mcpServers"]["local"]["timeout"], 60_000);
        assert!(root["mcpServers"].get("old").is_none(), "map is replaced");

        let back = read_mcp_servers_map().unwrap();
        assert_eq!(back["web"]["type"], "http");
        assert_eq!(back["web"]["url"], "https://h/mcp");
        assert_eq!(back["local"]["type"], "stdio");
    }

    #[test]
    #[serial_test::serial]
    fn invalid_json_is_an_error_for_read_and_write_and_is_not_overwritten() {
        let _home = TestHome::new();
        write_settings("{ not json");
        assert!(matches!(
            read_mcp_servers_map().expect_err("invalid JSON"),
            AppError::Localized {
                key: "gemini.settingsUnparseable",
                ..
            }
        ));
        assert!(set_mcp_servers_map(&HashMap::new()).is_err());
        assert_eq!(
            fs::read_to_string(user_config_path()).unwrap(),
            "{ not json",
            "a file we cannot parse must be left untouched"
        );
    }

    /// FIX-22: comments / trailing commas never turn the file into `{}`.
    #[test]
    #[serial_test::serial]
    fn fix22_jsonc_settings_are_kept_on_every_write_path() {
        let _home = TestHome::new();
        let jsonc = "{\n  // my theme\n  \"theme\": \"dark\",\n  \"mcpServers\": {},\n}\n";

        write_settings(jsonc);
        assert!(read_mcp_servers_map().unwrap().is_empty());
        set_mcp_servers_map(&HashMap::new()).unwrap();
        let root: Value =
            serde_json::from_str(&fs::read_to_string(user_config_path()).unwrap()).unwrap();
        assert_eq!(root["theme"], "dark");
        let mut bak = user_config_path().into_os_string();
        bak.push(".bak");
        assert_eq!(fs::read_to_string(&bak).unwrap(), jsonc, "original kept");

        write_settings(jsonc);
        crate::gemini_config::write_packycode_settings().unwrap();
        let root: Value =
            serde_json::from_str(&fs::read_to_string(user_config_path()).unwrap()).unwrap();
        assert_eq!(root["theme"], "dark");
        assert_eq!(root["security"]["auth"]["selectedType"], "gemini-api-key");

        let provider = crate::provider::Provider::with_id(
            "g".into(),
            "G".into(),
            json!({"env": {"GEMINI_API_KEY": "k", "GOOGLE_GEMINI_BASE_URL": "https://x"},
                   "config": {"model": "m"}}),
            None,
        );
        write_settings(jsonc);
        crate::services::provider::ProviderService::write_gemini_live(&provider).unwrap();
        let root: Value =
            serde_json::from_str(&fs::read_to_string(user_config_path()).unwrap()).unwrap();
        assert_eq!(root["theme"], "dark");
        assert_eq!(root["model"], "m");
    }

    /// FIX-22: a file no parser accepts fails every write path and stays byte-identical.
    #[test]
    #[serial_test::serial]
    fn fix22_unparseable_settings_are_never_replaced() {
        let _home = TestHome::new();
        let broken = "{ \"theme\": \"dark\", oops";
        let provider = crate::provider::Provider::with_id(
            "g".into(),
            "G".into(),
            json!({"env": {"GEMINI_API_KEY": "k"}, "config": {"model": "m"}}),
            None,
        );
        let null_cfg = crate::provider::Provider::with_id(
            "g".into(),
            "G".into(),
            json!({"env": {"GEMINI_API_KEY": "k"}}),
            None,
        );
        write_settings(broken);
        assert!(crate::gemini_config::write_packycode_settings().is_err());
        assert!(crate::gemini_config::write_google_oauth_settings().is_err());
        assert!(crate::services::provider::ProviderService::write_gemini_live(&provider).is_err());
        assert!(crate::services::provider::ProviderService::write_gemini_live(&null_cfg).is_err());
        assert_eq!(fs::read_to_string(user_config_path()).unwrap(), broken);
    }

    #[test]
    #[serial_test::serial]
    fn non_object_root_and_non_object_servers_are_rejected() {
        let _home = TestHome::new();
        write_settings("[1,2]");
        let err = set_mcp_servers_map(&HashMap::new()).expect_err("array root");
        assert!(matches!(err, AppError::Config(_)), "{err:?}");
        assert_eq!(fs::read_to_string(user_config_path()).unwrap(), "[1,2]");

        write_settings("{}");
        let mut servers = HashMap::new();
        servers.insert("bad".to_string(), json!("not an object"));
        let err = set_mcp_servers_map(&servers).expect_err("string spec");
        assert!(matches!(err, AppError::McpValidation(_)), "{err:?}");

        let mut servers = HashMap::new();
        servers.insert("bad".to_string(), json!({"server": 5}));
        let err = set_mcp_servers_map(&servers).expect_err("non-object server field");
        assert!(matches!(err, AppError::McpValidation(_)), "{err:?}");
        assert_eq!(fs::read_to_string(user_config_path()).unwrap(), "{}");
    }
}
