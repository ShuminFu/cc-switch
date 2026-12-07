use std::process::Command;

use crate::session_manager::providers::is_safe_session_id;

/// The resume command templates the session providers produce, up to the session id.
///
/// Keep in sync with the `resume_command` builders in `session_manager/providers/*.rs`;
/// a new template must be added here (and to the validator tests below) or its sessions
/// cannot be resumed in a terminal.
const RESUME_COMMAND_PREFIXES: &[&str] = &[
    "claude --resume ",
    "codex resume ",
    "gemini --resume ",
    "grok --resume ",
    "opencode -s ",
];

/// Check that a frontend-supplied resume command is exactly one of the backend templates
/// (`<prefix><id>`, single spaces, nothing trailing) with an id that passes
/// [`is_safe_session_id`].
///
/// `launch_session_terminal` splices the command into a shell string, so anything else
/// (extra tokens, `;`, `&&`, quotes, `$(`) is refused before any terminal is launched.
pub(crate) fn validate_resume_command(command: &str) -> Result<(), String> {
    let is_template = RESUME_COMMAND_PREFIXES
        .iter()
        .any(|prefix| command.strip_prefix(prefix).is_some_and(is_safe_session_id));

    if is_template {
        Ok(())
    } else {
        Err(format!("Unsupported resume command: {command:?}"))
    }
}

