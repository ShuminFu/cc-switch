use super::env_checker::{line_body, parse_assignment, EnvConflict};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
use winreg::enums::*;
#[cfg(target_os = "windows")]
use winreg::RegKey;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub backup_path: String,
    pub timestamp: String,
    pub conflicts: Vec<EnvConflict>,
}

/// File name prefix/suffix of env backups (`env-backup-<timestamp>.json`).
const BACKUP_PREFIX: &str = "env-backup-";
const BACKUP_SUFFIX: &str = ".json";

/// Delete environment variables with automatic backup
#[cfg(target_os = "windows")]
pub fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, String> {
    // Step 1: Create backup
    let backup_info = create_backup(&conflicts)?;

    // Step 2: Delete variables
    for conflict in &conflicts {
        if let Err(e) = delete_single_env(conflict) {
            // If deletion fails, we keep the backup but return error
            return Err(format!(
                "删除环境变量失败: {}. 备份已保存到: {}",
                e, backup_info.backup_path
            ));
        }
    }

    Ok(backup_info)
}

/// Delete environment variables with automatic backup.
///
/// Every shell-config edit is validated (allow-listed file, line still as
/// checked) before the backup is written or any file is touched; each file is
/// then rewritten once, atomically, with all of its selected lines removed.
#[cfg(not(target_os = "windows"))]
pub fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, String> {
    let home = crate::config::get_home_dir();
    let edits = plan_file_deletions(&conflicts, &home)?;

    let backup_info = create_backup(&conflicts)?;

    for (path, new_content) in &edits {
        // `atomic_write` follows a symlinked rc file (e.g. into a dotfiles
        // repo) and keeps the file's mode.
        crate::config::atomic_write(path, new_content.as_bytes()).map_err(|e| {
            format!(
                "删除环境变量失败: 写入文件失败 {}: {e}. 备份已保存到: {}",
                path.display(),
                backup_info.backup_path
            )
        })?;
    }

    Ok(backup_info)
}

/// Shell config edits grouped by physical file: `(key, write path, items)`.
///
/// Several allow-listed paths can be one file (e.g. `~/.bash_profile ->
/// ~/.bashrc`), and conflicts can name it through any of them. All edits to
/// one file must be planned from a single read and written once; otherwise a
/// later write through one alias, planned from the original content, undoes
/// the edits written through another. The key is the canonical path (the
/// literal path when it cannot be resolved). Writes go through the first
/// literal, allow-listed path seen, so `atomic_write` keeps the symlink.
#[cfg(not(target_os = "windows"))]
type FileGroups<T> = Vec<(PathBuf, PathBuf, Vec<T>)>;

#[cfg(not(target_os = "windows"))]
fn push_to_file_group<T>(groups: &mut FileGroups<T>, path: PathBuf, item: T) {
    let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    match groups.iter_mut().find(|(k, _, _)| *k == key) {
        Some((_, _, items)) => items.push(item),
        None => groups.push((key, path, vec![item])),
    }
}

/// Validate the conflicts and compute the new content of every shell config
/// file they touch, without writing anything.
#[cfg(not(target_os = "windows"))]
fn plan_file_deletions(
    conflicts: &[EnvConflict],
    home: &Path,
) -> Result<Vec<(PathBuf, String)>, String> {
    let mut per_file: FileGroups<LineTarget> = Vec::new();
    for conflict in conflicts {
        match conflict.source_type.as_str() {
            "file" => {
                // The allow-list check stays on the literal path.
                let (path, line) = allowed_source_path(&conflict.source_path, home)?;
                let target = (
                    line,
                    conflict.var_name.as_str(),
                    conflict.raw_line.as_deref(),
                );
                push_to_file_group(&mut per_file, path, target);
            }
            // On Unix, process environment variables cannot be deleted.
            "system" => {}
            other => return Err(format!("未知的环境变量来源类型: {other}")),
        }
    }

    // Line numbers seen through different aliases refer to the same lines,
    // so one `remove_lines` pass over all of them is correct.
    per_file
        .into_iter()
        .map(|(_, path, targets)| {
            let content = fs::read_to_string(&path)
                .map_err(|e| format!("读取文件失败 {}: {e}", path.display()))?;
            let new_content = remove_lines(&content, &targets).map_err(|e| {
                log::warn!(
                    "env delete rejected, {} changed since the check: {e}",
                    path.display()
                );
                stale_conflict_error(&path)
            })?;
            Ok((path, new_content))
        })
        .collect()
}

/// Error code returned when a shell config file changed since the conflicts
/// were checked. The frontend maps it to a localized message and re-checks.
#[cfg(not(target_os = "windows"))]
const ENV_CONFLICT_STALE: &str = "ENV_CONFLICT_STALE";

