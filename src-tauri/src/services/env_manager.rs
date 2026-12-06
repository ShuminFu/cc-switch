use super::env_checker::EnvConflict;
use crate::config::{atomic_write_private, ensure_private_dir, get_app_config_dir};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(not(target_os = "windows"))]
use super::env_checker::{parse_assignment, rc_files};
#[cfg(not(target_os = "windows"))]
use crate::config::{atomic_write, get_home_dir};
#[cfg(not(target_os = "windows"))]
use std::collections::{BTreeMap, BTreeSet};

#[cfg(target_os = "windows")]
use winreg::enums::*;
#[cfg(target_os = "windows")]
use winreg::RegKey;

/// Upper bound on `-N` suffixes tried when backup names collide.
const MAX_BACKUP_NAME_ATTEMPTS: usize = 1000;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub backup_path: String,
    pub timestamp: String,
    pub conflicts: Vec<EnvConflict>,
}

/// Delete environment variables with automatic backup
pub fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, String> {
    // Validate every requested removal and compute the new file contents up front, so a
    // rejected or stale request leaves both the rc files and the backup directory untouched.
    #[cfg(not(target_os = "windows"))]
    let edits = plan_rc_file_removals(&conflicts)?;

    let backup_info = create_backup(&conflicts)?;

    #[cfg(not(target_os = "windows"))]
    let result = write_rc_files(&edits);
    #[cfg(target_os = "windows")]
    let result = conflicts.iter().try_for_each(delete_single_env);

    // If deletion fails, we keep the backup but return error
    result.map_err(|e| {
        format!(
            "删除环境变量失败: {}. 备份已保存到: {}",
            e, backup_info.backup_path
        )
    })?;

    Ok(backup_info)
}

/// Create backup file before deletion
fn create_backup(conflicts: &[EnvConflict]) -> Result<BackupInfo, String> {
    let backup_dir = get_backup_dir();
    fs::create_dir_all(&backup_dir).map_err(|e| format!("创建备份目录失败: {e}"))?;
    // Backups contain the removed values, which are usually API keys
    ensure_private_dir(&backup_dir);

    let timestamp = Utc::now().format("%Y%m%d_%H%M%S%3f").to_string();
    let backup_file = reserve_backup_file(&backup_dir, &timestamp)?;

    let backup_info = BackupInfo {
        backup_path: backup_file.to_string_lossy().to_string(),
        timestamp,
        conflicts: conflicts.to_vec(),
    };

    let written = serde_json::to_string_pretty(&backup_info)
        .map_err(|e| format!("序列化备份数据失败: {e}"))
        .and_then(|json| {
            atomic_write_private(&backup_file, json.as_bytes())
                .map_err(|e| format!("写入备份文件失败: {e}"))
        });
    if let Err(e) = written {
        let _ = fs::remove_file(&backup_file);
        return Err(e);
    }

    Ok(backup_info)
}

/// Claims an unused backup file name, appending `-N` when the timestamped name is taken.
///
/// The name is reserved with `create_new`, so concurrent backups never share a file.
fn reserve_backup_file(dir: &Path, timestamp: &str) -> Result<PathBuf, String> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    for n in 0..MAX_BACKUP_NAME_ATTEMPTS {
        let name = if n == 0 {
            format!("env-backup-{timestamp}.json")
        } else {
            format!("env-backup-{timestamp}-{n}.json")
        };
        let path = dir.join(name);
        match options.open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("创建备份文件失败 {}: {e}", path.display())),
        }
    }

    Err("无法生成唯一的备份文件名".to_string())
}

/// Get backup directory path
fn get_backup_dir() -> PathBuf {
    get_app_config_dir().join("backups")
}

/// Delete a single environment variable
#[cfg(target_os = "windows")]
fn delete_single_env(conflict: &EnvConflict) -> Result<(), String> {
    match conflict.source_type.as_str() {
        "system" => {
            if conflict.source_path.contains("HKEY_CURRENT_USER") {
                let hkcu = RegKey::predef(HKEY_CURRENT_USER)
                    .open_subkey_with_flags("Environment", KEY_ALL_ACCESS)
                    .map_err(|e| format!("打开注册表失败: {}", e))?;

                hkcu.delete_value(&conflict.var_name)
                    .map_err(|e| format!("删除注册表项失败: {}", e))?;
            } else if conflict.source_path.contains("HKEY_LOCAL_MACHINE") {
                let hklm = RegKey::predef(HKEY_LOCAL_MACHINE)
                    .open_subkey_with_flags(
                        "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment",
                        KEY_ALL_ACCESS,
                    )
                    .map_err(|e| format!("打开系统注册表失败 (需要管理员权限): {}", e))?;

                hklm.delete_value(&conflict.var_name)
                    .map_err(|e| format!("删除系统注册表项失败: {}", e))?;
            }
            Ok(())
        }
        "file" => Err("Windows 系统不应该有文件类型的环境变量".to_string()),
        _ => Err(format!("未知的环境变量来源类型: {}", conflict.source_type)),
    }
}