/// macOS session-resume launchers. Linux resumes through
/// `commands::misc::launch_terminal_running` instead (see `launch_session_terminal`), so
/// this dispatcher and the launchers below are unused there.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn launch_terminal(
    target: &str,
    command: &str,
    cwd: Option<&str>,
    custom_config: Option<&str>,
) -> Result<(), String> {
    if command.trim().is_empty() {
        return Err("Resume command is empty".to_string());
    }

    if !cfg!(target_os = "macos") {
        return Err("Terminal resume is only supported on macOS and Linux".to_string());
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
    let full_command = build_shell_command(command, cwd)?;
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
    let full_command = build_shell_command(command, cwd)?;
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
    let full_command = build_shell_command(command, cwd)?;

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
    // cwd travels as a separate argv element (`--cwd`), never through the shell string.
    let full_command = command.to_string();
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
    // cwd travels as a separate argv element, never through the shell string.
    let full_command = command.to_string();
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

    let final_cmd_line = build_custom_command_line(template, command, cwd)?;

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

/// Fill a custom launcher template (run via `sh -c`).
///
/// `{cwd}` is substituted already single-quoted, so templates must use it bare
/// (`cd {cwd}`). A template that wraps it in its own quotes (`cd "{cwd}"`)
/// would double-quote it and, inside double quotes, re-enable `$(...)`
/// expansion. No custom template can be configured from the session UI today
/// (SessionManagerPage never passes `customConfig`).
fn build_custom_command_line(
    template: &str,
    command: &str,
    cwd: Option<&str>,
) -> Result<String, String> {
    let quoted_dir = quote_cwd_for_shell(cwd.unwrap_or("."))?;
    Ok(template
        .replace("{command}", command)
        .replace("{cwd}", &quoted_dir))
}

/// Build `cd '<cwd>' && <command>` for launchers that run a shell string.
///
/// Fails (instead of silently dropping the `cd`) when the directory cannot be
/// quoted unambiguously for every common login shell; see [`quote_cwd_for_shell`].
pub(crate) fn build_shell_command(command: &str, cwd: Option<&str>) -> Result<String, String> {
    match cwd {
        Some(dir) if !dir.trim().is_empty() => {
            Ok(format!("cd {} && {}", quote_cwd_for_shell(dir)?, command))
        }
        _ => Ok(command.to_string()),
    }
}

/// Validate a working directory and single-quote it for a shell string.
///
/// NUL, CR and LF are refused because they cannot be embedded in a one-line
/// command. Backslashes are refused because fish (a common login shell)
/// treats `\\` and `\'` as escapes even inside single quotes; without them,
/// POSIX single quoting means the same thing in sh, bash, zsh and fish.
fn quote_cwd_for_shell(dir: &str) -> Result<String, String> {
    if let Some(bad) = dir.chars().find(|c| matches!(c, '\0' | '\n' | '\r' | '\\')) {
        let what = match bad {
            '\0' => "a NUL character",
            '\n' | '\r' => "a line break",
            _ => "a backslash",
        };
        return Err(format!(
            "Cannot resume in directory {dir:?}: it contains {what}, which cannot be passed to the terminal safely"
        ));
    }
    Ok(shell_escape(dir))
}

/// POSIX single-quote quoting: nothing inside single quotes is expanded
/// (`$(...)`, backticks, `$VAR`), and an embedded `'` becomes `'\''`.
fn shell_escape(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn escape_osascript(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID_ID: &str = "4f8a2c1e-9b3d-4e5f-8a7b-1c2d3e4f5a6b";

    /// One case per provider template in `RESUME_COMMAND_PREFIXES`. A provider that adds a
    /// new resume template must add it to the validator and to this test.
    #[test]
    fn validate_resume_command_accepts_every_provider_template() {
        for command in [
            format!("claude --resume {UUID_ID}"),
            format!("codex resume {UUID_ID}"),
            format!("gemini --resume {UUID_ID}"),
            format!("grok --resume {UUID_ID}"),
            format!("opencode -s {UUID_ID}"),
            "opencode -s ses_1".to_string(),
            "codex resume 0193b1e2-7c4d-7a8b-9c0d-1e2f3a4b5c6d".to_string(),
        ] {
            assert_eq!(validate_resume_command(&command), Ok(()), "{command}");
        }
        assert_eq!(
            RESUME_COMMAND_PREFIXES.len(),
            5,
            "update the cases above when adding a template"
        );
    }

    #[test]
    fn validate_resume_command_rejects_injection_and_unknown_commands() {
        for command in [
            String::new(),
            "claude --resume".to_string(),
            "claude --resume ".to_string(),
            format!("claude --resume {UUID_ID}; rm -rf ~"),
            format!("claude --resume {UUID_ID} && x"),
            format!("claude --resume {UUID_ID} "),
            format!("claude --resume  {UUID_ID}"),
            format!(" claude --resume {UUID_ID}"),
            format!("claude  --resume {UUID_ID}"),
            format!("claude --resume {UUID_ID}\nid"),
            format!("claude --resume {UUID_ID} --dangerously-skip-permissions"),
            format!("claude --continue {UUID_ID}"),
            format!("rm --resume {UUID_ID}"),
            format!("/usr/bin/claude --resume {UUID_ID}"),
            format!("bash -c {UUID_ID}"),
            "claude --resume -rf".to_string(),
            "codex resume --last".to_string(),
            "claude --resume 'abc'".to_string(),
            "claude --resume \"abc\"".to_string(),
            "claude --resume $(id)".to_string(),
            "claude --resume abc$(id)".to_string(),
            "claude --resume `id`".to_string(),
            "claude --resume a|b".to_string(),
            format!("claude --resume {}", "a".repeat(129)),
        ] {
            assert!(
                validate_resume_command(&command).is_err(),
                "{command:?} must be rejected"
            );
        }
    }

    #[test]
    fn build_shell_command_keeps_command_without_cwd_prefix_when_not_provided() {
        assert_eq!(
            build_shell_command("claude --resume abc-123", None).as_deref(),
            Ok("claude --resume abc-123")
        );
        assert_eq!(
            build_shell_command("claude --resume abc-123", Some("  ")).as_deref(),
            Ok("claude --resume abc-123")
        );
    }

    #[test]
    fn build_shell_command_single_quotes_cwd() {
        assert_eq!(
            build_shell_command("claude --resume abc-123", Some("/tmp/project dir")).as_deref(),
            Ok("cd '/tmp/project dir' && claude --resume abc-123")
        );
    }

    #[test]
    fn shell_escape_prevents_command_substitution() {
        assert_eq!(
            shell_escape("/tmp/x$(touch ~/pwned)"),
            "'/tmp/x$(touch ~/pwned)'"
        );
        assert_eq!(shell_escape("/tmp/`id`"), "'/tmp/`id`'");
        assert_eq!(shell_escape("~/work/$proj"), "'~/work/$proj'");
        assert_eq!(shell_escape("/tmp/a \"b\" c"), "'/tmp/a \"b\" c'");
    }

    #[test]
    fn shell_escape_handles_single_quotes() {
        assert_eq!(shell_escape("it's"), r#"'it'\''s'"#);
        assert_eq!(shell_escape("'"), r#"''\'''"#);
        assert_eq!(shell_escape(""), "''");
    }

    #[test]
    fn build_shell_command_rejects_backslash_and_newline() {
        for dir in [
            "/tmp/a\\b",
            "/tmp/a\nb",
            "/tmp/a\rb",
            "/tmp/a\0b",
            "/tmp/x\n$(touch pwned)",
        ] {
            let err = build_shell_command("claude --resume abc", Some(dir))
                .expect_err("unsafe cwd must be rejected");
            assert!(err.contains("Cannot resume in directory"), "{err}");
        }
    }

    #[test]
    fn custom_template_substitutes_quoted_cwd() {
        assert_eq!(
            build_custom_command_line(
                "my-term --cwd {cwd} -e {command}",
                "claude --resume abc",
                Some("/tmp/$(id) dir"),
            )
            .as_deref(),
            Ok("my-term --cwd '/tmp/$(id) dir' -e claude --resume abc")
        );
        assert_eq!(
            build_custom_command_line("run {cwd}", "x", None).as_deref(),
            Ok("run '.'")
        );
        assert!(build_custom_command_line("run {cwd}", "x", Some("/tmp/a\\b")).is_err());
    }

    /// Directory names that must reach the shell verbatim.
    #[cfg(unix)]
    const HOSTILE_DIRS: &[&str] = &[
        "/tmp/x$(touch pwned)",
        "/tmp/`touch pwned`",
        "/tmp/$HOME and ${PATH}",
        "/tmp/it's here",
        "/tmp/'$(touch pwned)'",
        "/tmp/a \"b\" c",
        "/tmp/project dir",
        "/tmp/semi;colon&bg|pipe>redirect<in",
        "/tmp/glob*?[x]",
        "/tmp/%s%d%%",
        "/tmp/中文 目录",
        "-n",
    ];

    #[cfg(unix)]
    #[test]
    fn shell_escape_round_trips_through_sh() {
        let scratch = tempfile::tempdir().expect("tempdir");
        for input in HOSTILE_DIRS {
            let script = format!("printf %s {}", shell_escape(input));
            let output = Command::new("/bin/sh")
                .arg("-c")
                .arg(&script)
                .current_dir(scratch.path())
                .output()
                .expect("run /bin/sh");
            assert!(output.status.success(), "sh failed for {input:?}");
            assert_eq!(
                output.stdout,
                input.as_bytes(),
                "round trip changed {input:?}"
            );
        }
        assert!(
            !scratch.path().join("pwned").exists(),
            "command substitution must not run"
        );
    }

    #[cfg(unix)]
    #[test]
    fn build_shell_command_cds_into_hostile_directory_through_sh() {
        let root = tempfile::tempdir().expect("tempdir");
        let root = root.path().canonicalize().expect("canonical tempdir");
        let dir = root.join("x$(touch pwned) `touch pwned2` it's $HOME");
        std::fs::create_dir(&dir).expect("create hostile dir");
        let dir_str = dir.to_str().expect("utf-8 path");

        let script = build_shell_command("pwd -P", Some(dir_str)).expect("quotable cwd");
        let output = Command::new("/bin/sh")
            .arg("-c")
            .arg(&script)
            .current_dir(&root)
            .output()
            .expect("run /bin/sh");
        assert!(output.status.success(), "sh failed: {script}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim_end(), dir_str);
        assert!(!root.join("pwned").exists());
        assert!(!root.join("pwned2").exists());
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
            build_shell_command(command, None).as_deref(),
            Ok("claude --resume abc-123")
        );

        // Verify shell_escape works correctly for paths with spaces
        assert_eq!(shell_escape(cwd), "'/tmp/project dir'");
    }
}