/// The unwrapped JSON marker `{"code":"ENV_CONFLICT_STALE","context":{"path":…}}`
/// (same shape as the skill errors), passed through the command unchanged.
#[cfg(not(target_os = "windows"))]
fn stale_conflict_error(path: &Path) -> String {
    crate::error::format_skill_error(
        ENV_CONFLICT_STALE,
        &[("path", &path.display().to_string())],
        None,
    )
}

/// Parse a `path:line` source and make sure the file is one of the scanned
/// shell config files.
#[cfg(not(target_os = "windows"))]
fn allowed_source_path(source_path: &str, home: &Path) -> Result<(PathBuf, usize), String> {
    let (path, line) =
        parse_source_path(source_path).ok_or_else(|| "无效的文件路径格式".to_string())?;
    if !super::env_checker::shell_config_candidates(home).contains(&path) {
        return Err(format!("不允许修改该文件: {}", path.display()));
    }
    Ok((path, line))
}

/// Split `path:line` at the **last** colon, so paths that contain `:` work.
/// Line numbers are 1-based.
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(crate) fn parse_source_path(source_path: &str) -> Option<(PathBuf, usize)> {
    let (path, line) = source_path.rsplit_once(':')?;
    if path.is_empty() {
        return None;
    }
    let line = line.parse::<usize>().ok().filter(|line| *line > 0)?;
    Some((PathBuf::from(path), line))
}

/// A line selected for removal: `(1-based line, var name, raw line)`.
type LineTarget<'a> = (usize, &'a str, Option<&'a str>);

/// Remove exactly the given 1-based lines from `content`.
///
/// Each target is `(line, var name, raw line)`. Before anything is removed,
/// every target line must still equal its raw line (when known) or otherwise
/// still assign the variable; on any mismatch an `Err` is returned. All other
/// lines are kept byte-for-byte (including `\r\n` vs `\n` endings), and the
/// presence or absence of a final newline is preserved.
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(crate) fn remove_lines(content: &str, targets: &[LineTarget]) -> Result<String, String> {
    let segments: Vec<&str> = content.split_inclusive('\n').collect();

    let mut remove = BTreeSet::new();
    for &(line_no, name, raw) in targets {
        let segment = line_no
            .checked_sub(1)
            .and_then(|index| segments.get(index))
            .ok_or_else(|| format!("第 {line_no} 行不存在，文件已被修改"))?;
        let line = line_body(segment);
        let matches = match raw {
            Some(raw) => line == raw,
            None => parse_assignment(line).is_some_and(|(assigned, _)| assigned == name),
        };
        if !matches {
            return Err(format!("第 {line_no} 行已发生变化，不再是 {name} 的赋值"));
        }
        remove.insert(line_no - 1);
    }

    let mut out = String::with_capacity(content.len());
    for (index, segment) in segments.iter().enumerate() {
        if !remove.contains(&index) {
            out.push_str(segment);
        }
    }

    // Removing an unterminated last line leaves the previous line's
    // terminator at the end: drop it to keep "no final newline".
    if !content.ends_with('\n') {
        if let Some(stripped) = out.strip_suffix("\r\n").or_else(|| out.strip_suffix('\n')) {
            out.truncate(stripped.len());
        }
    }

    Ok(out)
}

/// The shell line that restores a deleted conflict.
///
/// The original line is returned verbatim when the backup recorded it (so
/// quoting and expansions such as `"$HOME/x"` survive). Legacy backups only
/// have the unquoted value: it is restored single-quoted.
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(crate) fn restore_line(conflict: &EnvConflict) -> Result<String, String> {
    if let Some(raw) = conflict.raw_line.as_deref() {
        let assigns_name =
            parse_assignment(raw).is_some_and(|(name, _)| name == conflict.var_name.as_str());
        if raw.contains(['\n', '\r']) || !assigns_name {
            return Err(format!("备份中的原始行无效: {}", conflict.var_name));
        }
        return Ok(raw.to_string());
    }

    if !is_valid_var_name(&conflict.var_name) {
        return Err(format!("无效的环境变量名: {}", conflict.var_name));
    }
    let quoted = conflict.var_value.replace('\'', r"'\''");
    Ok(format!("export {}='{quoted}'", conflict.var_name))
}

/// `^[A-Za-z_][A-Za-z0-9_]*$`
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn is_valid_var_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Append `line` to `content` with exactly one separating newline, in the
/// file's line-ending style. A file that ended with a newline still does.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn append_line(content: &str, line: &str) -> String {
    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let ends_with_newline = content.is_empty() || content.ends_with('\n');
    let mut out = String::with_capacity(content.len() + line.len() + 2 * eol.len());
    out.push_str(content);
    if !ends_with_newline {
        out.push_str(eol);
    }
    out.push_str(line);
    if ends_with_newline {
        out.push_str(eol);
    }
    out
}

