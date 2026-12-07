use serde::{Deserialize, Serialize};
#[cfg(not(target_os = "windows"))]
use std::fs;
#[cfg(not(target_os = "windows"))]
use std::ops::Range;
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

/// One `NAME=VALUE` word of a shell assignment line.
#[cfg(not(target_os = "windows"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Assignment<'a> {
    pub name: &'a str,
    /// The value with shell quoting removed (`'…'` taken literally, `"…"` and unquoted
    /// backslash escapes resolved). `$(…)`, `${…}`, `(…)` and backtick parts are kept
    /// verbatim.
    pub value: String,
    /// Byte range of the whole `NAME=VALUE` word in the line.
    pub span: Range<usize>,
    /// The value runs a command (`$(…)`, backticks), uses `$'…'`/`$"…"` quoting or has a
    /// redirection glued to it, so `value` is not what the shell assigns and a restore
    /// could not write the assignment back.
    pub needs_manual_edit: bool,
}

/// Why an assignment line must not be edited automatically.
#[cfg(not(target_os = "windows"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ManualEdit {
    /// The command goes on past the end of the line: an open quote or `$(`/`(`/`${`, a
    /// `\` continuation, a trailing `&&`/`||`/`|`, or a here-document.
    MultiLine,
    /// Another command follows (`A=1; cmd`), or `export` gets an argument that is neither
    /// `NAME=VALUE` nor a plain variable name.
    OtherCommand,
}

/// The variable assignments of one shell line, see [`parse_assignments`].
#[cfg(not(target_os = "windows"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AssignmentLine<'a> {
    pub assignments: Vec<Assignment<'a>>,
    /// Byte ranges of all words of the command, in order: `export`, the assignments, plain
    /// exported names and redirections.
    pub words: Vec<Range<usize>>,
    /// The line is an `export` command (`export A=1`), not a plain assignment (`A=1`).
    pub exported: bool,
    /// `export` also lists names it does not assign (`export A=1 PATH`).
    pub exports_names: bool,
    pub manual_edit: Option<ManualEdit>,
}

/// Parses a line of variable assignments: `NAME=VALUE …` or `export NAME[=VALUE] …`.
///
/// Words are split like the shell does (quotes, `\` escapes and `$(…)`/`${…}`/`(…)` nesting
/// are respected) and an unquoted `#` at the start of a word begins a comment. Returns
/// `None` when the line assigns nothing: comments, tests such as `[ "$A" = b ]`, aliases,
/// `A =1`, `export A` without a value, declarations via `declare`/`typeset`/`local`,
/// `export` with options, and prefix assignments that only apply to one command
/// (`A=1 cmd`). A line that does assign but is not safe to edit is returned with
/// [`AssignmentLine::manual_edit`] set.
#[cfg(not(target_os = "windows"))]
pub(crate) fn parse_assignments(line: &str) -> Option<AssignmentLine<'_>> {
    let scan = tokenize_shell_line(line);
    let line_end = scan.line_end();
    let words: Vec<&ShellWord> = scan
        .tokens
        .iter()
        .map_while(|token| match token {
            ShellToken::Word(word) => Some(word),
            ShellToken::Separator { .. } => None,
        })
        .collect();
    let exported = words
        .first()
        .is_some_and(|word| &line[word.span.clone()] == "export");

    let mut parsed = AssignmentLine {
        assignments: Vec::new(),
        words: words.iter().map(|word| word.span.clone()).collect(),
        exported,
        exports_names: false,
        manual_edit: None,
    };
    let mut multi_line = line_end.continues_on_next_line();
    let mut other_command = line_end == LineEnd::FollowedByCommand;
    let mut redirection_target = false;
    for word in &words[usize::from(exported)..] {
        let raw = &line[word.span.clone()];
        if std::mem::take(&mut redirection_target) {
            continue;
        }
        if let Some(operator) = redirection_operator(raw) {
            multi_line |= operator.starts_with("<<") && !operator.starts_with("<<<");
            redirection_target = operator.len() == raw.len();
        } else if let Some(name) = assignment_name(raw) {
            parsed.assignments.push(Assignment {
                name,
                value: word.text[name.len() + 1..].to_string(),
                span: word.span.clone(),
                needs_manual_edit: word.opaque,
            });
        } else if !exported || raw.starts_with('-') {
            return None;
        } else if is_shell_var_name(raw) {
            parsed.exports_names = true;
        } else {
            other_command = true;
        }
    }

    if parsed.assignments.is_empty() {
        return None;
    }
    parsed.manual_edit = if multi_line {
        Some(ManualEdit::MultiLine)
    } else if other_command {
        Some(ManualEdit::OtherCommand)
    } else {
        None
    };
    Some(parsed)
}

