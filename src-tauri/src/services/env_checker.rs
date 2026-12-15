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
    /// Whether CC Switch can remove this entry. Unix process-environment entries
    /// are inherited from the login session (shell profile, launchd, systemd user
    /// environment) and cannot be deleted from here.
    #[serde(default = "default_deletable")]
    pub deletable: bool,
    /// The app whose keywords the name matched; deletion re-checks the name
    /// against them (CCS-285).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

fn default_deletable() -> bool {
    true
}

#[cfg(target_os = "windows")]
use winreg::enums::*;
#[cfg(target_os = "windows")]
use winreg::RegKey;

/// `source_path` of user environment variables (Windows registry).
#[cfg(target_os = "windows")]
pub(crate) const HKCU_ENVIRONMENT: &str = "HKEY_CURRENT_USER\\Environment";
/// `source_path` of system environment variables (Windows registry).
#[cfg(target_os = "windows")]
pub(crate) const HKLM_ENVIRONMENT: &str =
    "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment";
/// The subkey of `HKEY_LOCAL_MACHINE` that holds the system environment.
#[cfg(target_os = "windows")]
pub(crate) const HKLM_ENVIRONMENT_SUBKEY: &str =
    "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment";

/// Check environment variables for conflicts
pub fn check_env_conflicts(app: &str) -> Result<Vec<EnvConflict>, String> {
    let keywords = get_keywords_for_app(app);
    let mut conflicts = Vec::new();

    // Check system environment variables
    conflicts.extend(check_system_env(&keywords)?);

    // Check shell configuration files (Unix only)
    #[cfg(not(target_os = "windows"))]
    conflicts.extend(check_shell_configs(&keywords)?);

    let app = app.to_lowercase();
    for conflict in &mut conflicts {
        conflict.app = Some(app.clone());
    }
    Ok(conflicts)
}

/// Whether `name` contains one of the keywords of `app`, as the scan matches.
pub(crate) fn matches_app_keywords(app: &str, name: &str) -> bool {
    let name = name.to_uppercase();
    get_keywords_for_app(app)
        .iter()
        .any(|keyword| name.contains(keyword))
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
                    source_path: HKCU_ENVIRONMENT.to_string(),
                    deletable: true,
                    app: None,
                });
            }
        }
    }

    // Check HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Session Manager\Environment
    if let Ok(hklm) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(HKLM_ENVIRONMENT_SUBKEY) {
        // Only an elevated process may change the system environment (CCS-285).
        let writable = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(HKLM_ENVIRONMENT_SUBKEY, KEY_SET_VALUE)
            .is_ok();
        for (name, value) in hklm.enum_values().filter_map(Result::ok) {
            if keywords.iter().any(|k| name.to_uppercase().contains(k)) {
                conflicts.push(EnvConflict {
                    var_name: name.clone(),
                    var_value: value.to_string(),
                    source_type: "system".to_string(),
                    source_path: HKLM_ENVIRONMENT.to_string(),
                    deletable: writable,
                    app: None,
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
                // 继承自登录会话，CC Switch 无法删除
                deletable: false,
                app: None,
            });
        }
    }

    Ok(conflicts)
}

/// The shell rc files scanned for conflicting exports (Unix only).
///
/// `delete_env_vars` / `restore_from_backup` only ever edit files from this list,
/// so a path sent by the frontend cannot point anywhere else.
#[cfg(not(target_os = "windows"))]
pub(crate) fn shell_config_files() -> Vec<String> {
    let home = crate::config::get_home_dir();
    let home = home.to_string_lossy();
    vec![
        format!("{home}/.bashrc"),
        format!("{home}/.bash_profile"),
        format!("{home}/.zshrc"),
        format!("{home}/.zprofile"),
        format!("{home}/.profile"),
        "/etc/profile".to_string(),
        "/etc/bashrc".to_string(),
    ]
}

/// Check shell configuration files for environment variable exports (Unix only)
#[cfg(not(target_os = "windows"))]
fn check_shell_configs(keywords: &[&str]) -> Result<Vec<EnvConflict>, String> {
    let mut conflicts = Vec::new();

    for file_path in shell_config_files() {
        if let Ok(content) = fs::read_to_string(&file_path) {
            for (line_num, line) in content.lines().enumerate() {
                let Some(assignment) = parse_shell_assignment(line) else {
                    continue;
                };
                if keywords
                    .iter()
                    .any(|k| assignment.name.to_uppercase().contains(k))
                {
                    conflicts.push(EnvConflict {
                        var_name: assignment.name.to_string(),
                        var_value: assignment.value,
                        source_type: "file".to_string(),
                        source_path: format!("{}:{}", file_path, line_num + 1),
                        deletable: true,
                        app: None,
                    });
                }
            }
        }
    }

    Ok(conflicts)
}

