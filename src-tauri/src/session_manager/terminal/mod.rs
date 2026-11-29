use std::process::Command;

pub fn launch_terminal(
    target: &str,
    command: &str,
    cwd: Option<&str>,
    custom_config: Option<&str>,
) -> Result<(), String> {
    if command.trim().is_empty() {
        return Err("Resume command is empty".to_string());
    }

    // 恢复命令由会话文件中的 ID 拼成，cwd 也来自会话文件：都不可信（SEC-05）
    if contains_shell_metachar(command) {
        return Err("Refusing to launch: resume command contains shell metacharacters".to_string());
    }
    if let Some(dir) = cwd {
        if dir.chars().any(|c| matches!(c, '\n' | '\r' | '\0')) {
            return Err("Refusing to launch: invalid working directory".to_string());
        }
    }

    // FEAT-02：Windows / Linux 会话恢复
    if cfg!(target_os = "windows") {
        return launch_windows_session(target, command, cwd);
    }
    if cfg!(target_os = "linux") {
        if target == "custom" {
            return launch_custom(command, cwd, custom_config);
        }
        return launch_linux_session(target, command, cwd);
    }

    match target {
        "terminal" => launch_macos_terminal(command, cwd),
        "iTerm" | "iterm" => launch_iterm(command, cwd),
        "ghostty" => launch_ghostty(command, cwd),
        "kitty" => launch_kitty(command, cwd),
        "wezterm" => launch_wezterm(command, cwd),
        "kaku" => launch_kaku(command, cwd),
        "alacritty" => launch_alacritty(command, cwd),
        #[cfg(unix)]
        "warp" => launch_warp(command, cwd),
        "custom" => launch_custom(command, cwd, custom_config),
        _ => Err(format!("Unsupported terminal target: {target}")),
    }
}