/// Whether `name` is a valid shell variable name.
#[cfg(not(target_os = "windows"))]
pub(crate) fn is_shell_var_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// The variable name of a raw `NAME=VALUE` word.
#[cfg(not(target_os = "windows"))]
fn assignment_name(word: &str) -> Option<&str> {
    let (name, _) = word.split_once('=')?;
    is_shell_var_name(name).then_some(name)
}

/// The redirection operator a raw word starts with (`>`, `2>>`, `&>`, `<&`, `>|`, `<<` …),
/// including a leading file descriptor number.
#[cfg(not(target_os = "windows"))]
fn redirection_operator(word: &str) -> Option<&str> {
    let fd_len = word.len() - word.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let rest = &word[fd_len..];
    if !(rest.starts_with(['<', '>']) || (fd_len == 0 && rest.starts_with("&>"))) {
        return None;
    }
    let operator_len = rest.len() - rest.trim_start_matches(['<', '>', '&', '|']).len();
    Some(&word[..fd_len + operator_len])
}

/// How a shell line (or the rest of one) ends.
#[cfg(not(target_os = "windows"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineEnd {
    /// The command ends on this line and nothing but a comment follows it.
    Complete,
    /// Another command follows after an unquoted `;`, `&`, `&&`, `|` or `||`.
    FollowedByCommand,
    /// An unterminated quote, backtick, `$(`, `$((`, `${` or `(` (array / subshell).
    Open,
    /// A trailing `\` line continuation.
    Escaped,
    /// A trailing `&&`, `||`, `|` or `|&` that chains to the next command line.
    Chained,
}

#[cfg(not(target_os = "windows"))]
impl LineEnd {
    pub(crate) fn continues_on_next_line(self) -> bool {
        matches!(self, Self::Open | Self::Escaped | Self::Chained)
    }
}

/// Scans `line` for where its command ends, tracking quotes and `$(`/`(`/`${` nesting.
/// A `#` that starts a word begins a comment and ends the scan.
///
/// The whole line is scanned: it continues on the next line when it ends inside a quote or
/// nesting, with a `\`, or with a chaining separator, whatever separators came before
/// (`a && b &&`). Only otherwise is an earlier separator followed by more text reported as
/// [`LineEnd::FollowedByCommand`]. Redirections such as `2>&1`, `&>` and `>|` are not
/// separators.
#[cfg(not(target_os = "windows"))]
pub(crate) fn scan_shell_line(line: &str) -> LineEnd {
    tokenize_shell_line(line).line_end()
}

/// A word of a shell line, as split by [`tokenize_shell_line`].
#[cfg(not(target_os = "windows"))]
#[derive(Debug)]
struct ShellWord {
    /// Byte range of the raw word (quotes and escapes included) in the line.
    span: Range<usize>,
    /// The word with quoting removed; nested `$(…)`, `${…}`, `(…)` and backtick parts are
    /// copied verbatim.
    text: String,
    /// `text` is not the word's value: it contains a command substitution (`$(…)`,
    /// `$((…))`, backticks), `$'…'`/`$"…"` quoting, or an unquoted `<`/`>`.
    opaque: bool,
}

#[cfg(not(target_os = "windows"))]
#[derive(Debug)]
enum ShellToken {
    Word(ShellWord),
    /// An unquoted `;`, `&`, `&&`, `|`, `||` or `|&` outside any nesting. `chains` is
    /// true for those that continue on the next command line (all but `;` and `&`).
    Separator {
        chains: bool,
    },
}

