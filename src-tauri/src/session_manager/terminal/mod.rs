//! Session resume in a terminal window.
//!
//! The command line is built on the backend from a validated session ID (see
//! `session_manager::resume`); the actual terminal launching is delegated to
//! the unified launchers in `services::terminal` (CCS-206).

use std::process::Command;

use crate::services::terminal;

/// Launches a terminal that resumes `session_id` for `provider_id`.
///
/// `target` is a terminal id (`terminal`, `iterm2`, `gnome-terminal`, `wt`,
/// ...) or `custom`, in which case `custom_config` is a user-supplied command
/// template with `{command}` / `{cwd}` placeholders.
pub fn launch_resume(
    target: &str,
    provider_id: &str,
    session_id: &str,
    cwd: Option<&str>,
    custom_config: Option<&str>,
) -> Result<(), String> {
    if let Some(dir) = cwd {
        if dir.contains('\0') || dir.contains('\n') || dir.contains('\r') {
            return Err("Session working directory contains invalid characters".to_string());
        }
    }
    let spec = crate::session_manager::provider::provider(provider_id)?
        .resume_spec(session_id, cwd)
        .ok_or_else(|| {
            format!("Session {session_id:?} of provider {provider_id} cannot be resumed")
        })?;
    launch_terminal(target, &spec.command, spec.cwd.as_deref(), custom_config)
}

/// Runs a backend-built `command` (in `cwd`) in the requested terminal.
pub fn launch_terminal(
    target: &str,
    command: &str,
    cwd: Option<&str>,
    custom_config: Option<&str>,
) -> Result<(), String> {
    if command.trim().is_empty() {
        return Err("Resume command is empty".to_string());
    }

    if target == "custom" {
        return launch_custom(command, cwd, custom_config);
    }

    let body = terminal::build_resume_script_body(command, cwd);
    let spec = terminal::write_launcher_script("resume", &body, &[])?;
    terminal::launch(Some(target), &spec)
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

    let final_cmd_line = render_custom_template(template, command, cwd);

    if cfg!(windows) {
        // Placeholder escaping is POSIX-shell specific.
        return Err("Custom terminal templates are not supported on Windows".to_string());
    }
    let status = Command::new("sh").arg("-c").arg(&final_cmd_line).status();

    let status = status.map_err(|e| format!("Failed to execute custom terminal launcher: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("Custom terminal execution returned error code".to_string())
    }
}

/// Placeholders are substituted as single shell words so that values derived
/// from session files can never break out of the template.
fn render_custom_template(template: &str, command: &str, cwd: Option<&str>) -> String {
    let cmd_str = shell_escape(command);
    let dir_str = shell_escape(cwd.unwrap_or("."));
    template
        .replace("{command}", &cmd_str)
        .replace("{cwd}", &dir_str)
}

fn shell_escape(value: &str) -> String {
    crate::session_manager::resume::shell_quote(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_template_placeholders_are_single_quoted_words() {
        let line = render_custom_template(
            "myterm --dir {cwd} -e {command}",
            "claude --resume abc-123",
            Some("/tmp/$(touch x)"),
        );
        assert_eq!(
            line,
            "myterm --dir '/tmp/$(touch x)' -e 'claude --resume abc-123'"
        );
    }

    #[test]
    fn empty_command_is_rejected() {
        assert!(launch_terminal("terminal", "  ", None, None).is_err());
    }
}
