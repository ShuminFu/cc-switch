use serde::{Deserialize, Serialize};
#[cfg(not(target_os = "windows"))]
use std::fs;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvConflict {
    pub var_name: String,
    pub var_value: String,
    pub source_type: String, // "system" | "file"
    pub source_path: String, // Registry path or file path
    /// Exact text of the rc-file line this conflict was read from (without the
    /// line terminator). Used to verify the line is unchanged before deleting it.
    /// Absent for system/registry conflicts and for older clients/backups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_line: Option<String>,
}

#[cfg(target_os = "windows")]
use winreg::enums::*;
#[cfg(target_os = "windows")]
use winreg::RegKey;

/// Check environment variables for conflicts
pub fn check_env_conflicts(app: &str) -> Result<Vec<EnvConflict>, String> {
    let keywords = get_keywords_for_app(app);
    let mut conflicts = Vec::new();

    // Check system environment variables
    conflicts.extend(check_system_env(&keywords)?);

    // Check shell configuration files (Unix only)
    #[cfg(not(target_os = "windows"))]
    conflicts.extend(check_shell_configs(&keywords)?);

    Ok(conflicts)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EnvKeyword {
    Exact(&'static str),
    Prefix(&'static str),
}

/// Get relevant keywords for each app
fn get_keywords_for_app(app: &str) -> Vec<EnvKeyword> {
    match app.to_lowercase().as_str() {
        "claude" => vec![EnvKeyword::Prefix("ANTHROPIC")],
        "codex" => vec![EnvKeyword::Prefix("OPENAI")],
        "gemini" => vec![
            EnvKeyword::Prefix("GEMINI"),
            EnvKeyword::Prefix("GOOGLE_GEMINI"),
        ],
        "grokbuild" | "grok" => vec![
            EnvKeyword::Exact("XAI_API_KEY"),
            EnvKeyword::Exact("GROK_DEFAULT_MODEL"),
        ],
        // SVC-35 (review S30): OpenCode, OpenClaw and Hermes read no
        // namespaced credential or endpoint variables. Their namespaced
        // variables are location overrides (HERMES_HOME, OPENCODE_DB,
        // OPENCODE_CONFIG_DIR, OPENCODE_INSTALL_DIR, ...) that cc-switch honours
        // itself, so reporting them would offer to delete a data-dir override.
        _ => vec![],
    }
}

fn matches_env_keyword(name: &str, keywords: &[EnvKeyword]) -> bool {
    let upper_name = name.to_uppercase();
    keywords.iter().any(|keyword| match keyword {
        EnvKeyword::Exact(name) => upper_name == *name,
        EnvKeyword::Prefix(prefix) => upper_name.starts_with(prefix),
    })
}

/// Check system environment variables (Windows Registry or Unix env)
#[cfg(target_os = "windows")]
fn check_system_env(keywords: &[EnvKeyword]) -> Result<Vec<EnvConflict>, String> {
    let mut conflicts = Vec::new();

    // Check HKEY_CURRENT_USER\Environment
    if let Ok(hkcu) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment") {
        for (name, value) in hkcu.enum_values().filter_map(Result::ok) {
            if matches_env_keyword(&name, keywords) {
                conflicts.push(EnvConflict {
                    var_name: name.clone(),
                    var_value: value.to_string(),
                    source_type: "system".to_string(),
                    source_path: "HKEY_CURRENT_USER\\Environment".to_string(),
                    original_line: None,
                });
            }
        }
    }

    // Check HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Session Manager\Environment
    if let Ok(hklm) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment")
    {
        for (name, value) in hklm.enum_values().filter_map(Result::ok) {
            if matches_env_keyword(&name, keywords) {
                conflicts.push(EnvConflict {
                    var_name: name.clone(),
                    var_value: value.to_string(),
                    source_type: "system".to_string(),
                    source_path: "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment".to_string(),
                    original_line: None,
                });
            }
        }
    }

    Ok(conflicts)
}

#[cfg(not(target_os = "windows"))]
fn check_system_env(keywords: &[EnvKeyword]) -> Result<Vec<EnvConflict>, String> {
    let mut conflicts = Vec::new();

    // Check current process environment
    for (key, value) in std::env::vars() {
        if matches_env_keyword(&key, keywords) {
            conflicts.push(EnvConflict {
                var_name: key,
                var_value: value,
                source_type: "system".to_string(),
                source_path: "Process Environment".to_string(),
                original_line: None,
            });
        }
    }

    Ok(conflicts)
}

/// The shell rc files cc-switch scans for conflicting exports (Unix only).
///
/// This is also the allow-list of files that delete/restore may rewrite.
#[cfg(not(target_os = "windows"))]
pub(crate) fn shell_config_files() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    vec![
        format!("{}/.bashrc", home),
        format!("{}/.bash_profile", home),
        format!("{}/.zshrc", home),
        format!("{}/.zprofile", home),
        format!("{}/.profile", home),
        // zsh reads these for every shell (including non-interactive ones),
        // so a variable set here shadows the live config too (SVC-48).
        format!("{}/.zshenv", home),
        format!("{}/.config/fish/config.fish", home),
        "/etc/profile".to_string(),
        "/etc/bashrc".to_string(),
        "/etc/zshrc".to_string(),
        "/etc/zprofile".to_string(),
        "/etc/zshenv".to_string(),
    ]
}

/// If `line` assigns a variable (`export NAME=value` or `NAME=value`), return
/// `(name, raw_value)`. Comment lines are ignored.
#[cfg(not(target_os = "windows"))]
pub(crate) fn parse_assignment(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if trimmed.starts_with('#') {
        return None;
    }
    if trimmed.starts_with("set ") {
        return parse_fish_set(trimmed);
    }
    let export_line = trimmed.strip_prefix("export ").unwrap_or(trimmed);
    let eq_pos = export_line.find('=')?;
    Some((
        export_line[..eq_pos].trim(),
        export_line[eq_pos + 1..].trim(),
    ))
}

/// fish: `set -gx NAME value` / `set -x NAME value` / `set -Ux NAME value`.
/// Only exported (`x`) variables count.
#[cfg(not(target_os = "windows"))]
fn parse_fish_set(trimmed: &str) -> Option<(&str, &str)> {
    let mut rest = trimmed.strip_prefix("set ")?.trim_start();
    let mut exported = false;
    while let Some(flag) = rest.strip_prefix('-') {
        let end = flag.find(char::is_whitespace)?;
        let flag_name = &flag[..end];
        if flag_name == "-export" || (!flag_name.starts_with('-') && flag_name.contains('x')) {
            exported = true;
        }
        rest = flag[end..].trim_start();
    }
    if !exported {
        return None;
    }
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let name = &rest[..end];
    if name.is_empty() || name.contains('=') {
        return None;
    }
    Some((name, rest[end..].trim()))
}

/// Scan one rc file's content for assignments whose name contains a keyword.
#[cfg(not(target_os = "windows"))]
pub(crate) fn scan_shell_config(
    file_path: &str,
    content: &str,
    keywords: &[EnvKeyword],
) -> Vec<EnvConflict> {
    let mut conflicts = Vec::new();
    // `str::lines` strips both "\n" and "\r\n", so line numbers match the
    // `split_inclusive('\n')` indexing used by env_manager.
    for (line_num, line) in content.lines().enumerate() {
        let Some((var_name, var_value)) = parse_assignment(line) else {
            continue;
        };
        if matches_env_keyword(var_name, keywords) {
            conflicts.push(EnvConflict {
                var_name: var_name.to_string(),
                var_value: var_value.trim_matches('"').trim_matches('\'').to_string(),
                source_type: "file".to_string(),
                source_path: format!("{}:{}", file_path, line_num + 1),
                original_line: Some(line.to_string()),
            });
        }
    }
    conflicts
}

/// Check shell configuration files for environment variable exports (Unix only)
#[cfg(not(target_os = "windows"))]
fn check_shell_configs(keywords: &[EnvKeyword]) -> Result<Vec<EnvConflict>, String> {
    let mut conflicts = Vec::new();

    for file_path in shell_config_files() {
        if let Ok(content) = fs::read_to_string(&file_path) {
            conflicts.extend(scan_shell_config(&file_path, &content, keywords));
        }
    }

    Ok(conflicts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_keywords() {
        assert_eq!(
            get_keywords_for_app("claude"),
            vec![EnvKeyword::Prefix("ANTHROPIC")]
        );
        assert_eq!(
            get_keywords_for_app("codex"),
            vec![EnvKeyword::Prefix("OPENAI")]
        );
        assert_eq!(
            get_keywords_for_app("gemini"),
            vec![
                EnvKeyword::Prefix("GEMINI"),
                EnvKeyword::Prefix("GOOGLE_GEMINI")
            ]
        );
        assert_eq!(
            get_keywords_for_app("grokbuild"),
            vec![
                EnvKeyword::Exact("XAI_API_KEY"),
                EnvKeyword::Exact("GROK_DEFAULT_MODEL")
            ]
        );
        assert_eq!(
            get_keywords_for_app("grok"),
            get_keywords_for_app("grokbuild")
        );
        assert_eq!(get_keywords_for_app("unknown"), Vec::<EnvKeyword>::new());
    }

    #[test]
    fn grok_keywords_only_match_credentials() {
        let keywords = get_keywords_for_app("grokbuild");

        assert!(matches_env_keyword("XAI_API_KEY", &keywords));
        assert!(matches_env_keyword("xai_api_key", &keywords));
        assert!(matches_env_keyword("GROK_DEFAULT_MODEL", &keywords));
        assert!(matches_env_keyword("grok_default_model", &keywords));
        assert!(!matches_env_keyword("MY_XAI_API_KEY", &keywords));
        assert!(!matches_env_keyword("XAI_API_KEY_BACKUP", &keywords));
        assert!(!matches_env_keyword("MY_GROK_DEFAULT_MODEL", &keywords));
        assert!(!matches_env_keyword("GROK_DEFAULT_MODEL_BACKUP", &keywords));
        assert!(!matches_env_keyword("GROK_BIN_DIR", &keywords));
        assert!(!matches_env_keyword("GROK_HOME", &keywords));
    }

    #[test]
    fn broad_app_keywords_match_only_at_the_start() {
        let keywords = get_keywords_for_app("claude");

        assert!(matches_env_keyword("ANTHROPIC_API_KEY", &keywords));
        assert!(matches_env_keyword("anthropic_base_url", &keywords));
        assert!(!matches_env_keyword("MY_ANTHROPIC_API_KEY", &keywords));
        assert!(!matches_env_keyword("NOT_ANTHROPIC", &keywords));
    }

    #[test]
    fn every_env_driven_app_has_keywords() {
        // SVC-35: every app with env-driven config is covered. Claude Desktop
        // has no env config; Pi's PI_CODING_AGENT_DIR, Hermes' HERMES_HOME and
        // OpenCode's OPENCODE_DB/OPENCODE_CONFIG_DIR are honoured by cc-switch
        // itself, so they are not conflicts (OpenClaw likewise has only
        // location variables).
        use crate::app_config::AppType;
        for app in AppType::all() {
            if matches!(
                app,
                AppType::ClaudeDesktop
                    | AppType::Pi
                    | AppType::OpenCode
                    | AppType::OpenClaw
                    | AppType::Hermes
            ) {
                continue;
            }
            assert!(
                !get_keywords_for_app(app.as_str()).is_empty(),
                "no env keywords for {}",
                app.as_str()
            );
        }
    }

    #[test]
    fn location_overrides_are_not_reported_as_conflicts() {
        // Review S30: these variables are honoured by cc-switch; deleting them
        // would make cc-switch and the CLI read different directories.
        for app in ["opencode", "openclaw", "hermes", "pi"] {
            let keywords = get_keywords_for_app(app);
            for var in [
                "HERMES_HOME",
                "OPENCODE_DB",
                "OPENCODE_CONFIG",
                "OPENCODE_CONFIG_DIR",
                "OPENCODE_INSTALL_DIR",
                "OPENCLAW_HOME",
                "PI_CODING_AGENT_DIR",
            ] {
                assert!(
                    !matches_env_keyword(var, &keywords),
                    "{var} reported as a conflict for {app}"
                );
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn fish_exports_are_detected() {
        assert_eq!(
            parse_assignment("set -gx ANTHROPIC_API_KEY 'a b'"),
            Some(("ANTHROPIC_API_KEY", "'a b'"))
        );
        assert_eq!(
            parse_assignment("set -x OPENAI_API_KEY sk"),
            Some(("OPENAI_API_KEY", "sk"))
        );
        assert_eq!(parse_assignment("set -l LOCAL_ONLY 1"), None);
        assert!(shell_config_files().iter().any(|p| p.ends_with("/.zshenv")));
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn scan_records_line_number_and_original_text() {
        let content =
            "# ANTHROPIC_API_KEY=commented\r\nexport ANTHROPIC_API_KEY=\"a b\"\r\nPATH=/bin\r\n";
        let conflicts = scan_shell_config(
            "/home/u/.zshrc",
            content,
            &[EnvKeyword::Prefix("ANTHROPIC")],
        );
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].var_name, "ANTHROPIC_API_KEY");
        assert_eq!(conflicts[0].var_value, "a b");
        assert_eq!(conflicts[0].source_path, "/home/u/.zshrc:2");
        assert_eq!(
            conflicts[0].original_line.as_deref(),
            Some("export ANTHROPIC_API_KEY=\"a b\"")
        );
    }
}
