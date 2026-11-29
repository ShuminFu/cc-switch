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

use std::collections::HashMap;

/// Placeholder replaced by the validated session id.
pub const SESSION_ID_PLACEHOLDER: &str = "{session_id}";
/// Placeholder replaced by the (escaped) session working directory.
pub const CWD_PLACEHOLDER: &str = "{cwd}";
const MAX_TEMPLATE_LEN: usize = 512;

/// Built-in resume command templates per provider.
pub fn default_resume_template(provider_id: &str) -> Option<&'static str> {
    Some(match provider_id {
        "claude" => "claude --resume {session_id}",
        "codex" => "codex resume {session_id}",
        "gemini" => "gemini --resume {session_id}",
        "opencode" => "opencode -s {session_id}",
        "grokbuild" => "grok --resume {session_id}",
        "hermes" => "hermes --resume {session_id}",
        // OpenClaw sessions are gateway-managed; users may configure a template.
        _ => return None,
    })
}

/// Validates a user-supplied resume template: single line, bounded length,
/// must contain `{session_id}` and no placeholders other than
/// `{session_id}` / `{cwd}`.
pub fn validate_resume_template(template: &str) -> Result<(), String> {
    let trimmed = template.trim();
    if trimmed.is_empty() {
        return Err("Resume template is empty".to_string());
    }
    if trimmed.len() > MAX_TEMPLATE_LEN {
        return Err(format!(
            "Resume template is longer than {MAX_TEMPLATE_LEN} characters"
        ));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err("Resume template must be a single line without control characters".to_string());
    }
    if !trimmed.contains(SESSION_ID_PLACEHOLDER) {
        return Err("Resume template must contain {session_id}".to_string());
    }
    let stripped = trimmed
        .replace(SESSION_ID_PLACEHOLDER, "")
        .replace(CWD_PLACEHOLDER, "");
    if stripped.contains('{') || stripped.contains('}') {
        return Err(
            "Resume template may only use the {session_id} and {cwd} placeholders".to_string(),
        );
    }
    Ok(())
}

/// Quote a working directory for the platform shell that runs the resume
/// command (POSIX `sh` on macOS/Linux, `cmd.exe` on Windows).
fn quote_cwd(cwd: &str) -> Option<String> {
    if cwd.contains(['\0', '\n', '\r']) {
        return None;
    }
    if cfg!(windows) {
        // Inside double quotes cmd.exe still expands %VAR% and treats `"` as a
        // terminator; reject those rather than attempt partial escaping.
        if cwd.contains(['"', '%']) {
            return None;
        }
        Some(format!("\"{cwd}\""))
    } else {
        Some(shell_quote(cwd))
    }
}

/// Render `template` for a session. The session id must pass
/// [`is_valid_session_id`] (so it is inserted verbatim: it cannot contain
/// shell metacharacters); `{cwd}` is quoted for the platform shell and
/// defaults to `.`.
pub fn render_resume_template(
    template: &str,
    session_id: &str,
    cwd: Option<&str>,
) -> Option<String> {
    if !is_valid_session_id(session_id) || validate_resume_template(template).is_err() {
        return None;
    }
    let mut out = template.trim().replace(SESSION_ID_PLACEHOLDER, session_id);
    if out.contains(CWD_PLACEHOLDER) {
        let cwd = cwd.filter(|c| !c.trim().is_empty()).unwrap_or(".");
        out = out.replace(CWD_PLACEHOLDER, &quote_cwd(cwd)?);
    }
    Some(out)
}

/// Template for `provider_id`: the user's override when valid, else the
/// built-in default.
pub fn resolve_resume_template<'a>(
    provider_id: &str,
    overrides: &'a HashMap<String, String>,
) -> Option<std::borrow::Cow<'a, str>> {
    if let Some(custom) = overrides.get(provider_id).filter(|t| !t.trim().is_empty()) {
        if validate_resume_template(custom).is_ok() {
            return Some(std::borrow::Cow::Borrowed(custom.as_str()));
        }
        log::warn!("Ignoring invalid resume template for {provider_id}");
    }
    default_resume_template(provider_id).map(std::borrow::Cow::Borrowed)
}

/// Builds the CLI resume command for a provider/session pair, honouring the
/// user's per-provider templates.
///
/// Returns `None` if the provider has no CLI resume support or the session ID
/// fails validation.
pub fn build_resume_command(provider_id: &str, session_id: &str) -> Option<String> {
    build_resume_command_in(provider_id, session_id, None)
}

/// Like [`build_resume_command`], substituting `{cwd}` with `cwd`.
pub fn build_resume_command_in(
    provider_id: &str,
    session_id: &str,
    cwd: Option<&str>,
) -> Option<String> {
    let settings = crate::settings::get_session_manager_settings();
    let template = resolve_resume_template(provider_id, &settings.resume_templates)?;
    render_resume_template(&template, session_id, cwd)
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
        let none = HashMap::new();
        let render = |provider: &str, id: &str| {
            resolve_resume_template(provider, &none)
                .and_then(|t| render_resume_template(&t, id, None))
        };
        assert_eq!(
            render("codex", "abc-1").as_deref(),
            Some("codex resume abc-1")
        );
        assert_eq!(
            render("hermes", "abc").as_deref(),
            Some("hermes --resume abc")
        );
        assert!(render("openclaw", "abc").is_none());
    }

    #[test]
    fn validates_templates() {
        assert!(validate_resume_template("claude --resume {session_id}").is_ok());
        assert!(validate_resume_template("cd {cwd} && claude -r {session_id}").is_ok());
        for bad in [
            "",
            "claude --resume",
            "claude {session_id} {evil}",
            "claude {session_id}\nrm -rf ~",
            &format!("x {{session_id}} {}", "a".repeat(600)),
        ] {
            assert!(validate_resume_template(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn custom_templates_override_defaults_and_escape_cwd() {
        let mut overrides = HashMap::new();
        overrides.insert(
            "claude".to_string(),
            "cd {cwd} && claude --resume {session_id} --verbose".to_string(),
        );
        overrides.insert("codex".to_string(), "codex {broken}".to_string());
        overrides.insert(
            "openclaw".to_string(),
            "openclaw attach {session_id}".to_string(),
        );

        let claude = resolve_resume_template("claude", &overrides).unwrap();
        let rendered = render_resume_template(&claude, "abc-1", Some("/tmp/a b$(x)")).unwrap();
        if cfg!(windows) {
            assert!(rendered.starts_with("cd \"/tmp/a b$(x)\" && "));
        } else {
            assert_eq!(
                rendered,
                "cd '/tmp/a b$(x)' && claude --resume abc-1 --verbose"
            );
        }
        // Invalid override falls back to the default.
        assert_eq!(
            resolve_resume_template("codex", &overrides).as_deref(),
            Some("codex resume {session_id}")
        );
        // Providers without a default can be enabled by a template.
        let openclaw = resolve_resume_template("openclaw", &overrides).unwrap();
        assert_eq!(
            render_resume_template(&openclaw, "s1", None).as_deref(),
            Some("openclaw attach s1")
        );
        // Invalid session ids are never rendered.
        assert!(render_resume_template(&openclaw, "s1; rm -rf ~", None).is_none());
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