/// The tokens of a shell line up to its end or comment.
#[cfg(not(target_os = "windows"))]
struct ShellScan {
    tokens: Vec<ShellToken>,
    /// [`LineEnd::Open`] or [`LineEnd::Escaped`] when the line itself is unterminated,
    /// otherwise [`LineEnd::Complete`].
    end: LineEnd,
}

#[cfg(not(target_os = "windows"))]
impl ShellScan {
    fn line_end(&self) -> LineEnd {
        if self.end != LineEnd::Complete {
            return self.end;
        }
        let is_separator = |token: &ShellToken| matches!(token, ShellToken::Separator { .. });
        match self.tokens.last() {
            Some(ShellToken::Separator { chains: true }) => LineEnd::Chained,
            _ if self
                .tokens
                .iter()
                .position(is_separator)
                .is_some_and(|index| index + 1 < self.tokens.len()) =>
            {
                LineEnd::FollowedByCommand
            }
            _ => LineEnd::Complete,
        }
    }
}

/// Splits a shell line into words and command separators.
///
/// Words are separated by unquoted blanks outside `$(…)`/`${…}`/`(…)` nesting; quotes, `\`
/// escapes and nesting are tracked so that their contents never split a word or end the
/// command. A `#` at the start of a word begins a comment and ends the scan.
#[cfg(not(target_os = "windows"))]
fn tokenize_shell_line(line: &str) -> ShellScan {
    let mut tokens = Vec::new();
    let mut word: Option<ShellWord> = None;
    let mut quote: Option<char> = None;
    let mut closers: Vec<char> = Vec::new();
    let mut word_start = true;
    let mut prev: Option<char> = None;
    let mut end = LineEnd::Complete;
    let mut stop = line.len();
    let mut chars = line.char_indices().peekable();

    fn finish_word(tokens: &mut Vec<ShellToken>, word: &mut Option<ShellWord>, at: usize) {
        if let Some(mut word) = word.take() {
            word.span.end = at;
            tokens.push(ShellToken::Word(word));
        }
    }

    while let Some((index, c)) = chars.next() {
        let top_level = quote.is_none() && closers.is_empty();
        if quote.is_none() && c == '#' && word_start {
            stop = index;
            break;
        }
        // `>&`, `<&` (fd duplication), `&>` (redirect both streams) and `>|` (clobber)
        // are redirections, not command separators.
        let separator = top_level
            && match c {
                ';' => true,
                '&' => !matches!(prev, Some('>' | '<')) && !matches!(chars.peek(), Some((_, '>'))),
                '|' => prev != Some('>'),
                _ => false,
            };

        if top_level && is_blank(c) {
            finish_word(&mut tokens, &mut word, index);
        } else if separator {
            finish_word(&mut tokens, &mut word, index);
            let chains = match c {
                '&' => chars.next_if(|&(_, next)| next == '&').is_some(),
                '|' => {
                    chars.next_if(|&(_, next)| matches!(next, '|' | '&'));
                    true
                }
                _ => false,
            };
            tokens.push(ShellToken::Separator { chains });
        } else {
            let word = word.get_or_insert_with(|| ShellWord {
                span: index..line.len(),
                text: String::new(),
                opaque: false,
            });
            // Inside nesting and backticks everything is kept verbatim.
            let verbatim = !closers.is_empty() || quote == Some('`');
            match (quote, c) {
                (Some('\''), '\'') => quote = None,
                (Some('\''), _) => word.text.push(c),
                (_, '\\') => match chars.next() {
                    Some((_, escaped)) => {
                        let literal_backslash = verbatim
                            || (quote == Some('"') && !matches!(escaped, '"' | '\\' | '$' | '`'));
                        if literal_backslash {
                            word.text.push('\\');
                        }
                        word.text.push(escaped);
                    }
                    None => {
                        end = LineEnd::Escaped;
                        break;
                    }
                },
                (Some(open), _) if c == open => {
                    quote = None;
                    if verbatim {
                        word.text.push(c);
                    }
                }
                (_, '$') if matches!(chars.peek(), Some((_, '(' | '{'))) => {
                    let (_, bracket) = chars.next().expect("peeked");
                    closers.push(if bracket == '(' { ')' } else { '}' });
                    word.opaque |= bracket == '(';
                    word.text.push(c);
                    word.text.push(bracket);
                }
                (_, ')' | '}') if closers.last() == Some(&c) => {
                    closers.pop();
                    word.text.push(c);
                }
                (Some(_), _) => {
                    // A backtick inside double quotes still runs a command.
                    word.opaque |= c == '`';
                    word.text.push(c);
                }
                (None, '\'' | '"' | '`') => {
                    quote = Some(c);
                    word.opaque |= c == '`' || (prev == Some('$') && closers.is_empty());
                    if verbatim || c == '`' {
                        word.text.push(c);
                    }
                }
                (None, '(') => {
                    closers.push(')');
                    word.text.push(c);
                }
                (None, _) => {
                    word.opaque |= top_level && matches!(c, '<' | '>');
                    word.text.push(c);
                }
            }
        }
        word_start = quote.is_none() && (is_blank(c) || matches!(c, ';' | '&' | '|'));
        prev = Some(c);
    }
    finish_word(&mut tokens, &mut word, stop);

    if end == LineEnd::Complete && (quote.is_some() || !closers.is_empty()) {
        end = LineEnd::Open;
    }
    ShellScan { tokens, end }
}

