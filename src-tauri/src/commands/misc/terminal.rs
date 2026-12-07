//! Provider terminal launching (`open_provider_terminal`) and the per-platform
//! terminal launchers shared with `launch_terminal_running`.
//!
//! Child module of `commands::misc`: `use super::*` keeps the parent's private and
//! cfg-gated helpers (`shell_single_quote`, `write_private_temp_file`,
//! `decode_command_output`, `CREATE_NO_WINDOW`, ...) resolvable on every platform.

use super::*;

// 以下 shell 解析辅助函数仅被 macOS/Linux 的终端启动逻辑使用；Windows 非 test 编译下为死代码。
#[cfg_attr(windows, allow(dead_code))]
fn fallback_user_shell() -> &'static str {
    if cfg!(target_os = "macos") {
        "/bin/zsh"
    } else {
        "/bin/bash"
    }
}

#[cfg_attr(windows, allow(dead_code))]
fn valid_user_shell_path(shell: &str) -> bool {
    if shell.is_empty()
        || !shell.starts_with('/')
        || !is_valid_shell(shell)
        || shell.chars().any(char::is_control)
    {
        return false;
    }

    let path = std::path::Path::new(shell);
    path.is_file() && is_executable_file(path)
}

#[cfg(unix)]
fn is_executable_file(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    path.metadata()
        .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
#[cfg_attr(windows, allow(dead_code))]
fn is_executable_file(path: &std::path::Path) -> bool {
    path.is_file()
}

/// 获取用户默认 shell 的完整路径；异常或被污染的 SHELL 回退到平台默认值。
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn get_user_shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|shell| valid_user_shell_path(shell))
        .unwrap_or_else(|| fallback_user_shell().to_string())
}

/// 构建 exec 行：引号保护 shell 路径，交还用户 shell 让其按默认规则加载 rc 配置。
#[cfg_attr(windows, allow(dead_code))]
fn build_exec_line(shell: &str, cwd: Option<&Path>) -> String {
    let quoted_shell = shell_single_quote(shell);

    match shell.rsplit('/').next().unwrap_or(shell) {
        "zsh" => cwd
            .map(|dir| {
                let command = format!(
                    "cd {} || exit 1; exec {} -i",
                    shell_single_quote(&dir.to_string_lossy()),
                    quoted_shell
                );
                format!("exec {} -lc {}", quoted_shell, shell_single_quote(&command))
            })
            .unwrap_or_else(|| format!("exec {quoted_shell} -l")),
        _ => format!("exec {quoted_shell}"),
    }
}

/// 构建 provider 命令行：通过用户 shell 的交互模式执行，确保 GUI 启动的终端也加载用户 PATH。
#[cfg_attr(windows, allow(dead_code))]
fn build_provider_command_line(shell: &str, config_path: &str, cwd: Option<&Path>) -> String {
    let claude_command = format!("claude --settings {}", shell_single_quote(config_path));
    let command = cwd
        .map(|dir| {
            format!(
                "cd {} && {}",
                shell_single_quote(&dir.to_string_lossy()),
                claude_command
            )
        })
        .unwrap_or(claude_command);

    build_user_shell_command_line(shell, &command)
}

/// 构建 `'<shell>' <flag> '<inner>'`：通过用户 shell 的交互模式（zsh 为 `-lic`，其余 `-ic`，
/// sh/dash 为 `-c`）执行 `inner`，让 GUI 拉起的终端也加载用户 PATH（nvm、volta、`~/.local/bin`）。
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn build_user_shell_command_line(shell: &str, inner: &str) -> String {
    format!(
        "{} {} {}",
        shell_single_quote(shell),
        provider_command_flag_for_shell(shell),
        shell_single_quote(inner)
    )
}

#[cfg_attr(windows, allow(dead_code))]
fn provider_command_flag_for_shell(shell: &str) -> &'static str {
    match shell.rsplit('/').next().unwrap_or(shell) {
        "dash" | "sh" => "-c",
        "zsh" => "-lic",
        _ => "-ic",
    }
}

#[cfg_attr(windows, allow(dead_code))]
fn build_final_shell_cd_command(shell: &str, cwd: Option<&Path>) -> String {
    if matches!(shell.rsplit('/').next().unwrap_or(shell), "zsh") {
        return String::new();
    }

    cwd.map(|dir| {
        format!(
            "cd {} || exit 1\n",
            shell_single_quote(&dir.to_string_lossy())
        )
    })
    .unwrap_or_default()
}

/// 打开指定提供商的终端
///
/// 根据提供商配置的环境变量启动一个带有该提供商特定设置的终端
/// 无需检查是否为当前激活的提供商，任何提供商都可以打开终端
#[allow(non_snake_case)]
#[tauri::command]
pub async fn open_provider_terminal(
    state: State<'_, crate::store::AppState>,
    app: String,
    #[allow(non_snake_case)] providerId: String,
    cwd: Option<String>,
) -> Result<bool, String> {
    let app_type = AppType::from_str(&app).map_err(|e| e.to_string())?;
    let launch_cwd = resolve_launch_cwd(cwd)?;

    // 获取提供商配置
    let providers = ProviderService::list(state.inner(), app_type.clone())
        .map_err(|e| format!("获取提供商列表失败: {e}"))?;

    let provider = providers
        .get(&providerId)
        .ok_or_else(|| format!("提供商 {providerId} 不存在"))?;

    // 从提供商配置中提取环境变量
    let config = &provider.settings_config;
    let env_vars = extract_env_vars_from_config(config, &app_type);

    // 根据平台启动终端，传入提供商ID作为配置文件名前缀。
    // 写临时文件、探测/拉起终端（macOS 的 osascript 会阻塞）都是阻塞操作，放到 blocking 线程。
    let provider_id = providerId.clone();
    tokio::task::spawn_blocking(move || {
        launch_terminal_with_env(env_vars, &provider_id, launch_cwd.as_deref())
    })
    .await
    .map_err(|e| format!("启动终端失败: terminal launch task join error: {e}"))?
    .map_err(|e| format!("启动终端失败: {e}"))?;

    Ok(true)
}

/// 从提供商配置中提取环境变量
fn extract_env_vars_from_config(
    config: &serde_json::Value,
    app_type: &AppType,
) -> Vec<(String, String)> {
    let mut env_vars = Vec::new();

    let Some(obj) = config.as_object() else {
        return env_vars;
    };

    // 处理 env 字段（Claude/Gemini 通用）
    if let Some(env) = obj.get("env").and_then(|v| v.as_object()) {
        for (key, value) in env {
            if let Some(str_val) = value.as_str() {
                env_vars.push((key.clone(), str_val.to_string()));
            }
        }

        // 处理 base_url: 根据应用类型添加对应的环境变量
        let base_url_key = match app_type {
            AppType::Claude | AppType::ClaudeDesktop => Some("ANTHROPIC_BASE_URL"),
            AppType::Gemini => Some("GOOGLE_GEMINI_BASE_URL"),
            _ => None,
        };

        if let Some(key) = base_url_key {
            if let Some(url_str) = env.get(key).and_then(|v| v.as_str()) {
                env_vars.push((key.to_string(), url_str.to_string()));
            }
        }
    }

    // Codex 使用 auth 字段转换为 OPENAI_API_KEY
    if *app_type == AppType::Codex {
        if let Some(auth) = obj.get("auth").and_then(|v| v.as_str()) {
            env_vars.push(("OPENAI_API_KEY".to_string(), auth.to_string()));
        }
    }

    // Gemini 使用 api_key 字段转换为 GEMINI_API_KEY
    if *app_type == AppType::Gemini {
        if let Some(api_key) = obj.get("api_key").and_then(|v| v.as_str()) {
            env_vars.push(("GEMINI_API_KEY".to_string(), api_key.to_string()));
        }
    }

    env_vars
}

fn resolve_launch_cwd(cwd: Option<String>) -> Result<Option<PathBuf>, String> {
    let Some(raw_path) = cwd.filter(|value| !value.trim().is_empty()) else {
        return Ok(None);
    };

    if raw_path.contains('\n') || raw_path.contains('\r') {
        return Err("目录路径包含非法换行符".to_string());
    }

    let path = Path::new(&raw_path);
    if !path.exists() {
        return Err(format!("目录不存在: {raw_path}"));
    }

    let resolved = std::fs::canonicalize(path).map_err(|e| format!("解析目录失败: {e}"))?;
    if !resolved.is_dir() {
        return Err(format!("选择的路径不是文件夹: {}", resolved.display()));
    }

    // Strip Windows extended-length prefix that canonicalize produces,
    // as it can break batch scripts and other shell commands.
    // Special-case \\?\UNC\server\share -> \\server\share for network/WSL paths.
    #[cfg(target_os = "windows")]
    let resolved = {
        let s = resolved.to_string_lossy();
        if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
            PathBuf::from(format!(r"\\{unc}"))
        } else if let Some(stripped) = s.strip_prefix(r"\\?\") {
            PathBuf::from(stripped)
        } else {
            resolved
        }
    };

    Ok(Some(resolved))
}