/// New content for one rc file, computed before anything is written.
#[cfg(not(target_os = "windows"))]
struct RcFileEdit {
    path: PathBuf,
    content: String,
}

/// Validates the requested removals and computes the resulting rc file contents.
///
/// Removals are grouped per file (by canonical path, so a symlinked rc file is read and
/// written once) and applied in descending line order so earlier line numbers stay valid.
#[cfg(not(target_os = "windows"))]
fn plan_rc_file_removals(conflicts: &[EnvConflict]) -> Result<Vec<RcFileEdit>, String> {
    type Removals<'a> = BTreeSet<(usize, &'a str)>;
    let mut per_file: BTreeMap<PathBuf, (PathBuf, Removals)> = BTreeMap::new();

    for conflict in conflicts {
        match conflict.source_type.as_str() {
            "file" => {
                let (path, line_no) = parse_source_path(&conflict.source_path)?;
                let rc_file = resolve_rc_file(path)?;
                per_file
                    .entry(canonical_or_self(&rc_file))
                    .or_insert_with(|| (rc_file, BTreeSet::new()))
                    .1
                    .insert((line_no, conflict.var_name.as_str()));
            }
            // On Unix, we can't directly delete process environment variables
            "system" => {}
            other => return Err(format!("未知的环境变量来源类型: {other}")),
        }
    }

    per_file
        .into_values()
        .map(|(path, removals)| {
            let mut content = fs::read_to_string(&path)
                .map_err(|e| format!("读取文件失败 {}: {e}", path.display()))?;
            let mut previous_line = None;
            for (line_no, var_name) in removals.into_iter().rev() {
                // One line cannot assign two different variables; once a line is removed the
                // next one shifts into its place, so a repeat would hit an unrequested line.
                if previous_line.replace(line_no) == Some(line_no) {
                    return Err(format!(
                        "{}: 第 {line_no} 行被重复指定，请重新检测",
                        path.display()
                    ));
                }
                content = remove_assignment_line(&content, line_no, var_name)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
            }
            Ok(RcFileEdit { path, content })
        })
        .collect()
}

#[cfg(not(target_os = "windows"))]
fn write_rc_files(edits: &[RcFileEdit]) -> Result<(), String> {
    edits.iter().try_for_each(|edit| {
        atomic_write(&edit.path, edit.content.as_bytes())
            .map_err(|e| format!("写入文件失败 {}: {e}", edit.path.display()))
    })
}

/// Splits a `"{path}:{line}"` source path; the path itself may contain `:`.
#[cfg(not(target_os = "windows"))]
fn parse_source_path(source_path: &str) -> Result<(&Path, usize), String> {
    source_path
        .rsplit_once(':')
        .and_then(|(path, line)| {
            let line_no = line.parse::<usize>().ok().filter(|n| *n > 0)?;
            Some((Path::new(path), line_no))
        })
        .ok_or_else(|| format!("无效的文件路径格式: {source_path}"))
}

/// Maps `path` to the home rc file it refers to, rejecting every other file.
#[cfg(not(target_os = "windows"))]
fn resolve_rc_file(path: &Path) -> Result<PathBuf, String> {
    let requested = canonical_or_self(path);
    rc_files(&get_home_dir())
        .into_iter()
        .find(|rc| canonical_or_self(rc) == requested)
        .ok_or_else(|| {
            format!(
                "拒绝修改 {}: 仅支持用户主目录下的 .bashrc、.bash_profile、.zshrc、.zprofile、.profile，请手动编辑该文件",
                path.display()
            )
        })
}