/// Whether `c` separates shell words (an unquoted space or tab).
#[cfg(not(target_os = "windows"))]
fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

/// Reports assignments in `content` whose variable name contains any of `keywords`.
///
/// Each matching `NAME=VALUE` word is one conflict, with the value unquoted. `source_path`
/// is `"{path}:{line}"` with 1-based line numbers, the same numbering env deletion uses to
/// locate the line again.
#[cfg(not(target_os = "windows"))]
fn scan_rc_content(path: &Path, content: &str, keywords: &[&str]) -> Vec<EnvConflict> {
    content
        .lines()
        .enumerate()
        .filter_map(|(index, line)| Some((index, parse_assignments(line)?)))
        .flat_map(|(index, parsed)| {
            let names: Vec<&str> = parsed.assignments.iter().map(|a| a.name).collect();
            parsed
                .assignments
                .into_iter()
                .enumerate()
                // A name assigned twice on one line (`A=1 A=2`) is one variable with the
                // last value; reporting it once keeps each (name, line) conflict unique.
                .filter(move |(position, assignment)| {
                    !names[position + 1..].contains(&assignment.name)
                })
                .map(|(_, assignment)| assignment)
                .filter(|assignment| {
                    let upper = assignment.name.to_uppercase();
                    keywords.iter().any(|k| upper.contains(k))
                })
                .map(move |assignment| EnvConflict {
                    var_name: assignment.name.to_string(),
                    var_value: assignment.value,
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

    /// A line and the `(name, value)` pairs `parse_assignments` should find in it.
    #[cfg(not(target_os = "windows"))]
    type AssignmentCase<'a> = (&'a str, Option<&'a [(&'a str, &'a str)]>);

    #[cfg(not(target_os = "windows"))]
    fn assert_assignments(cases: &[AssignmentCase]) {
        for (line, expected) in cases {
            let found: Option<Vec<(&str, String)>> = parse_assignments(line).map(|parsed| {
                parsed
                    .assignments
                    .into_iter()
                    .map(|a| (a.name, a.value))
                    .collect()
            });
            let expected =
                expected.map(|pairs| pairs.iter().map(|(n, v)| (*n, v.to_string())).collect());
            assert_eq!(found, expected, "line: {line:?}");
        }
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn parse_assignments_accepts_only_plain_assignments() {
        assert_assignments(&[
            ("export A=1", Some(&[("A", "1")])),
            ("A=1", Some(&[("A", "1")])),
            ("  A=\"x y\"", Some(&[("A", "x y")])),
            (
                "\texport\tOPENAI_API_KEY='k' # note",
                Some(&[("OPENAI_API_KEY", "k")]),
            ),
            ("_A1=", Some(&[("_A1", "")])),
            ("export=1", Some(&[("export", "1")])),
            ("if [ \"$A\" = y ]; then", None),
            ("alias a=b", None),
            ("# export A=1", None),
            ("A =1", None),
            ("1A=1", None),
            ("export A", None),
            ("declare -x A=1", None),
            ("", None),
        ]);
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn parse_assignments_splits_words_and_unquotes_values() {
        assert_assignments(&[
            // Quoting and escapes
            ("A='a \"b\" \\n'", Some(&[("A", "a \"b\" \\n")])),
            (
                r#"A="x \"y\" \\ \$z \` \a""#,
                Some(&[("A", r#"x "y" \ $z ` \a"#)]),
            ),
            (r"A=a\ b\$c\\", Some(&[("A", r"a b$c\")])),
            ("A='it'\\''s'", Some(&[("A", "it's")])),
            ("A=pre\"mid\"'post'", Some(&[("A", "premidpost")])),
            ("export A=\"abc\" # note", Some(&[("A", "abc")])),
            ("A=a#b", Some(&[("A", "a#b")])),
            ("A='#' #c", Some(&[("A", "#")])),
            ("A=1;", Some(&[("A", "1")])),
            // Several assignments and plain exported names
            ("export A=x B=y", Some(&[("A", "x"), ("B", "y")])),
            ("A=1 B='2 3'", Some(&[("A", "1"), ("B", "2 3")])),
            ("export A=x PATH", Some(&[("A", "x")])),
            ("export PATH A=x", Some(&[("A", "x")])),
            // Redirections are not commands
            ("export A=1 2>&1", Some(&[("A", "1")])),
            ("export A=1 &>/dev/null", Some(&[("A", "1")])),
            ("A=1 > /dev/null", Some(&[("A", "1")])),
            // Nesting is kept verbatim
            ("A=${B:-x y}/z", Some(&[("A", "${B:-x y}/z")])),
            ("A=(x y)", Some(&[("A", "(x y)")])),
            ("A=\"$(pass show k)\"", Some(&[("A", "$(pass show k)")])),
            ("A=`cat k`", Some(&[("A", "`cat k`")])),
            ("A=$(echo \"a b\")", Some(&[("A", "$(echo \"a b\")")])),
            // Prefix assignments for one command, `export` alone or with options
            ("ANTHROPIC_BASE_URL=http://x claude", None),
            ("A=1 B=2 cmd arg", None),
            ("A=1 > out cmd", None),
            ("export", None),
            ("export ", None),
            ("export # A=1", None),
            ("export -n A=1", None),
            ("export -- A=1", None),
            ("\"export\" A=1", None),
            ("\"A=1\"", None),
            ("A+=1", None),
            ("local A=1", None),
            ("typeset A=1", None),
            ("[ -f k ] && export A=1", None),
        ]);
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn parse_assignments_reports_spans_and_manual_edits() {
        let line = "  export A=x  B='y z' PATH # c";
        let parsed = parse_assignments(line).expect("assignments");
        let words: Vec<&str> = parsed.words.iter().map(|w| &line[w.clone()]).collect();
        assert_eq!(words, ["export", "A=x", "B='y z'", "PATH"]);
        let spans: Vec<&str> = parsed
            .assignments
            .iter()
            .map(|a| &line[a.span.clone()])
            .collect();
        assert_eq!(spans, ["A=x", "B='y z'"]);
        assert!(parsed.exports_names);
        assert_eq!(parsed.manual_edit, None);
        assert!(parsed.assignments.iter().all(|a| !a.needs_manual_edit));

        let manual = |line: &str| parse_assignments(line).expect(line).manual_edit;
        for line in [
            "export A=1; export B=2",
            "A=1 && echo hi",
            "A=1 | cat",
            "A=1 & echo hi",
            "A=1 ;;",
            "export A=1 B-C",
            "export A=1 $B",
        ] {
            assert_eq!(manual(line), Some(ManualEdit::OtherCommand), "{line:?}");
        }
        for line in [
            "export A=\"x",
            "export A='x",
            "export A=x \\",
            "export A=$(",
            "export A=`cmd",
            "export A=(",
            "export A=${B:-",
            "export A=1 &&",
            "export A=1 |",
            "A=1; cmd ||",
            "export A=1 <<EOF",
            "export A=$(cat k # c",
        ] {
            assert_eq!(manual(line), Some(ManualEdit::MultiLine), "{line:?}");
        }
        for line in ["export A=1 <<<x", "export A=1 2>&1", "A=1 &"] {
            assert_eq!(manual(line), None, "{line:?}");
        }

        let opaque =
            |line: &str| parse_assignments(line).expect(line).assignments[0].needs_manual_edit;
        for line in [
            "export A=\"$(pass show k)\"",
            "export A=$(cat k)",
            "export A=$((1+2))",
            "export A=`cat k`",
            "export A=\"`cat k`\"",
            "export A=$'a\\nb'",
            "export A=$\"a\"",
            "export A=1>x",
        ] {
            assert!(opaque(line), "{line:?}");
        }
        for line in [
            "export A=x",
            "export A='$(x)'",
            "export A=\"\\$(x)\"",
            "export A=${B}",
            "export A=\"$B\"",
            "export A=(x y)",
            "export A='1>x'",
        ] {
            assert!(!opaque(line), "{line:?}");
        }

        // Only the assignment with a command substitution is marked.
        let parsed = parse_assignments("export A=\"$(x)\" B=2").expect("assignments");
        let marks: Vec<bool> = parsed
            .assignments
            .iter()
            .map(|a| a.needs_manual_edit)
            .collect();
        assert_eq!(marks, [true, false]);
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn scan_shell_line_reports_how_the_command_ends() {
        let cases = [
            ("export A=1", LineEnd::Complete),
            ("export A='a' # it's", LineEnd::Complete),
            ("export A=\"a\\\"b\" # \"", LineEnd::Complete),
            ("export A=1 # a;b", LineEnd::Complete),
            ("export A=\"a|b;c&&d\"", LineEnd::Complete),
            ("export A=$(echo ')')", LineEnd::Complete),
            ("export A=1;", LineEnd::Complete),
            ("sleep 1 &", LineEnd::Complete),
            ("cmd >|/tmp/x", LineEnd::Complete),
            ("cmd >/dev/null 2>&1 &>/dev/null", LineEnd::Complete),
            ("# x \\", LineEnd::Complete),
            ("export A=1; cmd", LineEnd::FollowedByCommand),
            ("a && b", LineEnd::FollowedByCommand),
            ("a ;;", LineEnd::FollowedByCommand),
            ("export A='x", LineEnd::Open),
            ("export A=$(cat k # c", LineEnd::Open),
            ("export A=x \\", LineEnd::Escaped),
            ("a && b &&", LineEnd::Chained),
            ("cmd |&", LineEnd::Chained),
            ("[[ -n $X || -f k ]] && # c", LineEnd::Chained),
        ];
        for (line, expected) in cases {
            assert_eq!(scan_shell_line(line), expected, "{line:?}");
        }
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn scan_rc_content_reports_each_assignment_of_a_line() {
        let content = "export ANTHROPIC_API_KEY=x OPENAI_API_KEY=y ANTHROPIC_MODEL='m 1'\n\
                       ANTHROPIC_BASE_URL=http://x claude\n\
                       export ANTHROPIC_BASE_URL=\"abc\" # note\n\
                       export ANTHROPIC_AUTH_TOKEN=\"$(pass show k)\"\n\
                       export ANTHROPIC_MODEL=old OPENAI_API_KEY=y ANTHROPIC_MODEL=new\n";
        let conflicts = scan_rc_content(Path::new("/h/.bashrc"), content, &["ANTHROPIC"]);
        let found: Vec<_> = conflicts
            .iter()
            .map(|c| {
                (
                    c.var_name.as_str(),
                    c.var_value.as_str(),
                    c.source_path.as_str(),
                )
            })
            .collect();
        assert_eq!(
            found,
            vec![
                ("ANTHROPIC_API_KEY", "x", "/h/.bashrc:1"),
                ("ANTHROPIC_MODEL", "m 1", "/h/.bashrc:1"),
                ("ANTHROPIC_BASE_URL", "abc", "/h/.bashrc:3"),
                ("ANTHROPIC_AUTH_TOKEN", "$(pass show k)", "/h/.bashrc:4"),
                // Assigned twice on one line: reported once, with the value that wins.
                ("ANTHROPIC_MODEL", "new", "/h/.bashrc:5"),
            ]
        );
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
