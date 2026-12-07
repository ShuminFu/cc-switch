use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{atomic_write, get_claude_mcp_path};
use crate::error::AppError;

/// 需要在 Windows 上用 cmd /c 包装的命令
/// 这些命令在 Windows 上实际是 .cmd 批处理文件，需要通过 cmd /c 来执行
#[cfg(windows)]
const WINDOWS_WRAP_COMMANDS: &[&str] = &["npx", "npm", "yarn", "pnpm", "node", "bun", "deno"];

/// Windows 平台：将 `npx args...` 转换为 `cmd /c npx args...`
/// 解决 Claude Code /doctor 报告的 "Windows requires 'cmd /c' wrapper to execute npx" 警告
#[cfg(windows)]
fn wrap_command_for_windows(obj: &mut Map<String, Value>) {
    // 只处理 stdio 类型（默认或显式）
    let server_type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("stdio");
    if server_type != "stdio" {
        return;
    }

    let Some(cmd) = obj.get("command").and_then(|v| v.as_str()) else {
        return;
    };

    // 已经是 cmd 的不重复包装
    if cmd.eq_ignore_ascii_case("cmd") || cmd.eq_ignore_ascii_case("cmd.exe") {
        return;
    }

    // 提取命令名（去掉 .cmd 后缀和路径）
    let cmd_name = Path::new(cmd)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(cmd);

    let needs_wrap = WINDOWS_WRAP_COMMANDS
        .iter()
        .any(|&c| cmd_name.eq_ignore_ascii_case(c));

    if !needs_wrap {
        return;
    }

    // 构建新的 args: ["/c", "原命令", ...原args]
    let original_args = obj
        .get("args")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut new_args = vec![Value::String("/c".into()), Value::String(cmd.into())];
    new_args.extend(original_args);

    obj.insert("command".into(), Value::String("cmd".into()));
    obj.insert("args".into(), Value::Array(new_args));
}

/// 非 Windows 平台无需处理
#[cfg(not(windows))]
fn wrap_command_for_windows(_obj: &mut Map<String, Value>) {
    // 非 Windows 平台不做任何处理
}

/// 检测路径是否为 WSL 网络路径（如 \\wsl$\Ubuntu\... 或 \\wsl.localhost\Ubuntu\...）
/// WSL 环境运行的是 Linux，不需要 cmd /c 包装
/// 注意：仅检测直接 UNC 路径，映射磁盘符（如 Z: -> \\wsl$\...）无法检测
#[cfg(windows)]
fn is_wsl_path(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    if let Some(Component::Prefix(prefix)) = path.components().next() {
        match prefix.kind() {
            Prefix::UNC(server, _) | Prefix::VerbatimUNC(server, _) => {
                let s = server.to_string_lossy();
                s.eq_ignore_ascii_case("wsl$") || s.eq_ignore_ascii_case("wsl.localhost")
            }
            _ => false,
        }
    } else {
        false
    }
}

