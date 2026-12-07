#![allow(non_snake_case)]

use crate::session_manager;

#[tauri::command]
pub async fn list_sessions() -> Result<Vec<session_manager::SessionMeta>, String> {
    let sessions = tauri::async_runtime::spawn_blocking(session_manager::scan_sessions)
        .await
        .map_err(|e| format!("Failed to scan sessions: {e}"))?;
    Ok(sessions)
}

#[tauri::command]
pub async fn get_session_messages(
    providerId: String,
    sourcePath: String,
) -> Result<Vec<session_manager::SessionMessage>, String> {
    let provider_id = providerId.clone();
    let source_path = sourcePath.clone();
    tauri::async_runtime::spawn_blocking(move || {
        session_manager::load_messages(&provider_id, &source_path)
    })
    .await
    .map_err(|e| format!("Failed to load session messages: {e}"))?
}

/// Label of the resume launcher script (used in its temp-file name and banner).
/// A constant on purpose: nothing from the frontend reaches the file name or the `echo`.
#[cfg(target_os = "linux")]
const SESSION_RESUME_LABEL: &str = "session_resume";

/// Build the Linux terminal command line for a validated resume command:
/// `'<shell>' -ic 'cd '<cwd>' && <command>'` (`-lic` for zsh), so the agent CLI is found
/// through the user's interactive-shell PATH (nvm, volta, `~/.local/bin`) rather than the
/// desktop PATH the terminal inherits. A directory that cannot be quoted safely is refused.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn build_resume_command_line(
    shell: &str,
    command: &str,
    cwd: Option<&str>,
) -> Result<String, String> {
    let inner = session_manager::terminal::build_shell_command(command, cwd)?;
    Ok(crate::commands::misc::build_user_shell_command_line(
        shell, &inner,
    ))
}

#[tauri::command]
pub async fn launch_session_terminal(
    command: String,
    cwd: Option<String>,
    custom_config: Option<String>,
) -> Result<bool, String> {
    // The command comes from the frontend and is spliced into a shell string below:
    // only the exact backend resume templates are accepted, on every platform.
    session_manager::terminal::validate_resume_command(&command)?;

    #[cfg(target_os = "linux")]
    {
        let _ = custom_config;
        let line = build_resume_command_line(
            &crate::commands::misc::get_user_shell(),
            &command,
            cwd.as_deref(),
        )?;

        tauri::async_runtime::spawn_blocking(move || {
            crate::commands::misc::launch_terminal_running(&line, SESSION_RESUME_LABEL)
        })
        .await
        .map_err(|e| format!("Failed to launch terminal: {e}"))??;
    }

    #[cfg(not(target_os = "linux"))]
    {
        // Read preferred terminal from global settings
        let preferred = crate::settings::get_preferred_terminal();
        // Map global setting terminal names to session terminal names
        // Global uses "iterm2", session terminal uses "iterm"
        let target = match preferred.as_deref() {
            Some("iterm2") => "iterm".to_string(),
            Some(t) => t.to_string(),
            None => "terminal".to_string(), // Default to Terminal.app on macOS
        };

        tauri::async_runtime::spawn_blocking(move || {
            session_manager::terminal::launch_terminal(
                &target,
                &command,
                cwd.as_deref(),
                custom_config.as_deref(),
            )
        })
        .await
        .map_err(|e| format!("Failed to launch terminal: {e}"))??;
    }

    Ok(true)
}

#[tauri::command]
pub async fn delete_session(
    providerId: String,
    sessionId: String,
    sourcePath: String,
) -> Result<bool, String> {
    let provider_id = providerId.clone();
    let session_id = sessionId.clone();
    let source_path = sourcePath.clone();

    tauri::async_runtime::spawn_blocking(move || {
        session_manager::delete_session(&provider_id, &session_id, &source_path)
    })
    .await
    .map_err(|e| format!("Failed to delete session: {e}"))?
}

#[tauri::command]
pub async fn delete_sessions(
    items: Vec<session_manager::DeleteSessionRequest>,
) -> Result<Vec<session_manager::DeleteSessionOutcome>, String> {
    tauri::async_runtime::spawn_blocking(move || session_manager::delete_sessions(&items))
        .await
        .map_err(|e| format!("Failed to delete sessions: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RESUME: &str = "claude --resume 4f8a2c1e-9b3d-4e5f-8a7b-1c2d3e4f5a6b";

    #[test]
    fn resume_command_line_runs_through_user_shell_after_cd() {
        assert_eq!(
            build_resume_command_line("/bin/bash", RESUME, Some("/home/me/my project")).as_deref(),
            Ok(
                r#"'/bin/bash' -ic 'cd '"'"'/home/me/my project'"'"' && claude --resume 4f8a2c1e-9b3d-4e5f-8a7b-1c2d3e4f5a6b'"#
            )
        );
        assert_eq!(
            build_resume_command_line("/bin/zsh", RESUME, Some("/tmp/p")).as_deref(),
            Ok(
                r#"'/bin/zsh' -lic 'cd '"'"'/tmp/p'"'"' && claude --resume 4f8a2c1e-9b3d-4e5f-8a7b-1c2d3e4f5a6b'"#
            )
        );
        assert_eq!(
            build_resume_command_line("/bin/bash", RESUME, None).as_deref(),
            Ok("'/bin/bash' -ic 'claude --resume 4f8a2c1e-9b3d-4e5f-8a7b-1c2d3e4f5a6b'")
        );
    }

    #[test]
    fn resume_command_line_refuses_unquotable_directory() {
        for dir in ["/tmp/a\nb", "/tmp/a\\b"] {
            let err = build_resume_command_line("/bin/bash", RESUME, Some(dir))
                .expect_err("unquotable cwd must be refused");
            assert!(err.contains("Cannot resume in directory"), "{err}");
        }
    }

    #[tokio::test]
    async fn launch_session_terminal_rejects_non_template_command_before_launching() {
        let err = launch_session_terminal(
            "claude --resume abc; touch /tmp/pwned".to_string(),
            None,
            None,
        )
        .await
        .expect_err("injected command must be rejected");
        assert!(err.contains("Unsupported resume command"), "{err}");
    }
}