/// A whole-line shell variable assignment: `[export ]NAME=value [# comment]`.
#[cfg(not(target_os = "windows"))]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ShellAssignment<'a> {
    pub name: &'a str,
    /// The value with one level of surrounding quotes removed.
    pub value: String,
}

/// Parse `line` as a standalone variable assignment.
///
/// Only lines matching `^\s*(export\s+)?[A-Za-z_][A-Za-z0-9_]*=` whose value is a
/// single complete shell word (quotes, `$(...)`, `${...}` and backticks balanced on
/// this line) followed by nothing but an optional `# comment` are accepted. Anything
/// else — tests like `[[ "$ANTHROPIC_API_KEY" == "" ]]`, aliases, `NAME=x cmd`
/// prefixes, multi-line values, several statements on one line — returns `None`,
/// because replacing that line could change more than the one assignment.
#[cfg(not(target_os = "windows"))]
pub(crate) fn parse_shell_assignment(line: &str) -> Option<ShellAssignment<'_>> {
    let mut rest = line.trim_start();
    if let Some(after) = rest.strip_prefix("export") {
        if after.starts_with([' ', '\t']) {
            rest = after.trim_start();
        }
    }

    let name_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    if name_len == 0 || rest.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let name = &rest[..name_len];
    let value_part = rest[name_len..].strip_prefix('=')?;

    let end = scan_shell_word(value_part)?;
    let word = &value_part[..end];
    let tail = value_part[end..].trim();
    if !(tail.is_empty() || tail.starts_with('#')) {
        return None;
    }

    Some(ShellAssignment {
        name,
        value: unquote_shell_word(word),
    })
}

/// Byte length of the shell word at the start of `s`, or `None` if a quote or
/// substitution is not closed on this line (or the line ends in a `\` continuation).
#[cfg(not(target_os = "windows"))]
fn scan_shell_word(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b' ' | b'\t' | b';' | b'&' | b'|' | b'<' | b'>' => return Some(i),
            _ => i = skip_shell_token(b, i)?,
        }
    }
    Some(b.len())
}

/// Skip one token starting at `i` (an escape, quoted string, substitution or plain byte).
#[cfg(not(target_os = "windows"))]
fn skip_shell_token(b: &[u8], i: usize) -> Option<usize> {
    match b[i] {
        b'\\' => (i + 1 < b.len()).then_some(i + 2),
        b'\'' => find_byte(b, i + 1, b'\'').map(|p| p + 1),
        b'`' => find_byte(b, i + 1, b'`').map(|p| p + 1),
        b'"' => skip_double_quoted(b, i + 1),
        b'$' if b.get(i + 1) == Some(&b'(') => skip_nested(b, i + 2, b'(', b')'),
        b'$' if b.get(i + 1) == Some(&b'{') => skip_nested(b, i + 2, b'{', b'}'),
        _ => Some(i + 1),
    }
}

#[cfg(not(target_os = "windows"))]
fn find_byte(b: &[u8], from: usize, needle: u8) -> Option<usize> {
    b.get(from..)?
        .iter()
        .position(|c| *c == needle)
        .map(|p| from + p)
}

/// `i` points just after an opening `"`; returns the index after the closing one.
#[cfg(not(target_os = "windows"))]
fn skip_double_quoted(b: &[u8], mut i: usize) -> Option<usize> {
    while i < b.len() {
        match b[i] {
            b'"' => return Some(i + 1),
            b'\\' | b'`' => i = skip_shell_token(b, i)?,
            b'$' if matches!(b.get(i + 1), Some(b'(') | Some(b'{')) => i = skip_shell_token(b, i)?,
            _ => i += 1,
        }
    }
    None
}

/// `i` points just after an opening delimiter; returns the index after its match.
#[cfg(not(target_os = "windows"))]
fn skip_nested(b: &[u8], mut i: usize, open: u8, close: u8) -> Option<usize> {
    let mut depth = 1usize;
    while i < b.len() {
        let c = b[i];
        if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(i + 1);
            }
            i += 1;
        } else if c == open {
            depth += 1;
            i += 1;
        } else {
            i = skip_shell_token(b, i)?;
        }
    }
    None
}