#[cfg(not(windows))]
fn is_wsl_path(_path: &Path) -> bool {
    false
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpStatus {
    pub user_config_path: String,
    pub user_config_exists: bool,
    pub server_count: usize,
}

fn user_config_path() -> PathBuf {
    get_claude_mcp_path()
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

pub fn get_mcp_status() -> Result<McpStatus, AppError> {
    let path = user_config_path();
    let (exists, count) = if path.exists() {
        let v = read_json_value(&path)?;
        let servers = v.get("mcpServers").and_then(|x| x.as_object());
        (true, servers.map(|m| m.len()).unwrap_or(0))
    } else {
        (false, 0)
    };

    Ok(McpStatus {
        user_config_path: path.to_string_lossy().to_string(),
        user_config_exists: exists,
        server_count: count,
    })
}

pub fn read_mcp_json() -> Result<Option<String>, AppError> {
    let path = user_config_path();
    if !path.exists() {
        return Ok(None);
    }
    let content = fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?;
    Ok(Some(content))
}

/// 在 ~/.claude.json 根对象写入 hasCompletedOnboarding=true（用于跳过 Claude Code 初次安装确认）
/// 仅增量写入该字段，其他字段保持不变
pub fn set_has_completed_onboarding() -> Result<bool, AppError> {
    let path = user_config_path();
    let mut root = if path.exists() {
        read_json_value(&path)?
    } else {
        serde_json::json!({})
    };

    let obj = root
        .as_object_mut()
        .ok_or_else(|| AppError::Config("~/.claude.json 根必须是对象".into()))?;

    let already = obj
        .get("hasCompletedOnboarding")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if already {
        return Ok(false);
    }

    obj.insert("hasCompletedOnboarding".into(), Value::Bool(true));
    write_json_value(&path, &root)?;
    Ok(true)
}

/// 删除 ~/.claude.json 根对象的 hasCompletedOnboarding 字段（恢复 Claude Code 初次安装确认）
/// 仅增量删除该字段，其他字段保持不变
pub fn clear_has_completed_onboarding() -> Result<bool, AppError> {
    let path = user_config_path();
    if !path.exists() {
        return Ok(false);
    }

    let mut root = read_json_value(&path)?;
    let obj = root
        .as_object_mut()
        .ok_or_else(|| AppError::Config("~/.claude.json 根必须是对象".into()))?;

    let existed = obj.remove("hasCompletedOnboarding").is_some();
    if !existed {
        return Ok(false);
    }

    write_json_value(&path, &root)?;
    Ok(true)
}

pub fn upsert_mcp_server(id: &str, spec: Value) -> Result<bool, AppError> {
    if id.trim().is_empty() {
        return Err(AppError::InvalidInput("MCP 服务器 ID 不能为空".into()));
    }
    // 基础字段校验（尽量宽松）
    if !spec.is_object() {
        return Err(AppError::McpValidation(
            "MCP 服务器定义必须为 JSON 对象".into(),
        ));
    }
    let t_opt = spec.get("type").and_then(|x| x.as_str());
    let is_stdio = t_opt.map(|t| t == "stdio").unwrap_or(true); // 兼容缺省（按 stdio 处理）
    let is_http = t_opt.map(|t| t == "http").unwrap_or(false);
    let is_sse = t_opt.map(|t| t == "sse").unwrap_or(false);
    if !(is_stdio || is_http || is_sse) {
        return Err(AppError::McpValidation(
            "MCP 服务器 type 必须是 'stdio'、'http' 或 'sse'（或省略表示 stdio）".into(),
        ));
    }

    // stdio 类型必须有 command
    if is_stdio {
        let cmd = spec.get("command").and_then(|x| x.as_str()).unwrap_or("");
        if cmd.is_empty() {
            return Err(AppError::McpValidation(
                "stdio 类型的 MCP 服务器缺少 command 字段".into(),
            ));
        }
    }

    // http/sse 类型必须有 url
    if is_http || is_sse {
        let url = spec.get("url").and_then(|x| x.as_str()).unwrap_or("");
        if url.is_empty() {
            return Err(AppError::McpValidation(if is_http {
                "http 类型的 MCP 服务器缺少 url 字段".into()
            } else {
                "sse 类型的 MCP 服务器缺少 url 字段".into()
            }));
        }
    }

    let path = user_config_path();
    let mut root = if path.exists() {
        read_json_value(&path)?
    } else {
        serde_json::json!({})
    };

    // 确保 mcpServers 对象存在
    {
        let obj = root
            .as_object_mut()
            .ok_or_else(|| AppError::Config("mcp.json 根必须是对象".into()))?;
        if !obj.contains_key("mcpServers") {
            obj.insert("mcpServers".into(), serde_json::json!({}));
        }
    }

    let before = root.clone();
    if let Some(servers) = root.get_mut("mcpServers").and_then(|v| v.as_object_mut()) {
        servers.insert(id.to_string(), spec);
    }

    if before == root && path.exists() {
        return Ok(false);
    }

    write_json_value(&path, &root)?;
    Ok(true)
}

pub fn delete_mcp_server(id: &str) -> Result<bool, AppError> {
    if id.trim().is_empty() {
        return Err(AppError::InvalidInput("MCP 服务器 ID 不能为空".into()));
    }
    let path = user_config_path();
    if !path.exists() {
        return Ok(false);
    }
    let mut root = read_json_value(&path)?;
    let Some(servers) = root.get_mut("mcpServers").and_then(|v| v.as_object_mut()) else {
        return Ok(false);
    };
    let existed = servers.remove(id).is_some();
    if !existed {
        return Ok(false);
    }
    write_json_value(&path, &root)?;
    Ok(true)
}

pub fn validate_command_in_path(cmd: &str) -> Result<bool, AppError> {
    if cmd.trim().is_empty() {
        return Ok(false);
    }
    // 如果包含路径分隔符，直接判断是否存在可执行文件
    if cmd.contains('/') || cmd.contains('\\') {
        return Ok(Path::new(cmd).exists());
    }

    let path_var = env::var_os("PATH").unwrap_or_default();
    let paths = env::split_paths(&path_var);

    #[cfg(windows)]
    let exts: Vec<String> = env::var("PATHEXT")
        .unwrap_or(".COM;.EXE;.BAT;.CMD".into())
        .split(';')
        .map(|s| s.trim().to_uppercase())
        .collect();

    for p in paths {
        let candidate = p.join(cmd);
        if candidate.is_file() {
            return Ok(true);
        }
        #[cfg(windows)]
        {
            for ext in &exts {
                let cand = p.join(format!("{}{}", cmd, ext));
                if cand.is_file() {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

/// 将 CC Switch 管理的 MCP 规范转换为写入 ~/.claude.json 的条目：
/// 展开 `server` 包装、移除 UI 辅助字段，并在 Windows（非 WSL 目标）上为
/// npx/npm 等命令加 `cmd /c` 包装。
///
/// 只用于 CC Switch 管理的条目；用户手写的条目从不经过这里。
pub fn to_live_entry(id: &str, spec: &Value, is_wsl: bool) -> Result<Value, AppError> {
    let mut obj = spec
        .as_object()
        .cloned()
        .ok_or_else(|| AppError::McpValidation(format!("MCP 服务器 '{id}' 不是对象")))?;

    if let Some(server_val) = obj.remove("server") {
        obj = server_val.as_object().cloned().ok_or_else(|| {
            AppError::McpValidation(format!("MCP 服务器 '{id}' server 字段不是对象"))
        })?;
    }

    for key in [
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

    // Windows 平台自动包装 npx/npm 等命令为 cmd /c 格式（WSL 路径除外）
    if !is_wsl {
        wrap_command_for_windows(&mut obj);
    }

    Ok(Value::Object(obj))
}

/// 将给定的启用 MCP 服务器映射写入到用户级 ~/.claude.json 的 mcpServers 字段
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
    // 检测目标路径是否为 WSL，若是则跳过 cmd /c 包装
    let is_wsl_target = is_wsl_path(&path);
    if is_wsl_target {
        log::info!("检测到 WSL 路径，跳过 cmd /c 包装: {}", path.display());
    }
    let mut out: Map<String, Value> = Map::new();
    for (id, spec) in servers.iter() {
        out.insert(id.clone(), to_live_entry(id, spec, is_wsl_target)?);
    }

    {
        let obj = root
            .as_object_mut()
            .ok_or_else(|| AppError::Config("~/.claude.json 根必须是对象".into()))?;
        obj.insert("mcpServers".into(), Value::Object(out));
    }

    write_json_value(&path, &root)?;
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Test-only: real writes of `~/.claude.json` by [`apply_mcp_changes`] on
    /// this thread.
    static WRITES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Test-only: how many times [`apply_mcp_changes`] wrote the file on this thread.
#[cfg(test)]
pub(crate) fn writes_for_test() -> usize {
    WRITES.with(std::cell::Cell::get)
}

/// 以一次读-改-写把一批 MCP 变更投影到 ~/.claude.json 的 `mcpServers`：
///
/// - `upserts`：CC Switch 管理的条目，经 [`to_live_entry`] 转换后仅在与文件中
///   的当前值不同时写入（已有键保持原位置，新键追加到末尾）；
/// - `removals`：仅移除文件中实际存在的 id（保持其余键的顺序）。
///
/// 未被管理的条目既不会被读取转换，也不会被改写（包括非对象条目）。
/// 仅在确有变化时写文件；返回是否写入。空批次不读取文件（与逐条投影时一致：
/// 没有 MCP 服务器时，损坏的 ~/.claude.json 不会让投影失败）。
pub fn apply_mcp_changes(
    upserts: &[(String, Value)],
    removals: &[String],
) -> Result<bool, AppError> {
    if upserts.is_empty() && removals.is_empty() {
        return Ok(false);
    }
    let path = user_config_path();
    let mut root = read_json_value(&path)?;
    let is_wsl_target = is_wsl_path(&path);
    if is_wsl_target && !upserts.is_empty() {
        log::debug!("检测到 WSL 路径，跳过 cmd /c 包装: {}", path.display());
    }

    let root_obj = root
        .as_object_mut()
        .ok_or_else(|| AppError::Config("~/.claude.json 根必须是对象".into()))?;
    let mut changed = false;
    let servers_value = root_obj
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()));
    if !servers_value.is_object() {
        if upserts.is_empty() {
            // Nothing to remove from a non-object mcpServers.
            return Ok(false);
        }
        log::warn!("~/.claude.json 中的 mcpServers 不是对象，将被替换");
        *servers_value = Value::Object(Map::new());
        changed = true;
    }
    let Value::Object(servers) = servers_value else {
        unreachable!("mcpServers was just made an object");
    };

    for (id, spec) in upserts {
        let entry = to_live_entry(id, spec, is_wsl_target)?;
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
        dir: tempfile::TempDir,
        old: Option<std::ffi::OsString>,
    }

    impl TestHome {
        fn new() -> Self {
            let old = std::env::var_os("CC_SWITCH_TEST_HOME");
            let dir = tempfile::tempdir().expect("create test home");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            Self { dir, old }
        }

        fn claude_json(&self) -> PathBuf {
            self.dir.path().join(".claude.json")
        }

        fn seed(&self, value: &Value) {
            fs::write(
                self.claude_json(),
                serde_json::to_string_pretty(value).expect("serialize seed"),
            )
            .expect("seed ~/.claude.json");
        }

        fn read(&self) -> Value {
            let text = fs::read_to_string(self.claude_json()).expect("read ~/.claude.json");
            serde_json::from_str(&text).expect("parse ~/.claude.json")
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

    fn keys(value: &Value) -> Vec<String> {
        value.as_object().expect("object").keys().cloned().collect()
    }

    #[test]
    #[serial]
    fn apply_changes_preserves_key_order() {
        let home = TestHome::new();
        home.seed(&json!({
            "numStartups": 3,
            "mcpServers": {
                "z-user": { "command": "z" },
                "b-managed": { "command": "old" },
                "m-removed": { "command": "m" },
                "a-user": { "command": "a" }
            },
            "projects": { "/work": { "allowedTools": [] } }
        }));

        let wrote = apply_mcp_changes(
            &[
                (
                    "b-managed".to_string(),
                    json!({ "type": "stdio", "command": "new", "enabled": true }),
                ),
                (
                    "c-new".to_string(),
                    json!({ "type": "stdio", "command": "c" }),
                ),
            ],
            &["m-removed".to_string()],
        )
        .expect("apply changes");
        assert!(wrote);

        let root = home.read();
        assert_eq!(keys(&root), ["numStartups", "mcpServers", "projects"]);
        let servers = &root["mcpServers"];
        assert_eq!(keys(servers), ["z-user", "b-managed", "a-user", "c-new"]);
        assert_eq!(servers["b-managed"]["command"], "new");
        assert!(servers["b-managed"].get("enabled").is_none());
        // Unmanaged entries are not re-transformed.
        assert_eq!(servers["z-user"], json!({ "command": "z" }));
        assert_eq!(servers["a-user"], json!({ "command": "a" }));
    }

    #[test]
    #[serial]
    fn apply_changes_noop_does_not_write() {
        let home = TestHome::new();
        let spec = json!({
            "type": "stdio",
            "command": "npx",
            "args": ["-y", "pkg"],
            "name": "UI name",
            "enabled": true
        });
        let live = to_live_entry("managed", &spec, false).expect("transform");
        home.seed(&json!({
            "mcpServers": { "user": { "command": "u" }, "managed": live }
        }));
        let before = fs::read_to_string(home.claude_json()).unwrap();

        let writes = writes_for_test();
        let wrote = apply_mcp_changes(&[("managed".to_string(), spec)], &[]).expect("apply");
        assert!(
            !wrote,
            "an unchanged post-transform value must not be rewritten"
        );
        assert_eq!(writes_for_test(), writes);
        assert_eq!(fs::read_to_string(home.claude_json()).unwrap(), before);
    }

    #[test]
    #[serial]
    fn apply_changes_ignores_unmanaged_non_object_entry() {
        let home = TestHome::new();
        home.seed(&json!({
            "mcpServers": { "broken": "not-an-object", "list": [1, 2] }
        }));

        let wrote = apply_mcp_changes(
            &[(
                "managed".to_string(),
                json!({ "type": "stdio", "command": "m" }),
            )],
            &[],
        )
        .expect("a non-object unmanaged entry must not abort projection");
        assert!(wrote);

        let servers = home.read()["mcpServers"].clone();
        assert_eq!(servers["broken"], "not-an-object");
        assert_eq!(servers["list"], json!([1, 2]));
        assert_eq!(servers["managed"]["command"], "m");
        assert_eq!(keys(&servers), ["broken", "list", "managed"]);
    }

    #[test]
    #[serial]
    fn apply_changes_removing_absent_id_does_not_write() {
        let home = TestHome::new();
        let writes = writes_for_test();

        // Missing file: nothing to remove, nothing created.
        assert!(!apply_mcp_changes(&[], &["absent".to_string()]).unwrap());
        assert!(!home.claude_json().exists());

        home.seed(&json!({ "mcpServers": { "user": { "command": "u" } } }));
        assert!(!apply_mcp_changes(&[], &["absent".to_string()]).unwrap());
        // No mcpServers at all.
        home.seed(&json!({ "numStartups": 1 }));
        assert!(!apply_mcp_changes(&[], &["absent".to_string()]).unwrap());
        assert_eq!(home.read(), json!({ "numStartups": 1 }));
        assert_eq!(writes_for_test(), writes);
    }

    #[test]
    fn to_live_entry_unwraps_server_and_strips_ui_fields() {
        let spec = json!({
            "id": "x",
            "name": "X",
            "enabled": true,
            "source": "ui",
            "server": { "type": "http", "url": "https://example.com/mcp" }
        });
        assert_eq!(
            to_live_entry("x", &spec, false).unwrap(),
            json!({ "type": "http", "url": "https://example.com/mcp" })
        );
        assert!(to_live_entry("x", &json!("str"), false).is_err());
        assert!(to_live_entry("x", &json!({ "server": 1 }), false).is_err());
    }

    /// 测试 Windows 命令包装功能
    /// 由于使用条件编译，在非 Windows 平台上测试的是空函数
    #[test]
    fn test_wrap_command_for_windows_npx() {
        let mut obj = json!({"command": "npx", "args": ["-y", "@upstash/context7-mcp"]})
            .as_object()
            .unwrap()
            .clone();
        wrap_command_for_windows(&mut obj);

        #[cfg(windows)]
        {
            assert_eq!(obj["command"], "cmd");
            assert_eq!(
                obj["args"],
                json!(["/c", "npx", "-y", "@upstash/context7-mcp"])
            );
        }

        #[cfg(not(windows))]
        {
            // 非 Windows 平台不做任何处理
            assert_eq!(obj["command"], "npx");
        }
    }

    #[test]
    fn test_wrap_command_for_windows_npm() {
        let mut obj = json!({"command": "npm", "args": ["run", "start"]})
            .as_object()
            .unwrap()
            .clone();
        wrap_command_for_windows(&mut obj);

        #[cfg(windows)]
        {
            assert_eq!(obj["command"], "cmd");
            assert_eq!(obj["args"], json!(["/c", "npm", "run", "start"]));
        }
    }

    #[test]
    fn test_wrap_command_for_windows_already_cmd() {
        // 已经是 cmd 的不应该重复包装
        let mut obj = json!({"command": "cmd", "args": ["/c", "npx", "-y", "foo"]})
            .as_object()
            .unwrap()
            .clone();
        wrap_command_for_windows(&mut obj);

        assert_eq!(obj["command"], "cmd");
        // args 应该保持不变，不会变成 ["/c", "cmd", "/c", "npx", ...]
        assert_eq!(obj["args"], json!(["/c", "npx", "-y", "foo"]));
    }

    #[test]
    fn test_wrap_command_for_windows_http_type_skipped() {
        // http 类型不应该被处理
        let mut obj = json!({"type": "http", "url": "https://example.com/mcp"})
            .as_object()
            .unwrap()
            .clone();
        wrap_command_for_windows(&mut obj);

        assert!(!obj.contains_key("command"));
        assert_eq!(obj["url"], "https://example.com/mcp");
    }

    #[test]
    fn test_wrap_command_for_windows_other_command_skipped() {
        // 非目标命令（如 python）不应该被包装
        let mut obj = json!({"command": "python", "args": ["server.py"]})
            .as_object()
            .unwrap()
            .clone();
        wrap_command_for_windows(&mut obj);

        // python 不在 WINDOWS_WRAP_COMMANDS 列表中，不应该被包装
        assert_eq!(obj["command"], "python");
        assert_eq!(obj["args"], json!(["server.py"]));
    }

    #[test]
    fn test_wrap_command_for_windows_no_args() {
        // 没有 args 的情况
        let mut obj = json!({"command": "npx"}).as_object().unwrap().clone();
        wrap_command_for_windows(&mut obj);

        #[cfg(windows)]
        {
            assert_eq!(obj["command"], "cmd");
            assert_eq!(obj["args"], json!(["/c", "npx"]));
        }
    }

    #[test]
    fn test_wrap_command_for_windows_with_cmd_suffix() {
        // 处理 npx.cmd 格式
        let mut obj = json!({"command": "npx.cmd", "args": ["-y", "foo"]})
            .as_object()
            .unwrap()
            .clone();
        wrap_command_for_windows(&mut obj);

        #[cfg(windows)]
        {
            assert_eq!(obj["command"], "cmd");
            assert_eq!(obj["args"], json!(["/c", "npx.cmd", "-y", "foo"]));
        }
    }

    #[test]
    fn test_wrap_command_for_windows_case_insensitive() {
        // 大小写不敏感
        let mut obj = json!({"command": "NPX", "args": ["-y", "foo"]})
            .as_object()
            .unwrap()
            .clone();
        wrap_command_for_windows(&mut obj);

        #[cfg(windows)]
        {
            assert_eq!(obj["command"], "cmd");
            assert_eq!(obj["args"], json!(["/c", "NPX", "-y", "foo"]));
        }
    }

    /// 测试 WSL 路径检测功能
    #[test]
    fn test_is_wsl_path_wsl_dollar() {
        // wsl$ 格式 - 各种发行版
        #[cfg(windows)]
        {
            assert!(is_wsl_path(Path::new(r"\\wsl$\Ubuntu\home\user\.claude")));
            assert!(is_wsl_path(Path::new(r"\\wsl$\Debian\home\user\.claude")));
            assert!(is_wsl_path(Path::new(
                r"\\wsl$\openSUSE-Leap-15.2\home\user"
            )));
            assert!(is_wsl_path(Path::new(r"\\wsl$\kali-linux\home\user")));
            assert!(is_wsl_path(Path::new(r"\\wsl$\Arch\home\user")));
            assert!(is_wsl_path(Path::new(r"\\wsl$\Alpine\home\user")));
            assert!(is_wsl_path(Path::new(r"\\wsl$\Fedora\home\user")));
        }

        #[cfg(not(windows))]
        {
            // 非 Windows 平台始终返回 false
            assert!(!is_wsl_path(Path::new(r"\\wsl$\Ubuntu\home\user\.claude")));
        }
    }

    #[test]
    fn test_is_wsl_path_wsl_localhost() {
        // wsl.localhost 格式
        #[cfg(windows)]
        {
            assert!(is_wsl_path(Path::new(
                r"\\wsl.localhost\Ubuntu\home\user\.claude"
            )));
            assert!(is_wsl_path(Path::new(r"\\wsl.localhost\Debian\home\user")));
            assert!(is_wsl_path(Path::new(
                r"\\wsl.localhost\openSUSE-Leap-15.2\home\user"
            )));
        }
    }

    #[test]
    fn test_is_wsl_path_case_insensitive() {
        // 大小写不敏感
        #[cfg(windows)]
        {
            assert!(is_wsl_path(Path::new(r"\\WSL$\Ubuntu\home\user")));
            assert!(is_wsl_path(Path::new(r"\\Wsl$\Ubuntu\home\user")));
            assert!(is_wsl_path(Path::new(r"\\WSL.LOCALHOST\Ubuntu\home\user")));
            assert!(is_wsl_path(Path::new(r"\\Wsl.Localhost\Ubuntu\home\user")));
        }
    }

    #[test]
    fn test_is_wsl_path_non_wsl() {
        // 非 WSL 路径
        assert!(!is_wsl_path(Path::new(r"C:\Users\user\.claude")));
        assert!(!is_wsl_path(Path::new(r"D:\Workspace\project")));
        #[cfg(windows)]
        {
            assert!(!is_wsl_path(Path::new(r"\\server\share\path")));
            assert!(!is_wsl_path(Path::new(r"\\localhost\c$\Users")));
            assert!(!is_wsl_path(Path::new(r"\\192.168.1.1\share")));
        }
    }
}
