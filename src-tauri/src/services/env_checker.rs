use serde::{Deserialize, Serialize};
#[cfg(not(target_os = "windows"))]
use std::fs;
#[cfg(not(target_os = "windows"))]
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvConflict {
    pub var_name: String,
    pub var_value: String,
    pub source_type: String, // "system" | "file"
    pub source_path: String, // Registry path or file path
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
            });
        }
    }

    Ok(conflicts)
}

/// Shell startup files in the user's home directory that may define conflicting variables.
///
/// These are the only files env deletion/restore may modify; system-wide files such as
/// `/etc/profile` are scanned for reporting but never written.
#[cfg(not(target_os = "windows"))]
pub(crate) fn rc_files(home: &Path) -> Vec<PathBuf> {
    [
        ".bashrc",
        ".bash_profile",
        ".zshrc",
        ".zprofile",
        ".profile",
    ]
    .iter()
    .map(|name| home.join(name))
    .collect()
}

/// System-wide shell startup files, scanned read-only.
#[cfg(not(target_os = "windows"))]
const SYSTEM_RC_FILES: [&str; 2] = ["/etc/profile", "/etc/bashrc"];

/// Parses a POSIX shell variable assignment: `NAME=value` or `export NAME=value`.
///
/// Returns the variable name and the raw text after `=` (quotes and trailing text kept).
/// Comments, tests such as `[ "$A" = b ]`, aliases, `A =1`, and declarations via
/// `declare`/`typeset`/`local` are not treated as assignments.
#[cfg(not(target_os = "windows"))]
pub(crate) fn parse_assignment(line: &str) -> Option<(&str, &str)> {
    let mut rest = line.trim_start();
    if let Some(after) = rest.strip_prefix("export") {
        if after.starts_with([' ', '\t']) {
            rest = after.trim_start();
        }
    }

    let name_len = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let (name, after_name) = rest.split_at(name_len);
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }

    let value = after_name.strip_prefix('=')?;
    Some((name, value))
}

/// Reports assignments in `content` whose variable name contains any of `keywords`.
///
/// `source_path` is `"{path}:{line}"` with 1-based line numbers, the same numbering
/// env deletion uses to locate the line again.
#[cfg(not(target_os = "windows"))]
fn scan_rc_content(path: &Path, content: &str, keywords: &[&str]) -> Vec<EnvConflict> {
    content
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let (name, raw_value) = parse_assignment(line)?;
            let upper = name.to_uppercase();
            if !keywords.iter().any(|k| upper.contains(k)) {
                return None;
            }
            Some(EnvConflict {
                var_name: name.to_string(),
                var_value: raw_value
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_string(),
                source_type: "file".to_string(),
                source_path: format!("{}:{}", path.display(), index + 1),
            })
        })
        .collect()
}

/// Check shell configuration files for environment variable exports (Unix only)
#[cfg(not(target_os = "windows"))]
fn check_shell_configs(keywords: &[&str]) -> Result<Vec<EnvConflict>, String> {
    let config_files = rc_files(&crate::config::get_home_dir())
        .into_iter()
        .chain(SYSTEM_RC_FILES.iter().map(PathBuf::from));

    let mut conflicts = Vec::new();
    for file_path in config_files {
        if let Ok(content) = fs::read_to_string(&file_path) {
            conflicts.extend(scan_rc_content(&file_path, &content, keywords));
        }
    }

    Ok(conflicts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn parse_assignment_accepts_only_plain_assignments() {
        let cases: &[(&str, Option<(&str, &str)>)] = &[
            ("export A=1", Some(("A", "1"))),
            ("A=1", Some(("A", "1"))),
            ("  A=\"x y\"", Some(("A", "\"x y\""))),
            (
                "\texport\tOPENAI_API_KEY='k' # note",
                Some(("OPENAI_API_KEY", "'k' # note")),
            ),
            ("_A1=", Some(("_A1", ""))),
            ("export=1", Some(("export", "1"))),
            ("if [ \"$A\" = y ]; then", None),
            ("alias a=b", None),
            ("# export A=1", None),
            ("A =1", None),
            ("1A=1", None),
            ("export A", None),
            ("declare -x A=1", None),
            ("", None),
        ];
        for (line, expected) in cases {
            assert_eq!(parse_assignment(line), *expected, "line: {line:?}");
        }
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn scan_rc_content_reports_assignments_with_line_numbers() {
        let content = "# setup\r\n\
                       export OPENAI_API_KEY=\"sk-1\"\r\n\
                       if [ \"$OPENAI_API_KEY\" = \"\" ]; then\n\
                       \x20 OPENAI_BASE_URL='https://example.com'\n\
                       fi\n\
                       alias openai_key=OPENAI\n\
                       PATH=$PATH:/bin\n";
        let path = Path::new("/home/u/.zshrc");
        let conflicts = scan_rc_content(path, content, &["OPENAI"]);

        let found: Vec<_> = conflicts
            .iter()
            .map(|c| {
                (
                    c.var_name.as_str(),
                    c.var_value.as_str(),
                    c.source_type.as_str(),
                    c.source_path.as_str(),
                )
            })
            .collect();
        assert_eq!(
            found,
            vec![
                ("OPENAI_API_KEY", "sk-1", "file", "/home/u/.zshrc:2"),
                (
                    "OPENAI_BASE_URL",
                    "https://example.com",
                    "file",
                    "/home/u/.zshrc:4"
                ),
            ]
        );
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    #[serial_test::serial]
    fn check_shell_configs_scans_home_rc_files_only_for_assignments() {
        struct RestoreTestHome(Option<std::ffi::OsString>);
        impl Drop for RestoreTestHome {
            fn drop(&mut self) {
                match self.0.take() {
                    Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                    None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
                }
            }
        }

        let temp = tempfile::tempdir().expect("tempdir");
        let _restore = RestoreTestHome(std::env::var_os("CC_SWITCH_TEST_HOME"));
        std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());

        fs::write(
            temp.path().join(".bashrc"),
            "if [ \"$OPENAI_API_KEY\" = \"\" ]; then\n  export OPENAI_API_KEY=sk\nfi\n",
        )
        .expect("write bashrc");
        fs::write(temp.path().join(".zshrc"), "alias x=OPENAI_KEY\n").expect("write zshrc");

        let conflicts: Vec<_> = check_shell_configs(&["OPENAI"])
            .expect("scan")
            .into_iter()
            .filter(|c| c.source_path.starts_with(&*temp.path().to_string_lossy()))
            .collect();

        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        assert_eq!(conflicts[0].var_name, "OPENAI_API_KEY");
        assert_eq!(
            conflicts[0].source_path,
            format!("{}:2", temp.path().join(".bashrc").display())
        );
    }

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
}
