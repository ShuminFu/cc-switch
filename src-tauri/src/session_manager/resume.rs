//! Resume-command construction for session providers.
//!
//! Session IDs are parsed from on-disk session files, which may be planted by
//! untrusted repositories. Commands are therefore only ever built on the
//! backend, from a validated session ID, and never accepted verbatim over IPC.

/// Returns true when `id` is safe to splice into a shell command line.
pub fn is_valid_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
        && !id.starts_with('-')
}

/// Builds the CLI resume command for a provider/session pair.
///
/// Returns `None` if the provider has no CLI resume support or the session ID
/// fails validation.
pub fn build_resume_command(provider_id: &str, session_id: &str) -> Option<String> {
    if !is_valid_session_id(session_id) {
        return None;
    }
    let cmd = match provider_id {
        "claude" => format!("claude --resume {session_id}"),
        "codex" => format!("codex resume {session_id}"),
        "gemini" => format!("gemini --resume {session_id}"),
        "opencode" => format!("opencode -s {session_id}"),
        "grokbuild" => format!("grok --resume {session_id}"),
        _ => return None,
    };
    Some(cmd)
}

/// POSIX single-quote escaping: the result is always a single shell word with
/// no expansion of `$`, backticks, `!` or globbing.
pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_injection_in_session_id() {
        for bad in [
            "",
            "abc; rm -rf ~",
            "$(touch /tmp/x)",
            "`id`",
            "a b",
            "a\nb",
            "-rf",
            &"a".repeat(129),
        ] {
            assert!(!is_valid_session_id(bad), "{bad:?} should be rejected");
            assert!(build_resume_command("claude", bad).is_none());
        }
    }

    #[test]
    fn accepts_real_ids() {
        for ok in [
            "0b1c2d3e-4f50-6172-8394-a5b6c7d8e9f0",
            "ses_01HX.abc:def",
            "rollout-2025-01-01T00-00-00",
        ] {
            assert!(is_valid_session_id(ok), "{ok:?} should be accepted");
        }
        assert_eq!(
            build_resume_command("codex", "abc-1").as_deref(),
            Some("codex resume abc-1")
        );
        assert!(build_resume_command("hermes", "abc").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn shell_quote_prevents_expansion() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("pwned");
        let nasty = format!(
            "x $(touch {m}) `touch {m}` '\"; touch {m}; echo \"\n$HOME",
            m = marker.display()
        );
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("printf %s {}", shell_quote(&nasty)))
            .output()
            .unwrap();
        assert!(!marker.exists(), "shell expansion happened");
        assert_eq!(String::from_utf8(out.stdout).unwrap(), nasty);
    }
}
