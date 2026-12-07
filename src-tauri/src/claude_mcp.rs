use serde_json::{Map, Value};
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

    let existed = obj.shift_remove("hasCompletedOnboarding").is_some();
    if !existed {
        return Ok(false);
    }

    write_json_value(&path, &root)?;
    Ok(true)
}

/// 统一 MCP 结构中仅供 CC Switch UI 使用、不写入 live 配置的辅助字段
const UI_HELPER_FIELDS: &[&str] = &[
    "enabled",
    "source",
    "id",
    "name",
    "description",
    "tags",
    "homepage",
    "docs",
];

/// ~/.claude.json 在读取与写入之间被外部改动时，读-改-写的最大尝试次数
const MAX_APPLY_ATTEMPTS: usize = 3;

/// 将单个统一格式 MCP 条目转换为 ~/.claude.json 中的条目
///
/// 解包 `server` 字段并移除 UI 辅助字段；非 WSL 目标在 Windows 上为 npx 等命令加 `cmd /c`。
/// 删除字段用 `shift_remove` 以保留其余键的顺序（preserve_order 下 `remove` 是 swap_remove）。
fn to_claude_spec(id: &str, spec: &Value, is_wsl_target: bool) -> Result<Value, AppError> {
    let mut obj = spec
        .as_object()
        .cloned()
        .ok_or_else(|| AppError::McpValidation(format!("MCP 服务器 '{id}' 不是对象")))?;

    if let Some(server_val) = obj.shift_remove("server") {
        obj = server_val.as_object().cloned().ok_or_else(|| {
            AppError::McpValidation(format!("MCP 服务器 '{id}' server 字段不是对象"))
        })?;
    }

    for key in UI_HELPER_FIELDS {
        obj.shift_remove(*key);
    }

    if !is_wsl_target {
        wrap_command_for_windows(&mut obj);
    }

    Ok(Value::Object(obj))
}

/// 读取文件原始字节；文件不存在时返回 None
fn read_raw(path: &Path) -> Result<Option<Vec<u8>>, AppError> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(AppError::io(path, e)),
    }
}

/// 在 root 的 mcpServers 上原地应用增删：已有 id 保持原位置，新 id 追加到末尾，
/// 其余条目不做任何转换；只有存在 upsert 时才会创建 mcpServers 对象
fn apply_to_root(
    root: &mut Value,
    upserts: &[(&str, Value)],
    removals: &[&str],
) -> Result<(), AppError> {
    let obj = root
        .as_object_mut()
        .ok_or_else(|| AppError::Config("~/.claude.json 根必须是对象".into()))?;

    if !upserts.is_empty() && !obj.get("mcpServers").is_some_and(Value::is_object) {
        obj.insert("mcpServers".into(), Value::Object(Map::new()));
    }
    let Some(servers) = obj.get_mut("mcpServers").and_then(Value::as_object_mut) else {
        return Ok(());
    };

    for (id, spec) in upserts {
        servers.insert((*id).to_string(), spec.clone());
    }
    for id in removals {
        servers.shift_remove(*id);
    }
    Ok(())
}

#[cfg(test)]
type RecheckHook = Box<dyn FnMut(&Path)>;

#[cfg(test)]
thread_local! {
    /// 测试钩子：在算出新内容之后、写入前重新校验文件之前调用，用于模拟 Claude Code 的并发写入
    static BEFORE_RECHECK_HOOK: std::cell::RefCell<Option<RecheckHook>> =
        const { std::cell::RefCell::new(None) };
}

