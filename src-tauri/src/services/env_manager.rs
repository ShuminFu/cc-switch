use super::env_checker::EnvConflict;
use crate::config::{atomic_write_private, ensure_private_dir, get_app_config_dir};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(not(target_os = "windows"))]
use super::env_checker::{
    is_shell_var_name, parse_assignments, rc_files, scan_shell_line, AssignmentLine, LineEnd,
    ManualEdit,
};
#[cfg(not(target_os = "windows"))]
use crate::config::{atomic_write, get_home_dir};
#[cfg(not(target_os = "windows"))]
use std::collections::{BTreeMap, BTreeSet};
#[cfg(not(target_os = "windows"))]
use std::ops::Range;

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
    pub conflicts: Vec<BackupEntry>,
}

/// One deleted variable of a backup: the conflict, plus how its rc file assignment was
/// written (absent in backups made before this was recorded, and for registry and process
/// variables).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    #[serde(flatten)]
    pub conflict: EnvConflict,
    /// The value as written in the rc file, quotes and expansions included (`$B`,
    /// `"${B:-x}/y"`, `~/k`), so a restore writes back what the shell expanded rather than
    /// the literal text. Read from the file at deletion time, never taken from the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_value: Option<String>,
    /// Whether the assignment was an `export` command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exported: Option<bool>,
}

impl From<EnvConflict> for BackupEntry {
    fn from(conflict: EnvConflict) -> Self {
        Self {
            conflict,
            raw_value: None,
            exported: None,
        }
    }
}

