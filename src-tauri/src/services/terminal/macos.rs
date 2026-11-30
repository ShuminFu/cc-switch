//! macOS terminal launchers (Terminal.app, iTerm2, Ghostty, Warp, and the
//! `open -na` family: Alacritty, kitty, WezTerm, Kaku).

use super::*;
use std::path::Path;

/// macOS: 根据用户首选终端启动
pub(crate) fn launch_macos_terminal(
    config_file: &std::path::Path,
    cwd: Option<&Path>,
) -> Result<(), String> {
    let shell = get_user_shell();
    let exec_line = build_exec_line(&shell, cwd);
    let final_cd_command = build_final_shell_cd_command(&shell, cwd);

    let script_file = launch_temp_dir().join(format!(
        "{LAUNCH_FILE_PREFIX}launcher_{}.sh",
        secure_temp_token()
    ));
    let config_path = config_file.to_string_lossy();
    let provider_command = build_provider_command_line(&shell, &config_path, cwd);

    // Write the shell script to a temp file
    // 脚本使用 POSIX sh 语法确保可移植性，exec 行切换到用户交互式 shell
    let script_content = format!(
        r#"#!/usr/bin/env sh
trap 'rm -f "{config_path}" "{script_file}"' EXIT
echo "Using provider-specific claude config:"
echo "{config_path}"
{provider_command}
{final_cd_command}
{exec_line}
"#,
        config_path = config_path,
        script_file = script_file.display(),
        provider_command = provider_command,
        final_cd_command = final_cd_command,
        exec_line = exec_line,
    );

    // SEC-04: created 0700 + O_EXCL in one step.
    write_private_script(&script_file, script_content.as_bytes())
        .map_err(|e| crate::tr!("terminal.writeScriptFailed", e))?;

    open_script_in_preferred_terminal(&script_file)
}

/// macOS: run `script_file` in the user's preferred terminal, falling back to
/// Terminal.app when the preferred one fails.
pub(crate) fn open_script_in_preferred_terminal(script_file: &Path) -> Result<(), String> {
    let preferred = crate::settings::get_preferred_terminal();
    let terminal = preferred.as_deref().unwrap_or("terminal");

    // Note: Kitty doesn't need the -e flag, others do
    let result = match terminal {
        "iterm2" => launch_macos_iterm2(script_file),
        "warp" => launch_macos_warp(script_file),
        "alacritty" => launch_macos_open_app("Alacritty", script_file, true),
        "kitty" => launch_macos_open_app("kitty", script_file, false),
        "ghostty" => launch_macos_ghostty(script_file),
        "wezterm" => launch_macos_open_app("WezTerm", script_file, true),
        "kaku" => launch_macos_open_app("Kaku", script_file, true),
        _ => launch_macos_terminal_app(script_file),
    };

    // If preferred terminal fails and it's not the default, try Terminal.app as fallback
    if result.is_err() && terminal != "terminal" {
        log::warn!(
            "首选终端 {} 启动失败，回退到 Terminal.app: {:?}",
            terminal,
            result.as_ref().err()
        );
        return launch_macos_terminal_app(script_file);
    }

    result
}

/// macOS: Warp. Runs the launcher through the shared Warp URL helper.
pub(crate) fn launch_macos_warp(script_file: &Path) -> Result<(), String> {
    // A `.sh` path handed to Warp would be opened rather than executed, so the
    // shared helper writes a small exec wrapper (see `warp::launch_warp`).
    super::warp::launch_warp(
        &format!("sh {}", shell_single_quote(&script_file.to_string_lossy())),
        None,
    )
}

/// Escape a value as an AppleScript string literal.
pub(crate) fn applescript_string_literal(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Build the launcher command literal used by AppleScript.
pub(crate) fn applescript_launcher_command(script_file: &std::path::Path) -> String {
    applescript_string_literal(&format!(
        "sh {}",
        shell_single_quote(&script_file.to_string_lossy())
    ))
}

/// Build a launcher command that replaces the terminal-created shell session.
pub(crate) fn applescript_exec_launcher_command(script_file: &std::path::Path) -> String {
    applescript_string_literal(&format!(
        "exec sh {}",
        shell_single_quote(&script_file.to_string_lossy())
    ))
}

/// macOS: Terminal.app AppleScript.
/// A cold `activate` creates a default empty window before `do script` opens the command session.
/// Use `launch` for cold starts so `do script` can create the only new session without reusing restored windows.
pub(crate) fn build_macos_terminal_applescript(script_file: &std::path::Path) -> String {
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
pub(crate) fn run_terminal_osascript(
    applescript: &str,
    terminal_label: &str,
) -> Result<(), String> {
    use std::process::Command;

    let output = Command::new("osascript")
        .arg("-e")
        .arg(applescript)
        .output()
        .map_err(|e| crate::tr!("terminal.osascriptFailed", e))?;

    if !output.status.success() {
        let stderr = decode_command_output(&output.stderr);
        return Err(crate::tr!(
            "terminal.labelExitFailed",
            terminal_label,
            code = format!("{:?}", output.status.code()),
            stderr
        ));
    }

    Ok(())
}

/// macOS: Terminal.app
pub(crate) fn launch_macos_terminal_app(script_file: &std::path::Path) -> Result<(), String> {
    run_terminal_osascript(
        &build_macos_terminal_applescript(script_file),
        "Terminal.app",
    )
}

/// macOS: iTerm2
pub(crate) fn build_macos_iterm2_applescript(script_file: &std::path::Path) -> String {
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
pub(crate) fn launch_macos_iterm2(script_file: &std::path::Path) -> Result<(), String> {
    run_terminal_osascript(&build_macos_iterm2_applescript(script_file), "iTerm2")
}

/// Keep the launcher path inside a `sh -c` string.
/// A bare `.sh` passed through `open --args` may also be opened as a document.
pub(crate) fn build_macos_dash_c_command(script_file: &std::path::Path) -> String {
    format!(
        "exec sh {}",
        shell_single_quote(&script_file.to_string_lossy())
    )
}

/// macOS: Ghostty.
/// Warm starts use AppleScript to create one command window.
/// Cold starts use `initial-command` so the first default surface runs the launcher.
/// Do not use `initial-window=false` plus `new window`: cold launch can still create the default window first.
pub(crate) fn build_macos_ghostty_applescript(script_file: &std::path::Path) -> String {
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
pub(crate) fn launch_macos_ghostty(script_file: &std::path::Path) -> Result<(), String> {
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
pub(crate) fn launch_macos_open_app(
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
        .map_err(|e| crate::tr!("terminal.launchAppFailed", app_name, e))?;

    if !output.status.success() {
        let stderr = decode_command_output(&output.stderr);
        return Err(crate::tr!(
            "terminal.appExitFailed",
            app_name,
            code = format!("{:?}", output.status.code()),
            stderr
        ));
    }

    Ok(())
}