/// 创建临时配置文件并启动 claude 终端
/// 使用 --settings 参数传入提供商特定的 API 配置
fn launch_terminal_with_env(
    env_vars: Vec<(String, String)>,
    provider_id: &str,
    cwd: Option<&Path>,
) -> Result<(), String> {
    // 创建并写入配置文件（含 API Key：随机文件名、仅属主可读写）
    let config_file = write_claude_config(provider_id, &env_vars)?;

    #[cfg(target_os = "macos")]
    let result = launch_macos_terminal(&config_file, cwd);

    #[cfg(target_os = "linux")]
    let result = launch_linux_terminal(&config_file, cwd);

    #[cfg(target_os = "windows")]
    let result = launch_windows_terminal(&config_file, cwd);

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let result: Result<(), String> = {
        let _ = cwd;
        Err("不支持的操作系统".to_string())
    };

    // 所有终端都没能启动时，不会有启动脚本再去删除配置文件，这里兜底清理。
    if result.is_err() {
        let _ = std::fs::remove_file(&config_file);
    }
    result
}

/// 写入 claude 配置文件（`{"env": {...}}`），返回随机生成的私有临时文件路径
fn write_claude_config(
    provider_id: &str,
    env_vars: &[(String, String)],
) -> Result<PathBuf, String> {
    let mut config_obj = serde_json::Map::new();
    let mut env_obj = serde_json::Map::new();

    for (key, value) in env_vars {
        env_obj.insert(key.clone(), serde_json::Value::String(value.clone()));
    }

    config_obj.insert("env".to_string(), serde_json::Value::Object(env_obj));

    let config_json =
        serde_json::to_string_pretty(&config_obj).map_err(|e| format!("序列化配置失败: {e}"))?;

    write_private_temp_file(
        &format!("claude_{provider_id}_"),
        ".json",
        &config_json,
        false,
    )
    .map_err(|e| format!("写入配置文件失败: {e}"))
}

/// 构建 macOS/Linux 的 provider 启动脚本（POSIX sh）。
///
/// 末尾的 `exec` 会用用户 shell 替换脚本进程，此时 POSIX shell 不会执行
/// `trap … EXIT`；因此在 provider 命令结束后、`exec` 之前显式删除含 API Key 的
/// 配置文件与脚本自身。`trap` 只兜底 `cd … || exit 1` 之类的提前退出路径。
///
/// 直接关闭终端窗口时，pty 挂断会给脚本 shell（会话首进程）发 SIGHUP。dash
/// （Debian/Ubuntu 的 /bin/sh）被未捕获的信号杀死时**不会**执行 EXIT trap，
/// 配置文件就会残留在临时目录；因此再为 HUP/TERM 安装 `exit` trap，让 shell
/// 经由正常退出路径触发 EXIT 清理（POSIX 会等前台命令结束后再执行 trap，
/// 此时 claude 早已读完 `--settings`）。INT 有意不处理：用户 shell 为 sh/dash
/// 时 provider 命令与脚本同属一个进程组，claude 内的 Ctrl-C 不应结束脚本。
#[cfg_attr(windows, allow(dead_code))]
fn build_provider_launcher_script(
    config_path: &str,
    script_path: &str,
    provider_command: &str,
    final_cd_command: &str,
    exec_line: &str,
) -> String {
    let cleanup_command = format!(
        "rm -f -- {} {}",
        shell_single_quote(config_path),
        shell_single_quote(script_path)
    );

    format!(
        r#"#!/usr/bin/env sh
trap {trap_command} EXIT
trap 'exit 129' HUP
trap 'exit 143' TERM
echo "Using provider-specific claude config:"
echo {quoted_config_path}
{provider_command}
{cleanup_command}
{final_cd_command}
{exec_line}
"#,
        trap_command = shell_single_quote(&cleanup_command),
        quoted_config_path = shell_single_quote(config_path),
    )
}

/// macOS: 根据用户首选终端启动
#[cfg(target_os = "macos")]
fn launch_macos_terminal(config_file: &std::path::Path, cwd: Option<&Path>) -> Result<(), String> {
    let preferred = crate::settings::get_preferred_terminal();
    let terminal = preferred.as_deref().unwrap_or("terminal");

    let shell = get_user_shell();
    let exec_line = build_exec_line(&shell, cwd);
    let final_cd_command = build_final_shell_cd_command(&shell, cwd);

    let config_path = config_file.to_string_lossy();
    let provider_command = build_provider_command_line(&shell, &config_path, cwd);

    // Write the shell script to a private temp file (random name, 0o700)
    // 脚本使用 POSIX sh 语法确保可移植性，exec 行切换到用户交互式 shell
    let script_file = write_private_temp_file_with("cc_switch_launcher_", ".sh", true, |script| {
        build_provider_launcher_script(
            &config_path,
            &script.to_string_lossy(),
            &provider_command,
            &final_cd_command,
            &exec_line,
        )
    })
    .map_err(|e| format!("写入启动脚本失败: {e}"))?;

    // Try the preferred terminal first, fall back to Terminal.app if it fails
    // Note: Kitty doesn't need the -e flag, others do
    let result = match terminal {
        "iterm2" => launch_macos_iterm2(&script_file),
        "warp" => launch_macos_warp(&script_file),
        "alacritty" => launch_macos_open_app("Alacritty", &script_file, true),
        "kitty" => launch_macos_open_app("kitty", &script_file, false),
        "ghostty" => launch_macos_ghostty(&script_file),
        "wezterm" => launch_macos_open_app("WezTerm", &script_file, true),
        "kaku" => launch_macos_open_app("Kaku", &script_file, true),
        _ => launch_macos_terminal_app(&script_file),
    };

    // If preferred terminal fails and it's not the default, try Terminal.app as fallback
    let result = if result.is_err() && terminal != "terminal" {
        log::warn!(
            "首选终端 {} 启动失败，回退到 Terminal.app: {:?}",
            terminal,
            result.as_ref().err()
        );
        launch_macos_terminal_app(&script_file)
    } else {
        result
    };

    // 没有终端执行脚本时脚本不会自删，这里清理（配置文件由调用方清理）
    if result.is_err() {
        let _ = std::fs::remove_file(&script_file);
    }

    result
}

