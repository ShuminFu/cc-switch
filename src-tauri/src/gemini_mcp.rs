use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::atomic_write;
use crate::error::AppError;
use crate::gemini_config::{
    backup_gemini_settings, get_gemini_settings_path, parse_gemini_settings_lenient,
};

/// 获取 Gemini MCP 配置文件路径（~/.gemini/settings.json）
fn user_config_path() -> PathBuf {
    get_gemini_settings_path()
}

/// 宽松读取 settings.json（容忍 JSON5 注释与尾逗号），不做任何备份或写入
///
/// 返回根对象与是否按 JSON5 解析；文件不存在时返回空对象。
fn read_settings(path: &Path) -> Result<(Map<String, Value>, bool), AppError> {
    match fs::read_to_string(path) {
        Ok(content) => parse_gemini_settings_lenient(path, &content),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((Map::new(), false)),
        Err(e) => Err(AppError::io(path, e)),
    }
}

fn write_json_value(path: &Path, value: &Value) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let json =
        serde_json::to_string_pretty(value).map_err(|e| AppError::JsonSerialize { source: e })?;
    atomic_write(path, json.as_bytes())
}

/// 读取 Gemini settings.json 中的 mcpServers 映射（保持文件中的顺序）
///
/// 执行反向格式转换以保持与统一 MCP 结构的兼容性：
/// - httpUrl → url + type: "http"
/// - 仅有 url 字段 → 补齐 type: "sse"（Gemini 以字段名推断传输类型）
/// - 仅有 command 字段 → 补齐 type: "stdio"
pub fn read_mcp_servers_map() -> Result<Map<String, Value>, AppError> {
    let (mut root, _) = read_settings(&user_config_path())?;
    let mut servers = match root.shift_remove("mcpServers") {
        Some(Value::Object(servers)) => servers,
        _ => Map::new(),
    };

    // 反向格式转换：Gemini 特有格式 → 统一 MCP 格式
    for (_, spec) in servers.iter_mut() {
        if let Some(obj) = spec.as_object_mut() {
            // httpUrl → url + type: "http"
            if let Some(http_url) = obj.shift_remove("httpUrl") {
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

    if let Some(server_val) = obj.shift_remove("server") {
        obj = server_val.as_object().cloned().ok_or_else(|| {
            AppError::McpValidation(format!("MCP 服务器 '{id}' server 字段不是对象"))
        })?;
    }

    // Gemini 从字段名推断传输类型：HTTP 使用 "httpUrl"，SSE 使用 "url"
    if obj.get("type").and_then(|v| v.as_str()) == Some("http") {
        if let Some(url_value) = obj.shift_remove("url") {
            obj.insert("httpUrl".to_string(), url_value);
        }
    }

    // shift_remove 保留其余键的顺序（preserve_order 下 `remove` 是 swap_remove）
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
        obj.shift_remove(key);
    }

    let cross_app_ms = CROSS_APP_TIMEOUT_KEYS
        .iter()
        .filter_map(|(key, ms_per_unit)| {
            obj.shift_remove(*key)
                .and_then(|val| timeout_to_ms(&val, *ms_per_unit))
        })
        .max();

    let has_native_timeout = obj.get("timeout").is_some_and(Value::is_number);
    if let Some(ms) = cross_app_ms.filter(|_| !has_native_timeout) {
        obj.insert("timeout".to_string(), Value::Number(ms.into()));
    }

    Ok(Value::Object(obj))
}

/// 在 Gemini settings.json 的 mcpServers 中原地写入/删除 MCP 服务器，返回是否写了文件
///
/// - 只改动 `upserts` / `removals` 中的 id：已有条目保持原位置，新条目追加到末尾，
///   其他条目（包括用户手写的）与其余字段原样保留
/// - 结果与原内容结构相同时不写文件；文件不存在时的纯删除不会创建文件
/// - settings.json 含注释/尾逗号（JSON5）时照常读取；只有真正写入前才备份原文件
pub fn apply_mcp_server_changes(
    upserts: &[(&str, &Value)],
    removals: &[&str],
) -> Result<bool, AppError> {
    let path = user_config_path();
    let converted = upserts
        .iter()
        .map(|(id, spec)| Ok((*id, to_gemini_spec(id, spec)?)))
        .collect::<Result<Vec<_>, AppError>>()?;

    let (original, was_json5) = read_settings(&path)?;
    let mut root = original.clone();

    if !converted.is_empty() && !root.get("mcpServers").is_some_and(Value::is_object) {
        root.insert("mcpServers".into(), Value::Object(Map::new()));
    }
    if let Some(servers) = root.get_mut("mcpServers").and_then(Value::as_object_mut) {
        for (id, spec) in converted {
            servers.insert(id.to_string(), spec);
        }
        for id in removals {
            servers.shift_remove(*id);
        }
    }

    if root == original {
        return Ok(false);
    }

    if was_json5 {
        let backup = backup_gemini_settings(&path)?;
        log::warn!(
            "Gemini settings.json 不是严格 JSON；重写后注释将丢失，原文件已备份到 {}",
            backup.display()
        );
    }
    write_json_value(&path, &Value::Object(root))?;
    Ok(true)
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

    #[test]
    fn helper_field_strip_keeps_inner_key_order() {
        let out = convert(json!({
            "command": "x",
            "enabled": true,
            "args": ["a"],
            "type": "stdio",
            "env": { "B": "1", "A": "2" },
            "cwd": "/tmp"
        }));
        assert_eq!(keys(&out), vec!["command", "args", "env", "cwd"]);
        assert_eq!(keys(&out["env"]), vec!["B", "A"]);
    }

    /// 将 CC_SWITCH_TEST_HOME 指向临时目录；析构时恢复设置与原环境变量
    struct TestHome {
        dir: tempfile::TempDir,
        original: Option<std::ffi::OsString>,
    }

    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let original = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            crate::settings::reload_settings().expect("reload settings");
            fs::create_dir_all(dir.path().join(".gemini")).expect("create .gemini dir");
            Self { dir, original }
        }

        fn settings_path(&self) -> PathBuf {
            let path = self.dir.path().join(".gemini").join("settings.json");
            assert_eq!(user_config_path(), path);
            path
        }

        fn write(&self, content: &str) -> PathBuf {
            let path = self.settings_path();
            fs::write(&path, content).expect("seed settings.json");
            path
        }

        fn backups(&self) -> Vec<PathBuf> {
            fs::read_dir(self.dir.path().join(".gemini"))
                .expect("read .gemini dir")
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with("settings.json.bak-"))
                })
                .collect()
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            let _ = crate::settings::update_settings(crate::settings::AppSettings::default());
            match self.original.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn read_value(path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).expect("read file")).expect("parse")
    }

    fn keys(value: &Value) -> Vec<&str> {
        value
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect()
    }

    /// 文件内容与 inode：atomic_write 总是 rename 一个新 inode 进来，inode 不变即未写入
    fn snapshot(path: &Path) -> (Vec<u8>, Option<u64>) {
        #[cfg(unix)]
        let ino = {
            use std::os::unix::fs::MetadataExt;
            Some(fs::metadata(path).expect("metadata").ino())
        };
        #[cfg(not(unix))]
        let ino = None;
        (fs::read(path).expect("read file"), ino)
    }

    const ZAM: &str = r#"{
  "theme": "dark",
  "mcpServers": {
    "z": { "command": "z-cmd", "args": ["1"], "env": { "K": "v" } },
    "a": { "httpUrl": "https://a.example.com" },
    "m": { "command": "m-cmd" }
  },
  "security": {}
}"#;

    #[test]
    #[serial_test::serial]
    fn upsert_and_remove_keep_mcp_servers_order() {
        let home = TestHome::new();
        let path = home.write(ZAM);

        let new_spec = json!({ "type": "stdio", "command": "new-cmd" });
        assert!(apply_mcp_server_changes(&[("new", &new_spec)], &[]).unwrap());
        let written = read_value(&path);
        assert_eq!(keys(&written), vec!["theme", "mcpServers", "security"]);
        assert_eq!(keys(&written["mcpServers"]), vec!["z", "a", "m", "new"]);

        let a_updated = json!({ "type": "http", "url": "https://a2.example.com" });
        assert!(apply_mcp_server_changes(&[("a", &a_updated)], &[]).unwrap());
        let written = read_value(&path);
        assert_eq!(keys(&written["mcpServers"]), vec!["z", "a", "m", "new"]);
        assert_eq!(
            written["mcpServers"]["a"],
            json!({ "httpUrl": "https://a2.example.com" })
        );

        assert!(apply_mcp_server_changes(&[], &["a"]).unwrap());
        let written = read_value(&path);
        assert_eq!(keys(&written["mcpServers"]), vec!["z", "m", "new"]);
        assert_eq!(
            keys(&written["mcpServers"]["z"]),
            vec!["command", "args", "env"]
        );
        assert!(home.backups().is_empty());
    }

    #[test]
    #[serial_test::serial]
    fn unmanaged_entries_are_left_untouched() {
        let home = TestHome::new();
        let path = home.write(
            r#"{ "mcpServers": { "manual": { "command": "npx", "enabled": true, "description": "x", "tool_timeout_sec": 5 } } }"#,
        );

        let spec = json!({ "type": "sse", "url": "https://s.example.com" });
        assert!(apply_mcp_server_changes(&[("other", &spec)], &[]).unwrap());

        let written = read_value(&path);
        assert_eq!(
            written["mcpServers"]["manual"],
            json!({ "command": "npx", "enabled": true, "description": "x", "tool_timeout_sec": 5 })
        );
        assert_eq!(keys(&written["mcpServers"]), vec!["manual", "other"]);
    }

    #[test]
    #[serial_test::serial]
    fn noop_upsert_and_absent_removal_do_not_write() {
        let home = TestHome::new();
        let path = home.write(ZAM);
        let before = snapshot(&path);

        let m_same = json!({ "type": "stdio", "command": "m-cmd" });
        assert!(!apply_mcp_server_changes(&[("m", &m_same)], &[]).unwrap());
        assert_eq!(snapshot(&path), before);

        assert!(!apply_mcp_server_changes(&[], &["missing"]).unwrap());
        assert_eq!(snapshot(&path), before);
    }

    #[test]
    #[serial_test::serial]
    fn removal_without_settings_file_does_not_create_it() {
        let home = TestHome::new();
        let path = home.settings_path();

        assert!(!apply_mcp_server_changes(&[], &["missing"]).unwrap());
        assert!(!path.exists());
    }

    #[test]
    #[serial_test::serial]
    fn json5_settings_are_read_and_backed_up_only_on_write() {
        let home = TestHome::new();
        let original = r#"// my settings
{
  "theme": "dark", // inline
  "mcpServers": {
    "z": { "command": "z-cmd", },
    "a": { "httpUrl": "https://a.example.com" },
  },
}
"#;
        let path = home.write(original);

        let imported = read_mcp_servers_map().expect("json5 settings are readable");
        assert_eq!(imported.keys().collect::<Vec<_>>(), vec!["z", "a"]);
        assert_eq!(
            imported["a"],
            json!({ "url": "https://a.example.com", "type": "http" })
        );
        assert_eq!(
            imported["z"],
            json!({ "command": "z-cmd", "type": "stdio" })
        );

        let z_same = json!({ "type": "stdio", "command": "z-cmd" });
        assert!(!apply_mcp_server_changes(&[("z", &z_same)], &[]).unwrap());
        assert!(!apply_mcp_server_changes(&[], &["missing"]).unwrap());
        assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
        assert!(
            home.backups().is_empty(),
            "import and no-op syncs never back up"
        );

        let spec = json!({ "type": "stdio", "command": "new-cmd" });
        assert!(apply_mcp_server_changes(&[("new", &spec)], &[]).unwrap());
        let backups = home.backups();
        assert_eq!(backups.len(), 1, "a real write backs up once: {backups:?}");
        assert_eq!(fs::read(&backups[0]).unwrap(), original.as_bytes());

        let written = read_value(&path);
        assert_eq!(keys(&written), vec!["theme", "mcpServers"]);
        assert_eq!(keys(&written["mcpServers"]), vec!["z", "a", "new"]);
    }

    #[test]
    #[serial_test::serial]
    fn unparseable_or_non_object_settings_are_rejected_without_writing() {
        for original in ["{ not json", "[1, 2]"] {
            let home = TestHome::new();
            let path = home.write(original);

            let spec = json!({ "command": "x" });
            let err = apply_mcp_server_changes(&[("srv", &spec)], &[])
                .expect_err("invalid settings must error");
            assert!(
                matches!(
                    err,
                    AppError::Localized {
                        key: "gemini.settings.invalid",
                        ..
                    }
                ),
                "unexpected error for {original:?}: {err:?}"
            );
            assert!(read_mcp_servers_map().is_err());
            assert_eq!(fs::read(&path).unwrap(), original.as_bytes());
            assert!(home.backups().is_empty());
        }
    }
}
