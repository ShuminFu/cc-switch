//! Terminal launching (REF-05 / SEC-04).
//!
//! - `temp_files`: owner-only, unpredictable temp files under
//!   `$XDG_RUNTIME_DIR/cc-switch` (or the temp dir), plus stale-file cleanup.
//! - `shell`: POSIX user-shell helpers for the macOS/Linux launchers.
//! - `macos` / `linux` / `windows`: per-platform launchers.
//! - `warp`: the single Warp `warp://action/new_tab` implementation.
//! - `session`: session-resume launchers used by `session_manager`.

pub mod session;
#[cfg(any(unix, test))]
mod shell;
mod temp_files;
#[cfg(any(unix, test))]
mod warp;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "windows", test))]
mod windows;

#[cfg(target_os = "linux")]
pub(crate) use linux::*;
#[cfg(target_os = "macos")]
pub(crate) use macos::*;
#[cfg(any(unix, test))]
pub(crate) use shell::*;
pub(crate) use temp_files::*;
#[cfg(any(target_os = "windows", test))]
pub(crate) use windows::*;

use std::path::Path;

/// Validate that the given shell name is one of the allowed shells (user
/// shell resolution here, WSL shell preferences in `commands::misc`).
pub(crate) fn is_valid_shell(shell: &str) -> bool {
    matches!(
        shell.rsplit('/').next().unwrap_or(shell),
        "sh" | "bash" | "zsh" | "fish" | "dash"
    )
}

/// Decode a child process's stdout/stderr (the console code page on Windows).
pub(crate) fn decode_command_output(bytes: &[u8]) -> String {
    #[cfg(target_os = "windows")]
    {
        decode_windows_command_output(bytes)
    }

    #[cfg(not(target_os = "windows"))]
    {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn decode_windows_command_output(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }

    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }

    use windows_sys::Win32::Globalization::{GetACP, GetOEMCP, MultiByteToWideChar};

    fn decode_codepage(bytes: &[u8], codepage: u32) -> Option<String> {
        if codepage == 0 {
            return None;
        }

        let input_len = i32::try_from(bytes.len()).ok()?;
        unsafe {
            let wide_len = MultiByteToWideChar(
                codepage,
                0,
                bytes.as_ptr(),
                input_len,
                std::ptr::null_mut(),
                0,
            );
            if wide_len <= 0 {
                return None;
            }

            let mut wide = vec![0u16; wide_len as usize];
            let written = MultiByteToWideChar(
                codepage,
                0,
                bytes.as_ptr(),
                input_len,
                wide.as_mut_ptr(),
                wide_len,
            );
            if written <= 0 {
                return None;
            }

            Some(String::from_utf16_lossy(&wide[..written as usize]))
        }
    }

    let oem_cp = unsafe { GetOEMCP() };
    if let Some(decoded) = decode_codepage(bytes, oem_cp) {
        return decoded;
    }

    let ansi_cp = unsafe { GetACP() };
    if ansi_cp != oem_cp {
        if let Some(decoded) = decode_codepage(bytes, ansi_cp) {
            return decoded;
        }
    }

    String::from_utf8_lossy(bytes).into_owned()
}

/// The private launch dir, after sweeping abandoned launch files out of it.
fn prepared_launch_dir() -> std::path::PathBuf {
    let dir = launch_temp_dir();
    let removed = sweep_stale_launch_files(&dir, STALE_LAUNCH_FILE_AGE);
    if removed > 0 {
        log::info!("已清理 {removed} 个过期的终端启动临时文件");
    }
    dir
}

/// 创建临时配置文件并启动 claude 终端
/// 使用 --settings 参数传入提供商特定的 API 配置
pub(crate) fn launch_terminal_with_env(
    env_vars: Vec<(String, String)>,
    provider_id: &str,
    cwd: Option<&Path>,
) -> Result<(), String> {
    let temp_dir = prepared_launch_dir();
    // SEC-04：文件名不可预测（随机 token），provider_id 经过清洗，文件以 0600 + O_EXCL 创建
    let config_file = temp_dir.join(format!(
        "{CONFIG_FILE_PREFIX}{}_{}.json",
        sanitize_temp_label(provider_id),
        secure_temp_token()
    ));

    // 创建并写入配置文件
    write_claude_config(&config_file, &env_vars)?;

    #[cfg(target_os = "macos")]
    let result = launch_macos_terminal(&config_file, cwd);

    #[cfg(target_os = "linux")]
    let result = launch_linux_terminal(&config_file, cwd);

    #[cfg(target_os = "windows")]
    let result = launch_windows_terminal(&temp_dir, &config_file, cwd);

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    let result: Result<(), String> = {
        let _ = cwd;
        Err(crate::tr!("terminal.unsupportedOs"))
    };

    if result.is_err() {
        let _ = std::fs::remove_file(&config_file);
    }
    result
}