#[cfg(not(target_os = "windows"))]
fn canonical_or_self(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Removes the 1-based line `line_no`, which must still assign `var_name`.
///
/// Every other line keeps its exact bytes and line ending (`\n` or `\r\n`), and the file's
/// trailing-newline state is preserved. If the line is the only command of a block
/// (`then … fi`, `do … done`, `{ … }`), it is replaced by a `:` no-op with the same
/// indentation, because an empty block is a shell syntax error. An assignment that spans
/// several lines (open quote or `$(`/`(`/`${`, line continuation, a `&&`/`||`/`|` chain)
/// is refused rather than cut in half, and so is a line that holds another command after
/// the assignment (`A=1; B=2`), whose unrelated part would be lost.
#[cfg(not(target_os = "windows"))]
fn remove_assignment_line(content: &str, line_no: usize, var_name: &str) -> Result<String, String> {
    let stale =
        || format!("第 {line_no} 行已不是 {var_name} 的赋值语句，文件可能已被修改，请重新检测");

    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let index = line_no
        .checked_sub(1)
        .filter(|index| *index < lines.len())
        .ok_or_else(stale)?;
    let line = strip_line_ending(lines[index]);
    let value = match parse_assignment(line) {
        Some((name, value)) if name == var_name => value,
        _ => return Err(stale()),
    };
    let previous = lines[..index]
        .iter()
        .rev()
        .map(|l| strip_line_ending(l))
        .find(|l| is_command_line(l));

    // A `\` continuation only joins the very next line, while `&&` / `||` / `|` may be
    // followed by blank and comment lines before the command they chain to.
    let continues_previous = index
        .checked_sub(1)
        .is_some_and(|prev| ends_with_line_continuation(strip_line_ending(lines[prev])))
        || previous.is_some_and(|line| scan_shell_line(line) == LineEnd::Chained);
    let value_end = scan_shell_line(value);
    if continues_previous || value_end.continues_on_next_line() {
        return Err(format!(
            "第 {line_no} 行的 {var_name} 赋值跨越多行，无法自动删除，请手动编辑该文件"
        ));
    }
    if value_end == LineEnd::FollowedByCommand {
        return Err(format!(
            "第 {line_no} 行在 {var_name} 赋值之外还包含其他命令，无法自动删除，请手动编辑该文件"
        ));
    }
    let next = lines[index + 1..]
        .iter()
        .map(|l| strip_line_ending(l))
        .find(|l| is_command_line(l));
    let leaves_empty_block = previous.is_some_and(opens_block) && next.is_some_and(closes_block);

    let mut kept: Vec<&str> = lines[..index].to_vec();
    let placeholder: String;
    if leaves_empty_block {
        let indent = &line[..line.len() - line.trim_start().len()];
        let ending = &lines[index][line.len()..];
        placeholder = format!("{indent}:{ending}");
        kept.push(&placeholder);
    } else if !lines[index].ends_with('\n') {
        // The removed line was the unterminated last line: keep the file unterminated.
        if let Some(last) = kept.last_mut() {
            *last = strip_line_ending(last);
        }
    }
    kept.extend_from_slice(&lines[index + 1..]);

    Ok(kept.concat())
}

#[cfg(not(target_os = "windows"))]
fn strip_line_ending(line: &str) -> &str {
    match line.strip_suffix('\n') {
        Some(line) => line.strip_suffix('\r').unwrap_or(line),
        None => line,
    }
}

/// Whether `line` holds a command, i.e. is neither blank nor a comment.
#[cfg(not(target_os = "windows"))]
fn is_command_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    !trimmed.is_empty() && !trimmed.starts_with('#')
}

/// Splits a line into shell words at whitespace and `;` (no quote handling).
#[cfg(not(target_os = "windows"))]
fn shell_words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| c.is_whitespace() || c == ';')
        .filter(|word| !word.is_empty())
}

/// Whether `line` ends by opening a block body: `then`, `do`, `else` or `{`.
#[cfg(not(target_os = "windows"))]
fn opens_block(line: &str) -> bool {
    shell_words(line)
        .take_while(|word| !word.starts_with('#'))
        .last()
        .is_some_and(|word| matches!(word, "then" | "do" | "else" | "{") || word.ends_with("){"))
}

/// Whether `line` starts by closing a block body: `fi`, `done`, `}`, `else` or `elif`.
#[cfg(not(target_os = "windows"))]
fn closes_block(line: &str) -> bool {
    shell_words(line)
        .next()
        .is_some_and(|word| matches!(word, "fi" | "done" | "}" | "else" | "elif"))
}

/// Whether a command line ends with a `\` line continuation (an odd number of backslashes).
#[cfg(not(target_os = "windows"))]
fn ends_with_line_continuation(line: &str) -> bool {
    is_command_line(line) && (line.len() - line.trim_end_matches('\\').len()) % 2 == 1
}

/// How a shell line (or the rest of one, such as an assignment value) ends.
#[cfg(not(target_os = "windows"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineEnd {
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
    fn continues_on_next_line(self) -> bool {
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
fn scan_shell_line(line: &str) -> LineEnd {
    let mut quote: Option<char> = None;
    let mut closers: Vec<char> = Vec::new();
    let mut word_start = false;
    let mut prev: Option<char> = None;
    // The last top-level separator that only whitespace has followed so far:
    // `Some(chains)`, where `chains` is true for `&&`, `||`, `|` and `|&`.
    let mut pending_separator: Option<bool> = None;
    let mut followed_by_command = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if pending_separator.is_some() && !c.is_whitespace() && !(c == '#' && word_start) {
            pending_separator = None;
            followed_by_command = true;
        }
        match (quote, c) {
            (Some('\''), '\'') => quote = None,
            (Some('\''), _) => {}
            (_, '\\') => {
                if chars.next().is_none() {
                    return LineEnd::Escaped;
                }
            }
            (Some(open), _) if c == open => quote = None,
            (_, '$') if matches!(chars.peek(), Some('(' | '{')) => {
                let closer = if chars.next() == Some('(') { ')' } else { '}' };
                closers.push(closer);
            }
            (_, ')' | '}') if closers.last() == Some(&c) => {
                closers.pop();
            }
            (Some(_), _) => {}
            (None, '\'' | '"' | '`') => quote = Some(c),
            (None, '(') => closers.push(')'),
            (None, '#') if word_start => break,
            // `>&`, `<&` (fd duplication), `&>` (redirect both streams) and `>|` (clobber)
            // are redirections, not command separators.
            (None, '&') if matches!(prev, Some('>' | '<')) || chars.peek() == Some(&'>') => {}
            (None, '|') if prev == Some('>') => {}
            (None, ';' | '&' | '|') if closers.is_empty() => {
                let chains = match c {
                    '&' => chars.next_if_eq(&'&').is_some(),
                    '|' => {
                        chars.next_if(|next| matches!(next, '|' | '&'));
                        true
                    }
                    _ => false,
                };
                pending_separator = Some(chains);
            }
            (None, _) => {}
        }
        word_start = quote.is_none() && (c.is_whitespace() || matches!(c, ';' | '&' | '|'));
        prev = Some(c);
    }

    if quote.is_some() || !closers.is_empty() {
        LineEnd::Open
    } else if pending_separator == Some(true) {
        LineEnd::Chained
    } else if followed_by_command {
        LineEnd::FollowedByCommand
    } else {
        LineEnd::Complete
    }
}

