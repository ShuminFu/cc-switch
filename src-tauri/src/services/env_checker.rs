use regex::Regex;
use serde::{Deserialize, Serialize};
#[cfg(not(target_os = "windows"))]
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvConflict {
    pub var_name: String,
    pub var_value: String,
    pub source_type: String, // "system" | "file"
    pub source_path: String, // Registry path or file path
    /// The exact original shell-config line (without its line terminator).
    /// Used to verify the line before deleting it and to restore it verbatim.
    /// Absent for system variables and for backups written by older versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_line: Option<String>,
}

/// `NAME=` or `export NAME=` at the start of a line (leading blanks allowed).
static ASSIGNMENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:export\s+)?([A-Za-z_][A-Za-z0-9_]*)=").expect("valid assignment regex")
});

/// Parse a shell assignment line into `(name, raw value)`.
///
/// Only `NAME=value` and `export NAME=value` count; test expressions
/// (`[ "$X" = y ]`), aliases and other commands that merely contain `=` do
/// not. The value is returned as written (quotes and trailing text included).
pub(crate) fn parse_assignment(line: &str) -> Option<(&str, &str)> {
    let caps = ASSIGNMENT_RE.captures(line)?;
    let name = caps.get(1)?.as_str();
    let value = &line[caps.get(0)?.end()..];
    Some((name, value))
}

/// The content of one `split_inclusive('\n')` segment without its line
/// terminator (`\n` or `\r\n`). Shared by the checker and the line remover so
/// that both number and compare lines identically.
pub(crate) fn line_body(segment: &str) -> &str {
    segment
        .strip_suffix("\r\n")
        .or_else(|| segment.strip_suffix('\n'))
        .unwrap_or(segment)
}

/// Shell configuration files that are scanned for conflicting variables.
///
/// This list is also the allow-list of files that delete/restore may edit.
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(crate) fn shell_config_candidates(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join(".bashrc"),
        home.join(".bash_profile"),
        home.join(".zshrc"),
        home.join(".zprofile"),
        home.join(".profile"),
        PathBuf::from("/etc/profile"),
        PathBuf::from("/etc/bashrc"),
    ]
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

/// Get relevant keywords for each app
fn get_keywords_for_app(app: &str) -> Vec<&str> {
    match app.to_lowercase().as_str() {
        "claude" => vec!["ANTHROPIC"],
        "codex" => vec!["OPENAI"],
        "gemini" => vec!["GEMINI", "GOOGLE_GEMINI"],
        _ => vec![],
    }
}

/// Check system environment variables (Windows Registry or Unix env)
#[cfg(target_os = "windows")]
fn check_system_env(keywords: &[&str]) -> Result<Vec<EnvConflict>, String> {
    let mut conflicts = Vec::new();

    // Check HKEY_CURRENT_USER\Environment
    if let Ok(hkcu) = RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment") {
        for (name, value) in hkcu.enum_values().filter_map(Result::ok) {
            if keywords.iter().any(|k| name.to_uppercase().contains(k)) {
                conflicts.push(EnvConflict {
                    var_name: name.clone(),
                    var_value: value.to_string(),
                    source_type: "system".to_string(),
                    source_path: "HKEY_CURRENT_USER\\Environment".to_string(),
                    raw_line: None,
                });
            }
        }
    }

    // Check HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Session Manager\Environment
    if let Ok(hklm) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment")
    {
        for (name, value) in hklm.enum_values().filter_map(Result::ok) {
            if keywords.iter().any(|k| name.to_uppercase().contains(k)) {
                conflicts.push(EnvConflict {
                    var_name: name.clone(),
                    var_value: value.to_string(),
                    source_type: "system".to_string(),
                    source_path: "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment".to_string(),
                    raw_line: None,
                });
            }
        }
    }

    Ok(conflicts)
}

#[cfg(not(target_os = "windows"))]
fn check_system_env(keywords: &[&str]) -> Result<Vec<EnvConflict>, String> {
    let mut conflicts = Vec::new();

    // Check current process environment
    for (key, value) in std::env::vars() {
        if keywords.iter().any(|k| key.to_uppercase().contains(k)) {
            conflicts.push(EnvConflict {
                var_name: key,
                var_value: value,
                source_type: "system".to_string(),
                source_path: "Process Environment".to_string(),
                raw_line: None,
            });
        }
    }

    Ok(conflicts)
}

