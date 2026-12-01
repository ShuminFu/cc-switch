//! macOS: make a terminal run `sh <launcher>`.
//!
//! Terminal.app and iTerm2 are driven by AppleScript, Ghostty by AppleScript
//! with an `open -na` fallback, Warp through its URI scheme, and the rest via
//! `open -na <App> --args …`. Compiled in tests on every Unix host so the
//! builders below are covered without a macOS SDK; the actual launches need
//! the manual macOS checklist (see REF-14 in the roadmap).

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::path::Path;
use std::process::Command;

use super::shared::{applescript_string_literal, posix_single_quote};
use super::TerminalKind;

/// Try `kind`, then Terminal.app.
pub(super) fn launch_with_fallback(
    kind: &TerminalKind,
    script: &Path,
    cwd: Option<&Path>,
) -> Result<(), String> {
    let result = launch(kind, script, cwd);
    if result.is_err() && *kind != TerminalKind::AppleTerminal {
        log::warn!(
            "首选终端 {kind:?} 启动失败，回退到 Terminal.app: {:?}",
            result.as_ref().err()
        );
        return launch_terminal_app(script);
    }
    result
}

fn launch(kind: &TerminalKind, script: &Path, cwd: Option<&Path>) -> Result<(), String> {
    match kind {
        TerminalKind::ITerm2 => run_osascript(&build_iterm2_applescript(script), "iTerm2"),
        TerminalKind::Warp => launch_warp(script, cwd),
        TerminalKind::Alacritty => launch_open_app("Alacritty", script, true),
        TerminalKind::Kitty => launch_open_app("kitty", script, false),
        TerminalKind::Ghostty => launch_ghostty(script),
        TerminalKind::WezTerm => {
            run_open(&wezterm_compatible_args("WezTerm", script, cwd), "WezTerm")
        }
        TerminalKind::Kaku => run_open(&wezterm_compatible_args("Kaku", script, cwd), "Kaku"),
        _ => launch_terminal_app(script),
    }
}

/// `"sh '<script>'"` as an AppleScript string literal.
pub(super) fn applescript_launcher_command(script: &Path) -> String {
    applescript_string_literal(&format!(
        "sh {}",
        posix_single_quote(&script.to_string_lossy())
    ))
}

/// `"exec sh '<script>'"`: replaces the shell the terminal created.
pub(super) fn applescript_exec_launcher_command(script: &Path) -> String {
    applescript_string_literal(&format!(
        "exec sh {}",
        posix_single_quote(&script.to_string_lossy())
    ))
}

/// Terminal.app. A cold `activate` creates a default empty window before
/// `do script` opens the command session, so cold starts use `launch`.
pub(super) fn build_terminal_applescript(script: &Path) -> String {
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
        launcher = applescript_exec_launcher_command(script)
    )
}

pub(super) fn build_iterm2_applescript(script: &Path) -> String {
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
        launcher = applescript_exec_launcher_command(script)
    )
}

/// Ghostty. Warm starts use AppleScript to create one command window; cold
/// starts use `initial-command` so the first default surface runs the
/// launcher. `initial-window=false` plus `new window` is avoided: a cold
/// launch can still create the default window first.
pub(super) fn build_ghostty_applescript(script: &Path) -> String {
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
        launcher = applescript_launcher_command(script)
    )
}

/// Keep the launcher path inside a `sh -c` string: a bare `.sh` passed
/// through `open --args` may be opened as a document instead.
pub(super) fn dash_c_command(script: &Path) -> String {
    format!("exec sh {}", posix_single_quote(&script.to_string_lossy()))
}

/// `open` argv for Alacritty / kitty (`-e` only where the app needs it).
pub(super) fn open_app_args(app_name: &str, script: &Path, use_e_flag: bool) -> Vec<String> {
    let mut args = vec![
        "-na".to_string(),
        app_name.to_string(),
        "--args".to_string(),
    ];
    if use_e_flag {
        args.push("-e".to_string());
    }
    args.extend(["sh".to_string(), "-c".to_string(), dash_c_command(script)]);
    args
}

/// `open` argv for WezTerm and its derivative Kaku: `start [--cwd DIR] -- sh -c …`.
pub(super) fn wezterm_compatible_args(
    app_name: &str,
    script: &Path,
    cwd: Option<&Path>,
) -> Vec<String> {
    let mut args = vec![
        "-na".to_string(),
        app_name.to_string(),
        "--args".to_string(),
        "start".to_string(),
    ];
    if let Some(dir) = cwd {
        args.push("--cwd".to_string());
        args.push(dir.to_string_lossy().into_owned());
    }
    args.extend([
        "--".to_string(),
        "sh".to_string(),
        "-c".to_string(),
        dash_c_command(script),
    ]);
    args
}