/// Escape a value as an AppleScript string literal.
#[cfg(target_os = "macos")]
fn applescript_string_literal(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Build the launcher command literal used by AppleScript.
#[cfg(target_os = "macos")]
fn applescript_launcher_command(script_file: &std::path::Path) -> String {
    applescript_string_literal(&format!(
        "sh {}",
        shell_single_quote(&script_file.to_string_lossy())
    ))
}

/// Build a launcher command that replaces the terminal-created shell session.
#[cfg(target_os = "macos")]
fn applescript_exec_launcher_command(script_file: &std::path::Path) -> String {
    applescript_string_literal(&format!(
        "exec sh {}",
        shell_single_quote(&script_file.to_string_lossy())
    ))
}

/// macOS: Terminal.app AppleScript.
/// A cold `activate` creates a default empty window before `do script` opens the command session.
/// Use `launch` for cold starts so `do script` can create the only new session without reusing restored windows.
#[cfg(target_os = "macos")]
fn build_macos_terminal_applescript(script_file: &std::path::Path) -> String {
    format!(
        r#"set launcher_script to {launcher}
set was_running to application "Terminal" is running
tell application "Terminal"
    if was_running then
        activate
        do script launcher_script
    else
        launch
        do script launcher_script
        activate
    end if
end tell"#,
        launcher = applescript_exec_launcher_command(script_file)
    )
}

/// Run AppleScript through `osascript -e` with shared error handling.
#[cfg(target_os = "macos")]
fn run_terminal_osascript(applescript: &str, terminal_label: &str) -> Result<(), String> {
    use std::process::Command;

    let output = Command::new("osascript")
        .arg("-e")
        .arg(applescript)
        .output()
        .map_err(|e| format!("执行 osascript 失败: {e}"))?;

    if !output.status.success() {
        let stderr = decode_command_output(&output.stderr);
        return Err(format!(
            "{terminal_label} 执行失败 (exit code: {:?}): {}",
            output.status.code(),
            stderr
        ));
    }

    Ok(())
}

/// macOS: Terminal.app
#[cfg(target_os = "macos")]
fn launch_macos_terminal_app(script_file: &std::path::Path) -> Result<(), String> {
    run_terminal_osascript(
        &build_macos_terminal_applescript(script_file),
        "Terminal.app",
    )
}

/// macOS: iTerm2
#[cfg(target_os = "macos")]
fn build_macos_iterm2_applescript(script_file: &std::path::Path) -> String {
    format!(
        r#"set launcher_script to {launcher}
set was_running to application "iTerm" is running
tell application "iTerm"
    if was_running then
        activate
        if (count of windows) = 0 then
            create window with default profile
        else
            tell current window
                create tab with default profile
            end tell
        end if
    else
        activate
        set waited to 0
        repeat while (count of windows) = 0
            delay 0.1
            set waited to waited + 1
            if waited >= 30 then exit repeat
        end repeat
        if (count of windows) = 0 then
            create window with default profile
        end if
    end if
    tell current session of current window
        write text launcher_script
    end tell
end tell"#,
        launcher = applescript_exec_launcher_command(script_file)
    )
}

/// macOS: iTerm2
#[cfg(target_os = "macos")]
fn launch_macos_iterm2(script_file: &std::path::Path) -> Result<(), String> {
    run_terminal_osascript(&build_macos_iterm2_applescript(script_file), "iTerm2")
}

/// Keep the launcher path inside a `sh -c` string.
/// A bare `.sh` passed through `open --args` may also be opened as a document.
#[cfg(target_os = "macos")]
fn build_macos_dash_c_command(script_file: &std::path::Path) -> String {
    format!(
        "exec sh {}",
        shell_single_quote(&script_file.to_string_lossy())
    )
}

/// macOS: Ghostty.
/// Warm starts use AppleScript to create one command window.
/// Cold starts use `initial-command` so the first default surface runs the launcher.
/// Do not use `initial-window=false` plus `new window`: cold launch can still create the default window first.
#[cfg(target_os = "macos")]
fn build_macos_ghostty_applescript(script_file: &std::path::Path) -> String {
    format!(
        r#"set launcher_command to {launcher}
set was_running to application "Ghostty" is running
if was_running then
    tell application "Ghostty"
        new window with configuration {{command:launcher_command}}
    end tell
else
    do shell script "open -na Ghostty --args --quit-after-last-window-closed=true " & quoted form of ("--initial-command=" & launcher_command)
end if
"#,
        launcher = applescript_launcher_command(script_file)
    )
}

/// macOS: Ghostty
#[cfg(target_os = "macos")]
fn launch_macos_ghostty(script_file: &std::path::Path) -> Result<(), String> {
    match run_terminal_osascript(&build_macos_ghostty_applescript(script_file), "Ghostty") {
        Ok(()) => Ok(()),
        Err(applescript_error) => {
            log::warn!(
                "Ghostty AppleScript launch failed, falling back to open -na: {applescript_error}"
            );
            launch_macos_open_app("Ghostty", script_file, true)
        }
    }
}

/// macOS: 使用 open -na 启动支持 --args 参数的终端（Alacritty/Kitty/WezTerm/Kaku）
#[cfg(target_os = "macos")]
fn launch_macos_open_app(
    app_name: &str,
    script_file: &std::path::Path,
    use_e_flag: bool,
) -> Result<(), String> {
    use std::process::Command;

    let mut cmd = Command::new("open");
    cmd.arg("-na").arg(app_name).arg("--args");

    if use_e_flag {
        cmd.arg("-e");
    }
    // Keep the script path inside `sh -c`; a trailing bare `.sh` can be opened as a document.
    cmd.arg("sh")
        .arg("-c")
        .arg(build_macos_dash_c_command(script_file));

    let output = cmd
        .output()
        .map_err(|e| format!("启动 {app_name} 失败: {e}"))?;

    if !output.status.success() {
        let stderr = decode_command_output(&output.stderr);
        return Err(format!(
            "{} 启动失败 (exit code: {:?}): {}",
            app_name,
            output.status.code(),
            stderr
        ));
    }

    Ok(())
}

#[cfg(target_os = "macos")]
fn launch_macos_warp(script_file: &std::path::Path) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    let mut cmd = Command::new("open");
    cmd.arg("-a").arg("Warp");

    // Warp URI scheme cannot work well with script_file, because:
    //
    // 1. script_file's name ends up with .sh, so Warp would open the file rather than execute it
    // 2. script_file has no execution permission, so we need to add one more indirection
    let mut second_script_file = tempfile::Builder::new()
        .disable_cleanup(true)
        .permissions(std::fs::Permissions::from_mode(0o755))
        .tempfile()
        .map_err(|e| format!("Failed to create temporary script file: {e}"))?;

    writeln!(
        &mut second_script_file,
        r#"#!/usr/bin/env sh

        rm -- "$0"

        exec sh {quoted_script}
        "#,
        quoted_script = shell_single_quote(&script_file.to_string_lossy()),
    )
    .map_err(|e| format!("Failed to write to temporary script file for Warp: {e}"))?;

    let mut warp_url = url::Url::parse("warp://action/new_tab").unwrap();
    warp_url
        .query_pairs_mut()
        .append_pair("path", &second_script_file.path().to_string_lossy());
    let warp_url = warp_url.to_string();
    cmd.arg(warp_url);

    let output = cmd.output().map_err(|e| format!("启动 Warp 失败: {e}"))?;
    if !output.status.success() {
        let stderr = decode_command_output(&output.stderr);
        return Err(format!(
            "Warp 启动失败 (exit code: {:?}): {}",
            output.status.code(),
            stderr
        ));
    }

    Ok(())
}

/// Linux 终端候选表：终端名 + 在 `sh <script>` 之前传入的参数，按默认尝试顺序排列。
///
/// 这是 Linux 上唯一的终端列表，`launch_linux_terminal` 与 `launch_terminal_running`
/// 都经由 [`spawn_first_linux_terminal`] 使用它；新增终端或修正参数只需改这里。
#[cfg(target_os = "linux")]
const LINUX_TERMINALS: &[(&str, &[&str])] = &[
    ("gnome-terminal", &["--"]),
    ("konsole", &["-e"]),
    ("xfce4-terminal", &["-e"]),
    ("mate-terminal", &["--"]),
    ("lxterminal", &["-e"]),
    ("alacritty", &["-e"]),
    ("kitty", &["-e"]),
    ("ghostty", &["-e"]),
];

/// 不在 PATH 上时额外查找终端可执行文件的固定目录（按顺序）。
#[cfg(target_os = "linux")]
const LINUX_FALLBACK_BIN_DIRS: &[&str] = &["/usr/bin", "/bin", "/usr/local/bin"];

/// 按尝试顺序列出 Linux 终端候选：首选终端排第一（使用表中的参数，未知终端用 `-e`），
/// 其余表内终端按原顺序跟随且不重复。空字符串视为未设置首选终端。
#[cfg(target_os = "linux")]
pub(crate) fn linux_terminal_candidates(
    preferred: Option<&str>,
) -> Vec<(String, Vec<&'static str>)> {
    let preferred = preferred.filter(|name| !name.is_empty());
    let mut candidates = Vec::with_capacity(LINUX_TERMINALS.len() + 1);

    if let Some(pref) = preferred {
        let pref_args = LINUX_TERMINALS
            .iter()
            .find(|(name, _)| *name == pref)
            .map(|(_, args)| args.to_vec())
            .unwrap_or_else(|| vec!["-e"]); // 未知终端的默认参数
        candidates.push((pref.to_string(), pref_args));
    }

    candidates.extend(
        LINUX_TERMINALS
            .iter()
            .filter(|(name, _)| Some(*name) != preferred)
            .map(|(name, args)| (name.to_string(), args.to_vec())),
    );
    candidates
}

