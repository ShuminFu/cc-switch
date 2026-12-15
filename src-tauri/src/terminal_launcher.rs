//! Shared helpers for opening a command in the user's preferred terminal
//! (CCS-148): shell quoting, session-id validation and resume command
//! construction. Provider launch and session resume both go through
//! [`launch_in_terminal`], which uses the cross-platform launchers in
//! `commands::misc` (macOS, Linux and Windows).

/// Quote `value` as one POSIX shell word. Nothing inside is expanded:
/// `$`, backticks, `!`, quotes and newlines are all literal.
pub(crate) fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn is_plain_shell_word(value: &str) -> bool {
    !value.is_empty()
        && value.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, '.' | '_' | ':' | '/' | '=' | '@' | '%' | '+' | ',' | '-')
        })
}

/// Quote a single argument only when it needs it (keeps simple commands readable).
pub(crate) fn quote_shell_arg(value: &str) -> String {
    if is_plain_shell_word(value) {
        value.to_string()
    } else {
        shell_single_quote(value)
    }
}

/// Session IDs taken from session files may only use `[A-Za-z0-9._:-]`.
pub(crate) fn is_safe_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
}

/// Build `program args... session_id`, each argument quoted. Returns `None`
/// (no resume command at all) when `session_id` is not a safe ID.
pub(crate) fn resume_command(program: &str, args: &[&str], session_id: &str) -> Option<String> {
    if !is_safe_session_id(session_id) {
        return None;
    }
    let mut words = vec![quote_shell_arg(program)];
    words.extend(args.iter().map(|a| quote_shell_arg(a)));
    words.push(quote_shell_arg(session_id));
    Some(words.join(" "))
}

/// POSIX: `cd '<cwd>' && <command>` with the directory single-quoted.
#[cfg(not(windows))]
pub(crate) fn posix_command_in_dir(command: &str, cwd: Option<&str>) -> String {
    match cwd {
        Some(dir) if !dir.trim().is_empty() => {
            format!("cd {} && {}", shell_single_quote(dir), command)
        }
        _ => command.to_string(),
    }
}

/// Run a trusted command line in the user's preferred terminal (any OS).
pub(crate) fn launch_in_terminal(command_line: &str, label: &str) -> Result<(), String> {
    crate::commands::launch_terminal_running(command_line, label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_command_rejects_unsafe_ids_and_keeps_safe_ones_bare() {
        assert_eq!(
            resume_command("claude", &["--resume"], "abc-123_x.y:z").as_deref(),
            Some("claude --resume abc-123_x.y:z")
        );
        for bad in [
            "", "a b", "$(id)", "a;b", "`id`", "-rf", "a'b", "a\nb", "a|b",
        ] {
            assert_eq!(
                resume_command("claude", &["--resume"], bad),
                None,
                "{bad:?}"
            );
        }
    }

    #[test]
    fn quote_shell_arg_quotes_only_when_needed() {
        assert_eq!(quote_shell_arg("opencode"), "opencode");
        assert_eq!(quote_shell_arg("a b"), "'a b'");
        assert_eq!(quote_shell_arg("it's"), "'it'\"'\"'s'");
    }

    #[cfg(unix)]
    #[test]
    fn cwd_with_shell_metacharacters_is_taken_literally() {
        let tmp = tempfile::tempdir().unwrap();
        for name in [
            "a$(touch x)`id`!b",
            "q\"uo'te $VAR $HOME",
            "semi;colon&&amp",
        ] {
            let dir = tmp.path().join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let line = posix_command_in_dir("pwd -P", Some(&dir.to_string_lossy()));
            let out = std::process::Command::new("sh")
                .arg("-c")
                .arg(&line)
                .current_dir(tmp.path())
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{line}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let printed = String::from_utf8_lossy(&out.stdout).trim_end().to_string();
            assert_eq!(
                printed,
                dir.canonicalize().unwrap().to_string_lossy(),
                "{line}"
            );
            assert!(
                !tmp.path().join("x").exists(),
                "command substitution ran: {line}"
            );
        }
    }
}