/// Restore environment variables from backup
pub fn restore_from_backup(backup_path: String) -> Result<(), String> {
    // Read backup file
    let content = fs::read_to_string(&backup_path).map_err(|e| format!("读取备份文件失败: {e}"))?;

    let backup_info: BackupInfo =
        serde_json::from_str(&content).map_err(|e| format!("解析备份文件失败: {e}"))?;

    restore_conflicts(&backup_info.conflicts)
}

#[cfg(target_os = "windows")]
fn restore_conflicts(conflicts: &[EnvConflict]) -> Result<(), String> {
    for conflict in conflicts {
        restore_single_env(conflict)?;
    }
    Ok(())
}

/// Restore a single environment variable
#[cfg(target_os = "windows")]
fn restore_single_env(conflict: &EnvConflict) -> Result<(), String> {
    match conflict.source_type.as_str() {
        "system" => {
            if conflict.source_path.contains("HKEY_CURRENT_USER") {
                let (hkcu, _) = RegKey::predef(HKEY_CURRENT_USER)
                    .create_subkey("Environment")
                    .map_err(|e| format!("打开注册表失败: {}", e))?;

                hkcu.set_value(&conflict.var_name, &conflict.var_value)
                    .map_err(|e| format!("恢复注册表项失败: {}", e))?;
            } else if conflict.source_path.contains("HKEY_LOCAL_MACHINE") {
                let (hklm, _) = RegKey::predef(HKEY_LOCAL_MACHINE)
                    .create_subkey(
                        "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment",
                    )
                    .map_err(|e| format!("打开系统注册表失败 (需要管理员权限): {}", e))?;

                hklm.set_value(&conflict.var_name, &conflict.var_value)
                    .map_err(|e| format!("恢复系统注册表项失败: {}", e))?;
            }
            Ok(())
        }
        _ => Err(format!(
            "无法恢复类型为 {} 的环境变量",
            conflict.source_type
        )),
    }
}

/// Re-appends file-sourced variables as `export NAME='value'` lines.
///
/// All entries are validated before any file is written. Process-environment ("system")
/// entries cannot be restored on Unix and are skipped.
#[cfg(not(target_os = "windows"))]
fn restore_conflicts(conflicts: &[EnvConflict]) -> Result<(), String> {
    let mut targets = Vec::new();
    for conflict in conflicts {
        match conflict.source_type.as_str() {
            "file" => {
                let (path, _) = parse_source_path(&conflict.source_path)?;
                let rc_file = resolve_rc_file(path)?;
                if !is_shell_var_name(&conflict.var_name) {
                    return Err(format!("无效的环境变量名: {}", conflict.var_name));
                }
                targets.push((rc_file, conflict));
            }
            "system" => log::warn!(
                "跳过恢复进程环境变量 {}：无法写回运行中进程的环境",
                conflict.var_name
            ),
            other => return Err(format!("无法恢复类型为 {other} 的环境变量")),
        }
    }

    for (rc_file, conflict) in targets {
        append_export_line(&rc_file, &conflict.var_name, &conflict.var_value)?;
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn append_export_line(path: &Path, var_name: &str, value: &str) -> Result<(), String> {
    let mut content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("读取文件失败 {}: {e}", path.display())),
    };

    let uses_crlf = content
        .find('\n')
        .is_some_and(|end| content[..end].ends_with('\r'));
    let newline = if uses_crlf { "\r\n" } else { "\n" };
    if !content.is_empty() && !content.ends_with('\n') {
        content.push_str(newline);
    }
    content.push_str(&format!(
        "export {var_name}={}{newline}",
        shell_single_quote(value)
    ));

    atomic_write(path, content.as_bytes())
        .map_err(|e| format!("写入文件失败 {}: {e}", path.display()))
}

