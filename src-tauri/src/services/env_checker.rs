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
        // Grok Build (app id "grokbuild"); CC Switch itself falls back to XAI_API_KEY.
        "grok" | "grokbuild" => vec!["XAI_", "GROK_"],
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
    let mut files = vec![
        format!("{home}/.bashrc"),
        format!("{home}/.bash_profile"),
        format!("{home}/.zshrc"),
        format!("{home}/.zprofile"),
        format!("{home}/.profile"),
        "/etc/profile".to_string(),
        "/etc/bashrc".to_string(),
        // CCS-290: ~/.zshenv is read by every zsh, including non-interactive ones.
        format!("{home}/.zshenv"),
        format!("{home}/.zlogin"),
        format!("{home}/.bash_login"),
        "/etc/zshenv".to_string(),
        "/etc/zprofile".to_string(),
        "/etc/zshrc".to_string(),
    ];
    // zsh reads its user startup files from $ZDOTDIR when that is set.
    if let Some(zdotdir) = env_dir("ZDOTDIR").filter(|dir| dir != home.trim_end_matches('/')) {
        for name in [".zshenv", ".zprofile", ".zshrc", ".zlogin"] {
            files.push(format!("{zdotdir}/{name}"));
        }
    }
    files
}

/// fish config files. They are scanned for exports but never edited: deletion
/// re-checks each line as an sh assignment, which fish syntax is not.
#[cfg(not(target_os = "windows"))]
fn fish_config_files() -> Vec<String> {
    let home = crate::config::get_home_dir();
    let mut files = vec![format!(
        "{}/.config/fish/config.fish",
        home.to_string_lossy()
    )];
    if let Some(config_home) = env_dir("XDG_CONFIG_HOME") {
        let file = format!("{config_home}/fish/config.fish");
        if !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

/// The absolute directory in environment variable `name`, without trailing slashes.
#[cfg(not(target_os = "windows"))]
fn env_dir(name: &str) -> Option<String> {
    let value = std::env::var(name).ok()?;
    let dir = value.trim_end_matches('/');
    dir.starts_with('/').then(|| dir.to_string())
}

/// Check shell configuration files for environment variable exports (Unix only)
#[cfg(not(target_os = "windows"))]
fn check_shell_configs(keywords: &[&str]) -> Result<Vec<EnvConflict>, String> {
    check_shell_configs_with(keywords, can_rewrite)
}

/// [`check_shell_configs`] with the write-access check passed in, so tests that
/// run as root (who may write any file) can model a read-only rc file.
#[cfg(not(target_os = "windows"))]
fn check_shell_configs_with(
    keywords: &[&str],
    can_rewrite: impl Fn(&str) -> bool,
) -> Result<Vec<EnvConflict>, String> {
    let mut conflicts = Vec::new();
    let sh_files = shell_config_files().into_iter().map(|path| (path, false));
    let fish_files = fish_config_files().into_iter().map(|path| (path, true));

    for (file_path, is_fish) in sh_files.chain(fish_files) {
        let Ok(content) = fs::read_to_string(&file_path) else {
            continue;
        };
        // Deletion rewrites the file; offer it only where that can succeed (CCS-290).
        let deletable = !is_fish && can_rewrite(&file_path);
        for (line_num, line) in content.lines().enumerate() {
            let assignment = if is_fish {
                parse_fish_export(line)
            } else {
                parse_shell_assignment(line)
            };
            let Some(assignment) = assignment else {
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
                    deletable,
                    app: None,
                });
            }
        }
    }

    Ok(conflicts)
}

/// Whether this user may rewrite `path` the way deletion does: the resolved
/// file is replaced by a new one created in its directory, so both must be
/// writable.
#[cfg(not(target_os = "windows"))]
fn can_rewrite(path: &str) -> bool {
    let Ok(target) = fs::canonicalize(path) else {
        return false;
    };
    is_writable(&target) && target.parent().is_some_and(is_writable)
}

#[cfg(not(target_os = "windows"))]
fn is_writable(path: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `path` is a NUL-terminated string that outlives the call.
    unsafe { libc::access(path.as_ptr(), libc::W_OK) == 0 }
}

/// Parse a fish `set` that exports a variable, such as `set -gx NAME value`.
///
/// Only `-x`/`--export` calls reach child processes; erase, query, show, names
/// and unexport calls return `None`. The value words lose one level of quotes
/// and are joined by spaces.
#[cfg(not(target_os = "windows"))]
pub(crate) fn parse_fish_export(line: &str) -> Option<ShellAssignment<'_>> {
    let rest = line.trim_start().strip_prefix("set")?;
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let mut words = shell_words(rest)?.into_iter();
    let mut exported = false;
    let name = loop {
        let word = words.next()?;
        if word == "--" {
            break words.next()?;
        } else if let Some(long) = word.strip_prefix("--") {
            match long {
                "export" => exported = true,
                "erase" | "query" | "show" | "names" | "unexport" => return None,
                _ => {}
            }
        } else if let Some(short) = word.strip_prefix('-') {
            if short.contains(['e', 'q', 'S', 'n', 'u']) {
                return None;
            }
            exported |= short.contains('x');
        } else {
            break word;
        }
    };
    let valid_name = name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && name.bytes().next().is_some_and(|b| !b.is_ascii_digit());
    if !exported || !valid_name {
        return None;
    }
    let value = words.map(unquote_shell_word).collect::<Vec<_>>().join(" ");
    Some(ShellAssignment { name, value })
}