/// Check shell configuration files for environment variable exports (Unix only)
#[cfg(not(target_os = "windows"))]
fn check_shell_configs(keywords: &[&str]) -> Result<Vec<EnvConflict>, String> {
    let home = crate::config::get_home_dir();
    let mut conflicts = Vec::new();
    let mut scanned = std::collections::HashSet::new();

    for file_path in shell_config_candidates(&home) {
        // A symlinked pair (e.g. `~/.bash_profile -> ~/.bashrc`) is one file:
        // list its assignments once, under the first path scanned.
        if let Ok(canonical) = fs::canonicalize(&file_path) {
            if !scanned.insert(canonical) {
                continue;
            }
        }
        if let Ok(content) = fs::read_to_string(&file_path) {
            conflicts.extend(scan_shell_config(&file_path, &content, keywords));
        }
    }

    Ok(conflicts)
}

/// Collect the assignments in `content` whose name contains one of `keywords`.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn scan_shell_config(file_path: &Path, content: &str, keywords: &[&str]) -> Vec<EnvConflict> {
    let mut conflicts = Vec::new();
    for (index, segment) in content.split_inclusive('\n').enumerate() {
        let line = line_body(segment);
        let Some((var_name, raw_value)) = parse_assignment(line) else {
            continue;
        };
        if !keywords.iter().any(|k| var_name.to_uppercase().contains(k)) {
            continue;
        }
        conflicts.push(EnvConflict {
            var_name: var_name.to_string(),
            var_value: raw_value
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .to_string(),
            source_type: "file".to_string(),
            source_path: format!("{}:{}", file_path.display(), index + 1),
            raw_line: Some(line.to_string()),
        });
    }
    conflicts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_keywords() {
        assert_eq!(get_keywords_for_app("claude"), vec!["ANTHROPIC"]);
        assert_eq!(get_keywords_for_app("codex"), vec!["OPENAI"]);
        assert_eq!(
            get_keywords_for_app("gemini"),
            vec!["GEMINI", "GOOGLE_GEMINI"]
        );
        assert_eq!(get_keywords_for_app("unknown"), Vec::<&str>::new());
    }

    #[test]
    fn checker_ignores_test_expressions_and_aliases() {
        for line in [
            r#"if [ "$ANTHROPIC_X" = y ]; then"#,
            "alias a='ANTHROPIC_X=1 cmd'",
            "# export ANTHROPIC_X=commented",
            "echo ANTHROPIC_X=1",
            "  [[ $ANTHROPIC_X == y ]] && echo ok",
            "export",
            "",
        ] {
            assert_eq!(parse_assignment(line), None, "{line:?}");
        }

        let content = "if [ \"$ANTHROPIC_X\" = y ]; then\n  :\nfi\nalias a='ANTHROPIC_X=1 cmd'\n";
        let conflicts = scan_shell_config(Path::new("/home/u/.zshrc"), content, &["ANTHROPIC"]);
        assert!(conflicts.is_empty(), "{conflicts:?}");
    }

    #[test]
    fn checker_accepts_export_and_plain_assignment() {
        assert_eq!(
            parse_assignment(r#"export ANTHROPIC_X="v""#),
            Some(("ANTHROPIC_X", r#""v""#))
        );
        assert_eq!(
            parse_assignment("ANTHROPIC_X=v"),
            Some(("ANTHROPIC_X", "v"))
        );
        assert_eq!(
            parse_assignment("  export\tANTHROPIC_X=v"),
            Some(("ANTHROPIC_X", "v"))
        );

        let content = "export ANTHROPIC_X=\"v\"\r\nPATH=/bin\r\nANTHROPIC_Y=w";
        let conflicts = scan_shell_config(Path::new("/home/u/.bashrc"), content, &["ANTHROPIC"]);
        assert_eq!(conflicts.len(), 2);
        assert_eq!(conflicts[0].var_name, "ANTHROPIC_X");
        assert_eq!(conflicts[0].var_value, "v");
        assert_eq!(conflicts[0].source_path, "/home/u/.bashrc:1");
        assert_eq!(
            conflicts[0].raw_line.as_deref(),
            Some("export ANTHROPIC_X=\"v\""),
            "raw line excludes the CRLF terminator"
        );
        assert_eq!(conflicts[1].var_name, "ANTHROPIC_Y");
        assert_eq!(conflicts[1].source_path, "/home/u/.bashrc:3");
        assert_eq!(conflicts[1].raw_line.as_deref(), Some("ANTHROPIC_Y=w"));
    }

    #[test]
    fn env_conflict_without_raw_line_still_deserializes() {
        let legacy: EnvConflict = serde_json::from_str(
            r#"{"varName":"A","varValue":"b","sourceType":"file","sourcePath":"/x:1"}"#,
        )
        .unwrap();
        assert_eq!(legacy.raw_line, None);
        let json = serde_json::to_value(&legacy).unwrap();
        assert!(json.get("rawLine").is_none());
    }
}