/// 在 ~/.claude.json 的 mcpServers 中原地写入/删除 MCP 服务器，返回是否写了文件
///
/// - 只改动 `upserts` / `removals` 中的 id：已有条目保持原位置，新条目追加到末尾，
///   其他条目（包括用户手写的）与其余字段原样保留
/// - 结果与原内容结构相同时不写文件；文件不存在时的纯删除不会创建文件
/// - Claude Code 会频繁重写 ~/.claude.json：写入前重新读取，内容已变化则基于新内容重做，
///   最多尝试 [`MAX_APPLY_ATTEMPTS`] 次
pub fn apply_mcp_server_changes(
    upserts: &[(&str, &Value)],
    removals: &[&str],
) -> Result<bool, AppError> {
    let path = user_config_path();

    let is_wsl_target = is_wsl_path(&path);
    if is_wsl_target && !upserts.is_empty() {
        log::info!("检测到 WSL 路径，跳过 cmd /c 包装: {}", path.display());
    }
    let converted = upserts
        .iter()
        .map(|(id, spec)| Ok((*id, to_claude_spec(id, spec, is_wsl_target)?)))
        .collect::<Result<Vec<_>, AppError>>()?;

    for _ in 0..MAX_APPLY_ATTEMPTS {
        let raw = read_raw(&path)?;
        let original = match &raw {
            Some(bytes) => serde_json::from_slice(bytes).map_err(|e| AppError::json(&path, e))?,
            None => serde_json::json!({}),
        };

        let mut root = original.clone();
        apply_to_root(&mut root, &converted, removals)?;
        if root == original {
            return Ok(false);
        }

        #[cfg(test)]
        BEFORE_RECHECK_HOOK.with(|hook| {
            if let Some(hook) = hook.borrow_mut().as_mut() {
                hook(&path);
            }
        });

        if read_raw(&path)? != raw {
            log::info!(
                "{} 在读取后被修改，基于最新内容重新应用 MCP 变更",
                path.display()
            );
            continue;
        }

        write_json_value(&path, &root)?;
        return Ok(true);
    }

    Err(AppError::Config(format!(
        "{} 在写入 MCP 配置期间被反复修改（已尝试 {MAX_APPLY_ATTEMPTS} 次），已放弃写入，请稍后重试",
        path.display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

    /// 将 CC_SWITCH_TEST_HOME 指向临时目录；析构时清除测试钩子并恢复设置与原环境变量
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
            Self { dir, original }
        }

        fn mcp_path(&self) -> PathBuf {
            let path = self.dir.path().join(".claude.json");
            assert_eq!(user_config_path(), path);
            path
        }

        fn write(&self, value: &Value) -> PathBuf {
            let path = self.mcp_path();
            fs::write(&path, serde_json::to_string_pretty(value).unwrap()).expect("seed file");
            path
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            set_recheck_hook(None);
            let _ = crate::settings::update_settings(crate::settings::AppSettings::default());
            match self.original.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn set_recheck_hook(hook: Option<RecheckHook>) {
        BEFORE_RECHECK_HOOK.with(|slot| *slot.borrow_mut() = hook);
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

    fn seed_zam() -> Value {
        json!({
            "numStartups": 3,
            "mcpServers": {
                "z": { "command": "z-cmd", "args": ["1"], "env": { "K": "v" }, "type": "stdio" },
                "a": { "type": "http", "url": "https://a.example.com" },
                "m": { "command": "m-cmd" }
            },
            "projects": {}
        })
    }

    #[test]
    #[serial_test::serial]
    fn upsert_and_remove_keep_mcp_servers_order() {
        let home = TestHome::new();
        let path = home.write(&seed_zam());

        let new_spec = json!({ "type": "stdio", "command": "new-cmd" });
        assert!(apply_mcp_server_changes(&[("new", &new_spec)], &[]).unwrap());
        let written = read_value(&path);
        assert_eq!(
            keys(&written),
            vec!["numStartups", "mcpServers", "projects"]
        );
        assert_eq!(keys(&written["mcpServers"]), vec!["z", "a", "m", "new"]);

        let a_updated = json!({ "type": "http", "url": "https://a2.example.com" });
        assert!(apply_mcp_server_changes(&[("a", &a_updated)], &[]).unwrap());
        let written = read_value(&path);
        assert_eq!(keys(&written["mcpServers"]), vec!["z", "a", "m", "new"]);
        assert_eq!(written["mcpServers"]["a"], a_updated);

        assert!(apply_mcp_server_changes(&[], &["a"]).unwrap());
        let written = read_value(&path);
        assert_eq!(keys(&written["mcpServers"]), vec!["z", "m", "new"]);
    }

    #[test]
    fn to_claude_spec_keeps_inner_key_order() {
        let spec = json!({
            "command": "x",
            "enabled": true,
            "args": ["a"],
            "description": "d",
            "env": { "B": "1", "A": "2" },
            "type": "stdio"
        });
        let out = to_claude_spec("srv", &spec, false).unwrap();
        assert_eq!(keys(&out), vec!["command", "args", "env", "type"]);
        assert_eq!(keys(&out["env"]), vec!["B", "A"]);

        let wrapped = json!({ "id": "srv", "server": { "url": "u", "type": "sse" }, "tags": [] });
        let out = to_claude_spec("srv", &wrapped, false).unwrap();
        assert_eq!(keys(&out), vec!["url", "type"]);

        assert!(to_claude_spec("srv", &json!("nope"), false).is_err());
        assert!(to_claude_spec("srv", &json!({ "server": 1 }), false).is_err());
    }

    #[test]
    #[serial_test::serial]
    fn resync_with_helper_fields_keeps_inner_key_order() {
        let home = TestHome::new();
        let path = home.write(&seed_zam());

        // 同一规范带上 UI 辅助字段再次同步：结构相同，不写文件，内部键顺序不变
        let z_with_helpers = json!({
            "command": "z-cmd",
            "enabled": true,
            "args": ["1"],
            "env": { "K": "v" },
            "type": "stdio",
            "name": "Z"
        });
        let before = snapshot(&path);
        assert!(!apply_mcp_server_changes(&[("z", &z_with_helpers)], &[]).unwrap());
        assert_eq!(snapshot(&path), before);
        assert_eq!(
            keys(&read_value(&path)["mcpServers"]["z"]),
            vec!["command", "args", "env", "type"]
        );
    }

    #[test]
    #[serial_test::serial]
    fn unmanaged_entries_are_left_untouched() {
        let home = TestHome::new();
        let manual = json!({ "command": "npx", "enabled": true, "description": "x" });
        let path = home.write(&json!({ "mcpServers": { "manual": manual.clone() } }));

        let spec = json!({ "type": "stdio", "command": "python3" });
        assert!(apply_mcp_server_changes(&[("other", &spec)], &[]).unwrap());

        let written = read_value(&path);
        assert_eq!(written["mcpServers"]["manual"], manual);
        assert_eq!(
            keys(&written["mcpServers"]["manual"]),
            vec!["command", "enabled", "description"]
        );
        assert_eq!(keys(&written["mcpServers"]), vec!["manual", "other"]);
    }

    #[test]
    #[serial_test::serial]
    fn noop_upsert_and_absent_removal_do_not_write() {
        let home = TestHome::new();
        let path = home.write(&seed_zam());
        let before = snapshot(&path);

        let m_same = json!({ "command": "m-cmd" });
        assert!(!apply_mcp_server_changes(&[("m", &m_same)], &[]).unwrap());
        assert_eq!(snapshot(&path), before);

        assert!(!apply_mcp_server_changes(&[], &["missing"]).unwrap());
        assert_eq!(snapshot(&path), before);
    }

    #[test]
    #[serial_test::serial]
    fn removal_without_file_does_not_create_it() {
        let home = TestHome::new();
        let path = home.mcp_path();

        assert!(!apply_mcp_server_changes(&[], &["missing"]).unwrap());
        assert!(!path.exists());

        let spec = json!({ "type": "stdio", "command": "python3" });
        assert!(apply_mcp_server_changes(&[("srv", &spec)], &[]).unwrap());
        assert_eq!(read_value(&path), json!({ "mcpServers": { "srv": spec } }));
    }

    #[test]
    #[serial_test::serial]
    fn root_that_is_not_an_object_is_rejected_without_writing() {
        let home = TestHome::new();
        let path = home.write(&json!([1, 2]));
        let before = snapshot(&path);

        let spec = json!({ "command": "x" });
        assert!(apply_mcp_server_changes(&[("srv", &spec)], &[]).is_err());
        assert_eq!(snapshot(&path), before);
    }

    #[test]
    #[serial_test::serial]
    fn concurrent_change_is_reread_and_merged() {
        let home = TestHome::new();
        let path = home.write(&seed_zam());

        let mut fired = false;
        set_recheck_hook(Some(Box::new(move |path: &Path| {
            if fired {
                return;
            }
            fired = true;
            // 模拟 Claude Code 在 CC Switch 读取之后写入了新字段
            let mut current: Value =
                serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
            current["numStartups"] = json!(4);
            current["mcpServers"]["claude-added"] = json!({ "command": "c" });
            fs::write(path, serde_json::to_string_pretty(&current).unwrap()).unwrap();
        })));

        let spec = json!({ "command": "new-cmd" });
        assert!(apply_mcp_server_changes(&[("new", &spec)], &[]).unwrap());

        let written = read_value(&path);
        assert_eq!(written["numStartups"], json!(4));
        assert_eq!(
            keys(&written["mcpServers"]),
            vec!["z", "a", "m", "claude-added", "new"]
        );
    }

    #[test]
    #[serial_test::serial]
    fn gives_up_after_repeated_concurrent_changes() {
        let home = TestHome::new();
        let path = home.write(&seed_zam());

        let mut counter = 0;
        set_recheck_hook(Some(Box::new(move |path: &Path| {
            counter += 1;
            fs::write(path, format!("{{\"numStartups\": {counter}}}")).unwrap();
        })));

        let spec = json!({ "command": "new-cmd" });
        let err = apply_mcp_server_changes(&[("new", &spec)], &[])
            .expect_err("must give up when the file keeps changing");
        assert!(
            matches!(err, AppError::Config(_)),
            "unexpected error: {err:?}"
        );
        assert_eq!(
            read_value(&path),
            json!({ "numStartups": MAX_APPLY_ATTEMPTS }),
            "the external write must not be overwritten"
        );
    }
}