fn run_osascript(applescript: &str, label: &str) -> Result<(), String> {
    let output = Command::new("osascript")
        .arg("-e")
        .arg(applescript)
        .output()
        .map_err(|e| format!("执行 osascript 失败: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{label} 执行失败 (exit code: {:?}): {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn run_open(args: &[String], label: &str) -> Result<(), String> {
    let output = Command::new("open")
        .args(args)
        .output()
        .map_err(|e| format!("启动 {label} 失败: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{label} 启动失败 (exit code: {:?}): {}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn launch_terminal_app(script: &Path) -> Result<(), String> {
    run_osascript(&build_terminal_applescript(script), "Terminal.app")
}

fn launch_open_app(app_name: &str, script: &Path, use_e_flag: bool) -> Result<(), String> {
    run_open(&open_app_args(app_name, script, use_e_flag), app_name)
}

fn launch_ghostty(script: &Path) -> Result<(), String> {
    match run_osascript(&build_ghostty_applescript(script), "Ghostty") {
        Ok(()) => Ok(()),
        Err(applescript_error) => {
            log::warn!(
                "Ghostty AppleScript launch failed, falling back to open -na: {applescript_error}"
            );
            launch_open_app("Ghostty", script, true)
        }
    }
}

/// Warp opens an executable launcher via its URI scheme; the shared helper
/// wraps `sh <script>` in one, created in `cwd` so the tab starts there.
fn launch_warp(script: &Path, cwd: Option<&Path>) -> Result<(), String> {
    super::shared::launch_warp_exec(
        &format!("sh {}", posix_single_quote(&script.to_string_lossy())),
        cwd,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iterm2_applescript_cold_start_avoids_current_window_before_one_exists() {
        let script = build_iterm2_applescript(Path::new("/tmp/cc_switch_launcher.sh"));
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

    #[test]
    fn iterm2_applescript_keeps_new_tab_behavior_for_existing_windows() {
        let script = build_iterm2_applescript(Path::new("/tmp/cc_switch_launcher.sh"));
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

    #[test]
    fn terminal_applescript_cold_start_uses_launch_before_do_script() {
        let script = build_terminal_applescript(Path::new("/tmp/cc_switch_launcher.sh"));
        assert!(script.contains(r#"set was_running to application "Terminal" is running"#));
        assert!(
            script.contains(
                "else\n        launch\n        do script launcher_script\n        activate"
            ),
            "{script}"
        );
        assert!(
            script.contains(
                "if was_running then\n        activate\n        do script launcher_script\n"
            ),
            "{script}"
        );
        assert!(
            script.contains(r#"set launcher_script to "exec sh '/tmp/cc_switch_launcher.sh'""#),
            "{script}"
        );
        assert!(!script.contains(" in window 1"));
        assert!(!script.contains("count of windows"));
    }

    #[test]
    fn ghostty_applescript_cold_start_uses_initial_command() {
        let script = build_ghostty_applescript(Path::new("/tmp/cc_switch_launcher.sh"));
        assert!(
            script.contains(r#"set launcher_command to "sh '/tmp/cc_switch_launcher.sh'""#),
            "{script}"
        );
        assert!(script.contains("new window with configuration {command:launcher_command}"));
        assert!(!script.contains(" --args -e"));
        assert!(script.contains(
            r#"do shell script "open -na Ghostty --args --quit-after-last-window-closed=true " & quoted form of ("--initial-command=" & launcher_command)"#
        ));
        assert!(!script.contains("--initial-window=false"));
        assert!(!script.contains("close window"));
    }

    #[test]
    fn dash_c_command_wraps_script_path_inside_quoted_arg() {
        assert_eq!(
            dash_c_command(Path::new("/tmp/cc_switch_launcher_1.sh")),
            "exec sh '/tmp/cc_switch_launcher_1.sh'"
        );
        assert_eq!(
            dash_c_command(Path::new("/Users/me/it's dir/x.sh")),
            r#"exec sh '/Users/me/it'"'"'s dir/x.sh'"#
        );
    }

    #[test]
    fn applescript_builders_safely_quote_special_paths() {
        let expected = r#""sh '/Users/me/it'\"'\"'s dir/x.sh'""#;
        let p = Path::new("/Users/me/it's dir/x.sh");
        assert_eq!(applescript_launcher_command(p), expected);
        let exec = r#""exec sh '/Users/me/it'\"'\"'s dir/x.sh'""#;
        assert_eq!(applescript_exec_launcher_command(p), exec);
        assert!(build_terminal_applescript(p).contains(exec));
        assert!(build_iterm2_applescript(p).contains(exec));
        assert!(build_ghostty_applescript(p).contains(expected));
    }

    #[test]
    fn open_app_args_keep_script_inside_dash_c() {
        let p = Path::new("/tmp/x.sh");
        assert_eq!(
            open_app_args("Alacritty", p, true),
            [
                "-na",
                "Alacritty",
                "--args",
                "-e",
                "sh",
                "-c",
                "exec sh '/tmp/x.sh'"
            ]
        );
        assert_eq!(
            open_app_args("kitty", p, false),
            ["-na", "kitty", "--args", "sh", "-c", "exec sh '/tmp/x.sh'"]
        );
    }

    #[test]
    fn wezterm_compatible_terminals_use_start_and_cwd_arguments() {
        assert_eq!(
            wezterm_compatible_args(
                "Kaku",
                Path::new("/tmp/x.sh"),
                Some(Path::new("/tmp/project dir"))
            ),
            [
                "-na",
                "Kaku",
                "--args",
                "start",
                "--cwd",
                "/tmp/project dir",
                "--",
                "sh",
                "-c",
                "exec sh '/tmp/x.sh'"
            ]
        );
    }
}