/// Remove one level of quotes when the whole word is a single quoted string.
#[cfg(not(target_os = "windows"))]
fn unquote_shell_word(word: &str) -> String {
    let b = word.as_bytes();
    if b.len() >= 2 {
        if b[0] == b'\'' && find_byte(b, 1, b'\'') == Some(b.len() - 1) {
            return word[1..word.len() - 1].to_string();
        }
        if b[0] == b'"' && skip_double_quoted(b, 1) == Some(b.len()) {
            return word[1..word.len() - 1].to_string();
        }
    }
    word.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_os = "windows"))]
    #[test]
    #[serial_test::serial]
    fn unix_process_env_entries_are_not_deletable() {
        std::env::set_var("CCS135_PROBE_VALUE", "1");
        let conflicts = check_system_env(&["CCS135_PROBE"]).unwrap();
        std::env::remove_var("CCS135_PROBE_VALUE");
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].source_path, "Process Environment");
        assert!(!conflicts[0].deletable);
    }

    #[test]
    fn deletable_defaults_to_true_for_old_payloads() {
        let c: EnvConflict = serde_json::from_str(
            r#"{"varName":"A","varValue":"b","sourceType":"file","sourcePath":"/x:1"}"#,
        )
        .unwrap();
        assert!(c.deletable);
    }

    /// CCS-285: every scanned entry names its app, and the keyword check
    /// that deletion relies on matches like the scan.
    #[cfg(not(target_os = "windows"))]
    #[test]
    #[serial_test::serial]
    fn scanned_conflicts_name_their_app() {
        let _home = crate::test_support::TestHome::new();
        std::env::set_var("CCS285_ANTHROPIC_PROBE", "1");
        let conflicts = check_env_conflicts("Claude").unwrap();
        std::env::remove_var("CCS285_ANTHROPIC_PROBE");
        let probe = conflicts
            .iter()
            .find(|c| c.var_name == "CCS285_ANTHROPIC_PROBE")
            .expect("scanned");
        assert_eq!(probe.app.as_deref(), Some("claude"));
        assert!(conflicts.iter().all(|c| c.app.as_deref() == Some("claude")));

        assert!(matches_app_keywords("claude", "my_anthropic_key"));
        assert!(matches_app_keywords("gemini", "GOOGLE_GEMINI_API_KEY"));
        assert!(!matches_app_keywords("claude", "OPENAI_API_KEY"));
        assert!(!matches_app_keywords("claude", "Path"));
        assert!(!matches_app_keywords("unknown", "ANTHROPIC_API_KEY"));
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

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn parses_only_standalone_assignments() {
        fn ok(line: &str) -> Option<(String, String)> {
            parse_shell_assignment(line).map(|a| (a.name.to_string(), a.value))
        }
        let owned = |n: &str, v: &str| Some((n.to_string(), v.to_string()));

        assert_eq!(
            ok("export ANTHROPIC_API_KEY=sk-1"),
            owned("ANTHROPIC_API_KEY", "sk-1")
        );
        assert_eq!(
            ok("  ANTHROPIC_BASE_URL='https://x'"),
            owned("ANTHROPIC_BASE_URL", "https://x")
        );
        assert_eq!(
            ok(r#"export OPENAI_BASE_URL="https://x" # work"#),
            owned("OPENAI_BASE_URL", "https://x")
        );
        assert_eq!(
            ok("  export ANTHROPIC_API_KEY=$(cat ~/.keys)"),
            owned("ANTHROPIC_API_KEY", "$(cat ~/.keys)")
        );
        assert_eq!(
            ok("export\tGEMINI_API_KEY=\"${HOME}/a b\""),
            owned("GEMINI_API_KEY", "${HOME}/a b")
        );
        assert_eq!(ok("OPENAI_API_KEY="), owned("OPENAI_API_KEY", ""));

        for line in [
            r#"if [[ "$ANTHROPIC_API_KEY" == "" ]]; then"#,
            r#"[[ "$ANTHROPIC_API_KEY" == "" ]]"#,
            "alias c='ANTHROPIC_BASE_URL=x claude'",
            "ANTHROPIC_BASE_URL=x claude",
            "export ANTHROPIC_API_KEY=a; export OPENAI_API_KEY=b",
            "export ANTHROPIC_API_KEY=\"unterminated",
            "export ANTHROPIC_API_KEY=continued\\",
            "# export ANTHROPIC_API_KEY=x",
            "1ANTHROPIC=x",
            "exportANTHROPIC_API_KEY",
            "local ANTHROPIC_API_KEY=x",
        ] {
            assert_eq!(parse_shell_assignment(line), None, "{line:?}");
        }
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    #[serial_test::serial]
    fn shell_scan_reports_line_numbers_and_skips_non_assignments() {
        let home = crate::test_support::TestHome::new();
        let rc = home.path().join(".zshrc");
        std::fs::write(
            &rc,
            "if [[ \"$ANTHROPIC_API_KEY\" == \"\" ]]; then\n  export ANTHROPIC_API_KEY=\"k\" # note\nfi\nalias c='ANTHROPIC_BASE_URL=x claude'\n",
        )
        .unwrap();
        let conflicts: Vec<_> = check_shell_configs(&["ANTHROPIC"])
            .unwrap()
            .into_iter()
            .filter(|c| c.source_path.starts_with(&*home.path().to_string_lossy()))
            .collect();
        assert_eq!(conflicts.len(), 1, "{conflicts:?}");
        assert_eq!(conflicts[0].var_name, "ANTHROPIC_API_KEY");
        assert_eq!(conflicts[0].var_value, "k");
        assert_eq!(
            conflicts[0].source_path,
            format!("{}:2", rc.to_string_lossy())
        );
    }
}