#[cfg(not(target_os = "windows"))]
fn is_shell_var_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// Quotes `value` for POSIX shells so it is taken literally (no expansion or word splitting).
#[cfg(not(target_os = "windows"))]
fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[serial_test::serial]
    fn test_backup_dir_is_under_app_config_dir() {
        assert_eq!(get_backup_dir(), get_app_config_dir().join("backups"));
    }

    #[cfg(not(target_os = "windows"))]
    mod unix {
        use super::super::*;
        use serial_test::serial;

        #[test]
        fn remove_assignment_line_removes_only_the_given_line() {
            let content = "export OPENAI_API_KEY=a\nf() {\n  OPENAI_API_KEY=b\n  echo hi\n}\n";
            assert_eq!(
                remove_assignment_line(content, 1, "OPENAI_API_KEY").unwrap(),
                "f() {\n  OPENAI_API_KEY=b\n  echo hi\n}\n"
            );
            assert_eq!(
                remove_assignment_line(content, 3, "OPENAI_API_KEY").unwrap(),
                "export OPENAI_API_KEY=a\nf() {\n  echo hi\n}\n"
            );
        }

        /// Asserts that `sh` parses `script` without a syntax error.
        fn assert_sh_syntax_ok(script: &str) {
            let output = std::process::Command::new("sh")
                .arg("-nc")
                .arg(script)
                .output()
                .expect("run sh");
            assert!(output.status.success(), "{script:?}: {output:?}");
        }

        #[test]
        fn remove_assignment_line_keeps_blocks_non_empty() {
            let cases = [
                (
                    "if [ -f x ]; then # keys\n  # comment\n  export A=1\nfi\n",
                    3,
                    "if [ -f x ]; then # keys\n  # comment\n  :\nfi\n",
                ),
                ("f() {\r\n\texport A=1\r\n}\r\n", 2, "f() {\r\n\t:\r\n}\r\n"),
                (
                    "if x; then\n  A=1\nelse\n  B=1\nfi",
                    2,
                    "if x; then\n  :\nelse\n  B=1\nfi",
                ),
                (
                    "for x in a; do\n  A=1\ndone",
                    2,
                    "for x in a; do\n  :\ndone",
                ),
                // Not the only command: removed outright.
                (
                    "if x; then\n  A=1\n  B=1\nfi\n",
                    2,
                    "if x; then\n  B=1\nfi\n",
                ),
            ];
            for (content, line_no, expected) in cases {
                let updated = remove_assignment_line(content, line_no, "A").unwrap();
                assert_eq!(updated, expected, "{content:?}");
                assert_sh_syntax_ok(&updated.replace('\r', ""));
            }

            // Removing both assignments of a block (descending order) leaves one placeholder.
            let content = "if x; then\n  A=1\n  B=1\nfi\n";
            let updated = remove_assignment_line(content, 3, "B").unwrap();
            let updated = remove_assignment_line(&updated, 2, "A").unwrap();
            assert_eq!(updated, "if x; then\n  :\nfi\n");
        }

        #[test]
        fn remove_assignment_line_refuses_multi_line_assignments() {
            let cases = [
                ("export A=\"x: 1\ny: 2\"\n", 1),
                ("export A='x\ny'\n", 1),
                ("export A=x \\\n  y\n", 1),
                ("export A=`cmd\n  arg`\n", 1),
                ("run --flag \\\n  A=1\n", 2),
                ("export A=$(\n  cat k\n)\n", 1),
                ("export A=\"$(\n  cat k\n)\"\n", 1),
                ("A=(\n  x\n)\n", 1),
                ("export A=$((\n 1+2))\n", 1),
                ("export A=${B:-\n  x}\n", 1),
                ("export A=$(cat k # c\n)\n", 1),
                ("[ -f k ] &&\n  export A=1\n", 2),
                ("[ -f k ] && # c\n  export A=1\n", 2),
                ("[ -f k ] ||\n\n  # c\n  export A=1\n", 4),
                ("cmd |\n  A=1\n", 2),
                ("cmd |&\n  A=1\n", 2),
                ("export A=1 &&\n  echo hi\n", 1),
                ("export A=1 |\n  cat\n", 1),
                ("export A=1 && \\\n  echo hi\n", 1),
                // Only the end of the previous command line decides whether it chains:
                // earlier separators and redirections such as `2>&1` must not hide it.
                ("[ -f k ] && [ -r k ] &&\n  export A=1\n", 2),
                ("command -v x >/dev/null 2>&1 &&\n  export A=1\n", 2),
                ("cmd &>/dev/null ||\n  export A=1\n", 2),
                ("cmd; other |\n  A=1\n", 2),
                ("[[ -n $X || -f k ]] &&\n  export A=1\n", 2),
                ("export A=1; cmd &&\n  echo hi\n", 1),
            ];
            for (content, line_no) in cases {
                let err = remove_assignment_line(content, line_no, "A").unwrap_err();
                assert!(err.contains("跨越多行"), "{content:?}: {err}");
            }

            for value in [
                "'a' # it's",
                "\"a\\\"b\" # \"",
                "a#b",
                "\"$(cmd 'x')\"",
                "x \\\\",
                "$(cat ~/.key)",
                "$(echo ')')",
                "${B:-x}/y",
                "$((1+2)) # (",
                "(x y)",
                "1 # a;b",
                "\"a|b;c&&d\"",
                "1;",
                "1 &",
            ] {
                assert_eq!(scan_shell_line(value), LineEnd::Complete, "{value:?}");
            }
            let content = "# see C:\\\nexport A=1\n";
            assert_eq!(
                remove_assignment_line(content, 2, "A").unwrap(),
                "# see C:\\\n"
            );
        }

        #[test]
        fn remove_assignment_line_refuses_lines_with_other_commands() {
            let cases = [
                ("export A=1; export PATH=/x\n", 1),
                ("export A=1 && echo hi\n", 1),
                ("export A=1 || echo hi\n", 1),
                ("export A=1 & echo hi\n", 1),
                ("A=1 | cat\n", 1),
                ("A=$(cat k); B=2\n", 1),
                ("case $x in\n  a)\n    A=1 ;;\n  b) B=1 ;;\nesac\n", 3),
            ];
            for (content, line_no) in cases {
                let err = remove_assignment_line(content, line_no, "A").unwrap_err();
                assert!(err.contains("其他命令"), "{content:?}: {err}");
            }
        }

        #[test]
        fn remove_assignment_line_keeps_rc_file_parseable() {
            let cases = [
                ("export A=$(cat ~/.key)\necho ok\n", 1, "echo ok\n"),
                ("export A=\"$(cmd 'x')\"\necho ok\n", 1, "echo ok\n"),
                ("A=(x y)\necho ok\n", 1, "echo ok\n"),
                ("export A=1 # a;b\necho ok\n", 1, "echo ok\n"),
                ("export A=${B:-x}/y\necho ok\n", 1, "echo ok\n"),
                ("export A=1;\necho ok\n", 1, "echo ok\n"),
                (
                    "[ -f k ] && echo hi\nexport A=1\necho ok\n",
                    2,
                    "[ -f k ] && echo hi\necho ok\n",
                ),
                ("sleep 1 &\nexport A=1\n", 2, "sleep 1 &\n"),
                (
                    "command -v x >/dev/null 2>&1 && echo hi\nexport A=1\n",
                    2,
                    "command -v x >/dev/null 2>&1 && echo hi\n",
                ),
                ("cmd >|/tmp/x\nexport A=1\n", 2, "cmd >|/tmp/x\n"),
                ("export A=1 2>&1\necho ok\n", 1, "echo ok\n"),
                ("export A=1 &>/dev/null\necho ok\n", 1, "echo ok\n"),
                (
                    "if [ -f k ]; then\n  export A=$(cat k)\nfi\n",
                    2,
                    "if [ -f k ]; then\n  :\nfi\n",
                ),
            ];
            for (content, line_no, expected) in cases {
                let updated = remove_assignment_line(content, line_no, "A").unwrap();
                assert_eq!(updated, expected, "{content:?}");
                assert_sh_syntax_ok(&updated);
            }
        }

        #[test]
        fn remove_assignment_line_preserves_crlf_and_trailing_newline_state() {
            let crlf = "# rc\r\nexport A=1\r\nB=2\r\n";
            assert_eq!(
                remove_assignment_line(crlf, 2, "A").unwrap(),
                "# rc\r\nB=2\r\n"
            );

            let no_trailing = "# rc\r\nA=1";
            assert_eq!(remove_assignment_line(no_trailing, 2, "A").unwrap(), "# rc");

            let only_line = "A=1\n";
            assert_eq!(remove_assignment_line(only_line, 1, "A").unwrap(), "");
        }

        #[test]
        fn remove_assignment_line_rejects_stale_line() {
            let content = "if [ \"$A\" = x ]; then\nexport A=1\nexport B=1\n";
            for (line_no, name) in [(1, "A"), (3, "A"), (0, "A"), (4, "A"), (2, "AB")] {
                let err = remove_assignment_line(content, line_no, name).unwrap_err();
                assert!(err.contains("请重新检测"), "{err}");
            }
        }

        #[test]
        fn shell_single_quote_escapes_single_quotes() {
            assert_eq!(shell_single_quote("a b $c #d"), "'a b $c #d'");
            assert_eq!(shell_single_quote("it's"), r"'it'\''s'");
            assert_eq!(shell_single_quote(""), "''");
        }

        #[test]
        fn parse_source_path_uses_last_colon() {
            assert_eq!(
                parse_source_path("/a:b/.zshrc:12").unwrap(),
                (Path::new("/a:b/.zshrc"), 12)
            );
            assert!(parse_source_path("/a/.zshrc").is_err());
            assert!(parse_source_path("/a/.zshrc:0").is_err());
            assert!(parse_source_path("/a/.zshrc:x").is_err());
        }

        /// Points `get_home_dir()` (and thus the default app config dir) at a temp dir.
        struct TestHome {
            dir: tempfile::TempDir,
            previous: Option<std::ffi::OsString>,
        }

        impl TestHome {
            fn new() -> Self {
                let dir = tempfile::tempdir().expect("tempdir");
                let previous = std::env::var_os("CC_SWITCH_TEST_HOME");
                std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
                Self { dir, previous }
            }

            fn path(&self) -> &Path {
                self.dir.path()
            }

            fn write(&self, name: &str, content: &str) -> PathBuf {
                let path = self.path().join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, content).unwrap();
                path
            }
        }

        impl Drop for TestHome {
            fn drop(&mut self) {
                match self.previous.take() {
                    Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                    None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
                }
            }
        }

        fn file_conflict(name: &str, value: &str, path: &Path, line: usize) -> EnvConflict {
            EnvConflict {
                var_name: name.to_string(),
                var_value: value.to_string(),
                source_type: "file".to_string(),
                source_path: format!("{}:{line}", path.display()),
            }
        }

        fn backup_files() -> Vec<PathBuf> {
            let Ok(entries) = fs::read_dir(get_backup_dir()) else {
                return Vec::new();
            };
            let mut files: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("env-backup-"))
                })
                .collect();
            files.sort();
            files
        }

        #[test]
        #[serial]
        fn delete_env_vars_removes_only_reported_line() {
            let home = TestHome::new();
            let zshrc = home.write(
                ".zshrc",
                "export OPENAI_API_KEY=a\r\nf() {\r\n  OPENAI_API_KEY=b\r\n}\r\nexport OPENAI_BASE_URL=u\r\n",
            );
            let system = EnvConflict {
                var_name: "OPENAI_API_KEY".to_string(),
                var_value: "a".to_string(),
                source_type: "system".to_string(),
                source_path: "Process Environment".to_string(),
            };

            let info = delete_env_vars(vec![
                file_conflict("OPENAI_API_KEY", "a", &zshrc, 1),
                file_conflict("OPENAI_BASE_URL", "u", &zshrc, 5),
                system,
            ])
            .expect("delete");

            assert_eq!(
                fs::read_to_string(&zshrc).unwrap(),
                "f() {\r\n  OPENAI_API_KEY=b\r\n}\r\n"
            );
            let backup_path = PathBuf::from(&info.backup_path);
            assert_eq!(backup_path.parent().unwrap(), get_backup_dir());
            let saved: BackupInfo =
                serde_json::from_str(&fs::read_to_string(&backup_path).unwrap()).unwrap();
            assert_eq!(saved.conflicts.len(), 3);
        }

        #[test]
        #[serial]
        fn delete_env_vars_keeps_symlinked_rc_file() {
            let home = TestHome::new();
            let target = home.write(
                "dotfiles/zshrc",
                "export ANTHROPIC_API_KEY=k\nexport KEEP=1\n",
            );
            let link = home.path().join(".zshrc");
            std::os::unix::fs::symlink(&target, &link).unwrap();

            delete_env_vars(vec![file_conflict("ANTHROPIC_API_KEY", "k", &link, 1)])
                .expect("delete");

            assert!(fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink());
            assert_eq!(fs::read_to_string(&target).unwrap(), "export KEEP=1\n");
        }

        #[test]
        #[serial]
        fn delete_env_vars_rejects_stale_line_without_changes() {
            let home = TestHome::new();
            let original = "export OPENAI_API_KEY=a\nexport KEEP=1\n";
            let bashrc = home.write(".bashrc", original);

            let err = delete_env_vars(vec![file_conflict("OPENAI_API_KEY", "a", &bashrc, 2)])
                .unwrap_err();

            assert!(err.contains("请重新检测"), "{err}");
            assert_eq!(fs::read_to_string(&bashrc).unwrap(), original);
            assert!(backup_files().is_empty());

            // The same line requested for two names (e.g. merged results of two scans): once
            // line 1 is removed, line 2 shifts up and must not be removed in its place.
            let original = "export OPENAI_BASE_URL=b\nexport OPENAI_API_KEY=a\nexport KEEP=1\n";
            fs::write(&bashrc, original).unwrap();
            let err = delete_env_vars(vec![
                file_conflict("OPENAI_BASE_URL", "b", &bashrc, 1),
                file_conflict("OPENAI_API_KEY", "a", &bashrc, 1),
            ])
            .unwrap_err();

            assert!(err.contains("重复指定"), "{err}");
            assert_eq!(fs::read_to_string(&bashrc).unwrap(), original);
            assert!(backup_files().is_empty());
        }

        #[test]
        #[serial]
        fn delete_env_vars_rejects_files_outside_home_rc_list() {
            let home = TestHome::new();
            let original = "OPENAI_API_KEY=a\n";
            let zshrc = home.write(".zshrc", original);
            let ssh_config = home.write(".ssh/config", original);
            let etc_profile = Path::new("/etc/profile");

            for outside in [ssh_config.as_path(), etc_profile] {
                let err = delete_env_vars(vec![
                    file_conflict("OPENAI_API_KEY", "a", &zshrc, 1),
                    file_conflict("OPENAI_API_KEY", "a", outside, 1),
                ])
                .unwrap_err();
                assert!(err.contains("拒绝修改"), "{err}");
            }

            assert_eq!(fs::read_to_string(&zshrc).unwrap(), original);
            assert_eq!(fs::read_to_string(&ssh_config).unwrap(), original);
            assert!(backup_files().is_empty());
        }

        #[test]
        #[serial]
        fn backups_created_in_the_same_second_are_distinct() {
            use std::os::unix::fs::PermissionsExt;

            let _home = TestHome::new();
            let conflicts = vec![file_conflict("A", "1", Path::new("/x/.zshrc"), 1)];

            let first = create_backup(&conflicts).expect("first backup");
            let second = create_backup(&conflicts).expect("second backup");
            let third = create_backup(&conflicts).expect("third backup");

            assert_ne!(first.backup_path, second.backup_path);
            assert_ne!(second.backup_path, third.backup_path);
            let files = backup_files();
            assert_eq!(files.len(), 3, "{files:?}");
            for file in &files {
                let saved: BackupInfo =
                    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
                assert_eq!(saved.conflicts.len(), 1);
                let mode = fs::metadata(file).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600);
            }
        }

        #[test]
        #[serial]
        fn same_timestamp_gets_numbered_suffix() {
            let home = TestHome::new();
            let dir = home.path().join("backups");
            fs::create_dir_all(&dir).unwrap();

            let first = reserve_backup_file(&dir, "20260101_000000000").unwrap();
            let second = reserve_backup_file(&dir, "20260101_000000000").unwrap();

            assert_eq!(first, dir.join("env-backup-20260101_000000000.json"));
            assert_eq!(second, dir.join("env-backup-20260101_000000000-1.json"));
        }

        fn write_backup(home: &TestHome, conflicts: Vec<EnvConflict>) -> String {
            let path = home.path().join("backup.json");
            let info = BackupInfo {
                backup_path: path.to_string_lossy().to_string(),
                timestamp: "t".to_string(),
                conflicts,
            };
            fs::write(&path, serde_json::to_string(&info).unwrap()).unwrap();
            path.to_string_lossy().to_string()
        }

        #[test]
        #[serial]
        fn restore_quotes_values_for_the_shell() {
            let home = TestHome::new();
            let zshrc = home.write(".zshrc", "# rc");
            let system = EnvConflict {
                var_name: "OPENAI_API_KEY".to_string(),
                var_value: "sk".to_string(),
                source_type: "system".to_string(),
                source_path: "Process Environment".to_string(),
            };
            let backup = write_backup(
                &home,
                vec![
                    system,
                    file_conflict("VAR", "a b $c #d", &zshrc, 3),
                    file_conflict("QUOTED", "it's \"x\"", &zshrc, 4),
                ],
            );

            restore_from_backup(backup).expect("restore");

            let content = fs::read_to_string(&zshrc).unwrap();
            assert!(
                content.starts_with("# rc\nexport VAR='a b $c #d'\n"),
                "{content}"
            );
            assert!(content.ends_with('\n'));

            let output = std::process::Command::new("sh")
                .arg("-c")
                .arg(". \"$1\"; printf %s \"$VAR\"; printf '|'; printf %s \"$QUOTED\"")
                .arg("sh")
                .arg(&zshrc)
                .output()
                .expect("run sh");
            assert!(output.status.success(), "{output:?}");
            assert_eq!(
                String::from_utf8(output.stdout).unwrap(),
                "a b $c #d|it's \"x\""
            );
        }

        #[test]
        #[serial]
        fn restore_rejects_disallowed_entries_without_changes() {
            let home = TestHome::new();
            let original = "# rc\n";
            let zshrc = home.write(".zshrc", original);

            let cases = [
                file_conflict("VAR", "x", Path::new("/etc/profile"), 1),
                file_conflict("VAR", "x", &home.path().join(".ssh/config"), 1),
                file_conflict("VAR=1; touch /tmp/x; Y", "x", &zshrc, 1),
            ];
            for bad in cases {
                let backup = write_backup(&home, vec![file_conflict("OK", "1", &zshrc, 1), bad]);
                assert!(restore_from_backup(backup).is_err());
            }

            assert_eq!(fs::read_to_string(&zshrc).unwrap(), original);
            assert!(!home.path().join(".ssh/config").exists());
        }
    }
}