/// 在进程内查找可执行文件（不再派生 `which`）。
///
/// - 含 `/` 的名称直接检查该路径（与 `Command::new("/abs/path")` 一致）；
/// - 否则依次查找 `path_var` 中的绝对目录（忽略空项与相对目录，避免按应用工作目录解析），
///   再查找 `extra_dirs`；
/// - 仅接受跟随符号链接后为普通文件且带执行权限的路径；
/// - 返回找到的路径本身而不做 canonicalize，使 `x-terminal-emulator` 这类 alternatives
///   符号链接保留自己的 argv[0]。
#[cfg(target_os = "linux")]
fn find_executable(
    name: &str,
    path_var: Option<&std::ffi::OsStr>,
    extra_dirs: &[&Path],
) -> Option<PathBuf> {
    fn is_executable_candidate(path: &Path) -> bool {
        // `is_file` 跟随符号链接；目录与悬空链接都会被拒绝。
        path.is_file() && is_executable_file(path)
    }

    if name.is_empty() {
        return None;
    }

    if name.contains('/') {
        let path = Path::new(name);
        return is_executable_candidate(path).then(|| path.to_path_buf());
    }

    let path_dirs = path_var
        .map(|value| std::env::split_paths(value).collect::<Vec<_>>())
        .unwrap_or_default();

    path_dirs
        .iter()
        .map(PathBuf::as_path)
        .filter(|dir| dir.is_absolute())
        .chain(extra_dirs.iter().copied())
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable_candidate(candidate))
}

/// 依次尝试 [`linux_terminal_candidates`] 中的终端，以 `<terminal> <args> sh <script>`
/// 拉起第一个能在 PATH 或固定目录中找到、且成功派生的终端。
///
/// 候选按解析出的完整路径启动（`/usr/local/bin` 下但不在 PATH 上的终端也能启动）。
/// 失败时不删除脚本，由调用方清理。
#[cfg(target_os = "linux")]
pub(crate) fn spawn_first_linux_terminal(script: &Path) -> Result<(), String> {
    use std::process::Command;

    let preferred = crate::settings::get_preferred_terminal();
    let path_var = std::env::var_os("PATH");
    let fallback_dirs: Vec<&Path> = LINUX_FALLBACK_BIN_DIRS.iter().map(Path::new).collect();

    let mut last_error = String::from("未找到可用的终端");

    for (terminal, args) in linux_terminal_candidates(preferred.as_deref()) {
        let Some(executable) = find_executable(&terminal, path_var.as_deref(), &fallback_dirs)
        else {
            continue;
        };

        match Command::new(&executable)
            .args(&args)
            .arg("sh")
            .arg(script)
            .spawn()
        {
            Ok(_) => return Ok(()),
            Err(e) => {
                last_error = format!("执行 {} 失败: {}", terminal, e);
            }
        }
    }

    Err(last_error)
}

/// Linux: 根据用户首选终端启动
#[cfg(target_os = "linux")]
fn launch_linux_terminal(config_file: &std::path::Path, cwd: Option<&Path>) -> Result<(), String> {
    let shell = get_user_shell();
    let exec_line = build_exec_line(&shell, cwd);
    let final_cd_command = build_final_shell_cd_command(&shell, cwd);

    // Create a private temp script file (random name, 0o700)
    let config_path = config_file.to_string_lossy();
    let provider_command = build_provider_command_line(&shell, &config_path, cwd);

    let script_file = write_private_temp_file_with("cc_switch_launcher_", ".sh", true, |script| {
        build_provider_launcher_script(
            &config_path,
            &script.to_string_lossy(),
            &provider_command,
            &final_cd_command,
            &exec_line,
        )
    })
    .map_err(|e| format!("写入启动脚本失败: {e}"))?;

    // Clean up on failure (the config file is removed by the caller)
    spawn_first_linux_terminal(&script_file).inspect_err(|_| {
        let _ = std::fs::remove_file(&script_file);
    })
}

