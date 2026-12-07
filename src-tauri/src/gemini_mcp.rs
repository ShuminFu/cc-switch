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

/// Timeout keys of the unified MCP format that Gemini folds into `timeout`.
const UNIFIED_TIMEOUT_KEYS: &[&str] = &[
    "startup_timeout_sec",
    "startup_timeout_ms",
    "tool_timeout_sec",
    "tool_timeout_ms",
];

/// 将 CC Switch 管理的 MCP 规范转换为写入 Gemini settings.json 的条目：
/// - 展开 `server` 包装；
/// - `type: "http"` 的 `url` → `httpUrl`（SSE 保持 `url`），移除 `type` 与 UI 辅助字段；
/// - `startup_timeout_*`/`tool_timeout_*` 折算为 Gemini 的 `timeout`（毫秒，取较大值，
///   默认 startup=10s、tool=60s）。例外：只带显式 `timeout`、没有任何
///   `startup_timeout_*`/`tool_timeout_*` 的规范保留自己的 `timeout`。
///
/// 只用于 CC Switch 管理的条目；用户手写的条目从不经过这里。
pub fn to_live_entry(id: &str, spec: &Value) -> Result<Value, AppError> {
    let mut obj = spec
        .as_object()
        .cloned()
        .ok_or_else(|| AppError::McpValidation(format!("MCP 服务器 '{id}' 不是对象")))?;

    // 提取 server 字段（如果存在）
    if let Some(server_val) = obj.remove("server") {
        obj = server_val.as_object().cloned().ok_or_else(|| {
            AppError::McpValidation(format!("MCP 服务器 '{id}' server 字段不是对象"))
        })?;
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

    // 显式 timeout 且没有统一格式的超时字段：保留用户/规范给定的 timeout
    let has_unified_timeout = UNIFIED_TIMEOUT_KEYS
        .iter()
        .any(|key| obj.contains_key(*key));
    if obj.contains_key("timeout") && !has_unified_timeout {
        return Ok(Value::Object(obj));
    }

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

    // 构建 mcpServers 对象：移除 UI 辅助字段（enabled/source），仅保留实际 MCP 规范
    let mut out: Map<String, Value> = Map::new();
    for (id, spec) in servers.iter() {
        out.insert(id.clone(), to_live_entry(id, spec)?);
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
thread_local! {
    /// Test-only: real writes of Gemini `settings.json` by
    /// [`apply_mcp_changes`] on this thread.
    static WRITES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Test-only: how many times [`apply_mcp_changes`] wrote the file on this thread.
#[cfg(test)]
pub(crate) fn writes_for_test() -> usize {
    WRITES.with(std::cell::Cell::get)
}

/// 以一次读-改-写把一批 MCP 变更投影到 Gemini settings.json 的 `mcpServers`：
///
/// - `upserts`：CC Switch 管理的条目，经 [`to_live_entry`] 转换后仅在与文件中
///   的当前值不同时写入（已有键保持原位置，新键追加到末尾）；
/// - `removals`：仅移除文件中实际存在的 id（保持其余键的顺序）。
///
/// 未被管理的条目既不会被读取转换，也不会被改写（包括其 `timeout` 和非对象条目）。
/// 仅在确有变化时写文件；返回是否写入。空批次不读取文件（与逐条投影时一致：
/// 没有 MCP 服务器时，损坏的 settings.json 不会让投影失败）。
pub fn apply_mcp_changes(
    upserts: &[(String, Value)],
    removals: &[String],
) -> Result<bool, AppError> {
    if upserts.is_empty() && removals.is_empty() {
        return Ok(false);
    }
    let path = user_config_path();
    let mut root = read_json_value(&path)?;

    let root_obj = root
        .as_object_mut()
        .ok_or_else(|| AppError::Config("~/.gemini/settings.json 根必须是对象".into()))?;
    let mut changed = false;
    let servers_value = root_obj
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()));
    if !servers_value.is_object() {
        if upserts.is_empty() {
            // Nothing to remove from a non-object mcpServers.
            return Ok(false);
        }
        log::warn!("~/.gemini/settings.json 中的 mcpServers 不是对象，将被替换");
        *servers_value = Value::Object(Map::new());
        changed = true;
    }
    let Value::Object(servers) = servers_value else {
        unreachable!("mcpServers was just made an object");
    };

    for (id, spec) in upserts {
        let entry = to_live_entry(id, spec)?;
        if servers.get(id) != Some(&entry) {
            servers.insert(id.clone(), entry);
            changed = true;
        }
    }
    for id in removals {
        if servers.shift_remove(id).is_some() {
            changed = true;
        }
    }

    if !changed {
        return Ok(false);
    }
    write_json_value(&path, &root)?;
    #[cfg(test)]
    WRITES.with(|writes| writes.set(writes.get() + 1));
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use serial_test::serial;

    /// Points `CC_SWITCH_TEST_HOME` at a fresh temp dir; restores it on drop.
    /// Use with `#[serial]`.
    struct TestHome {
        _dir: tempfile::TempDir,
        old: Option<std::ffi::OsString>,
    }

    impl TestHome {
        fn new() -> Self {
            let old = std::env::var_os("CC_SWITCH_TEST_HOME");
            let dir = tempfile::tempdir().expect("create test home");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            fs::create_dir_all(dir.path().join(".gemini")).expect("create ~/.gemini");
            Self { _dir: dir, old }
        }

        fn seed(&self, value: &Value) {
            fs::write(
                user_config_path(),
                serde_json::to_string_pretty(value).expect("serialize seed"),
            )
            .expect("seed settings.json");
        }

        fn servers(&self) -> Value {
            let text = fs::read_to_string(user_config_path()).expect("read settings.json");
            let root: Value = serde_json::from_str(&text).expect("parse settings.json");
            root["mcpServers"].clone()
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            match self.old.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    #[test]
    #[serial]
    fn gemini_apply_changes_preserves_unmanaged_timeout() {
        let home = TestHome::new();
        home.seed(&json!({
            "theme": "dark",
            "mcpServers": { "user": { "command": "u", "timeout": 30000 } }
        }));

        let wrote = apply_mcp_changes(
            &[(
                "managed".to_string(),
                json!({ "type": "stdio", "command": "m" }),
            )],
            &[],
        )
        .unwrap();
        assert!(wrote);

        let servers = home.servers();
        assert_eq!(servers["user"], json!({ "command": "u", "timeout": 30000 }));
        assert_eq!(
            servers["managed"],
            json!({ "command": "m", "timeout": 60000 })
        );
    }

    #[test]
    #[serial]
    fn gemini_apply_changes_keeps_explicit_managed_timeout() {
        let home = TestHome::new();
        let spec = json!({ "type": "stdio", "command": "m", "timeout": 30000 });
        assert!(apply_mcp_changes(&[("managed".to_string(), spec.clone())], &[]).unwrap());
        assert_eq!(home.servers()["managed"]["timeout"], 30000);

        // Projecting again is a no-op (the post-transform value is unchanged).
        let writes = writes_for_test();
        assert!(!apply_mcp_changes(&[("managed".to_string(), spec)], &[]).unwrap());
        assert_eq!(writes_for_test(), writes);

        // A unified timeout key still wins over an explicit `timeout`.
        let mixed = json!({ "command": "m", "timeout": 30000, "tool_timeout_sec": 120 });
        assert_eq!(to_live_entry("m", &mixed).unwrap()["timeout"], 120_000);
    }

    #[test]
    #[serial]
    fn gemini_apply_changes_converts_managed_entry() {
        let home = TestHome::new();
        home.seed(&json!({ "mcpServers": { "stale": { "command": "s" } } }));

        let wrote = apply_mcp_changes(
            &[(
                "remote".to_string(),
                json!({
                    "type": "http",
                    "url": "https://example.com/mcp",
                    "startup_timeout_sec": 90,
                    "name": "Remote",
                    "enabled": true
                }),
            )],
            &["stale".to_string(), "absent".to_string()],
        )
        .unwrap();
        assert!(wrote);

        assert_eq!(
            home.servers(),
            json!({
                "remote": { "httpUrl": "https://example.com/mcp", "timeout": 90000 }
            })
        );
    }

    #[test]
    #[serial]
    fn gemini_apply_changes_ignores_unmanaged_non_object_entry() {
        let home = TestHome::new();
        home.seed(&json!({ "mcpServers": { "broken": 42 } }));
        assert!(apply_mcp_changes(
            &[("m".to_string(), json!({ "command": "m" }))],
            &["absent".to_string()]
        )
        .unwrap());
        let servers = home.servers();
        assert_eq!(servers["broken"], 42);
        assert_eq!(servers["m"], json!({ "command": "m", "timeout": 60000 }));
    }
}
