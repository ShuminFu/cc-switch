//! Windows terminal launchers (cmd, PowerShell, Windows Terminal) and the
//! batch-escaping helpers they use. The pure helpers are also compiled for
//! tests on every platform.

#[cfg(target_os = "windows")]
use super::*;
#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
use std::path::Path;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Windows: 根据用户首选终端启动
#[cfg(target_os = "windows")]
pub(crate) fn launch_windows_terminal(
    temp_dir: &std::path::Path,
    config_file: &std::path::Path,
    cwd: Option<&Path>,
) -> Result<(), String> {
    let bat_file = temp_dir.join(format!(
        "{LAUNCH_FILE_PREFIX}claude_{}.bat",
        secure_temp_token()
    ));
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

    write_private_temp_file(&bat_file, content.as_bytes())
        .map_err(|e| crate::tr!("common.writeBatchFileFailed", e))?;

    start_bat_in_preferred_terminal(&bat_file.to_string_lossy())
}

/// Windows: run a .bat in the preferred terminal (cmd, PowerShell or Windows
/// Terminal), falling back to cmd when the preferred one fails.
#[cfg(target_os = "windows")]
pub(crate) fn start_bat_in_preferred_terminal(bat_path: &str) -> Result<(), String> {
    let preferred = crate::settings::get_preferred_terminal();
    let terminal = preferred.as_deref().unwrap_or("cmd");
    let ps_cmd = format!("& '{}'", bat_path);

    // Try the preferred terminal first
    let result = match terminal {
        "powershell" => run_windows_start_command(
            &["powershell", "-NoExit", "-Command", &ps_cmd],
            "PowerShell",
        ),
        "wt" => run_windows_start_command(&["wt", "cmd", "/K", bat_path], "Windows Terminal"),
        _ => run_windows_start_command(&["cmd", "/K", bat_path], "cmd"), // "cmd" or default
    };

    // If preferred terminal fails and it's not the default, try cmd as fallback
    if result.is_err() && terminal != "cmd" {
        log::warn!(
            "首选终端 {} 启动失败，回退到 cmd: {:?}",
            terminal,
            result.as_ref().err()
        );
        return run_windows_start_command(&["cmd", "/K", bat_path], "cmd");
    }

    result
}

pub(crate) fn is_windows_unc_path(path: &str) -> bool {
    path.starts_with(r"\\")
}

pub(crate) fn build_windows_cwd_command_str(path: &str) -> String {
    let escaped = escape_windows_batch_value(path);

    if is_windows_unc_path(path) {
        // `cmd.exe` cannot make a UNC path current via `cd`; `pushd` maps it first.
        format!("pushd \"{escaped}\" || exit /b 1\r\n")
    } else {
        format!("cd /d \"{escaped}\" || exit /b 1\r\n")
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn build_windows_cwd_command(cwd: Option<&Path>) -> String {
    cwd.map(|dir| build_windows_cwd_command_str(&dir.to_string_lossy()))
        .unwrap_or_default()
}

pub(crate) fn escape_windows_batch_value(value: &str) -> String {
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
pub(crate) fn run_windows_start_command(args: &[&str], terminal_name: &str) -> Result<(), String> {
    use std::process::Command;

    let mut full_args = vec!["/C", "start"];
    full_args.extend(args);

    let output = Command::new("cmd")
        .args(&full_args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| crate::tr!("terminal.launchNamedFailed", terminal_name, e))?;

    if !output.status.success() {
        let stderr = decode_command_output(&output.stderr);
        return Err(crate::tr!(
            "terminal.namedExitFailed",
            terminal_name,
            code = format!("{:?}", output.status.code()),
            stderr
        ));
    }

    Ok(())
}
