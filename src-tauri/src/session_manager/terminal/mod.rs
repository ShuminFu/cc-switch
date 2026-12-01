//! Session resume: validate the resume command and hand it to the shared
//! terminal launcher (`platform::terminal`, REF-14).

use std::path::PathBuf;

use crate::platform::terminal::{
    contains_shell_metachar, launch, AfterCommand, LaunchCommand, LaunchSpec, TerminalKind,
};

/// Build the launch for a resume command. The command is made from IDs in
/// session files and the cwd comes from them too, so both are untrusted
/// (SEC-05): metacharacters are refused, and the command is passed as argv.
pub(crate) fn resume_spec(command: &str, cwd: Option<&str>) -> Result<LaunchSpec, String> {
    if command.trim().is_empty() {
        return Err("Resume command is empty".to_string());
    }
    if contains_shell_metachar(command) {
        return Err("Refusing to launch: resume command contains shell metacharacters".to_string());
    }
    let cwd = cwd.filter(|dir| !dir.trim().is_empty());
    if let Some(dir) = cwd {
        if dir.chars().any(|c| matches!(c, '\n' | '\r' | '\0')) {
            return Err("Refusing to launch: invalid working directory".to_string());
        }
    }
    Ok(LaunchSpec {
        label: "resume".to_string(),
        cwd: cwd.map(PathBuf::from),
        banner: Vec::new(),
        command: LaunchCommand::Argv(command.split_whitespace().map(str::to_string).collect()),
        cleanup: Vec::new(),
        after: AfterCommand::InteractiveShell,
    })
}

pub fn launch_terminal(
    target: &str,
    command: &str,
    cwd: Option<&str>,
    custom_config: Option<&str>,
) -> Result<(), String> {
    let spec = resume_spec(command, cwd)?;
    launch(&TerminalKind::parse(Some(target), custom_config), &spec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_command_becomes_argv_with_cwd() {
        let spec = resume_spec("claude  --resume abc", Some("/tmp/my dir")).unwrap();
        assert_eq!(
            spec.command,
            LaunchCommand::Argv(vec!["claude".into(), "--resume".into(), "abc".into()])
        );
        assert_eq!(spec.cwd, Some(PathBuf::from("/tmp/my dir")));
        assert_eq!(spec.after, AfterCommand::InteractiveShell);
        assert_eq!(resume_spec("codex resume 1", Some("  ")).unwrap().cwd, None);
    }

    #[test]
    fn launch_rejects_metacharacters_in_resume_command() {
        let err =
            launch_terminal("terminal", "claude --resume $(rm -rf ~)", None, None).unwrap_err();
        assert!(err.contains("metacharacters"));
        assert!(resume_spec("  ", None).is_err());
        assert!(resume_spec("claude", Some("/tmp/a\nb")).is_err());
    }
}