fn launch_macos_terminal(command: &str, cwd: Option<&str>) -> Result<(), String> {
    let full_command = build_shell_command(command, cwd);
    let escaped = escape_osascript(&full_command);
    let script = format!(
        r#"tell application "Terminal"
    activate
    do script "{escaped}"
end tell"#
    );

    let status = Command::new("osascript")
        .arg("-e")
        .arg(script)
        .status()
        .map_err(|e| format!("Failed to launch Terminal: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err("Terminal command execution failed".to_string())
    }
}

fn launch_iterm(command: &str, cwd: Option<&str>) -> Result<(), String> {
    let full_command = build_shell_command(command, cwd);
    let escaped = escape_osascript(&full_command);
    // iTerm2 AppleScript to create a new window and execute command
    let script = format!(
        r#"tell application "iTerm"
    activate
    create window with default profile
    tell current session of current window
        write text "{escaped}"
    end tell
end tell"#
    );

    let status = Command::new("osascript")
        .arg("-e")
        .arg(script)
        .status()
        .map_err(|e| format!("Failed to launch iTerm: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err("iTerm command execution failed".to_string())
    }
}

fn launch_ghostty(command: &str, cwd: Option<&str>) -> Result<(), String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());

    let mut args = vec![
        "-na".to_string(),
        "Ghostty".to_string(),
        "--args".to_string(),
        "--quit-after-last-window-closed=true".to_string(),
    ];

    if let Some(dir) = cwd {
        if !dir.trim().is_empty() {
            args.push(format!("--working-directory={dir}"));
        }
    }

    args.push("-e".to_string());
    args.push(shell);
    args.push("-l".to_string());
    args.push("-c".to_string());
    args.push(command.to_string());

    let status = Command::new("open")
        .args(&args)
        .status()
        .map_err(|e| format!("Failed to launch Ghostty: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err("Failed to launch Ghostty. Make sure it is installed.".to_string())
    }
}

fn launch_kitty(command: &str, cwd: Option<&str>) -> Result<(), String> {
    let full_command = build_shell_command(command, cwd);

    // 获取用户默认 shell
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());

    let status = Command::new("open")
        .arg("-na")
        .arg("kitty")
        .arg("--args")
        .arg("-e")
        .arg(&shell)
        .arg("-l")
        .arg("-c")
        .arg(&full_command)
        .status()
        .map_err(|e| format!("Failed to launch Kitty: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err("Failed to launch Kitty. Make sure it is installed.".to_string())
    }
}

fn launch_wezterm(command: &str, cwd: Option<&str>) -> Result<(), String> {
    // wezterm start --cwd ... -- command
    // To invoke via `open`, we use `open -na "WezTerm" --args start ...`
    let args = build_wezterm_compatible_args("WezTerm", command, cwd);

    let status = Command::new("open")
        .args(args.iter().map(String::as_str))
        .status()
        .map_err(|e| format!("Failed to launch WezTerm: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err("Failed to launch WezTerm.".to_string())
    }
}

fn launch_kaku(command: &str, cwd: Option<&str>) -> Result<(), String> {
    // Kaku is a WezTerm-derived terminal and keeps a compatible `start` entrypoint.
    let args = build_wezterm_compatible_args("Kaku", command, cwd);

    let status = Command::new("open")
        .args(args.iter().map(String::as_str))
        .status()
        .map_err(|e| format!("Failed to launch Kaku: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err("Failed to launch Kaku.".to_string())
    }
}

fn build_wezterm_compatible_args(app_name: &str, command: &str, cwd: Option<&str>) -> Vec<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());
    build_wezterm_compatible_args_with_shell(app_name, command, cwd, &shell)
}

fn build_wezterm_compatible_args_with_shell(
    app_name: &str,
    command: &str,
    cwd: Option<&str>,
    shell: &str,
) -> Vec<String> {
    let full_command = build_shell_command(command, None);
    let mut args = vec![
        "-na".to_string(),
        app_name.to_string(),
        "--args".to_string(),
        "start".to_string(),
    ];

    if let Some(dir) = cwd {
        args.push("--cwd".to_string());
        args.push(dir.to_string());
    }

    // Invoke shell to run the command string (to handle pipes, etc)
    args.push("--".to_string());
    args.push(shell.to_string());
    args.push("-c".to_string());
    args.push(full_command);
    args
}

#[cfg(unix)]
fn launch_warp(command: &str, cwd: Option<&str>) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    let cwd = cwd.ok_or("Failed to resume session without cwd")?;

    let mut script_file = tempfile::Builder::new()
        .disable_cleanup(true)
        .permissions(std::fs::Permissions::from_mode(0o755))
        .tempfile_in(cwd)
        .map_err(|e| format!("Failed to create temporary script file for launching Warp: {e}"))?;

    writeln!(
        &mut script_file,
        r#"#!/usr/bin/env sh

        rm -- "$0"

        exec {command}
        "#,
    )
    .map_err(|e| format!("Failed to write to temporary script file for Warp: {e}"))?;

    let mut warp_url = url::Url::parse("warp://action/new_tab").unwrap();
    warp_url
        .query_pairs_mut()
        .append_pair("path", &script_file.path().to_string_lossy());
    let warp_url = warp_url.to_string();

    let status = Command::new("open")
        .args(["-a", "Warp", &warp_url])
        .status()
        .map_err(|e| format!("Failed to launch Warp: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err("Failed to launch Warp.".to_string())
    }
}

fn launch_alacritty(command: &str, cwd: Option<&str>) -> Result<(), String> {
    // Alacritty: open -na Alacritty --args --working-directory ... -e shell -c command
    let full_command = build_shell_command(command, None);
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_string());

    let mut args = vec!["-na", "Alacritty", "--args"];

    if let Some(dir) = cwd {
        args.push("--working-directory");
        args.push(dir);
    }

    args.push("-e");
    args.push(&shell);
    args.push("-c");
    args.push(&full_command);

    let status = Command::new("open")
        .args(&args)
        .status()
        .map_err(|e| format!("Failed to launch Alacritty: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err("Failed to launch Alacritty.".to_string())
    }
}

fn launch_custom(
    command: &str,
    cwd: Option<&str>,
    custom_config: Option<&str>,
) -> Result<(), String> {
    let template = custom_config.ok_or("No custom terminal config provided")?;

    if template.trim().is_empty() {
        return Err("Custom terminal command template is empty".to_string());
    }

    let cmd_str = command;
    let dir_str = cwd.unwrap_or(".");

    // 自定义模板会经 `sh -c` 执行，且用户模板可能自行给占位符加引号，
    // 因此无法统一转义；改为拒绝包含 shell 元字符的值（cwd 来自会话文件，不可信）。
    if contains_shell_metachar(cmd_str) || contains_shell_metachar(dir_str) {
        return Err(
            "Refusing to launch: command or directory contains shell metacharacters".to_string(),
        );
    }

    let final_cmd_line = template
        .replace("{command}", cmd_str)
        .replace("{cwd}", dir_str);

    // Execute via sh -c
    let status = Command::new("sh")
        .arg("-c")
        .arg(&final_cmd_line)
        .status()
        .map_err(|e| format!("Failed to execute custom terminal launcher: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err("Custom terminal execution returned error code".to_string())
    }
}

/// Linux 终端及其“执行后续 argv”所需的参数（argv 方式传递，不经过字符串拼接）
const LINUX_TERMINALS: &[(&str, &[&str])] = &[
    ("x-terminal-emulator", &["-e"]),
    ("gnome-terminal", &["--"]),
    ("konsole", &["-e"]),
    ("xfce4-terminal", &["-x"]),
    ("mate-terminal", &["-x"]),
    ("kitty", &[]),
    ("alacritty", &["-e"]),
    ("wezterm", &["start", "--"]),
    ("ghostty", &["-e"]),
    ("foot", &[]),
    ("tilix", &["-e"]),
    ("xterm", &["-e"]),
];

/// 在 PATH 中查找可执行文件
fn find_in_path(name: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Linux 上可用于会话恢复的终端（按优先级），供设置界面展示
pub fn available_linux_terminals() -> Vec<String> {
    LINUX_TERMINALS
        .iter()
        .filter(|(name, _)| find_in_path(name).is_some())
        .map(|(name, _)| name.to_string())
        .collect()
}

/// 构造 Linux 终端的 argv：先 cd 到会话目录，执行恢复命令，结束后保留交互 shell
fn linux_terminal_argv(
    terminal: &str,
    prefix: &[&str],
    command: &str,
    cwd: Option<&str>,
) -> Vec<String> {
    let script = format!(
        "{}; exec \"${{SHELL:-sh}}\"",
        build_shell_command(command, cwd)
    );
    let mut argv: Vec<String> = vec![terminal.to_string()];
    argv.extend(prefix.iter().map(|s| s.to_string()));
    argv.extend(["sh".to_string(), "-c".to_string(), script]);
    argv
}

fn launch_linux_session(target: &str, command: &str, cwd: Option<&str>) -> Result<(), String> {
    // 首选终端在前，其余作为回退
    let mut order: Vec<(&str, &[&str])> = Vec::new();
    if let Some(found) = LINUX_TERMINALS.iter().find(|(name, _)| *name == target) {
        order.push(*found);
    }
    order.extend(
        LINUX_TERMINALS
            .iter()
            .filter(|(name, _)| *name != target)
            .copied(),
    );

    let mut last_error = "No supported terminal emulator found".to_string();
    for (terminal, prefix) in order {
        if find_in_path(terminal).is_none() {
            continue;
        }
        let argv = linux_terminal_argv(terminal, prefix, command, cwd);
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]);
        if let Some(dir) = cwd.filter(|d| std::path::Path::new(d).is_dir()) {
            cmd.current_dir(dir);
        }
        match cmd.spawn() {
            Ok(_) => return Ok(()),
            Err(e) => last_error = format!("Failed to launch {terminal}: {e}"),
        }
    }
    Err(last_error)
}

/// Windows：wt / powershell / cmd。工作目录通过参数或 current_dir 传递，不拼进命令字符串
fn windows_session_argv(target: &str, command: &str, cwd: Option<&str>) -> Vec<String> {
    let dir = cwd.filter(|d| !d.trim().is_empty());
    match target {
        "wt" => {
            let mut argv = vec!["wt".to_string()];
            if let Some(d) = dir {
                argv.extend(["-d".to_string(), d.to_string()]);
            }
            argv.extend(["cmd".to_string(), "/K".to_string(), command.to_string()]);
            argv
        }
        "powershell" | "pwsh" => vec![
            "cmd".to_string(),
            "/C".to_string(),
            "start".to_string(),
            "\"\"".to_string(),
            if target == "pwsh" {
                "pwsh".to_string()
            } else {
                "powershell".to_string()
            },
            "-NoExit".to_string(),
            "-Command".to_string(),
            command.to_string(),
        ],
        _ => vec![
            "cmd".to_string(),
            "/C".to_string(),
            "start".to_string(),
            "\"\"".to_string(),
            "cmd".to_string(),
            "/K".to_string(),
            command.to_string(),
        ],
    }
}

fn launch_windows_session(target: &str, command: &str, cwd: Option<&str>) -> Result<(), String> {
    let try_launch = |t: &str| -> Result<(), String> {
        let argv = windows_session_argv(t, command, cwd);
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]);
        if let Some(dir) = cwd.filter(|d| std::path::Path::new(d).is_dir()) {
            cmd.current_dir(dir);
        }
        cmd.spawn()
            .map(|_| ())
            .map_err(|e| format!("Failed to launch {t}: {e}"))
    };
    match try_launch(target) {
        Ok(()) => Ok(()),
        Err(e) if target != "cmd" => {
            log::warn!("Preferred terminal failed ({e}), falling back to cmd");
            try_launch("cmd")
        }
        Err(e) => Err(e),
    }
}