/// Create backup file before deletion
fn create_backup(conflicts: &[EnvConflict]) -> Result<BackupInfo, String> {
    let backup_dir = get_backup_dir();
    // Env backups hold the removed keys' values: owner-only dir and files
    // (the dir best effort under a config-dir override).
    crate::config::create_app_backup_dir(&backup_dir)
        .map_err(|e| format!("创建备份目录失败: {e}"))?;

    let timestamp = Utc::now().format("%Y%m%d_%H%M%S_%3f").to_string();
    let (backup_file, mut file) = create_unique_backup_file(&backup_dir, &timestamp)?;

    let backup_info = BackupInfo {
        backup_path: backup_file.to_string_lossy().to_string(),
        timestamp,
        conflicts: conflicts.to_vec(),
    };

    let written = serde_json::to_string_pretty(&backup_info)
        .map_err(|e| format!("序列化备份数据失败: {e}"))
        .and_then(|json| {
            file.write_all(json.as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(|e| format!("写入备份文件失败: {e}"))
        });
    if let Err(e) = written {
        drop(file);
        let _ = fs::remove_file(&backup_file);
        return Err(e);
    }

    Ok(backup_info)
}

/// Create `env-backup-<timestamp>.json` (or `..._N.json` on collision) with
/// `create_new`, so two backups never overwrite each other. On unix the file
/// is created owner-only (`0600`).
fn create_unique_backup_file(dir: &Path, timestamp: &str) -> Result<(PathBuf, fs::File), String> {
    const MAX_ATTEMPTS: usize = 1000;
    for attempt in 0..MAX_ATTEMPTS {
        let name = if attempt == 0 {
            format!("{BACKUP_PREFIX}{timestamp}{BACKUP_SUFFIX}")
        } else {
            format!("{BACKUP_PREFIX}{timestamp}_{attempt}{BACKUP_SUFFIX}")
        };
        let path = dir.join(name);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("创建备份文件失败: {e}")),
        }
    }
    Err("创建备份文件失败: 文件名冲突过多".to_string())
}

/// Directory that new env backups are written to.
fn get_backup_dir() -> PathBuf {
    crate::config::get_app_config_dir().join("backups")
}

/// Directories that `restore_from_backup` accepts backups from: the current
/// backup dir and the pre-unification `~/.cc-switch/backups`.
fn allowed_backup_dirs() -> Vec<PathBuf> {
    let mut candidates = vec![get_backup_dir()];
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".cc-switch").join("backups"));
    }
    candidates
}

/// Only `env-backup-*.json` files located directly in a backup dir may be
/// restored. Returns the canonical path of the backup file.
fn validate_backup_path(backup_path: &Path) -> Result<PathBuf, String> {
    let rejected = || format!("不允许从该位置恢复备份: {}", backup_path.display());

    let canonical = fs::canonicalize(backup_path).map_err(|e| format!("读取备份文件失败: {e}"))?;
    let name_ok = canonical
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.len() > BACKUP_PREFIX.len() + BACKUP_SUFFIX.len()
                && name.starts_with(BACKUP_PREFIX)
                && name.ends_with(BACKUP_SUFFIX)
        });
    if !name_ok {
        return Err(rejected());
    }

    let parent = canonical.parent().ok_or_else(rejected)?;
    let in_backup_dir = allowed_backup_dirs()
        .iter()
        .filter_map(|dir| fs::canonicalize(dir).ok())
        .any(|dir| dir == parent);
    if !in_backup_dir {
        return Err(rejected());
    }

    Ok(canonical)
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

