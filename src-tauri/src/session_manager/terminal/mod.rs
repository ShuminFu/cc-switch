//! Session resume: open the resume command in the user's preferred terminal.
//!
//! Uses the shared cross-platform launcher (macOS, Linux, Windows) instead of
//! a separate macOS-only copy (CCS-148). The working directory is quoted for
//! the target shell, so a project path is never expanded or executed.

/// Build the command line that changes into `cwd` and runs `command`.
pub fn build_shell_command(command: &str, cwd: Option<&str>) -> Result<String, String> {
    if let Some(dir) = cwd {
        if dir.chars().any(|c| c.is_control()) {
            return Err("Session directory contains control characters".to_string());
        }
    }
    #[cfg(windows)]
    {
        let prefix = cwd
            .filter(|dir| !dir.trim().is_empty())
            .map(crate::commands::build_windows_cwd_command_str)
            .transpose()?
            .unwrap_or_default();
        Ok(format!("{prefix}{command}"))
    }
    #[cfg(not(windows))]
    {
        Ok(crate::terminal_launcher::posix_command_in_dir(command, cwd))
    }
}

pub fn launch_terminal(command: &str, cwd: Option<&str>) -> Result<(), String> {
    if command.trim().is_empty() {
        return Err("Resume command is empty".to_string());
    }
    if command.contains(['\n', '\r']) {
        return Err("Resume command must be a single line".to_string());
    }
    let line = build_shell_command(command, cwd)?;
    crate::terminal_launcher::launch_in_terminal(&line, "session_resume")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_shell_command_keeps_command_without_cwd_prefix_when_not_provided() {
        assert_eq!(
            build_shell_command("claude --resume abc-123", None).unwrap(),
            "claude --resume abc-123"
        );
    }

    #[cfg(unix)]
    #[test]
    fn build_shell_command_single_quotes_the_cwd() {
        assert_eq!(
            build_shell_command("claude --resume abc", Some("/tmp/a$(touch x)`id`!b")).unwrap(),
            "cd '/tmp/a$(touch x)`id`!b' && claude --resume abc"
        );
        assert_eq!(
            build_shell_command("x", Some("/tmp/it's $VAR \"q\"")).unwrap(),
            "cd '/tmp/it'\"'\"'s $VAR \"q\"' && x"
        );
    }

    #[test]
    fn control_characters_in_cwd_are_rejected() {
        assert!(build_shell_command("x", Some("/tmp/a\nrm -rf b")).is_err());
        assert!(launch_terminal("claude --resume a\nid", None).is_err());
    }
}
