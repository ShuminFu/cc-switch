//! Shell hook for per-directory providers (CCS-1302).
//!
//! `cc-switch hook <shell>` prints a snippet for the user's shell profile.
//! Whenever the working directory changes (`chpwd` in zsh, the prompt in
//! bash and PowerShell, `--on-variable PWD` in fish) it runs
//! `cc-switch env --cwd "$PWD" --shell <shell>` and evaluates the output.
//! `env` switches every app with an auto-switch binding containing the
//! directory to the bound provider (through the running app when there is
//! one, CCS-718), so the first session started there already uses it,
//! instead of the watcher switching only after a session file appeared.
//! It prints `CC_SWITCH_PROJECT_PROVIDERS` (`app=provider` pairs, or unset
//! outside a bound directory) for prompts and scripts.

use serde_json::Value;

/// Name of the variable the hook exports.
pub const ENV_VAR: &str = "CC_SWITCH_PROJECT_PROVIDERS";

/// Shells the hook supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellKind {
    Bash,
    Zsh,
    Fish,
    Pwsh,
}

/// Parses a shell name (`powershell` is accepted for `pwsh`).
pub fn shell_kind(shell: &str) -> Result<ShellKind, String> {
    match shell {
        "bash" => Ok(ShellKind::Bash),
        "zsh" => Ok(ShellKind::Zsh),
        "fish" => Ok(ShellKind::Fish),
        "pwsh" | "powershell" => Ok(ShellKind::Pwsh),
        other => Err(format!(
            "Unsupported shell: {other} (bash, zsh, fish, pwsh)"
        )),
    }
}

/// The hook snippet for `shell`.
pub fn script(shell: &str) -> Result<String, String> {
    Ok(match shell_kind(shell)? {
        ShellKind::Zsh => r#"# cc-switch shell hook (zsh): per-directory providers
_cc_switch_chpwd() {
    eval "$(command cc-switch env --cwd "$PWD" --shell zsh 2>/dev/null)"
}
autoload -Uz add-zsh-hook
add-zsh-hook chpwd _cc_switch_chpwd
_cc_switch_chpwd
"#
        .to_string(),
        ShellKind::Bash => r#"# cc-switch shell hook (bash): per-directory providers
_cc_switch_prompt() {
    if [[ "$PWD" != "${_CC_SWITCH_LAST_PWD-}" ]]; then
        _CC_SWITCH_LAST_PWD="$PWD"
        eval "$(command cc-switch env --cwd "$PWD" --shell bash 2>/dev/null)"
    fi
}
case ";${PROMPT_COMMAND-};" in
    *";_cc_switch_prompt;"*) ;;
    *) PROMPT_COMMAND="_cc_switch_prompt${PROMPT_COMMAND:+;$PROMPT_COMMAND}" ;;
esac
"#
        .to_string(),
        ShellKind::Fish => r#"# cc-switch shell hook (fish): per-directory providers
function __cc_switch_chpwd --on-variable PWD
    command cc-switch env --cwd "$PWD" --shell fish 2>/dev/null | source
end
__cc_switch_chpwd
"#
        .to_string(),
        ShellKind::Pwsh => r#"# cc-switch shell hook (PowerShell): per-directory providers
$global:__CcSwitchLastPwd = $null
$global:__CcSwitchPrompt = $function:prompt
function global:prompt {
    if ($PWD.Path -ne $global:__CcSwitchLastPwd) {
        $global:__CcSwitchLastPwd = $PWD.Path
        $code = (& cc-switch env --cwd $PWD.Path --shell pwsh 2>$null) -join "`n"
        if ($code) { Invoke-Expression $code }
    }
    & $global:__CcSwitchPrompt
}
"#
        .to_string(),
    })
}

fn quote(kind: ShellKind, value: &str) -> String {
    match kind {
        ShellKind::Pwsh => format!("'{}'", value.replace('\'', "''")),
        ShellKind::Fish => format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'")),
        ShellKind::Bash | ShellKind::Zsh => format!("'{}'", value.replace('\'', "'\\''")),
    }
}

/// Shell code for the result of an `env` request: the exported variable
/// and one comment per switch (comments keep `eval` harmless).
pub fn render_env(value: &Value, shell: &str) -> Result<String, String> {
    let kind = shell_kind(shell)?;
    let pairs: Vec<String> = value["bound"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            Some(format!(
                "{}={}",
                b["app"].as_str()?,
                b["providerId"].as_str()?
            ))
        })
        .collect();
    let mut out = String::new();
    // Line breaks would end the comment and run the rest as code.
    let plain = |v: &Value| -> String {
        v.as_str()
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .collect()
    };
    for switched in value["switched"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "# cc-switch: switched {} to {}\n",
            plain(&switched["app"]),
            plain(&switched["providerId"])
        ));
    }
    if pairs.is_empty() {
        out.push_str(&match kind {
            ShellKind::Bash | ShellKind::Zsh => format!("unset {ENV_VAR}"),
            ShellKind::Fish => format!("set -e {ENV_VAR}"),
            ShellKind::Pwsh => {
                format!("Remove-Item Env:{ENV_VAR} -ErrorAction SilentlyContinue")
            }
        });
    } else {
        let joined = quote(kind, &pairs.join(" "));
        out.push_str(&match kind {
            ShellKind::Bash | ShellKind::Zsh => format!("export {ENV_VAR}={joined}"),
            ShellKind::Fish => format!("set -gx {ENV_VAR} {joined}"),
            ShellKind::Pwsh => format!("$env:{ENV_VAR} = {joined}"),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_shell_has_a_hook_that_calls_env_with_the_directory() {
        for shell in ["bash", "zsh", "fish", "pwsh", "powershell"] {
            let script = script(shell).unwrap();
            assert!(script.contains("cc-switch env --cwd"), "{shell}");
        }
        assert!(script("tcsh").is_err());
    }

    #[test]
    fn renders_exports_per_shell() {
        let value = json!({
            "bound": [{ "app": "claude", "providerId": "it's", "path": "/p" }],
            "switched": [{ "app": "claude", "providerId": "it's" }],
        });
        assert_eq!(
            render_env(&value, "bash").unwrap(),
            "# cc-switch: switched claude to it's\nexport CC_SWITCH_PROJECT_PROVIDERS='claude=it'\\''s'"
        );
        assert_eq!(
            render_env(&value, "fish").unwrap(),
            "# cc-switch: switched claude to it's\nset -gx CC_SWITCH_PROJECT_PROVIDERS 'claude=it\\'s'"
        );
        assert_eq!(
            render_env(&value, "pwsh").unwrap(),
            "# cc-switch: switched claude to it's\n$env:CC_SWITCH_PROJECT_PROVIDERS = 'claude=it''s'"
        );
        let none = json!({ "bound": [], "switched": [] });
        assert_eq!(
            render_env(&none, "zsh").unwrap(),
            "unset CC_SWITCH_PROJECT_PROVIDERS"
        );
    }
}
