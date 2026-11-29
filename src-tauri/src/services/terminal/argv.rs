//! Pure command/argument builders for terminal launchers (CCS-206).
//!
//! Launchers execute processes; everything they pass is built here as plain
//! data so the exact argv/scripts for every platform can be unit-tested on
//! any CI host. The macOS builders are compiled on macOS and in tests.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::path::Path;

use super::shell::shell_single_quote;

/// Escape a value as an AppleScript string literal.
pub(crate) fn applescript_string_literal(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Build the launcher command literal used by AppleScript.
pub(crate) fn applescript_launcher_command(script_file: &Path) -> String {
    applescript_string_literal(&format!(
        "sh {}",
        shell_single_quote(&script_file.to_string_lossy())
    ))
}

/// Build a launcher command that replaces the terminal-created shell session.
pub(crate) fn applescript_exec_launcher_command(script_file: &Path) -> String {
    applescript_string_literal(&format!(
        "exec sh {}",
        shell_single_quote(&script_file.to_string_lossy())
    ))
}

/// macOS: Terminal.app AppleScript.
/// A cold `activate` creates a default empty window before `do script` opens the command session.
/// Use `launch` for cold starts so `do script` can create the only new session without reusing restored windows.
pub(crate) fn build_macos_terminal_applescript(script_file: &Path) -> String {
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

/// macOS: iTerm2
pub(crate) fn build_macos_iterm2_applescript(script_file: &Path) -> String {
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

/// Keep the launcher path inside a `sh -c` string.
/// A bare `.sh` passed through `open --args` may also be opened as a document.
pub(crate) fn build_macos_dash_c_command(script_file: &Path) -> String {
    format!(
        "exec sh {}",
        shell_single_quote(&script_file.to_string_lossy())
    )
}

/// macOS: Ghostty.
/// Warm starts use AppleScript to create one command window.
/// Cold starts use `initial-command` so the first default surface runs the launcher.
/// Do not use `initial-window=false` plus `new window`: cold launch can still create the default window first.
pub(crate) fn build_macos_ghostty_applescript(script_file: &Path) -> String {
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

/// `open` arguments for terminals started as `open -na <App> --args [-e] sh -c 'exec sh <script>'`.
/// The script path stays inside `sh -c`; a trailing bare `.sh` argument can be
/// opened as a document instead of executed.
pub(crate) fn macos_open_app_args(
    app_name: &str,
    script_file: &Path,
    use_e_flag: bool,
) -> Vec<String> {
    let mut args = vec![
        "-na".to_string(),
        app_name.to_string(),
        "--args".to_string(),
    ];
    if use_e_flag {
        args.push("-e".to_string());
    }
    args.push("sh".to_string());
    args.push("-c".to_string());
    args.push(build_macos_dash_c_command(script_file));
    args
}

/// Self-deleting trampoline Warp executes (Warp opens `.sh` files instead of
/// running them, and the launcher script is not executable).
pub(crate) fn warp_trampoline_script(script_file: &Path) -> String {
    format!(
        "#!/usr/bin/env sh\n\nrm -- \"$0\"\n\nexec sh {}\n",
        shell_single_quote(&script_file.to_string_lossy())
    )
}

/// `warp://action/new_tab?path=<trampoline>` with the path URL-encoded.
pub(crate) fn warp_new_tab_url(trampoline: &Path) -> String {
    let mut url = url::Url::parse("warp://action/new_tab").expect("static URL");
    url.query_pairs_mut()
        .append_pair("path", &trampoline.to_string_lossy());
    url.to_string()
}

/// Full argv for `cmd /C start <args...>` on Windows.
pub(crate) fn windows_start_argv(args: &[&str]) -> Vec<String> {
    let mut argv = vec!["/C".to_string(), "start".to_string()];
    argv.extend(args.iter().map(|a| a.to_string()));
    argv
}