/// 写入 claude 配置文件
pub(crate) fn write_claude_config(
    config_file: &std::path::Path,
    env_vars: &[(String, String)],
) -> Result<(), String> {
    let mut config_obj = serde_json::Map::new();
    let mut env_obj = serde_json::Map::new();

    for (key, value) in env_vars {
        env_obj.insert(key.clone(), serde_json::Value::String(value.clone()));
    }

    config_obj.insert("env".to_string(), serde_json::Value::Object(env_obj));

    let config_json = serde_json::to_string_pretty(&config_obj)
        .map_err(|e| crate::tr!("common.serializeConfigFailed", e))?;

    write_private_temp_file(config_file, config_json.as_bytes())
        .map_err(|e| crate::tr!("terminal.writeConfigFailed", e))
}

/// 打开用户首选终端并在其中执行一段可信命令脚本。脚本尾部 `read -r` / `pause`
/// 是刻意设计的——让命令退出后窗口不要瞬间关闭，用户才看得到 `command
/// not found` / `ModuleNotFoundError` 这类诊断信息。
///
/// **Security**：`command_line` 会被原样拼进 shell/batch 脚本，调用方必须
/// 保证它是可信字符串（当前只由后端硬编码调用）。
pub(crate) fn launch_terminal_running(command_line: &str, label: &str) -> Result<(), String> {
    let temp_dir = prepared_launch_dir();
    let pid = std::process::id();
    let label_for_file = sanitize_temp_label(label);

    #[cfg(unix)]
    {
        let script_file = temp_dir.join(format!(
            "{LAUNCH_FILE_PREFIX}{label_for_file}_{pid}_{}.sh",
            secure_temp_token()
        ));
        let script_content = format!(
            r#"#!/usr/bin/env sh
trap 'rm -f "{script_path}"' EXIT
echo "[cc-switch] Starting: {label}"
echo ""
{cmd}
echo ""
echo "[cc-switch] Command exited. Press Enter to close."
read -r _
"#,
            script_path = script_file.display(),
            label = label,
            cmd = command_line,
        );
        write_private_script(&script_file, script_content.as_bytes())
            .map_err(|e| crate::tr!("terminal.writeScriptFailed", e))?;

        #[cfg(target_os = "macos")]
        return open_script_in_preferred_terminal(&script_file);

        #[cfg(target_os = "linux")]
        return spawn_script_in_terminal(&script_file);

        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = std::fs::remove_file(&script_file);
            Err(crate::tr!("terminal.unsupportedOs"))
        }
    }

    #[cfg(target_os = "windows")]
    {
        let bat_file = temp_dir.join(format!(
            "{LAUNCH_FILE_PREFIX}{label_for_file}_{pid}_{}.bat",
            secure_temp_token()
        ));
        let content = format!(
            "@echo off\r\necho [cc-switch] Starting: {label}\r\necho.\r\n{cmd}\r\necho.\r\necho [cc-switch] Command exited. Press any key to close.\r\npause >nul\r\ndel \"%~f0\" >nul 2>&1\r\n",
            label = label,
            cmd = command_line,
        );
        write_private_temp_file(&bat_file, content.as_bytes())
            .map_err(|e| crate::tr!("common.writeBatchFileFailed", e))?;

        let result = start_bat_in_preferred_terminal(&bat_file.to_string_lossy());

        // The .bat self-deletes (`del "%~f0"`) after it runs, but that only
        // fires if *some* terminal actually launched it. If every attempt
        // failed, sweep the temp file ourselves to avoid pollution.
        if result.is_err() {
            let _ = std::fs::remove_file(&bat_file);
        }
        result
    }

    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let _ = (temp_dir, pid, command_line, label_for_file);
        Err(crate::tr!("terminal.unsupportedOs"))
    }
}