/// Delete environment variables with automatic backup
pub fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, String> {
    // Validate every requested removal and compute the new file contents up front, so a
    // rejected or stale request leaves both the rc files and the backup directory untouched.
    #[cfg(not(target_os = "windows"))]
    let plan = plan_rc_file_removals(&conflicts)?;
    #[cfg(not(target_os = "windows"))]
    let backup_info = create_backup(&plan.backup)?;
    #[cfg(target_os = "windows")]
    let backup_info = {
        check_registry_values(&conflicts)?;
        create_backup(
            &conflicts
                .iter()
                .cloned()
                .map(BackupEntry::from)
                .collect::<Vec<_>>(),
        )?
    };

    #[cfg(not(target_os = "windows"))]
    let result = write_rc_files(&plan.edits);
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
fn create_backup(conflicts: &[BackupEntry]) -> Result<BackupInfo, String> {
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

/// Refuses the request when a registry variable no longer holds the value it was reported
/// with, so the backup never records a value other than the one deleted.
#[cfg(target_os = "windows")]
fn check_registry_values(conflicts: &[EnvConflict]) -> Result<(), String> {
    for conflict in conflicts.iter().filter(|c| c.source_type == "system") {
        let key = if conflict.source_path.contains("HKEY_CURRENT_USER") {
            RegKey::predef(HKEY_CURRENT_USER).open_subkey("Environment")
        } else if conflict.source_path.contains("HKEY_LOCAL_MACHINE") {
            RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey("SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment")
        } else {
            continue;
        };
        // Formatted like the checker reports registry values.
        let current = key
            .and_then(|key| key.get_raw_value(&conflict.var_name))
            .map(|value| value.to_string());
        if current.ok().as_deref() != Some(conflict.var_value.as_str()) {
            return Err(format!(
                "{} 的值已改变或已被删除，请重新检测",
                conflict.var_name
            ));
        }
    }
    Ok(())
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

/// A deletion request checked against the rc files: their new contents and the backup.
#[cfg(not(target_os = "windows"))]
struct RemovalPlan {
    edits: Vec<RcFileEdit>,
    /// The requested conflicts in request order; file entries carry their assignment's
    /// source text as found in the file.
    backup: Vec<BackupEntry>,
}

/// An assignment as [`remove_assignments`] found it on the line it was removed from.
#[cfg(not(target_os = "windows"))]
#[derive(Debug, Clone, PartialEq, Eq)]
struct RemovedAssignment {
    /// The value with shell quoting removed, as the checker reports it.
    value: String,
    /// The value as written, quotes and expansions included.
    raw_value: String,
    exported: bool,
}

/// The result of [`remove_assignments`].
#[cfg(not(target_os = "windows"))]
#[derive(Debug)]
struct LineRemoval {
    content: String,
    /// Each removed name with its assignment; the last one when the line assigns the name
    /// twice (`A=1 A=2`), which is the value the shell keeps.
    removed: BTreeMap<String, RemovedAssignment>,
}

/// Validates the requested removals and computes the resulting rc file contents and backup.
///
/// Removals are grouped per file (by canonical path, so a symlinked rc file is read and
/// written once) and per line, since one line may assign several variables
/// (`export A=1 B=2`). Lines are edited in descending order so earlier line numbers stay
/// valid when a line is removed. Each variable must still have the value it was reported
/// with: a value changed since the scan is refused as stale, so the backup holds what is
/// actually deleted.
#[cfg(not(target_os = "windows"))]
fn plan_rc_file_removals(conflicts: &[EnvConflict]) -> Result<RemovalPlan, String> {
    // Per line: the requested (name, reported value) pairs.
    type Removals<'a> = BTreeMap<usize, BTreeSet<(&'a str, &'a str)>>;
    let mut per_file: BTreeMap<PathBuf, (PathBuf, Removals)> = BTreeMap::new();
    // Per conflict: the canonical rc file and line of a file entry, `None` for the others.
    let mut locations = Vec::with_capacity(conflicts.len());

    for conflict in conflicts {
        let location = match conflict.source_type.as_str() {
            "file" => {
                let (path, line_no) = parse_source_path(&conflict.source_path)?;
                let rc_file = resolve_rc_file(path)?;
                let key = canonical_or_self(&rc_file);
                per_file
                    .entry(key.clone())
                    .or_insert_with(|| (rc_file, BTreeMap::new()))
                    .1
                    .entry(line_no)
                    .or_default()
                    .insert((conflict.var_name.as_str(), conflict.var_value.as_str()));
                Some((key, line_no))
            }
            // On Unix, we can't directly delete process environment variables
            "system" => None,
            other => return Err(format!("未知的环境变量来源类型: {other}")),
        };
        locations.push(location);
    }

    let mut removed = BTreeMap::new();
    let mut edits = Vec::with_capacity(per_file.len());
    for (key, (path, removals)) in per_file {
        let mut content = fs::read_to_string(&path)
            .map_err(|e| format!("读取文件失败 {}: {e}", path.display()))?;
        for (line_no, requested) in removals.into_iter().rev() {
            let mut names: Vec<&str> = requested.iter().map(|(name, _)| *name).collect();
            names.dedup();
            let removal = remove_assignments(&content, line_no, &names)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            for (name, value) in requested {
                if removal.removed.get(name).map(|a| a.value.as_str()) != Some(value) {
                    return Err(format!(
                        "{}: 第 {line_no} 行的 {name} 的值已改变，文件可能已被修改，请重新检测",
                        path.display()
                    ));
                }
            }
            for (name, assignment) in removal.removed {
                removed.insert((key.clone(), line_no, name), assignment);
            }
            content = removal.content;
        }
        edits.push(RcFileEdit { path, content });
    }

    let backup = conflicts
        .iter()
        .zip(locations)
        .map(|(conflict, location)| {
            let mut entry = BackupEntry::from(conflict.clone());
            let assignment = location.and_then(|(file, line_no)| {
                removed.get(&(file, line_no, conflict.var_name.clone()))
            });
            if let Some(assignment) = assignment {
                entry.raw_value = Some(assignment.raw_value.clone());
                entry.exported = Some(assignment.exported);
            }
            entry
        })
        .collect();

    Ok(RemovalPlan { edits, backup })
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

/// Removes the assignments of `names` from the 1-based line `line_no`, which must still
/// assign each of them, and returns the new content with the removed assignments as written.
///
/// When the line assigns nothing else (and `export` lists no further names), the whole line
/// is removed: every other line keeps its exact bytes and line ending (`\n` or `\r\n`), and
/// the file's trailing-newline state is preserved. If the line is the only command of a
/// block (`then … fi`, `do … done`, `{ … }`), it is replaced by a `:` no-op with the same
/// indentation, because an empty block is a shell syntax error. Otherwise only the requested
/// `NAME=VALUE` words and the blanks before each are cut, keeping `export`, the other words
/// and any trailing comment.
///
/// An assignment that spans several lines (open quote or `$(`/`(`/`${`, line continuation,
/// a `&&`/`||`/`|` chain) is refused rather than cut in half, and so is a line that holds
/// another command after the assignments (`A=1; B=2`), whose unrelated part would be lost,
/// and a value that runs a command (`$(…)`, backticks), which a restore could not write back.
#[cfg(not(target_os = "windows"))]
fn remove_assignments(
    content: &str,
    line_no: usize,
    names: &[&str],
) -> Result<LineRemoval, String> {
    let var_names = names.join("、");
    let stale =
        || format!("第 {line_no} 行已不是 {var_names} 的赋值语句，文件可能已被修改，请重新检测");

    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let index = line_no
        .checked_sub(1)
        .filter(|index| *index < lines.len())
        .ok_or_else(stale)?;
    let line = strip_line_ending(lines[index]);
    let parsed = parse_assignments(line)
        .filter(|parsed| {
            names
                .iter()
                .all(|name| parsed.assignments.iter().any(|a| a.name == *name))
        })
        .ok_or_else(stale)?;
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
    if continues_previous || parsed.manual_edit == Some(ManualEdit::MultiLine) {
        return Err(format!(
            "第 {line_no} 行的 {var_names} 赋值跨越多行，无法自动删除，请手动编辑该文件"
        ));
    }
    if parsed.manual_edit == Some(ManualEdit::OtherCommand) {
        return Err(format!(
            "第 {line_no} 行在 {var_names} 赋值之外还包含其他命令，无法自动删除，请手动编辑该文件"
        ));
    }
    let requested = |name: &str| names.contains(&name);
    if parsed
        .assignments
        .iter()
        .any(|a| a.needs_manual_edit && requested(a.name))
    {
        return Err(format!(
            "第 {line_no} 行的 {var_names} 的值包含命令替换等无法自动恢复的写法，无法自动删除，请手动编辑该文件"
        ));
    }
    let removed = parsed
        .assignments
        .iter()
        .filter(|a| requested(a.name))
        .map(|a| {
            let assignment = RemovedAssignment {
                value: a.value.clone(),
                raw_value: line[a.span.start + a.name.len() + 1..a.span.end].to_string(),
                exported: parsed.exported,
            };
            (a.name.to_string(), assignment)
        })
        .collect();

    if parsed.exports_names || !parsed.assignments.iter().all(|a| requested(a.name)) {
        let ending = &lines[index][line.len()..];
        let edited = format!("{}{ending}", remove_words(line, &parsed, names));
        let mut kept: Vec<&str> = lines.clone();
        kept[index] = &edited;
        return Ok(LineRemoval {
            content: kept.concat(),
            removed,
        });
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

    Ok(LineRemoval {
        content: kept.concat(),
        removed,
    })
}

/// Rebuilds `line` without the assignment words of `names`, dropping the blanks before each
/// removed word (after it, for the first word) and keeping the indentation, the other words
/// with their spacing and everything after the last word, such as a comment.
#[cfg(not(target_os = "windows"))]
fn remove_words(line: &str, parsed: &AssignmentLine<'_>, names: &[&str]) -> String {
    let removed: Vec<&Range<usize>> = parsed
        .assignments
        .iter()
        .filter(|a| names.contains(&a.name))
        .map(|a| &a.span)
        .collect();
    let (Some(first), Some(last)) = (parsed.words.first(), parsed.words.last()) else {
        return line.to_string();
    };

    let mut edited = line[..first.start].to_string();
    let mut wrote_word = false;
    for (index, word) in parsed.words.iter().enumerate() {
        if removed.contains(&word) {
            continue;
        }
        if wrote_word {
            edited.push_str(&line[parsed.words[index - 1].end..word.start]);
        }
        edited.push_str(&line[word.clone()]);
        wrote_word = true;
    }
    edited.push_str(&line[last.end..]);
    edited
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

/// Restore environment variables from backup
pub fn restore_from_backup(backup_path: String) -> Result<(), String> {
    // Read backup file
    let content = fs::read_to_string(&backup_path).map_err(|e| format!("读取备份文件失败: {e}"))?;

    let backup_info: BackupInfo =
        serde_json::from_str(&content).map_err(|e| format!("解析备份文件失败: {e}"))?;

    restore_conflicts(&backup_info.conflicts)
}

#[cfg(target_os = "windows")]
fn restore_conflicts(entries: &[BackupEntry]) -> Result<(), String> {
    for entry in entries {
        restore_single_env(&entry.conflict)?;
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

/// Re-appends file-sourced variables to their rc files, each as [`restore_line`] writes it.
///
/// All entries are validated before any file is written. Process-environment ("system")
/// entries cannot be restored on Unix and are skipped.
#[cfg(not(target_os = "windows"))]
fn restore_conflicts(entries: &[BackupEntry]) -> Result<(), String> {
    let mut targets = Vec::new();
    for entry in entries {
        let conflict = &entry.conflict;
        match conflict.source_type.as_str() {
            "file" => {
                let (path, _) = parse_source_path(&conflict.source_path)?;
                let rc_file = resolve_rc_file(path)?;
                if !is_shell_var_name(&conflict.var_name) {
                    return Err(format!("无效的环境变量名: {}", conflict.var_name));
                }
                targets.push((rc_file, restore_line(entry)));
            }
            "system" => log::warn!(
                "跳过恢复进程环境变量 {}：无法写回运行中进程的环境",
                conflict.var_name
            ),
            other => return Err(format!("无法恢复类型为 {other} 的环境变量")),
        }
    }

    for (rc_file, line) in targets {
        append_line(&rc_file, &line)?;
    }
    Ok(())
}

/// The line that re-creates a deleted assignment: as it was written (`export A=$B`, or
/// `A=1` for a line without `export`) when the backup recorded that and it passes
/// [`verbatim_assignment`], otherwise (and for older backups) the literal value as
/// `export NAME='value'`.
#[cfg(not(target_os = "windows"))]
fn restore_line(entry: &BackupEntry) -> String {
    let conflict = &entry.conflict;
    let verbatim = entry.raw_value.as_deref().and_then(|raw| {
        let exported = entry.exported != Some(false);
        let line = verbatim_assignment(&conflict.var_name, &conflict.var_value, raw, exported);
        if line.is_none() {
            log::warn!(
                "备份中 {} 的原始写法无法安全写回，改为按字面值恢复",
                conflict.var_name
            );
        }
        line
    });
    verbatim.unwrap_or_else(|| {
        format!(
            "export {}={}",
            conflict.var_name,
            shell_single_quote(&conflict.var_value)
        )
    })
}

/// `[export ]NAME=RAW`, if that line is one plain assignment of `name` with the unquoted
/// value `value`, as deletion would accept it: on one line, with no command substitution,
/// other command, redirection or comment. A restore request may name any backup file, so
/// its text is checked rather than trusted.
#[cfg(not(target_os = "windows"))]
fn verbatim_assignment(name: &str, value: &str, raw: &str, exported: bool) -> Option<String> {
    if raw.contains(['\n', '\r']) {
        return None;
    }
    let prefix = if exported { "export " } else { "" };
    let line = format!("{prefix}{name}={raw}");
    let parsed = parse_assignments(&line)?;
    let [assignment] = parsed.assignments.as_slice() else {
        return None;
    };
    let plain = parsed.manual_edit.is_none()
        && parsed.exported == exported
        && !parsed.exports_names
        && !assignment.needs_manual_edit
        && assignment.name == name
        && assignment.value == value
        && assignment.span == (prefix.len()..line.len());
    plain.then_some(line)
}

#[cfg(not(target_os = "windows"))]
fn append_line(path: &Path, line: &str) -> Result<(), String> {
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
    content.push_str(line);
    content.push_str(newline);

    atomic_write(path, content.as_bytes())
        .map_err(|e| format!("写入文件失败 {}: {e}", path.display()))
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
        fn remove_assignments_removes_only_the_given_line() {
            let content = "export OPENAI_API_KEY=a\nf() {\n  OPENAI_API_KEY=b\n  echo hi\n}\n";
            assert_eq!(
                remove_assignments(content, 1, &["OPENAI_API_KEY"])
                    .unwrap()
                    .content,
                "f() {\n  OPENAI_API_KEY=b\n  echo hi\n}\n"
            );
            assert_eq!(
                remove_assignments(content, 3, &["OPENAI_API_KEY"])
                    .unwrap()
                    .content,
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
        fn remove_assignments_keeps_blocks_non_empty() {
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
                let updated = remove_assignments(content, line_no, &["A"])
                    .unwrap()
                    .content;
                assert_eq!(updated, expected, "{content:?}");
                assert_sh_syntax_ok(&updated.replace('\r', ""));
            }

            // Removing both assignments of a block (descending order) leaves one placeholder.
            let content = "if x; then\n  A=1\n  B=1\nfi\n";
            let updated = remove_assignments(content, 3, &["B"]).unwrap().content;
            let updated = remove_assignments(&updated, 2, &["A"]).unwrap().content;
            assert_eq!(updated, "if x; then\n  :\nfi\n");
        }

        #[test]
        fn remove_assignments_refuses_multi_line_assignments() {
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
                let err = remove_assignments(content, line_no, &["A"]).unwrap_err();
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
                remove_assignments(content, 2, &["A"]).unwrap().content,
                "# see C:\\\n"
            );
        }

        #[test]
        fn remove_assignments_refuses_lines_with_other_commands() {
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
                let err = remove_assignments(content, line_no, &["A"]).unwrap_err();
                assert!(err.contains("其他命令"), "{content:?}: {err}");
            }
        }

        #[test]
        fn remove_assignments_keeps_rc_file_parseable() {
            let cases = [
                ("export A='$(echo hi)'\"x y\"\necho ok\n", 1, "echo ok\n"),
                ("export A=\"$K\" # ')'\necho ok\n", 1, "echo ok\n"),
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
                    "if [ -f k ]; then\n  export A=\"$K\"\nfi\n",
                    2,
                    "if [ -f k ]; then\n  :\nfi\n",
                ),
            ];
            for (content, line_no, expected) in cases {
                let updated = remove_assignments(content, line_no, &["A"])
                    .unwrap()
                    .content;
                assert_eq!(updated, expected, "{content:?}");
                assert_sh_syntax_ok(&updated);
            }
        }

        #[test]
        fn remove_assignments_refuses_command_substitution() {
            let cases = [
                ("export A=$(cat ~/.key)\necho ok\n", 1),
                ("export A=\"$(pass show k)\"\n", 1),
                ("export A=\"$(cmd 'x')\"\necho ok\n", 1),
                ("export A=`cat k`\n", 1),
                ("export A=\"x`cat k`\"\n", 1),
                ("export A=$((1 + 2))\n", 1),
                ("if [ -f k ]; then\n  export A=$(cat k)\nfi\n", 2),
                ("export B=1 A=\"$(x)\"\n", 1),
            ];
            for (content, line_no) in cases {
                let err = remove_assignments(content, line_no, &["A"]).unwrap_err();
                assert!(
                    err.contains("命令替换") && err.contains("请手动编辑该文件"),
                    "{content:?}: {err}"
                );
            }

            // Another variable of the same line can still be removed.
            assert_eq!(
                remove_assignments("export A=\"$(x)\" B=2\n", 1, &["B"])
                    .unwrap()
                    .content,
                "export A=\"$(x)\"\n"
            );
        }

        #[test]
        fn remove_assignments_removes_only_requested_words() {
            let content = "# rc\nexport ANTHROPIC_API_KEY=x OPENAI_API_KEY=y # keys\necho ok\n";
            let cases: &[(&str, usize, &[&str], &str)] = &[
                (
                    content,
                    2,
                    &["ANTHROPIC_API_KEY"],
                    "# rc\nexport OPENAI_API_KEY=y # keys\necho ok\n",
                ),
                (
                    content,
                    2,
                    &["OPENAI_API_KEY"],
                    "# rc\nexport ANTHROPIC_API_KEY=x # keys\necho ok\n",
                ),
                (
                    content,
                    2,
                    &["ANTHROPIC_API_KEY", "OPENAI_API_KEY"],
                    "# rc\necho ok\n",
                ),
                (
                    "export ANTHROPIC_API_KEY=x PATH\n",
                    1,
                    &["ANTHROPIC_API_KEY"],
                    "export PATH\n",
                ),
                ("  A='1 2'  B=2\tC=3\n", 1, &["A"], "  B=2\tC=3\n"),
                ("  A='1 2'  B=2\tC=3\n", 1, &["B"], "  A='1 2'\tC=3\n"),
                ("  A='1 2'  B=2\tC=3\n", 1, &["C"], "  A='1 2'  B=2\n"),
                ("  A='1 2'  B=2\tC=3\n", 1, &["A", "B"], "  C=3\n"),
                ("export A=1 B=2;\n", 1, &["A"], "export B=2;\n"),
                ("export A=1 B=2 A=3\n", 1, &["A"], "export B=2\n"),
                ("A=1 B=2 > /dev/null\n", 1, &["A"], "B=2 > /dev/null\n"),
                ("export A=1 2>&1\necho ok\n", 1, &["A"], "echo ok\n"),
                (
                    "if x; then\n  export A=1 B=2\nfi\n",
                    2,
                    &["A"],
                    "if x; then\n  export B=2\nfi\n",
                ),
                (
                    "if x; then\n  export A=1 B=2\nfi\n",
                    2,
                    &["A", "B"],
                    "if x; then\n  :\nfi\n",
                ),
            ];
            for &(content, line_no, names, expected) in cases {
                let updated = remove_assignments(content, line_no, names).unwrap().content;
                assert_eq!(updated, expected, "{content:?} {names:?}");
                assert_sh_syntax_ok(&updated);
            }

            // The remaining assignments still take effect.
            let output = std::process::Command::new("sh")
                .arg("-c")
                .arg(format!(
                    "{}printf '%s|%s' \"$ANTHROPIC_API_KEY\" \"$OPENAI_API_KEY\"",
                    remove_assignments(content, 2, &["ANTHROPIC_API_KEY"])
                        .unwrap()
                        .content
                ))
                .env_remove("ANTHROPIC_API_KEY")
                .env_remove("OPENAI_API_KEY")
                .output()
                .expect("run sh");
            assert_eq!(String::from_utf8(output.stdout).unwrap(), "ok\n|y");
        }

        #[test]
        fn remove_assignments_preserves_line_endings_of_edited_lines() {
            assert_eq!(
                remove_assignments("# rc\r\nexport A=1 B=2\r\nC=3", 2, &["A"])
                    .unwrap()
                    .content,
                "# rc\r\nexport B=2\r\nC=3"
            );
            assert_eq!(
                remove_assignments("# rc\r\nA=1 B=2", 2, &["B"])
                    .unwrap()
                    .content,
                "# rc\r\nA=1"
            );
            assert_eq!(
                remove_assignments("# rc\r\nA=1 B=2\r\n", 2, &["A", "B"])
                    .unwrap()
                    .content,
                "# rc\r\n"
            );
        }

        #[test]
        fn remove_assignments_preserves_crlf_and_trailing_newline_state() {
            let crlf = "# rc\r\nexport A=1\r\nB=2\r\n";
            assert_eq!(
                remove_assignments(crlf, 2, &["A"]).unwrap().content,
                "# rc\r\nB=2\r\n"
            );

            let no_trailing = "# rc\r\nA=1";
            assert_eq!(
                remove_assignments(no_trailing, 2, &["A"]).unwrap().content,
                "# rc"
            );

            let only_line = "A=1\n";
            assert_eq!(
                remove_assignments(only_line, 1, &["A"]).unwrap().content,
                ""
            );
        }

        #[test]
        fn remove_assignments_rejects_stale_line() {
            let content = "if [ \"$A\" = x ]; then\nexport A=1\nexport B=1\n";
            for (line_no, name) in [(1, "A"), (3, "A"), (0, "A"), (4, "A"), (2, "AB")] {
                let err = remove_assignments(content, line_no, &[name]).unwrap_err();
                assert!(err.contains("请重新检测"), "{err}");
            }

            let content = "export A=1 B=2\nANTHROPIC_BASE_URL=http://x claude\n";
            let cases: [(usize, &[&str]); 3] =
                [(1, &["A", "C"]), (1, &["C"]), (2, &["ANTHROPIC_BASE_URL"])];
            for (line_no, names) in cases {
                let err = remove_assignments(content, line_no, names).unwrap_err();
                assert!(err.contains("请重新检测"), "{names:?}: {err}");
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

            // The same line requested for a name it does not assign (e.g. merged results of
            // two scans): once line 1 is removed, line 2 shifts up and must not be removed
            // in its place.
            let original = "export OPENAI_BASE_URL=b\nexport OPENAI_API_KEY=a\nexport KEEP=1\n";
            fs::write(&bashrc, original).unwrap();
            let err = delete_env_vars(vec![
                file_conflict("OPENAI_BASE_URL", "b", &bashrc, 1),
                file_conflict("OPENAI_API_KEY", "a", &bashrc, 1),
            ])
            .unwrap_err();

            assert!(err.contains("请重新检测"), "{err}");
            assert_eq!(fs::read_to_string(&bashrc).unwrap(), original);
            assert!(backup_files().is_empty());
        }

        #[test]
        #[serial]
        fn delete_env_vars_rejects_a_value_changed_since_the_scan() {
            let home = TestHome::new();
            let original = "export KEEP=1\nexport ANTHROPIC_API_KEY=sk-new\n";
            let zshrc = home.write(".zshrc", original);

            let err = delete_env_vars(vec![file_conflict(
                "ANTHROPIC_API_KEY",
                "sk-old",
                &zshrc,
                2,
            )])
            .unwrap_err();
            assert!(err.contains("请重新检测"), "{err}");
            assert_eq!(fs::read_to_string(&zshrc).unwrap(), original);
            assert!(backup_files().is_empty());

            // A name assigned twice on one line is reported with its last value.
            let original = "export A=x A=y\nexport KEEP=1\n";
            fs::write(&zshrc, original).unwrap();
            let stale = [
                vec![file_conflict("A", "x", &zshrc, 1)],
                vec![
                    file_conflict("A", "y", &zshrc, 1),
                    file_conflict("A", "x", &zshrc, 1),
                ],
            ];
            for conflicts in stale {
                let err = delete_env_vars(conflicts).unwrap_err();
                assert!(err.contains("请重新检测"), "{err}");
                assert_eq!(fs::read_to_string(&zshrc).unwrap(), original);
                assert!(backup_files().is_empty());
            }

            let info = delete_env_vars(vec![file_conflict("A", "y", &zshrc, 1)]).expect("delete");
            assert_eq!(fs::read_to_string(&zshrc).unwrap(), "export KEEP=1\n");
            assert_eq!(info.conflicts[0].conflict.var_value, "y");
            restore_from_backup(info.backup_path).expect("restore");
            assert_eq!(
                fs::read_to_string(&zshrc).unwrap(),
                "export KEEP=1\nexport A=y\n"
            );
        }

        /// File conflicts the checker reports for `app` in the test home's rc files.
        fn scanned_conflicts(home: &TestHome, app: &str) -> Vec<EnvConflict> {
            let home_prefix = home.path().to_string_lossy().to_string();
            crate::services::env_checker::check_env_conflicts(app)
                .expect("scan")
                .into_iter()
                .filter(|c| c.source_type == "file" && c.source_path.starts_with(&home_prefix))
                .collect()
        }

        #[test]
        #[serial]
        fn delete_env_vars_removes_one_variable_of_a_shared_line() {
            let home = TestHome::new();
            let bashrc = home.write(
                ".bashrc",
                "export ANTHROPIC_API_KEY=x OPENAI_API_KEY=y\nexport KEEP=1\n",
            );

            let claude = scanned_conflicts(&home, "claude");
            let codex = scanned_conflicts(&home, "codex");
            assert_eq!(claude.len(), 1, "{claude:?}");
            assert_eq!(codex.len(), 1, "{codex:?}");
            assert_eq!(claude[0].source_path, codex[0].source_path);

            delete_env_vars(claude).expect("delete one");
            assert_eq!(
                fs::read_to_string(&bashrc).unwrap(),
                "export OPENAI_API_KEY=y\nexport KEEP=1\n"
            );

            // Both variables of one line, requested together, remove the line.
            fs::write(
                &bashrc,
                "export ANTHROPIC_API_KEY=x OPENAI_API_KEY=y\nexport KEEP=1\n",
            )
            .unwrap();
            let both: Vec<_> = scanned_conflicts(&home, "claude")
                .into_iter()
                .chain(scanned_conflicts(&home, "codex"))
                .collect();
            delete_env_vars(both).expect("delete both");
            assert_eq!(fs::read_to_string(&bashrc).unwrap(), "export KEEP=1\n");
        }

        #[test]
        #[serial]
        fn delete_then_restore_writes_back_the_assignment_as_written() {
            let home = TestHome::new();
            let zshrc = home.write(
                ".zshrc",
                "# rc\nexport ANTHROPIC_BASE_URL=\"abc\" # note\nexport KEEP=1\n",
            );

            let conflicts = scanned_conflicts(&home, "claude");
            assert_eq!(conflicts.len(), 1, "{conflicts:?}");
            assert_eq!(conflicts[0].var_value, "abc");

            let info = delete_env_vars(conflicts).expect("delete");
            assert_eq!(fs::read_to_string(&zshrc).unwrap(), "# rc\nexport KEEP=1\n");

            restore_from_backup(info.backup_path).expect("restore");
            assert_eq!(
                fs::read_to_string(&zshrc).unwrap(),
                "# rc\nexport KEEP=1\nexport ANTHROPIC_BASE_URL=\"abc\"\n"
            );
        }

        #[test]
        #[serial]
        fn delete_then_restore_round_trips_the_source_text() {
            let home = TestHome::new();
            let cases = [
                ("export A=$B", "$B"),
                ("export A='$B'", "$B"),
                ("export A=\"${B:-x}/y\"", "${B:-x}/y"),
                ("export A=~/k", "~/k"),
                ("export A='it'\\''s'", "it's"),
                ("A=1", "1"),
                ("A=(x y)", "(x y)"),
            ];
            for (line, value) in cases {
                let zshrc = home.write(".zshrc", &format!("export KEEP=1\n{line}\n"));
                let info =
                    delete_env_vars(vec![file_conflict("A", value, &zshrc, 2)]).expect("delete");
                assert_eq!(fs::read_to_string(&zshrc).unwrap(), "export KEEP=1\n");
                let saved: serde_json::Value =
                    serde_json::from_str(&fs::read_to_string(&info.backup_path).unwrap()).unwrap();
                let entry = &saved["conflicts"][0];
                assert_eq!(entry["rawValue"], line.split_once('=').unwrap().1, "{line}");
                assert_eq!(entry["exported"], line.starts_with("export "), "{line}");

                restore_from_backup(info.backup_path).expect("restore");
                assert_eq!(
                    fs::read_to_string(&zshrc).unwrap(),
                    format!("export KEEP=1\n{line}\n"),
                    "{line}"
                );
            }

            // One variable of a shared line comes back on its own line, as written.
            let zshrc = home.write(".zshrc", "export A=\"$B\" C=1\n");
            let info = delete_env_vars(vec![file_conflict("A", "$B", &zshrc, 1)]).expect("delete");
            restore_from_backup(info.backup_path).expect("restore");
            assert_eq!(
                fs::read_to_string(&zshrc).unwrap(),
                "export C=1\nexport A=\"$B\"\n"
            );
        }

        /// Sources `rc` in a clean `sh` and prints the variables the CFG-01 scenario uses;
        /// `ANTHROPIC_PLAIN` is read in a child process, so it only shows when exported.
        fn sourced_values(rc: &Path) -> String {
            let output = std::process::Command::new("sh")
                .arg("-c")
                .arg(
                    ". \"$1\"; printf '%s|' \"$OPENAI_API_KEY\" \"$ANTHROPIC_BASE_URL\" \"$OPENAI_CFG\"; \
                     sh -c 'printf %s \"$ANTHROPIC_PLAIN\"'",
                )
                .arg("sh")
                .arg(rc)
                .env_clear()
                .env("PATH", std::env::var_os("PATH").unwrap_or_default())
                .env("HOME", "/home/cc-switch-test")
                .output()
                .expect("run sh");
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).unwrap()
        }

        #[test]
        #[serial]
        fn restored_variables_expand_as_before_deletion() {
            let home = TestHome::new();
            let zshrc = home.write(
                ".zshrc",
                "export OPENAI_KEY_WORK=sk-real\n\
                 export OPENAI_API_KEY=$OPENAI_KEY_WORK\n\
                 export ANTHROPIC_BASE_URL=\"${P:-https://a}\"\n\
                 export OPENAI_CFG=~/oai\n\
                 ANTHROPIC_PLAIN=x\n",
            );
            let before = sourced_values(&zshrc);
            assert!(before.starts_with("sk-real|https://a|"), "{before}");

            let conflicts: Vec<EnvConflict> = scanned_conflicts(&home, "codex")
                .into_iter()
                .chain(scanned_conflicts(&home, "claude"))
                .filter(|c| c.var_name != "OPENAI_KEY_WORK")
                .collect();
            assert_eq!(conflicts.len(), 4, "{conflicts:?}");

            let info = delete_env_vars(conflicts).expect("delete");
            assert_eq!(
                fs::read_to_string(&zshrc).unwrap(),
                "export OPENAI_KEY_WORK=sk-real\n"
            );

            restore_from_backup(info.backup_path).expect("restore");
            assert_eq!(sourced_values(&zshrc), before);
            assert_eq!(
                fs::read_to_string(&zshrc).unwrap(),
                "export OPENAI_KEY_WORK=sk-real\n\
                 export OPENAI_API_KEY=$OPENAI_KEY_WORK\n\
                 export OPENAI_CFG=~/oai\n\
                 export ANTHROPIC_BASE_URL=\"${P:-https://a}\"\n\
                 ANTHROPIC_PLAIN=x\n"
            );
        }

        #[test]
        #[serial]
        fn delete_env_vars_leaves_unsafe_lines_untouched() {
            let home = TestHome::new();
            let original = "export ANTHROPIC_API_KEY=\"$(pass show k)\"\n\
                            ANTHROPIC_BASE_URL=http://x claude\n";
            let bashrc = home.write(".bashrc", original);

            let conflicts = scanned_conflicts(&home, "claude");
            assert_eq!(conflicts.len(), 1, "{conflicts:?}");
            assert_eq!(conflicts[0].var_name, "ANTHROPIC_API_KEY");
            assert_eq!(conflicts[0].var_value, "$(pass show k)");

            let err = delete_env_vars(conflicts).unwrap_err();
            assert!(err.contains("请手动编辑该文件"), "{err}");

            // A prefix assignment for one command is never reported nor modified.
            let err = delete_env_vars(vec![file_conflict(
                "ANTHROPIC_BASE_URL",
                "http://x",
                &bashrc,
                2,
            )])
            .unwrap_err();
            assert!(err.contains("请重新检测"), "{err}");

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
            let conflicts = vec![BackupEntry::from(file_conflict(
                "A",
                "1",
                Path::new("/x/.zshrc"),
                1,
            ))];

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
            write_backup_entries(home, conflicts.into_iter().map(BackupEntry::from).collect())
        }

        fn write_backup_entries(home: &TestHome, conflicts: Vec<BackupEntry>) -> String {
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
        fn restore_writes_unsafe_source_text_only_as_a_literal() {
            let home = TestHome::new();
            let zshrc = home.write(".zshrc", "");
            let entry = |raw: &str, value: &str, exported: Option<bool>| BackupEntry {
                raw_value: Some(raw.to_string()),
                exported,
                ..BackupEntry::from(file_conflict("A", value, &zshrc, 1))
            };
            let cases = [
                (entry("x; touch /tmp/pwned", "x", None), "x"),
                (entry("$(id)", "$(id)", None), "$(id)"),
                (entry("`id`", "`id`", None), "`id`"),
                (entry("x\ntouch /tmp/pwned", "x\ntouch", None), "x\ntouch"),
                (entry("x >/tmp/pwned", "x", None), "x"),
                (entry("x # c", "x", None), "x"),
                (entry("x B=1", "x", None), "x"),
                (entry("\"x", "x", None), "x"),
                (entry("$'\\x41'", "A", None), "A"),
                // Source text that does not spell the recorded value.
                (entry("$B", "sk", Some(true)), "sk"),
            ];
            for (bad, value) in cases {
                fs::write(&zshrc, "").unwrap();
                let raw = bad.raw_value.clone().unwrap();
                restore_from_backup(write_backup_entries(&home, vec![bad])).expect("restore");
                assert_eq!(
                    fs::read_to_string(&zshrc).unwrap(),
                    format!("export A={}\n", shell_single_quote(value)),
                    "{raw:?}"
                );
            }

            // Older backups carry no source text: the literal value is written.
            fs::write(&zshrc, "").unwrap();
            let old = r#"{"backupPath":"b","timestamp":"t","conflicts":[{"varName":"A","varValue":"$B","sourceType":"file","sourcePath":"ZSHRC:1"}]}"#
                .replace("ZSHRC", &zshrc.to_string_lossy());
            let old_backup = home.path().join("old-backup.json");
            fs::write(&old_backup, old).unwrap();
            restore_from_backup(old_backup.to_string_lossy().to_string()).expect("restore");
            assert_eq!(fs::read_to_string(&zshrc).unwrap(), "export A='$B'\n");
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