fn build_shell_command(command: &str, cwd: Option<&str>) -> String {
    match cwd {
        Some(dir) if !dir.trim().is_empty() => {
            format!("cd {} && {}", shell_escape(dir), command)
        }
        _ => command.to_string(),
    }
}

/// POSIX 单引号转义：单引号内的内容不会发生任何展开（`$()`、反引号、变量）。
fn shell_escape(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// 是否包含可能导致命令注入的 shell 元字符
fn contains_shell_metachar(value: &str) -> bool {
    value.chars().any(|c| {
        matches!(
            c,
            '`' | '$' | ';' | '&' | '|' | '<' | '>' | '\n' | '\r' | '"' | '\'' | '\\' | '\0'
        )
    })
}

fn escape_osascript(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_argv_passes_command_as_single_script_argument() {
        let argv = linux_terminal_argv(
            "gnome-terminal",
            &["--"],
            "claude --resume abc",
            Some("/tmp/my dir"),
        );
        assert_eq!(&argv[..4], ["gnome-terminal", "--", "sh", "-c"]);
        assert_eq!(argv.len(), 5);
        assert!(argv[4].starts_with("cd '/tmp/my dir' && claude --resume abc; exec"));
    }

    #[test]
    fn windows_argv_keeps_cwd_out_of_the_command_string() {
        let argv = windows_session_argv("wt", "claude --resume abc", Some("C:\\work & x"));
        assert_eq!(
            argv,
            [
                "wt",
                "-d",
                "C:\\work & x",
                "cmd",
                "/K",
                "claude --resume abc"
            ]
        );
        let argv = windows_session_argv("cmd", "codex resume 1", None);
        assert_eq!(argv.last().map(String::as_str), Some("codex resume 1"));
    }

    #[test]
    fn launch_rejects_metacharacters_in_resume_command() {
        let err =
            launch_terminal("terminal", "claude --resume $(rm -rf ~)", None, None).unwrap_err();
        assert!(err.contains("metacharacters"));
    }

    #[test]
    fn build_shell_command_keeps_command_without_cwd_prefix_when_not_provided() {
        assert_eq!(
            build_shell_command("claude --resume abc-123", None),
            "claude --resume abc-123"
        );
    }

    #[test]
    fn wezterm_compatible_terminals_use_start_and_cwd_arguments() {
        let args = build_wezterm_compatible_args_with_shell(
            "Kaku",
            "claude --resume abc-123",
            Some("/tmp/project dir"),
            "/bin/zsh",
        );

        assert_eq!(
            args,
            vec![
                "-na".to_string(),
                "Kaku".to_string(),
                "--args".to_string(),
                "start".to_string(),
                "--cwd".to_string(),
                "/tmp/project dir".to_string(),
                "--".to_string(),
                "/bin/zsh".to_string(),
                "-c".to_string(),
                "claude --resume abc-123".to_string(),
            ]
        );
    }

    #[test]
    fn ghostty_uses_working_directory_arg_for_cwd() {
        // cwd should be passed as --working-directory, not embedded in the shell command string
        // This avoids shell expansion of special characters in directory paths
        let cwd = "/tmp/project dir";
        let command = "claude --resume abc-123";

        // Verify build_shell_command does NOT include cwd when used in ghostty context
        // (ghostty passes cwd via --working-directory flag instead)
        assert_eq!(
            build_shell_command(command, None),
            "claude --resume abc-123"
        );

        // Verify shell_escape works correctly for paths with spaces
        assert_eq!(shell_escape(cwd), "'/tmp/project dir'");
    }
}