/// Restore environment variables from backup
pub fn restore_from_backup(backup_path: String) -> Result<(), String> {
    let backup_file = validate_backup_path(Path::new(&backup_path))?;
    let content = fs::read_to_string(&backup_file).map_err(|e| format!("读取备份文件失败: {e}"))?;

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

/// Validate every conflict first, then append the restored lines to each
/// allow-listed shell config file in one atomic write per physical file.
#[cfg(not(target_os = "windows"))]
fn restore_conflicts(conflicts: &[EnvConflict]) -> Result<(), String> {
    let home = crate::config::get_home_dir();
    let mut per_file: FileGroups<(usize, String)> = Vec::new();
    for conflict in conflicts {
        match conflict.source_type.as_str() {
            "file" => {
                let (path, line_no) = allowed_source_path(&conflict.source_path, &home)?;
                let line = restore_line(conflict)?;
                push_to_file_group(&mut per_file, path, (line_no, line));
            }
            // Process environment variables were never deleted on Unix.
            "system" => {}
            other => return Err(format!("无法恢复类型为 {other} 的环境变量")),
        }
    }

    let mut planned = Vec::with_capacity(per_file.len());
    for (_, path, lines) in per_file {
        let mut content = fs::read_to_string(&path)
            .map_err(|e| format!("读取文件失败 {}: {e}", path.display()))?;
        // The same original line listed under several aliases was removed
        // once, so it is restored once.
        let mut seen = BTreeSet::new();
        for (line_no, line) in &lines {
            if seen.insert((*line_no, line.as_str())) {
                content = append_line(&content, line);
            }
        }
        planned.push((path, content));
    }

    for (path, content) in planned {
        crate::config::atomic_write(&path, content.as_bytes())
            .map_err(|e| format!("写入文件失败 {}: {e}", path.display()))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn file_conflict(name: &str, value: &str, source_path: &str, raw: Option<&str>) -> EnvConflict {
        EnvConflict {
            var_name: name.to_string(),
            var_value: value.to_string(),
            source_type: "file".to_string(),
            source_path: source_path.to_string(),
            raw_line: raw.map(str::to_string),
        }
    }

    #[test]
    fn parse_source_path_handles_colons() {
        assert_eq!(
            parse_source_path("/home/u/my:dir/.zshrc:12"),
            Some((PathBuf::from("/home/u/my:dir/.zshrc"), 12))
        );
        assert_eq!(
            parse_source_path("/home/u/.bashrc:1"),
            Some((PathBuf::from("/home/u/.bashrc"), 1))
        );
        assert_eq!(parse_source_path("/home/u/.bashrc"), None);
        assert_eq!(parse_source_path("/home/u/.bashrc:0"), None);
        assert_eq!(parse_source_path("/home/u/.bashrc:x"), None);
        assert_eq!(parse_source_path(":3"), None);
    }

    #[test]
    fn remove_lines_only_removes_target_lines() {
        let content = "# rc\nexport ANTHROPIC_X=a\nPATH=/bin\nalias x=y\nexport ANTHROPIC_X=b\n";

        // Only line 5 is selected: line 2 assigning the same name stays.
        let out =
            remove_lines(content, &[(5, "ANTHROPIC_X", Some("export ANTHROPIC_X=b"))]).unwrap();
        assert_eq!(out, "# rc\nexport ANTHROPIC_X=a\nPATH=/bin\nalias x=y\n");

        // Both lines in one call: grouping keeps line numbers stable.
        let out = remove_lines(
            content,
            &[
                (5, "ANTHROPIC_X", Some("export ANTHROPIC_X=b")),
                (2, "ANTHROPIC_X", Some("export ANTHROPIC_X=a")),
            ],
        )
        .unwrap();
        assert_eq!(out, "# rc\nPATH=/bin\nalias x=y\n");

        // Legacy conflicts without a raw line: the line must still assign the name.
        let out = remove_lines(content, &[(2, "ANTHROPIC_X", None)]).unwrap();
        assert_eq!(out, "# rc\nPATH=/bin\nalias x=y\nexport ANTHROPIC_X=b\n");

        // The same line selected twice is removed once.
        let out = remove_lines(
            content,
            &[(2, "ANTHROPIC_X", None), (2, "ANTHROPIC_X", None)],
        )
        .unwrap();
        assert_eq!(out, "# rc\nPATH=/bin\nalias x=y\nexport ANTHROPIC_X=b\n");
    }

    #[test]
    fn remove_lines_preserves_crlf_and_final_newline() {
        let crlf = "A=1\r\nexport ANTHROPIC_X=v\r\nB=2\r\n";
        let out = remove_lines(crlf, &[(2, "ANTHROPIC_X", Some("export ANTHROPIC_X=v"))]).unwrap();
        assert_eq!(out, "A=1\r\nB=2\r\n");

        let no_final_newline = "A=1\nANTHROPIC_X=v\nB=2";
        let out = remove_lines(no_final_newline, &[(2, "ANTHROPIC_X", None)]).unwrap();
        assert_eq!(out, "A=1\nB=2");

        // Removing the unterminated last line keeps "no final newline".
        let out = remove_lines(no_final_newline, &[(3, "B", None)]).unwrap();
        assert_eq!(out, "A=1\nANTHROPIC_X=v");

        let mixed = "A=1\r\nANTHROPIC_X=v\nB=2\n";
        let out = remove_lines(mixed, &[(2, "ANTHROPIC_X", None)]).unwrap();
        assert_eq!(out, "A=1\r\nB=2\n");
    }

    #[test]
    fn remove_lines_rejects_changed_line() {
        let content = "A=1\nexport ANTHROPIC_X=new\n";
        assert!(remove_lines(
            content,
            &[(2, "ANTHROPIC_X", Some("export ANTHROPIC_X=old"))]
        )
        .is_err());
        // Without a raw line the name must still be assigned on that line.
        assert!(remove_lines(content, &[(1, "ANTHROPIC_X", None)]).is_err());
        assert!(remove_lines(content, &[(3, "ANTHROPIC_X", None)]).is_err());
        // One bad target rejects the whole edit.
        assert!(remove_lines(
            content,
            &[
                (2, "ANTHROPIC_X", Some("export ANTHROPIC_X=new")),
                (1, "ANTHROPIC_X", None)
            ]
        )
        .is_err());
    }

    #[test]
    fn restore_line_prefers_raw_line() {
        let conflict = file_conflict(
            "H",
            "a: 1; b: 2",
            "/home/u/.zshrc:3",
            Some(r#"export H="a: 1; b: 2""#),
        );
        assert_eq!(restore_line(&conflict).unwrap(), r#"export H="a: 1; b: 2""#);

        let expanding = file_conflict("K", "$HOME/x", "/home/u/.zshrc:4", Some(r#"K="$HOME/x""#));
        assert_eq!(restore_line(&expanding).unwrap(), r#"K="$HOME/x""#);

        // A raw line that is not a single assignment of the name is refused.
        let injected = file_conflict("H", "x", "/home/u/.zshrc:1", Some("H=x\nrm -rf ~"));
        assert!(restore_line(&injected).is_err());
        let other_name = file_conflict("H", "x", "/home/u/.zshrc:1", Some("G=x; H=y"));
        assert!(restore_line(&other_name).is_err());
    }

    #[test]
    fn restore_line_quotes_legacy_values() {
        let legacy = file_conflict("H", "a: 1; b: 2", "/home/u/.zshrc:3", None);
        assert_eq!(restore_line(&legacy).unwrap(), "export H='a: 1; b: 2'");

        let quote = file_conflict("H", "it's", "/home/u/.zshrc:3", None);
        assert_eq!(restore_line(&quote).unwrap(), r"export H='it'\''s'");

        let bad_name = file_conflict("if [ \"$H\"", "x", "/home/u/.zshrc:3", None);
        assert!(restore_line(&bad_name).is_err());
    }

    #[test]
    fn append_line_uses_one_separator_and_file_style() {
        assert_eq!(append_line("", "A=1"), "A=1\n");
        assert_eq!(append_line("X=0\n", "A=1"), "X=0\nA=1\n");
        assert_eq!(append_line("X=0", "A=1"), "X=0\nA=1");
        assert_eq!(append_line("X=0\r\n", "A=1"), "X=0\r\nA=1\r\n");
        assert_eq!(append_line("X=0\r\nY=1", "A=1"), "X=0\r\nY=1\r\nA=1");
    }

    #[cfg(unix)]
    mod unix {
        use super::*;
        use serial_test::serial;
        use std::ffi::OsString;

        /// Points `CC_SWITCH_TEST_HOME` and `HOME` at a fresh temp dir and
        /// restores both on drop.
        struct TestHome {
            dir: tempfile::TempDir,
            old_test_home: Option<OsString>,
            old_home: Option<OsString>,
        }

        impl TestHome {
            fn new() -> Self {
                let dir = tempfile::tempdir().expect("temp home");
                let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
                let old_home = std::env::var_os("HOME");
                std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
                std::env::set_var("HOME", dir.path());
                Self {
                    dir,
                    old_test_home,
                    old_home,
                }
            }

            fn path(&self) -> &Path {
                self.dir.path()
            }
        }

        impl Drop for TestHome {
            fn drop(&mut self) {
                match self.old_test_home.take() {
                    Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                    None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
                }
                match self.old_home.take() {
                    Some(value) => std::env::set_var("HOME", value),
                    None => std::env::remove_var("HOME"),
                }
            }
        }

        fn dir_entries(dir: &Path) -> Vec<PathBuf> {
            match fs::read_dir(dir) {
                Ok(entries) => entries.filter_map(|e| e.ok()).map(|e| e.path()).collect(),
                Err(_) => Vec::new(),
            }
        }

        /// What the checker reports for `ANTHROPIC*` assignments in `rc`.
        fn conflicts_for(rc: &Path) -> Vec<EnvConflict> {
            let content = fs::read_to_string(rc).unwrap();
            content
                .split_inclusive('\n')
                .enumerate()
                .filter_map(|(index, segment)| {
                    let line = line_body(segment);
                    let (name, value) = parse_assignment(line)?;
                    name.starts_with("ANTHROPIC").then(|| {
                        file_conflict(
                            name,
                            value.trim_matches('"'),
                            &format!("{}:{}", rc.display(), index + 1),
                            Some(line),
                        )
                    })
                })
                .collect()
        }

        #[test]
        #[serial]
        fn delete_rejects_non_allowlisted_file() {
            let home = TestHome::new();
            let outside = home.path().join("notes.sh");
            let original = "export ANTHROPIC_X=1\n";
            fs::write(&outside, original).unwrap();

            let conflict = file_conflict(
                "ANTHROPIC_X",
                "1",
                &format!("{}:1", outside.display()),
                Some("export ANTHROPIC_X=1"),
            );
            assert!(delete_env_vars(vec![conflict]).is_err());
            let tmp_conflict = file_conflict("ANTHROPIC_X", "1", "/tmp/x:1", None);
            assert!(delete_env_vars(vec![tmp_conflict]).is_err());

            assert_eq!(fs::read_to_string(&outside).unwrap(), original);
            assert!(
                dir_entries(&get_backup_dir()).is_empty(),
                "no backup is written for a rejected delete"
            );
        }

        #[test]
        #[serial]
        fn delete_and_restore_roundtrip_keeps_raw_line() {
            let home = TestHome::new();
            let rc = home.path().join(".zshrc");
            let original = "# rc\r\nexport ANTHROPIC_X=1\r\nexport H=\"a: 1; b: 2\"\r\nexport ANTHROPIC_X=2\r\n";
            fs::write(&rc, original).unwrap();

            let mut conflicts = conflicts_for(&rc);
            assert_eq!(conflicts.len(), 2);
            // Select only the second ANTHROPIC_X line (line 4).
            let selected = conflicts.split_off(1);
            let backup = delete_env_vars(selected).unwrap();
            assert_eq!(
                fs::read_to_string(&rc).unwrap(),
                "# rc\r\nexport ANTHROPIC_X=1\r\nexport H=\"a: 1; b: 2\"\r\n"
            );

            restore_from_backup(backup.backup_path).unwrap();
            assert_eq!(fs::read_to_string(&rc).unwrap(), original);

            // A quoted value containing `;` round-trips verbatim.
            let h = file_conflict(
                "H",
                "a: 1; b: 2",
                &format!("{}:3", rc.display()),
                Some("export H=\"a: 1; b: 2\""),
            );
            let backup = delete_env_vars(vec![h]).unwrap();
            assert!(!fs::read_to_string(&rc).unwrap().contains("export H="));
            restore_from_backup(backup.backup_path).unwrap();
            assert!(fs::read_to_string(&rc)
                .unwrap()
                .ends_with("export H=\"a: 1; b: 2\"\r\n"));
        }

        #[test]
        #[serial]
        fn delete_rejects_changed_line_and_leaves_file_untouched() {
            let home = TestHome::new();
            let rc = home.path().join(".bashrc");
            fs::write(&rc, "export ANTHROPIC_X=old\n").unwrap();
            let conflicts = conflicts_for(&rc);

            let changed = "export ANTHROPIC_X=new\n";
            fs::write(&rc, changed).unwrap();
            assert!(delete_env_vars(conflicts).is_err());
            assert_eq!(fs::read(&rc).unwrap(), changed.as_bytes());
        }

        #[test]
        #[serial]
        fn plan_file_deletions_stale_line_returns_code() {
            let home = TestHome::new();
            let rc = home.path().join(".zshrc");
            fs::write(&rc, "# rc\nexport ANTHROPIC_X=old\n").unwrap();
            let conflicts = conflicts_for(&rc);
            assert_eq!(conflicts.len(), 1);

            let assert_stale_marker = |err: String| {
                let marker: serde_json::Value =
                    serde_json::from_str(&err).expect("stale error is an unwrapped JSON marker");
                assert_eq!(marker["code"], ENV_CONFLICT_STALE);
                assert_eq!(marker["context"]["path"], rc.display().to_string());
                assert!(
                    !err.contains("请重新检测"),
                    "no Chinese wrapper around the marker: {err}"
                );
            };

            // The line changed since the check.
            let changed = "# rc\nexport ANTHROPIC_X=new\n";
            fs::write(&rc, changed).unwrap();
            assert_stale_marker(plan_file_deletions(&conflicts, home.path()).unwrap_err());
            assert_stale_marker(delete_env_vars(conflicts.clone()).unwrap_err());
            assert_eq!(fs::read(&rc).unwrap(), changed.as_bytes());

            // The line no longer exists.
            let shorter = "# rc\n";
            fs::write(&rc, shorter).unwrap();
            assert_stale_marker(plan_file_deletions(&conflicts, home.path()).unwrap_err());
            assert_eq!(fs::read(&rc).unwrap(), shorter.as_bytes());
            assert!(
                dir_entries(&get_backup_dir()).is_empty(),
                "no backup is written for a stale delete"
            );
        }

        #[test]
        #[serial]
        fn restore_rejects_backup_outside_backup_dir() {
            let home = TestHome::new();
            let rc = home.path().join(".zshrc");
            fs::write(&rc, "A=1\n").unwrap();

            let info = BackupInfo {
                backup_path: String::new(),
                timestamp: "t".to_string(),
                conflicts: vec![file_conflict(
                    "ANTHROPIC_X",
                    "1",
                    &format!("{}:2", rc.display()),
                    Some("ANTHROPIC_X=1"),
                )],
            };
            let json = serde_json::to_string(&info).unwrap();

            // Right name, wrong directory.
            let outside = home.path().join("env-backup-20250101_000000_000.json");
            fs::write(&outside, &json).unwrap();
            assert!(restore_from_backup(outside.display().to_string()).is_err());

            // Right directory, wrong name.
            let backup_dir = get_backup_dir();
            fs::create_dir_all(&backup_dir).unwrap();
            let wrong_name = backup_dir.join("cc-switch.json");
            fs::write(&wrong_name, &json).unwrap();
            assert!(restore_from_backup(wrong_name.display().to_string()).is_err());

            // A symlink in the backup dir that points outside is rejected.
            let link = backup_dir.join("env-backup-link.json");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(restore_from_backup(link.display().to_string()).is_err());

            // Traversal out of the backup dir.
            let traversal = backup_dir
                .join("..")
                .join("..")
                .join("env-backup-20250101_000000_000.json");
            assert!(restore_from_backup(traversal.display().to_string()).is_err());

            assert_eq!(fs::read_to_string(&rc).unwrap(), "A=1\n");

            // A backup inside the backup dir that targets a non-allowlisted
            // file is rejected as well.
            let foreign = BackupInfo {
                conflicts: vec![file_conflict("ANTHROPIC_X", "1", "/tmp/x:1", None)],
                ..info
            };
            let inside = backup_dir.join("env-backup-20250101_000000_001.json");
            fs::write(&inside, serde_json::to_string(&foreign).unwrap()).unwrap();
            assert!(restore_from_backup(inside.display().to_string()).is_err());
        }

        #[test]
        #[serial]
        fn restore_accepts_legacy_backup_dir_and_quotes_legacy_value() {
            let home = TestHome::new();
            let rc = home.path().join(".zshrc");
            fs::write(&rc, "A=1\n").unwrap();

            // Legacy backups live in `dirs::home_dir()/.cc-switch/backups`
            // and have no rawLine. `TestHome` restores HOME on drop.
            let legacy_home = tempfile::tempdir().unwrap();
            std::env::set_var("HOME", legacy_home.path());
            let legacy_dir = legacy_home.path().join(".cc-switch").join("backups");
            fs::create_dir_all(&legacy_dir).unwrap();
            let legacy = legacy_dir.join("env-backup-20240101_000000.json");
            fs::write(
                &legacy,
                format!(
                    r#"{{"backupPath":"x","timestamp":"t","conflicts":[{{"varName":"H","varValue":"a: 1; b: 2","sourceType":"file","sourcePath":"{}:2"}}]}}"#,
                    rc.display()
                ),
            )
            .unwrap();

            restore_from_backup(legacy.display().to_string()).unwrap();
            assert_eq!(
                fs::read_to_string(&rc).unwrap(),
                "A=1\nexport H='a: 1; b: 2'\n"
            );
        }

        #[test]
        #[serial]
        fn delete_keeps_symlinked_rc_file() {
            let home = TestHome::new();
            let dotfiles = home.path().join("dotfiles");
            fs::create_dir_all(&dotfiles).unwrap();
            let target = dotfiles.join("zshrc");
            fs::write(&target, "A=1\nexport ANTHROPIC_X=v\n").unwrap();
            let rc = home.path().join(".zshrc");
            std::os::unix::fs::symlink(&target, &rc).unwrap();

            delete_env_vars(conflicts_for(&rc)).unwrap();

            assert!(fs::symlink_metadata(&rc).unwrap().file_type().is_symlink());
            assert_eq!(fs::read_to_string(&target).unwrap(), "A=1\n");
        }

        /// `~/.bash_profile -> ~/.bashrc` (a common dotfiles layout): the two
        /// allow-listed paths are one physical file.
        fn symlinked_bash_pair(home: &TestHome, content: &str) -> (PathBuf, PathBuf) {
            let bashrc = home.path().join(".bashrc");
            fs::write(&bashrc, content).unwrap();
            let profile = home.path().join(".bash_profile");
            std::os::unix::fs::symlink(&bashrc, &profile).unwrap();
            (bashrc, profile)
        }

        fn conflict_at(conflicts: &[EnvConflict], rc: &Path, line: usize) -> EnvConflict {
            let source = format!("{}:{line}", rc.display());
            conflicts
                .iter()
                .find(|c| c.source_path == source)
                .unwrap_or_else(|| panic!("no conflict at {source}"))
                .clone()
        }

        #[test]
        #[serial]
        fn delete_through_symlinked_alias_pair_keeps_both_deletions() {
            let home = TestHome::new();
            let original =
                "# rc\nA=1\nexport ANTHROPIC_API_KEY=sk-secret\nB=2\nexport ANTHROPIC_BASE_URL=https://x\n";
            let (bashrc, profile) = symlinked_bash_pair(&home, original);

            // Frontend state (or an older checker) can list the same lines
            // under both aliases; the user picks one line under each.
            let selected = vec![
                conflict_at(&conflicts_for(&bashrc), &bashrc, 3),
                conflict_at(&conflicts_for(&profile), &profile, 5),
            ];
            let backup = delete_env_vars(selected).expect("delete");
            assert_eq!(backup.conflicts.len(), 2);

            assert!(fs::symlink_metadata(&profile)
                .unwrap()
                .file_type()
                .is_symlink());
            assert_eq!(fs::read_to_string(&bashrc).unwrap(), "# rc\nA=1\nB=2\n");

            // Restoring a backup that holds lines under both aliases brings
            // both lines back.
            restore_from_backup(backup.backup_path).unwrap();
            let restored = fs::read_to_string(&bashrc).unwrap();
            assert_eq!(
                restored,
                "# rc\nA=1\nB=2\nexport ANTHROPIC_API_KEY=sk-secret\nexport ANTHROPIC_BASE_URL=https://x\n"
            );
        }

        #[test]
        #[serial]
        fn delete_and_restore_same_line_under_both_aliases_happens_once() {
            let home = TestHome::new();
            let original = "A=1\nexport ANTHROPIC_API_KEY=sk-secret\nB=2\n";
            let (bashrc, profile) = symlinked_bash_pair(&home, original);

            // "Select all" with the line listed under both aliases.
            let mut selected = conflicts_for(&bashrc);
            selected.extend(conflicts_for(&profile));
            assert_eq!(selected.len(), 2);
            let backup = delete_env_vars(selected).expect("delete");
            assert_eq!(fs::read_to_string(&bashrc).unwrap(), "A=1\nB=2\n");

            // The line was removed once, so it is restored once.
            restore_from_backup(backup.backup_path).unwrap();
            assert_eq!(
                fs::read_to_string(&bashrc).unwrap(),
                "A=1\nB=2\nexport ANTHROPIC_API_KEY=sk-secret\n"
            );
        }

        #[test]
        #[serial]
        fn checker_lists_a_symlinked_rc_pair_once() {
            let home = TestHome::new();
            let (bashrc, _profile) =
                symlinked_bash_pair(&home, "A=1\nexport ANTHROPIC_API_KEY=sk-secret\n");

            let home_prefix = home.path().display().to_string();
            let listed: Vec<String> = crate::services::env_checker::check_env_conflicts("claude")
                .unwrap()
                .into_iter()
                .filter(|c| c.source_type == "file" && c.source_path.starts_with(&home_prefix))
                .map(|c| c.source_path)
                .collect();
            assert_eq!(listed, vec![format!("{}:2", bashrc.display())]);
        }

        #[test]
        #[serial]
        fn backups_in_same_second_do_not_collide() {
            let _home = TestHome::new();
            let dir = get_backup_dir();
            fs::create_dir_all(&dir).unwrap();

            let (first, _) = create_unique_backup_file(&dir, "20250101_000000_000").unwrap();
            let (second, _) = create_unique_backup_file(&dir, "20250101_000000_000").unwrap();
            assert_ne!(first, second);
            assert!(second
                .file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with("_1.json"));

            let a = create_backup(&[]).unwrap();
            let b = create_backup(&[]).unwrap();
            assert_ne!(a.backup_path, b.backup_path);
            assert!(Path::new(&a.backup_path).exists());
            assert!(Path::new(&b.backup_path).exists());
            assert_eq!(dir_entries(&dir).len(), 4);
        }

        #[test]
        #[serial]
        fn env_backup_dir_chmod_failure_is_fatal_only_without_config_dir_override() {
            use std::os::unix::fs::PermissionsExt;
            let home = TestHome::new();
            let rc = home.path().join(".zshrc");
            fs::write(&rc, "export ANTHROPIC_X=1\n").unwrap();
            let conflicts = conflicts_for(&rc);

            // Default config dir: the owner-only backup dir stays mandatory.
            assert!(crate::config::with_failing_dir_chmod(|| create_backup(&conflicts)).is_err());

            // A config-dir override on a file system without unix permissions:
            // the backup dir is restricted best effort.
            let override_dir = home.path().join("custom-cc-switch");
            let backup = crate::config::with_app_config_dir_override(override_dir.clone(), || {
                crate::config::with_failing_dir_chmod(|| create_backup(&conflicts))
            })
            .expect("backup under a config-dir override");

            let path = PathBuf::from(&backup.backup_path);
            assert!(path.starts_with(&override_dir));
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600,
                "the backup file is created owner-only"
            );
        }

        #[test]
        #[serial]
        fn env_backup_is_owner_only() {
            use std::os::unix::fs::PermissionsExt;
            let _home = TestHome::new();
            let dir = get_backup_dir();
            // A backups dir left behind with a permissive mode is tightened.
            fs::create_dir_all(&dir).unwrap();
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();

            let info = create_backup(&[file_conflict(
                "ANTHROPIC_API_KEY",
                "sk-secret",
                "/home/u/.zshrc:1",
                Some("export ANTHROPIC_API_KEY=sk-secret"),
            )])
            .unwrap();

            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(Path::new(&info.backup_path)), 0o600);
            assert_eq!(mode(&dir), 0o700);
        }
    }
}