/// The shell words of `s` up to the end of the line, a comment or a statement
/// separator; `None` if a quote or substitution is not closed on this line.
#[cfg(not(target_os = "windows"))]
fn shell_words(mut s: &str) -> Option<Vec<&str>> {
    let mut words = Vec::new();
    loop {
        s = s.trim_start();
        if s.is_empty() || s.starts_with('#') {
            return Some(words);
        }
        let end = scan_shell_word(s)?;
        if end == 0 {
            return Some(words);
        }
        words.push(&s[..end]);
        s = &s[end..];
    }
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
        assert_eq!(get_keywords_for_app("grok"), vec!["XAI_", "GROK_"]);
        assert_eq!(get_keywords_for_app("grokbuild"), vec!["XAI_", "GROK_"]);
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

    /// The rc-file entries of `conflicts` that come from the test home.
    #[cfg(not(target_os = "windows"))]
    fn from_home<'a>(
        home: &crate::test_support::TestHome,
        conflicts: &'a [EnvConflict],
    ) -> Vec<&'a EnvConflict> {
        let prefix = home.path().to_string_lossy().to_string();
        conflicts
            .iter()
            .filter(|c| c.source_path.starts_with(&prefix))
            .collect()
    }

    /// CCS-290: zsh's env and login files, bash's login file and the
    /// `$ZDOTDIR` variants are scanned, and their entries can be deleted.
    #[cfg(not(target_os = "windows"))]
    #[test]
    #[serial_test::serial]
    fn zshenv_exports_are_reported_for_claude() {
        let mut home = crate::test_support::TestHome::new();
        let zdotdir = home.path().join("zdot");
        std::fs::create_dir(&zdotdir).unwrap();
        home.env()
            .set("ZDOTDIR", format!("{}/", zdotdir.display()))
            .remove("XDG_CONFIG_HOME");
        let zshenv = home.path().join(".zshenv");
        std::fs::write(&zshenv, "export ANTHROPIC_BASE_URL=https://proxy.invalid\n").unwrap();
        let zlogin = home.path().join(".zlogin");
        std::fs::write(&zlogin, "\nexport ANTHROPIC_MODEL=m\n").unwrap();
        let bash_login = home.path().join(".bash_login");
        std::fs::write(&bash_login, "export ANTHROPIC_API_KEY=k\n").unwrap();
        let zdot_zshrc = zdotdir.join(".zshrc");
        std::fs::write(&zdot_zshrc, "export ANTHROPIC_AUTH_TOKEN=t\n").unwrap();

        let conflicts = check_env_conflicts("claude").unwrap();
        let mut found: Vec<_> = from_home(&home, &conflicts)
            .into_iter()
            .map(|c| (c.var_name.as_str(), c.source_path.clone(), c.deletable))
            .collect();
        found.sort();
        let at = |path: &std::path::Path, line: usize| format!("{}:{line}", path.display());
        assert_eq!(
            found,
            vec![
                ("ANTHROPIC_API_KEY", at(&bash_login, 1), true),
                ("ANTHROPIC_AUTH_TOKEN", at(&zdot_zshrc, 1), true),
                ("ANTHROPIC_BASE_URL", at(&zshenv, 1), true),
                ("ANTHROPIC_MODEL", at(&zlogin, 2), true),
            ]
        );

        let entry = conflicts
            .iter()
            .find(|c| c.source_path == at(&zshenv, 1))
            .cloned()
            .unwrap();
        crate::services::env_manager::delete_env_vars(vec![entry]).unwrap();
        assert_eq!(
            std::fs::read_to_string(&zshenv).unwrap(),
            ": # removed by CC Switch (ANTHROPIC_BASE_URL)\n"
        );
    }

    /// CCS-290: entries in a file this user cannot rewrite, and fish exports,
    /// are reported but not offered for deletion.
    #[cfg(not(target_os = "windows"))]
    #[test]
    #[serial_test::serial]
    fn entries_in_files_that_cannot_be_rewritten_are_not_deletable() {
        use std::os::unix::fs::PermissionsExt;
        let mut home = crate::test_support::TestHome::new();
        home.env().remove("ZDOTDIR").remove("XDG_CONFIG_HOME");
        let profile = home.path().join(".profile");
        std::fs::write(&profile, "export ANTHROPIC_API_KEY=a\n").unwrap();
        let zshrc = home.path().join(".zshrc");
        std::fs::write(&zshrc, "export ANTHROPIC_API_KEY=b\n").unwrap();
        let fish_dir = home.path().join(".config").join("fish");
        std::fs::create_dir_all(&fish_dir).unwrap();
        let fish = fish_dir.join("config.fish");
        std::fs::write(
            &fish,
            "if status is-interactive\n    set -gx ANTHROPIC_API_KEY \"c\"\nend\n",
        )
        .unwrap();

        let profile_path = profile.to_string_lossy().to_string();
        let conflicts =
            check_shell_configs_with(&["ANTHROPIC"], |path| path != profile_path).unwrap();
        let mut found: Vec<_> = from_home(&home, &conflicts)
            .into_iter()
            .map(|c| (c.var_value.as_str(), c.source_path.clone(), c.deletable))
            .collect();
        found.sort();
        assert_eq!(
            found,
            vec![
                ("a", format!("{profile_path}:1"), false),
                ("b", format!("{}:1", zshrc.display()), true),
                ("c", format!("{}:2", fish.display()), false),
            ]
        );
        let mut fish_entry = conflicts
            .iter()
            .find(|c| c.var_value == "c")
            .cloned()
            .unwrap();
        fish_entry.app = Some("claude".to_string());
        assert!(crate::services::env_manager::delete_env_vars(vec![fish_entry]).is_err());
        assert!(std::fs::read_to_string(&fish).unwrap().contains("set -gx"));

        // The real check: a dangling link cannot be rewritten, nor (unless
        // running as root, who may write anything) a read-only file.
        assert!(can_rewrite(&zshrc.to_string_lossy()));
        let dangling = home.path().join(".bash_login");
        std::os::unix::fs::symlink(home.path().join("missing"), &dangling).unwrap();
        assert!(!can_rewrite(&dangling.to_string_lossy()));
        std::fs::set_permissions(&profile, std::fs::Permissions::from_mode(0o444)).unwrap();
        // SAFETY: geteuid has no preconditions and cannot fail.
        if unsafe { libc::geteuid() } != 0 {
            assert!(!can_rewrite(&profile_path));
            let conflicts = check_shell_configs(&["ANTHROPIC"]).unwrap();
            let profile_entry = from_home(&home, &conflicts)
                .into_iter()
                .find(|c| c.var_value == "a")
                .map(|c| c.deletable);
            assert_eq!(profile_entry, Some(false));
        }
    }

    /// CCS-290: Grok's variables are checked under both of its app ids.
    #[cfg(not(target_os = "windows"))]
    #[test]
    #[serial_test::serial]
    fn grok_conflicts_include_xai_api_key() {
        let mut home = crate::test_support::TestHome::new();
        home.env().remove("ZDOTDIR").remove("XDG_CONFIG_HOME");
        std::fs::write(
            home.path().join(".bashrc"),
            "export OPENAI_API_KEY=o\nexport XAI_API_KEY=xai-stale\n",
        )
        .unwrap();
        for app in ["grok", "grokbuild"] {
            let conflicts = check_env_conflicts(app).unwrap();
            let found: Vec<_> = from_home(&home, &conflicts)
                .into_iter()
                .map(|c| (c.var_name.as_str(), c.var_value.as_str(), c.app.as_deref()))
                .collect();
            assert_eq!(found, vec![("XAI_API_KEY", "xai-stale", Some(app))]);
        }
        assert!(matches_app_keywords("grokbuild", "GROK_API_KEY"));
        assert!(!matches_app_keywords("grok", "OPENAI_API_KEY"));
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn parses_only_exporting_fish_sets() {
        fn parsed(line: &str) -> Option<(String, String)> {
            parse_fish_export(line).map(|a| (a.name.to_string(), a.value))
        }
        let owned = |n: &str, v: &str| Some((n.to_string(), v.to_string()));

        assert_eq!(
            parsed("set -gx ANTHROPIC_API_KEY sk-1"),
            owned("ANTHROPIC_API_KEY", "sk-1")
        );
        assert_eq!(
            parsed("  set -x ANTHROPIC_BASE_URL 'https://x' # work"),
            owned("ANTHROPIC_BASE_URL", "https://x")
        );
        assert_eq!(
            parsed("set --global --export OPENAI_API_KEY \"k\""),
            owned("OPENAI_API_KEY", "k")
        );
        assert_eq!(
            parsed("set -Ux -- GEMINI_API_KEY a b"),
            owned("GEMINI_API_KEY", "a b")
        );
        assert_eq!(parsed("set -x XAI_API_KEY"), owned("XAI_API_KEY", ""));

        for line in [
            "set -g ANTHROPIC_API_KEY k",
            "set -e ANTHROPIC_API_KEY",
            "set -ex ANTHROPIC_API_KEY",
            "set -q ANTHROPIC_API_KEY",
            "set -u ANTHROPIC_API_KEY k",
            "set --export --erase ANTHROPIC_API_KEY",
            "setenv ANTHROPIC_API_KEY k",
            "set -gx ANTHROPIC_API_KEY \"unterminated",
            "set -gx 1ANTHROPIC v",
            "set -gx PATH[1] /x",
            "# set -gx ANTHROPIC_API_KEY k",
            "export ANTHROPIC_API_KEY=k",
        ] {
            assert_eq!(parse_fish_export(line), None, "{line:?}");
        }
    }
}