/// Windows: 根据用户首选终端启动
#[cfg(target_os = "windows")]
fn launch_windows_terminal(
    config_file: &std::path::Path,
    cwd: Option<&Path>,
) -> Result<(), String> {
    let preferred = crate::settings::get_preferred_terminal();
    let terminal = preferred.as_deref().unwrap_or("cmd");

    let config_path_for_batch = escape_windows_batch_value(&config_file.to_string_lossy());
    let cwd_command = build_windows_cwd_command(cwd);

    let content = format!(
        "@echo off
{cwd_command}
echo Using provider-specific claude config:
echo {}
claude --settings \"{}\"
del \"{}\" >nul 2>&1
del \"%~f0\" >nul 2>&1
",
        config_path_for_batch,
        config_path_for_batch,
        config_path_for_batch,
        cwd_command = cwd_command,
    );

    let bat_file = write_private_temp_file("cc_switch_claude_", ".bat", &content, false)
        .map_err(|e| format!("写入批处理文件失败: {e}"))?;

    let bat_path = bat_file.to_string_lossy();
    let ps_cmd = format!("& '{}'", bat_path);

    // Try the preferred terminal first
    let result = match terminal {
        "powershell" => run_windows_start_command(
            &["powershell", "-NoExit", "-Command", &ps_cmd],
            "PowerShell",
        ),
        "wt" => run_windows_start_command(&["wt", "cmd", "/K", &bat_path], "Windows Terminal"),
        _ => run_windows_start_command(&["cmd", "/K", &bat_path], "cmd"), // "cmd" or default
    };

    // If preferred terminal fails and it's not the default, try cmd as fallback
    let result = if result.is_err() && terminal != "cmd" {
        log::warn!(
            "首选终端 {} 启动失败，回退到 cmd: {:?}",
            terminal,
            result.as_ref().err()
        );
        run_windows_start_command(&["cmd", "/K", &bat_path], "cmd")
    } else {
        result
    };

    // The .bat deletes itself only if some terminal ran it (the config file is removed by the caller)
    if result.is_err() {
        let _ = std::fs::remove_file(&bat_file);
    }

    result
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn is_windows_unc_path(path: &str) -> bool {
    path.starts_with(r"\\")
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn build_windows_cwd_command_str(path: &str) -> String {
    let escaped = escape_windows_batch_value(path);

    if is_windows_unc_path(path) {
        // `cmd.exe` cannot make a UNC path current via `cd`; `pushd` maps it first.
        format!("pushd \"{escaped}\" || exit /b 1\r\n")
    } else {
        format!("cd /d \"{escaped}\" || exit /b 1\r\n")
    }
}

#[cfg(target_os = "windows")]
fn build_windows_cwd_command(cwd: Option<&Path>) -> String {
    cwd.map(|dir| build_windows_cwd_command_str(&dir.to_string_lossy()))
        .unwrap_or_default()
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn escape_windows_batch_value(value: &str) -> String {
    value
        .replace('^', "^^")
        .replace('%', "%%")
        .replace('&', "^&")
        .replace('|', "^|")
        .replace('<', "^<")
        .replace('>', "^>")
        .replace('(', "^(")
        .replace(')', "^)")
}
/// Windows: Run a start command with common error handling
#[cfg(target_os = "windows")]
fn run_windows_start_command(args: &[&str], terminal_name: &str) -> Result<(), String> {
    use std::process::Command;

    let mut full_args = vec!["/C", "start"];
    full_args.extend(args);

    let output = Command::new("cmd")
        .args(&full_args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("启动 {} 失败: {e}", terminal_name))?;

    if !output.status.success() {
        let stderr = decode_command_output(&output.stderr);
        return Err(format!(
            "{} 启动失败 (exit code: {:?}): {}",
            terminal_name,
            output.status.code(),
            stderr
        ));
    }

    Ok(())
}

/// 打开用户首选终端并在其中执行一段可信命令脚本。脚本尾部 `read -r` / `pause`
/// 是刻意设计的——让命令退出后窗口不要瞬间关闭，用户才看得到 `command
/// not found` / `ModuleNotFoundError` 这类诊断信息。
///
/// **Security**：`command_line` 会被原样拼进 shell/batch 脚本，调用方必须
/// 保证它是可信字符串：要么由后端硬编码（hermes），要么像 Linux 会话恢复
/// （`launch_session_terminal`）那样先经 `validate_resume_command` 校验命令、
/// 再对目录与整行做单引号转义。`label` 会进入临时文件名与 `echo`，只能传常量。
pub(crate) fn launch_terminal_running(command_line: &str, label: &str) -> Result<(), String> {
    // 私有临时脚本（随机文件名、0o700）。脚本以 `read -r` 结尾而非 `exec`，正常退出时 trap 会删除自身。
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let script_file =
        write_private_temp_file_with(&format!("cc_switch_{label}_"), ".sh", true, |script| {
            let cleanup_command =
                format!("rm -f -- {}", shell_single_quote(&script.to_string_lossy()));
            format!(
                r#"#!/usr/bin/env sh
trap {trap_command} EXIT
echo "[cc-switch] Starting: {label}"
echo ""
{cmd}
echo ""
echo "[cc-switch] Command exited. Press Enter to close."
read -r _
"#,
                trap_command = shell_single_quote(&cleanup_command),
                label = label,
                cmd = command_line,
            )
        })
        .map_err(|e| format!("写入启动脚本失败: {e}"))?;

    #[cfg(target_os = "macos")]
    {
        let preferred = crate::settings::get_preferred_terminal();
        let terminal = preferred.as_deref().unwrap_or("terminal");

        let result = match terminal {
            "iterm2" => launch_macos_iterm2(&script_file),
            "warp" => launch_macos_warp(&script_file),
            "alacritty" => launch_macos_open_app("Alacritty", &script_file, true),
            "kitty" => launch_macos_open_app("kitty", &script_file, false),
            "ghostty" => launch_macos_ghostty(&script_file),
            "wezterm" => launch_macos_open_app("WezTerm", &script_file, true),
            "kaku" => launch_macos_open_app("Kaku", &script_file, true),
            _ => launch_macos_terminal_app(&script_file),
        };

        let result = if result.is_err() && terminal != "terminal" {
            log::warn!(
                "首选终端 {} 启动失败，回退到 Terminal.app: {:?}",
                terminal,
                result.as_ref().err()
            );
            launch_macos_terminal_app(&script_file)
        } else {
            result
        };

        if result.is_err() {
            let _ = std::fs::remove_file(&script_file);
        }
        result
    }

    #[cfg(target_os = "linux")]
    {
        spawn_first_linux_terminal(&script_file).inspect_err(|_| {
            let _ = std::fs::remove_file(&script_file);
        })
    }

    #[cfg(target_os = "windows")]
    {
        let preferred = crate::settings::get_preferred_terminal();
        let terminal = preferred.as_deref().unwrap_or("cmd");

        let content = format!(
            "@echo off\r\necho [cc-switch] Starting: {label}\r\necho.\r\n{cmd}\r\necho.\r\necho [cc-switch] Command exited. Press any key to close.\r\npause >nul\r\ndel \"%~f0\" >nul 2>&1\r\n",
            label = label,
            cmd = command_line,
        );
        let bat_file =
            write_private_temp_file(&format!("cc_switch_{label}_"), ".bat", &content, false)
                .map_err(|e| format!("写入批处理文件失败: {e}"))?;

        let bat_path = bat_file.to_string_lossy();
        let ps_cmd = format!("& '{}'", bat_path);

        let result = match terminal {
            "powershell" => run_windows_start_command(
                &["powershell", "-NoExit", "-Command", &ps_cmd],
                "PowerShell",
            ),
            "wt" => run_windows_start_command(&["wt", "cmd", "/K", &bat_path], "Windows Terminal"),
            _ => run_windows_start_command(&["cmd", "/K", &bat_path], "cmd"),
        };

        let final_result = if result.is_err() && terminal != "cmd" {
            log::warn!(
                "首选终端 {} 启动失败，回退到 cmd: {:?}",
                terminal,
                result.as_ref().err()
            );
            run_windows_start_command(&["cmd", "/K", &bat_path], "cmd")
        } else {
            result
        };

        // The .bat self-deletes (`del "%~f0"`) after it runs, but that only
        // fires if *some* terminal actually launched it. If every attempt
        // failed, sweep the temp file ourselves to avoid pollution.
        if final_result.is_err() {
            let _ = std::fs::remove_file(&bat_file);
        }
        final_result
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = (command_line, label);
        Err("不支持的操作系统".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn unix_file_mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;

        std::fs::metadata(path)
            .expect("temp file metadata should be readable")
            .permissions()
            .mode()
            & 0o777
    }

    #[cfg(unix)]
    fn set_test_executable(path: &Path, executable: bool) {
        use std::os::unix::fs::PermissionsExt;

        let mode = if executable { 0o755 } else { 0o644 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .expect("fixture permissions should be set");
    }

    #[test]
    fn test_build_exec_line() {
        assert_eq!(build_exec_line("/bin/zsh", None), "exec '/bin/zsh' -l");
        assert_eq!(build_exec_line("/bin/bash", None), "exec '/bin/bash'");
        assert_eq!(
            build_exec_line("/opt/homebrew dir/bin/fish", None),
            "exec '/opt/homebrew dir/bin/fish'"
        );
        assert_eq!(build_exec_line("/bin/sh", None), "exec '/bin/sh'");
        assert_eq!(
            build_exec_line("/tmp/shell'quote/zsh", None),
            "exec '/tmp/shell'\"'\"'quote/zsh' -l"
        );
        assert_eq!(
            build_exec_line("/bin/zsh", Some(Path::new("/tmp/project"))),
            r#"exec '/bin/zsh' -lc 'cd '"'"'/tmp/project'"'"' || exit 1; exec '"'"'/bin/zsh'"'"' -i'"#
        );
    }

    #[test]
    fn test_build_provider_command_line_uses_user_shell_environment() {
        assert_eq!(
            build_provider_command_line("/bin/zsh", "/tmp/claude config.json", None),
            "'/bin/zsh' -lic 'claude --settings '\"'\"'/tmp/claude config.json'\"'\"''"
        );
        assert_eq!(
            build_provider_command_line(
                "/bin/bash",
                "/tmp/claude config.json",
                Some(Path::new("/tmp/project"))
            ),
            r#"'/bin/bash' -ic 'cd '"'"'/tmp/project'"'"' && claude --settings '"'"'/tmp/claude config.json'"'"''"#
        );
        assert_eq!(
            build_provider_command_line(
                "/bin/sh",
                "/tmp/claude config.json",
                Some(Path::new("/tmp/project O'Brien"))
            ),
            r#"'/bin/sh' -c 'cd '"'"'/tmp/project O'"'"'"'"'"'"'"'"'Brien'"'"' && claude --settings '"'"'/tmp/claude config.json'"'"''"#
        );
    }

    #[test]
    fn user_shell_command_line_uses_interactive_flag() {
        assert_eq!(
            build_user_shell_command_line("/bin/bash", "claude --resume abc"),
            "'/bin/bash' -ic 'claude --resume abc'"
        );
        assert_eq!(
            build_user_shell_command_line("/usr/bin/zsh", "claude --resume abc"),
            "'/usr/bin/zsh' -lic 'claude --resume abc'"
        );
        assert_eq!(
            build_user_shell_command_line("/bin/sh", "claude --resume abc"),
            "'/bin/sh' -c 'claude --resume abc'"
        );
        assert_eq!(
            build_user_shell_command_line("/bin/dash", "x"),
            "'/bin/dash' -c 'x'"
        );
        assert_eq!(
            build_user_shell_command_line("/usr/bin/fish", "x"),
            "'/usr/bin/fish' -ic 'x'"
        );
    }

    #[test]
    fn user_shell_command_line_quotes_inner_cd_and_command() {
        let inner = crate::session_manager::terminal::build_shell_command(
            "codex resume 0193b1e2-7c4d-7a8b-9c0d-1e2f3a4b5c6d",
            Some("/tmp/my project's dir"),
        )
        .expect("quotable cwd");

        assert_eq!(
            build_user_shell_command_line("/bin/bash", &inner),
            r#"'/bin/bash' -ic 'cd '"'"'/tmp/my project'"'"'\'"'"''"'"'s dir'"'"' && codex resume 0193b1e2-7c4d-7a8b-9c0d-1e2f3a4b5c6d'"#
        );
    }

    /// The outer line is run by `sh` (the launcher script); the inner `cd` and command must
    /// reach the user's shell verbatim, without expanding anything in the directory name.
    #[cfg(unix)]
    #[test]
    fn user_shell_command_line_round_trips_through_sh() {
        let root = tempfile::tempdir().expect("tempdir");
        let root = root.path().canonicalize().expect("canonical tempdir");
        let dir = root.join("it's a $(touch pwned) `touch pwned2` dir");
        std::fs::create_dir(&dir).expect("create hostile dir");
        let dir_str = dir.to_str().expect("utf-8 path");

        let inner = crate::session_manager::terminal::build_shell_command("pwd -P", Some(dir_str))
            .expect("quotable cwd");
        let line = build_user_shell_command_line("/bin/sh", &inner);

        let output = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(&line)
            .current_dir(&root)
            .output()
            .expect("run /bin/sh");
        assert!(output.status.success(), "sh failed: {line}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim_end(), dir_str);
        assert!(!root.join("pwned").exists());
        assert!(!root.join("pwned2").exists());
    }

    #[test]
    fn test_build_final_shell_cd_command() {
        assert_eq!(build_final_shell_cd_command("/bin/zsh", None), "");
        assert_eq!(
            build_final_shell_cd_command("/bin/zsh", Some(Path::new("/tmp/project"))),
            ""
        );
        assert_eq!(
            build_final_shell_cd_command("/bin/bash", Some(Path::new("/tmp/project O'Brien"))),
            "cd '/tmp/project O'\"'\"'Brien' || exit 1\n"
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_get_user_shell_fallback() {
        // $SHELL 未设置时应按平台 fallback
        // 此测试验证 fallback 逻辑，但不验证环境变量值（取决于运行环境）
        let shell = get_user_shell();
        // 至少应返回一个合法的绝对路径
        assert!(valid_user_shell_path(&shell));
        // basename 应为合法 shell 名
        let basename = shell.rsplit('/').next().unwrap_or("sh");
        assert!(["sh", "bash", "zsh", "fish", "dash"].contains(&basename));
    }

    #[cfg(unix)]
    #[test]
    fn test_valid_user_shell_path() {
        let temp = tempfile::tempdir().expect("temp dir should be created");
        let executable_zsh = temp.path().join("zsh");
        std::fs::write(&executable_zsh, "#!/usr/bin/env sh\n")
            .expect("shell fixture should be written");
        set_test_executable(&executable_zsh, true);

        let executable_fish_dir = temp.path().join("homebrew dir/bin");
        std::fs::create_dir_all(&executable_fish_dir)
            .expect("shell fixture directory should be created");
        let executable_fish = executable_fish_dir.join("fish");
        std::fs::write(&executable_fish, "#!/usr/bin/env sh\n")
            .expect("shell fixture should be written");
        set_test_executable(&executable_fish, true);

        let non_executable_bash = temp.path().join("bash");
        std::fs::write(&non_executable_bash, "#!/usr/bin/env sh\n")
            .expect("shell fixture should be written");
        set_test_executable(&non_executable_bash, false);

        assert!(valid_user_shell_path(&executable_zsh.to_string_lossy()));
        assert!(valid_user_shell_path(&executable_fish.to_string_lossy()));
        assert!(!valid_user_shell_path(""));
        assert!(!valid_user_shell_path("zsh"));
        assert!(!valid_user_shell_path(
            &temp.path().join("missing/zsh").to_string_lossy()
        ));
        assert!(!valid_user_shell_path(
            &non_executable_bash.to_string_lossy()
        ));
        assert!(!valid_user_shell_path(
            &temp.path().join("zsh; rm -rf /").to_string_lossy()
        ));
        assert!(!valid_user_shell_path(&format!(
            "{}\n/bin/bash",
            executable_zsh.to_string_lossy()
        )));
        assert!(!valid_user_shell_path("/usr/bin/powershell"));
    }

    #[test]
    fn resolve_launch_cwd_accepts_existing_directory() {
        let resolved =
            resolve_launch_cwd(Some(std::env::temp_dir().to_string_lossy().into_owned()))
                .expect("temp dir should resolve")
                .expect("temp dir should be present");

        assert!(resolved.is_dir());
    }

    #[test]
    fn resolve_launch_cwd_rejects_missing_directory() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock should be after epoch")
            .as_nanos();
        let missing = std::env::temp_dir().join(format!("cc-switch-missing-{unique}"));

        let error = resolve_launch_cwd(Some(missing.to_string_lossy().into_owned()))
            .expect_err("missing directory should fail");

        assert!(error.contains("目录不存在"));
    }

    #[test]
    fn write_claude_config_roundtrip() {
        let env_vars = vec![
            (
                "ANTHROPIC_AUTH_TOKEN".to_string(),
                "sk-test-123".to_string(),
            ),
            (
                "ANTHROPIC_BASE_URL".to_string(),
                "https://api.example.com".to_string(),
            ),
        ];

        let path = write_claude_config("provider/../1", &env_vars)
            .expect("claude config should be written");
        let raw = std::fs::read_to_string(&path);
        #[cfg(unix)]
        let mode = unix_file_mode(&path);
        let _ = std::fs::remove_file(&path);

        assert_eq!(path.parent(), Some(std::env::temp_dir().as_path()));
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("config file name should be UTF-8");
        assert!(name.starts_with("claude_provider____1_"), "{name}");
        assert!(name.ends_with(".json"), "{name}");
        #[cfg(unix)]
        assert_eq!(mode, 0o600);

        let json: serde_json::Value =
            serde_json::from_str(&raw.expect("config readable")).expect("config is valid JSON");
        assert_eq!(
            json,
            serde_json::json!({
                "env": {
                    "ANTHROPIC_AUTH_TOKEN": "sk-test-123",
                    "ANTHROPIC_BASE_URL": "https://api.example.com"
                }
            })
        );
    }

    #[test]
    fn launcher_script_removes_config_before_exec() {
        let provider_command =
            "'/bin/bash' -ic 'claude --settings '\"'\"'/tmp/claude_p_x.json'\"'\"''";
        let script = build_provider_launcher_script(
            "/tmp/claude_p_x.json",
            "/tmp/cc_switch_launcher_x.sh",
            provider_command,
            "cd '/tmp/project' || exit 1\n",
            "exec '/bin/bash'",
        );
        let lines: Vec<&str> = script.lines().collect();
        let position = |needle: &str| {
            lines
                .iter()
                .position(|line| *line == needle)
                .unwrap_or_else(|| panic!("missing line {needle:?} in:\n{script}"))
        };

        assert_eq!(lines[0], "#!/usr/bin/env sh");
        assert!(lines[1].starts_with("trap ") && lines[1].ends_with(" EXIT"));
        let provider_idx = position(provider_command);
        let rm_idx = position("rm -f -- '/tmp/claude_p_x.json' '/tmp/cc_switch_launcher_x.sh'");
        let cd_idx = position("cd '/tmp/project' || exit 1");
        let exec_idx = position("exec '/bin/bash'");
        assert!(
            provider_idx < rm_idx,
            "rm must run after the provider:\n{script}"
        );
        assert!(
            rm_idx < cd_idx,
            "rm must run before the final cd:\n{script}"
        );
        assert!(cd_idx < exec_idx, "exec must come last:\n{script}");
        assert_eq!(exec_idx, lines.len() - 1);
    }

    #[test]
    fn launcher_script_quotes_paths() {
        let config_path = "/tmp/dir with space/it's $HOME `id`.json";
        let script_path = "/tmp/dir with space/launcher \"x\".sh";
        let script =
            build_provider_launcher_script(config_path, script_path, "true", "", "exec true");

        let cleanup = format!(
            "rm -f -- {} {}",
            shell_single_quote(config_path),
            shell_single_quote(script_path)
        );
        assert_eq!(
            cleanup,
            r#"rm -f -- '/tmp/dir with space/it'"'"'s $HOME `id`.json' '/tmp/dir with space/launcher "x".sh'"#
        );
        assert!(
            script.contains(&format!("\ntrap {} EXIT\n", shell_single_quote(&cleanup))),
            "trap must single-quote the whole cleanup command:\n{script}"
        );
        assert!(script.contains(&format!("\n{cleanup}\n")), "{script}");
        assert!(
            script.contains(&format!("\necho {}\n", shell_single_quote(config_path))),
            "config path must not be expanded by echo:\n{script}"
        );
        assert!(!script.contains(&format!("\"{config_path}\"")), "{script}");
    }

    /// Run the generated launcher with `sh`: both the explicit cleanup line (before `exec`)
    /// and the EXIT trap (early exit) must delete the config and the script, even for hostile paths.
    #[cfg(unix)]
    #[test]
    fn launcher_script_deletes_config_and_itself_when_run() {
        let dir = tempfile::tempdir().expect("temp dir should be created");

        for (provider_command, final_cd_command) in [
            // Normal path: provider exits, the explicit cleanup line runs, then `exec`
            // (POSIX shells do not run the EXIT trap on `exec`).
            ("true", "cd '/' || exit 1\n"),
            // Early-exit path: the script exits before reaching the cleanup line, so only
            // the (nested-quoted) EXIT trap can delete the files.
            ("exit 3", ""),
        ] {
            let config = dir.path().join("cfg it's $HOME `id`.json");
            let script = dir.path().join("launcher \"x\" $(id).sh");
            std::fs::write(&config, "{\"env\":{}}").expect("config fixture should be written");
            let content = build_provider_launcher_script(
                &config.to_string_lossy(),
                &script.to_string_lossy(),
                provider_command,
                final_cd_command,
                "exec true",
            );
            std::fs::write(&script, content).expect("script fixture should be written");

            let output = std::process::Command::new("sh")
                .arg(&script)
                .output()
                .expect("sh should run the launcher");

            assert!(
                !config.exists(),
                "config must be deleted (provider={provider_command:?}): {output:?}"
            );
            assert!(
                !script.exists(),
                "script must delete itself (provider={provider_command:?}): {output:?}"
            );
        }
    }

    /// Closing the terminal window hangs up the pty: SIGHUP goes to the launcher `sh` (the
    /// session leader) and to the foreground job while the provider still runs. dash does not
    /// run an EXIT trap when an untrapped signal kills it, so the launcher must trap HUP/TERM
    /// itself; otherwise the API-key config stays in the temp dir.
    #[cfg(unix)]
    #[test]
    fn launcher_script_deletes_config_when_shell_gets_hangup_or_term() {
        use std::os::unix::process::CommandExt;

        // (signal, signal the whole process group?, provider sleep seconds)
        for (signal, whole_group, sleep_secs) in [
            // Shell only: the trap is deferred until the provider exits on its own.
            ("HUP", false, 2),
            // Whole group (pty hangup / kill of the terminal job): the provider dies too.
            ("HUP", true, 30),
            ("TERM", true, 30),
        ] {
            let dir = tempfile::tempdir().expect("temp dir should be created");
            let config = dir.path().join("cfg it's.json");
            let script = dir.path().join("launcher.sh");
            let marker = dir.path().join("provider_started");
            std::fs::write(
                &config,
                "{\"env\":{\"ANTHROPIC_AUTH_TOKEN\":\"sk-secret\"}}",
            )
            .expect("config fixture should be written");
            let provider_command = format!(
                "touch {}; sleep {sleep_secs}",
                shell_single_quote(&marker.to_string_lossy())
            );
            let content = build_provider_launcher_script(
                &config.to_string_lossy(),
                &script.to_string_lossy(),
                &provider_command,
                "",
                "exec true",
            );
            std::fs::write(&script, content).expect("script fixture should be written");

            let mut child = std::process::Command::new("sh")
                .arg(&script)
                .process_group(0)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("sh should run the launcher");
            let start = std::time::Instant::now();
            while !marker.exists() {
                assert!(
                    start.elapsed() < std::time::Duration::from_secs(5),
                    "provider command never started"
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
            }

            let target = if whole_group {
                format!("-{}", child.id())
            } else {
                child.id().to_string()
            };
            let killed = std::process::Command::new("kill")
                .args([format!("-{signal}").as_str(), "--", target.as_str()])
                .status()
                .expect("kill should run");
            assert!(killed.success(), "kill -{signal} {target} failed");
            let exit = child.wait().expect("launcher should exit");

            let case = format!("SIG{signal} to {target} (exit={exit:?})");
            assert!(!config.exists(), "API-key config survived {case}");
            assert!(!script.exists(), "launcher script survived {case}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn iterm2_applescript_cold_start_avoids_current_window_before_one_exists() {
        let script = build_macos_iterm2_applescript(Path::new("/tmp/cc_switch_launcher.sh"));

        let cold_start_branch = script
            .split("else\n        activate")
            .nth(1)
            .expect("cold start branch should be present")
            .split("    end if\n    tell current session")
            .next()
            .expect("cold start branch should end before writing command");

        assert!(cold_start_branch.contains("repeat while (count of windows) = 0"));
        assert!(cold_start_branch.contains("create window with default profile"));
        assert!(!cold_start_branch.contains("tell current window"));
        assert!(!cold_start_branch.contains("create tab with default profile"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn iterm2_applescript_keeps_new_tab_behavior_for_existing_windows() {
        let script = build_macos_iterm2_applescript(Path::new("/tmp/cc_switch_launcher.sh"));

        let running_branch = script
            .split("if was_running then")
            .nth(1)
            .expect("already-running branch should be present")
            .split("else\n        activate")
            .next()
            .expect("already-running branch should end before cold start branch");

        assert!(running_branch.contains("if (count of windows) = 0 then"));
        assert!(running_branch.contains("create window with default profile"));
        assert!(running_branch.contains("create tab with default profile"));
    }

    /// Terminal `activate` creates a default empty window on cold start; `launch` does not.
    #[cfg(target_os = "macos")]
    #[test]
    fn terminal_applescript_cold_start_uses_launch_before_do_script() {
        let script = build_macos_terminal_applescript(Path::new("/tmp/cc_switch_launcher.sh"));

        assert!(
            script.contains(r#"set was_running to application "Terminal" is running"#),
            "missing was_running detection:\n{script}"
        );
        // Cold launches avoid `activate` until after `do script`, so no default empty window is created first.
        assert!(
            script.contains(
                "else\n        launch\n        do script launcher_script\n        activate"
            ),
            "cold start should launch before activating:\n{script}"
        );
        // Already-running launches should create a fresh session.
        assert!(
            script.contains(
                "if was_running then\n        activate\n        do script launcher_script\n"
            ),
            "already-running branch should use bare do script:\n{script}"
        );
        assert!(
            script.contains(r#"set launcher_script to "exec sh '/tmp/cc_switch_launcher.sh'""#),
            "Terminal should replace the auto-created shell:\n{script}"
        );
    }

    /// Restored windows should not receive the launcher command.
    #[cfg(target_os = "macos")]
    #[test]
    fn terminal_applescript_does_not_hijack_restored_windows() {
        let script = build_macos_terminal_applescript(Path::new("/tmp/cc_switch_launcher.sh"));
        assert!(
            !script.contains(" in window 1"),
            "should not inject into an existing/restored Terminal window:\n{script}"
        );
        assert!(
            !script.contains("count of windows"),
            "should not infer restored-window safety from window count:\n{script}"
        );
    }

    /// Ghostty cold starts use `initial-command`; warm starts use the scripting dictionary.
    #[cfg(target_os = "macos")]
    #[test]
    fn ghostty_applescript_cold_start_uses_initial_command() {
        let script = build_macos_ghostty_applescript(Path::new("/tmp/cc_switch_launcher.sh"));

        // Warm launches execute through the AppleScript command property, not `open -na ... -e`.
        assert!(
            script.contains(r#"set launcher_command to "sh '/tmp/cc_switch_launcher.sh'""#),
            "missing launcher_command:\n{script}"
        );
        assert!(script.contains("if was_running then"));
        assert!(script.contains("new window with configuration {command:launcher_command}"));
        assert!(
            !script.contains(" --args -e"),
            "should not execute through open -na -e:\n{script}"
        );
        // Cold launches make Ghostty's first default surface execute the launcher.
        assert!(script.contains(r#"set was_running to application "Ghostty" is running"#));
        assert!(
            script.contains(
                r#"do shell script "open -na Ghostty --args --quit-after-last-window-closed=true " & quoted form of ("--initial-command=" & launcher_command)"#
            ),
            "cold start should use initial-command:\n{script}"
        );
        assert!(
            !script.contains("--initial-window=false"),
            "should not rely on initial-window=false:\n{script}"
        );
        assert!(
            !script.contains("delay 0.5"),
            "should not rely on a fixed delay:\n{script}"
        );
        assert!(
            !script.contains("old_ids"),
            "should not track default windows for closing:\n{script}"
        );
        assert!(
            !script.contains("close window"),
            "should not close a default window:\n{script}"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn dash_c_command_wraps_script_path_inside_quoted_arg() {
        // The script path must stay inside the `-c` string, not as a bare argv.
        let s = build_macos_dash_c_command(Path::new("/tmp/cc_switch_launcher_1.sh"));
        assert_eq!(s, "exec sh '/tmp/cc_switch_launcher_1.sh'");

        // Spaces and single quotes must stay shell-safe too.
        let s2 = build_macos_dash_c_command(Path::new("/Users/me/it's dir/x.sh"));
        assert_eq!(s2, r#"exec sh '/Users/me/it'"'"'s dir/x.sh'"#);
    }

    /// AppleScript launchers need both shell-path quoting and AppleScript string quoting.
    #[cfg(target_os = "macos")]
    #[test]
    fn applescript_builders_safely_quote_special_paths() {
        // First shell-quote the path, then wrap the whole command as an AppleScript string.
        let expected = r#""sh '/Users/me/it'\"'\"'s dir/x.sh'""#;
        let p = Path::new("/Users/me/it's dir/x.sh");
        assert_eq!(applescript_launcher_command(p), expected);
        assert_eq!(
            applescript_exec_launcher_command(p),
            r#""exec sh '/Users/me/it'\"'\"'s dir/x.sh'""#
        );
        assert!(
            build_macos_terminal_applescript(p)
                .contains(r#""exec sh '/Users/me/it'\"'\"'s dir/x.sh'""#),
            "Terminal did not quote safely"
        );
        assert!(
            build_macos_iterm2_applescript(p)
                .contains(r#""exec sh '/Users/me/it'\"'\"'s dir/x.sh'""#),
            "iTerm2 did not quote safely"
        );
        assert!(
            build_macos_ghostty_applescript(p).contains(expected),
            "Ghostty did not keep the non-exec launcher"
        );
    }

    #[test]
    fn build_windows_cwd_command_str_uses_cd_for_drive_paths() {
        let command = build_windows_cwd_command_str(r"C:\work\repo");

        assert_eq!(command, "cd /d \"C:\\work\\repo\" || exit /b 1\r\n");
    }

    #[test]
    fn build_windows_cwd_command_str_uses_pushd_for_unc_paths() {
        let command = build_windows_cwd_command_str(r"\\wsl$\Ubuntu\home\coder\repo");

        assert_eq!(
            command,
            "pushd \"\\\\wsl$\\Ubuntu\\home\\coder\\repo\" || exit /b 1\r\n"
        );
    }

    #[test]
    fn build_windows_cwd_command_str_escapes_batch_metacharacters() {
        let command = build_windows_cwd_command_str(r"\\server\share\100%&(test)");

        assert_eq!(
            command,
            "pushd \"\\\\server\\share\\100%%^&^(test^)\" || exit /b 1\r\n"
        );
    }

    #[cfg(target_os = "linux")]
    fn candidate_names(candidates: &[(String, Vec<&'static str>)]) -> Vec<String> {
        candidates.iter().map(|(name, _)| name.clone()).collect()
    }

    #[cfg(target_os = "linux")]
    const DEFAULT_LINUX_TERMINAL_ORDER: &[&str] = &[
        "gnome-terminal",
        "konsole",
        "xfce4-terminal",
        "mate-terminal",
        "lxterminal",
        "alacritty",
        "kitty",
        "ghostty",
    ];

    #[cfg(target_os = "linux")]
    #[test]
    fn candidates_default_order() {
        let candidates = linux_terminal_candidates(None);

        assert_eq!(candidate_names(&candidates), DEFAULT_LINUX_TERMINAL_ORDER);
        assert_eq!(candidates[0].1, vec!["--"]);
        assert_eq!(candidates[1].1, vec!["-e"]);
        assert_eq!(candidates[3].1, vec!["--"]);
        // An empty preference behaves like no preference.
        assert_eq!(linux_terminal_candidates(Some("")), candidates);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn candidates_known_preferred_first_with_own_args() {
        let candidates = linux_terminal_candidates(Some("mate-terminal"));

        assert_eq!(
            candidates[0],
            ("mate-terminal".to_string(), vec!["--"]),
            "known preference keeps its table args"
        );
        assert_eq!(
            candidate_names(&candidates),
            [
                "mate-terminal",
                "gnome-terminal",
                "konsole",
                "xfce4-terminal",
                "lxterminal",
                "alacritty",
                "kitty",
                "ghostty",
            ]
        );
        assert_eq!(linux_terminal_candidates(Some("kitty"))[0].1, vec!["-e"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn candidates_unknown_preferred_gets_dash_e() {
        let candidates = linux_terminal_candidates(Some("foot"));

        assert_eq!(candidates[0], ("foot".to_string(), vec!["-e"]));
        assert_eq!(
            candidate_names(&candidates[1..]),
            DEFAULT_LINUX_TERMINAL_ORDER
        );

        let absolute = linux_terminal_candidates(Some("/opt/term/bin/wezterm"));
        assert_eq!(
            absolute[0],
            ("/opt/term/bin/wezterm".to_string(), vec!["-e"])
        );
        assert_eq!(absolute.len(), DEFAULT_LINUX_TERMINAL_ORDER.len() + 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn candidates_have_no_duplicates() {
        for preferred in [None, Some("gnome-terminal"), Some("ghostty"), Some("foot")] {
            let names = candidate_names(&linux_terminal_candidates(preferred));
            let unique: std::collections::HashSet<_> = names.iter().collect();
            assert_eq!(unique.len(), names.len(), "duplicates for {preferred:?}");
        }
    }

    #[cfg(target_os = "linux")]
    fn write_test_program(path: &Path, executable: bool) {
        std::fs::write(path, "#!/bin/sh\n").expect("program fixture should be written");
        set_test_executable(path, executable);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn find_executable_finds_exec_file_in_path() {
        let temp = tempfile::tempdir().expect("temp dir should be created");
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        let extra = temp.path().join("extra");
        for dir in [&first, &second, &extra] {
            std::fs::create_dir(dir).expect("fixture dir should be created");
        }
        write_test_program(&second.join("konsole"), true);
        write_test_program(&extra.join("konsole"), true);
        write_test_program(&extra.join("kitty"), true);

        let path_var = std::env::join_paths([&first, &second]).expect("PATH should join");

        assert_eq!(
            find_executable("konsole", Some(&path_var), &[extra.as_path()]),
            Some(second.join("konsole")),
            "PATH entries win over the extra dirs"
        );
        assert_eq!(
            find_executable("kitty", Some(&path_var), &[extra.as_path()]),
            Some(extra.join("kitty")),
            "the extra dirs are searched after PATH"
        );
        assert_eq!(
            find_executable("kitty", None, &[extra.as_path()]),
            Some(extra.join("kitty")),
            "a missing PATH still searches the extra dirs"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn find_executable_skips_non_executable() {
        let temp = tempfile::tempdir().expect("temp dir should be created");
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        std::fs::create_dir(&first).expect("fixture dir should be created");
        std::fs::create_dir(&second).expect("fixture dir should be created");
        write_test_program(&first.join("alacritty"), false);
        write_test_program(&second.join("alacritty"), true);

        let path_var = std::env::join_paths([&first, &second]).expect("PATH should join");

        assert_eq!(
            find_executable("alacritty", Some(&path_var), &[]),
            Some(second.join("alacritty"))
        );
        assert_eq!(
            find_executable("alacritty", Some(first.as_os_str()), &[]),
            None
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn find_executable_skips_directories() {
        let temp = tempfile::tempdir().expect("temp dir should be created");
        let dir_entry = temp.path().join("ghostty");
        std::fs::create_dir(&dir_entry).expect("fixture dir should be created");
        set_test_executable(&dir_entry, true);

        assert_eq!(
            find_executable("ghostty", Some(temp.path().as_os_str()), &[]),
            None
        );
        assert_eq!(
            find_executable(&dir_entry.to_string_lossy(), None, &[]),
            None
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn find_executable_follows_symlink_and_returns_link_path() {
        let temp = tempfile::tempdir().expect("temp dir should be created");
        let real_dir = temp.path().join("real");
        let link_dir = temp.path().join("links");
        std::fs::create_dir(&real_dir).expect("fixture dir should be created");
        std::fs::create_dir(&link_dir).expect("fixture dir should be created");
        let target = real_dir.join("gnome-terminal.real");
        write_test_program(&target, true);
        let link = link_dir.join("x-terminal-emulator");
        std::os::unix::fs::symlink(&target, &link).expect("symlink should be created");
        let dangling = link_dir.join("dangling");
        std::os::unix::fs::symlink(real_dir.join("missing"), &dangling)
            .expect("symlink should be created");

        assert_eq!(
            find_executable("x-terminal-emulator", Some(link_dir.as_os_str()), &[]),
            Some(link),
            "the symlink itself is returned, not its target"
        );
        assert_eq!(
            find_executable("dangling", Some(link_dir.as_os_str()), &[]),
            None
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn find_executable_checks_absolute_name_directly() {
        let temp = tempfile::tempdir().expect("temp dir should be created");
        let program = temp.path().join("my-term");
        write_test_program(&program, true);
        let other = tempfile::tempdir().expect("temp dir should be created");

        assert_eq!(
            find_executable(
                &program.to_string_lossy(),
                Some(other.path().as_os_str()),
                &[other.path()]
            ),
            Some(program.clone())
        );

        set_test_executable(&program, false);
        assert_eq!(find_executable(&program.to_string_lossy(), None, &[]), None);
        assert_eq!(
            find_executable(&temp.path().join("missing").to_string_lossy(), None, &[]),
            None
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn find_executable_returns_none_when_missing() {
        let temp = tempfile::tempdir().expect("temp dir should be created");
        write_test_program(&temp.path().join("kitty"), true);

        assert_eq!(
            find_executable("konsole", Some(temp.path().as_os_str()), &[temp.path()]),
            None
        );
        assert_eq!(
            find_executable("", Some(temp.path().as_os_str()), &[]),
            None
        );
        // Relative PATH entries are not resolved against the app's working directory.
        assert_eq!(
            find_executable("kitty", Some(std::ffi::OsStr::new("relative-dir")), &[]),
            None
        );
    }
}
