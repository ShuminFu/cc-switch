use super::env_checker::EnvConflict;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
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
    /// Exact rc-file line replacements made by the deletion (Unix).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_edits: Vec<EnvFileEdit>,
    /// Full pre-edit copies of every rc file that was changed (Unix).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_snapshots: Vec<EnvFileSnapshot>,
}

/// One rc-file line that was replaced by a no-op marker.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EnvFileEdit {
    /// The rc file as scanned (one of `shell_config_files()`).
    pub path: String,
    /// 1-based line number.
    pub line_number: usize,
    pub var_name: String,
    /// The original line text, without its line ending.
    pub original_line: String,
    /// The marker line that replaced it, without its line ending.
    pub replacement_line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvFileSnapshot {
    pub path: String,
    pub content: String,
}

/// Delete environment variables with automatic backup
#[cfg(target_os = "windows")]
pub fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, String> {
    // Step 1: Create backup
    let backup_info = create_backup(&conflicts, Vec::new(), Vec::new())?;

    // Step 2: Delete variables
    for conflict in &conflicts {
        match delete_single_env(conflict) {
            Ok(_) => {}
            Err(e) => {
                // If deletion fails, we keep the backup but return error
                return Err(format!(
                    "删除环境变量失败: {}. 备份已保存到: {}",
                    e, backup_info.backup_path
                ));
            }
        }
    }

    Ok(backup_info)
}

/// Delete environment variables with automatic backup.
///
/// Rc-file conflicts are edited line-precisely: every selected line is re-checked
/// against the file on disk and replaced by a `:` no-op marker (keeping if/then and
/// function bodies valid). Nothing is written unless every selected line still
/// matches; the backup (including full pre-edit copies) is written before any rc
/// file, and each rc file is replaced atomically.
#[cfg(not(target_os = "windows"))]
pub fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, String> {
    let mut targets: Vec<(String, usize, String)> = Vec::new();
    for conflict in &conflicts {
        match conflict.source_type.as_str() {
            "file" => {
                let (path, line_number) = parse_rc_source_path(&conflict.source_path)?;
                let target = (path, line_number, conflict.var_name.clone());
                if !targets.contains(&target) {
                    targets.push(target);
                }
            }
            // On Unix we can't delete the parent process environment
            "system" => {}
            other => return Err(format!("未知的环境变量来源类型: {other}")),
        }
    }

    let plans = plan_rc_deletions(&targets)?;
    let (edits, snapshots): (Vec<_>, Vec<_>) = plans
        .iter()
        .map(|plan| {
            (
                plan.edits.clone(),
                EnvFileSnapshot {
                    path: plan.path.clone(),
                    content: plan.original_content.clone(),
                },
            )
        })
        .unzip();
    let backup_info = create_backup(&conflicts, edits.concat(), snapshots)?;

    for plan in &plans {
        write_rc_atomically(&plan.resolved_path, plan.new_content.as_bytes()).map_err(|e| {
            format!(
                "删除环境变量失败: {e}. 备份已保存到: {}",
                backup_info.backup_path
            )
        })?;
    }

    Ok(backup_info)
}

/// Marker that replaces a deleted assignment. `:` is a no-op builtin in sh/bash/zsh,
/// so the surrounding block stays syntactically valid.
#[cfg(not(target_os = "windows"))]
fn removal_marker(indent: &str, var_name: &str) -> String {
    format!("{indent}: # removed by CC Switch ({var_name})")
}

/// Split `path:line` (the path may itself contain ':') and require that the path is
/// one of the scanned rc files.
#[cfg(not(target_os = "windows"))]
fn parse_rc_source_path(source_path: &str) -> Result<(String, usize), String> {
    let (path, line) = source_path
        .rsplit_once(':')
        .ok_or_else(|| "无效的文件路径格式".to_string())?;
    let line_number: usize = line
        .parse()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| "无效的行号".to_string())?;
    ensure_scanned_rc_file(path)?;
    Ok((path.to_string(), line_number))
}

#[cfg(not(target_os = "windows"))]
fn ensure_scanned_rc_file(path: &str) -> Result<(), String> {
    if super::env_checker::shell_config_files()
        .iter()
        .any(|p| p == path)
    {
        Ok(())
    } else {
        Err(format!("拒绝修改未被扫描的文件: {path}"))
    }
}

#[cfg(not(target_os = "windows"))]
struct RcFilePlan {
    path: String,
    resolved_path: PathBuf,
    original_content: String,
    new_content: String,
    edits: Vec<EnvFileEdit>,
}

/// Split into (body, line ending) pairs; joining them reproduces `content` exactly.
#[cfg(not(target_os = "windows"))]
fn split_lines_keep_endings(content: &str) -> Vec<(&str, &str)> {
    content
        .split_inclusive('\n')
        .map(|chunk| {
            let body_len = chunk
                .strip_suffix("\r\n")
                .or_else(|| chunk.strip_suffix('\n'))
                .map_or(chunk.len(), str::len);
            chunk.split_at(body_len)
        })
        .collect()
}

#[cfg(not(target_os = "windows"))]
fn plan_rc_deletions(targets: &[(String, usize, String)]) -> Result<Vec<RcFilePlan>, String> {
    let mut plans: Vec<RcFilePlan> = Vec::new();
    for (path, _, _) in targets {
        if plans.iter().any(|plan| &plan.path == path) {
            continue;
        }
        // 解析 symlink（dotfile 管理器），写入真实文件而不是替换链接本身
        let resolved_path =
            fs::canonicalize(path).map_err(|e| format!("读取文件失败 {path}: {e}"))?;
        let original_content =
            fs::read_to_string(&resolved_path).map_err(|e| format!("读取文件失败 {path}: {e}"))?;

        let mut lines: Vec<(String, &str)> = split_lines_keep_endings(&original_content)
            .into_iter()
            .map(|(body, ending)| (body.to_string(), ending))
            .collect();
        let mut edits = Vec::new();
        for (_, line_number, var_name) in targets.iter().filter(|(p, _, _)| p == path) {
            let stale = || format!("{path}:{line_number} 已不再设置 {var_name}，请重新检测后再试");
            let (body, _) = lines.get_mut(line_number - 1).ok_or_else(stale)?;
            let assigned = super::env_checker::parse_shell_assignment(body).map(|a| a.name);
            if assigned != Some(var_name.as_str()) {
                return Err(stale());
            }
            let indent_len = body.len() - body.trim_start().len();
            let replacement_line = removal_marker(&body[..indent_len], var_name);
            edits.push(EnvFileEdit {
                path: path.clone(),
                line_number: *line_number,
                var_name: var_name.clone(),
                original_line: std::mem::replace(body, replacement_line.clone()),
                replacement_line,
            });
        }

        let new_content = lines
            .iter()
            .map(|(body, ending)| format!("{body}{ending}"))
            .collect();
        plans.push(RcFilePlan {
            path: path.clone(),
            resolved_path,
            original_content: original_content.clone(),
            new_content,
            edits,
        });
    }
    Ok(plans)
}

/// Replace `path` through a temp file in the same directory: write, fsync, copy the
/// original permissions, then rename over it, so a crash never leaves a truncated file.
#[cfg(not(target_os = "windows"))]
fn write_rc_atomically(path: &Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let dir = path
        .parent()
        .ok_or_else(|| format!("无效的文件路径: {}", path.display()))?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let io_err = |e: std::io::Error| format!("写入文件失败 {}: {e}", path.display());

    let mut tmp = tempfile::Builder::new()
        .prefix(&format!(".{file_name}.cc-switch-"))
        .tempfile_in(dir)
        .map_err(io_err)?;
    tmp.write_all(data).map_err(io_err)?;
    tmp.as_file().sync_all().map_err(io_err)?;
    if let Ok(meta) = fs::metadata(path) {
        fs::set_permissions(tmp.path(), meta.permissions()).map_err(io_err)?;
    }
    tmp.persist(path).map_err(|e| io_err(e.error))?;
    if let Ok(dir_handle) = fs::File::open(dir) {
        let _ = dir_handle.sync_all();
    }
    Ok(())
}

/// Create backup file before deletion
fn create_backup(
    conflicts: &[EnvConflict],
    file_edits: Vec<EnvFileEdit>,
    file_snapshots: Vec<EnvFileSnapshot>,
) -> Result<BackupInfo, String> {
    // Get backup directory
    let backup_dir = get_backup_dir()?;
    fs::create_dir_all(&backup_dir).map_err(|e| format!("创建备份目录失败: {e}"))?;

    // Generate backup file name with timestamp (never overwrite an earlier backup)
    let timestamp = Utc::now().format("%Y%m%d_%H%M%S").to_string();
    let mut backup_file = backup_dir.join(format!("env-backup-{timestamp}.json"));
    let mut counter = 1;
    while backup_file.exists() {
        backup_file = backup_dir.join(format!("env-backup-{timestamp}_{counter}.json"));
        counter += 1;
    }

    // Create backup data
    let backup_info = BackupInfo {
        backup_path: backup_file.to_string_lossy().to_string(),
        timestamp: timestamp.clone(),
        conflicts: conflicts.to_vec(),
        file_edits,
        file_snapshots,
    };

    // Write backup file
    let json = serde_json::to_string_pretty(&backup_info)
        .map_err(|e| format!("序列化备份数据失败: {e}"))?;

    fs::write(&backup_file, json).map_err(|e| format!("写入备份文件失败: {e}"))?;
    // 备份含密钥与 rc 文件全文：仅当前用户可读
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&backup_file, fs::Permissions::from_mode(0o600));
    }

    Ok(backup_info)
}

/// Get backup directory path
fn get_backup_dir() -> Result<PathBuf, String> {
    let home = crate::config::get_home_dir();
    Ok(home.join(".cc-switch").join("backups"))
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
    // 只接受本应用备份目录中的 env 备份文件
    let backup_dir = get_backup_dir()?;
    let requested = Path::new(&backup_path);
    let is_env_backup = requested.parent() == Some(backup_dir.as_path())
        && requested
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("env-backup-") && n.ends_with(".json"));
    if !is_env_backup {
        return Err(format!("无效的备份文件路径: {backup_path}"));
    }

    // Read backup file
    let content = fs::read_to_string(&backup_path).map_err(|e| format!("读取备份文件失败: {e}"))?;

    let backup_info: BackupInfo =
        serde_json::from_str(&content).map_err(|e| format!("解析备份文件失败: {e}"))?;

    #[cfg(not(target_os = "windows"))]
    if !backup_info.file_edits.is_empty() {
        restore_rc_edits(&backup_info.file_edits)?;
    }

    // Restore each variable
    for conflict in &backup_info.conflicts {
        #[cfg(not(target_os = "windows"))]
        if conflict.source_type == "file" && !backup_info.file_edits.is_empty() {
            continue; // 已通过 file_edits 精确恢复
        }
        restore_single_env(conflict)?;
    }

    Ok(())
}

/// Swap each removal marker back to its original line verbatim. All edits are
/// validated before any file is written.
#[cfg(not(target_os = "windows"))]
fn restore_rc_edits(edits: &[EnvFileEdit]) -> Result<(), String> {
    let mut paths: Vec<&str> = Vec::new();
    for edit in edits {
        ensure_scanned_rc_file(&edit.path)?;
        if !paths.contains(&edit.path.as_str()) {
            paths.push(&edit.path);
        }
    }

    let mut writes = Vec::new();
    for path in paths {
        let resolved = fs::canonicalize(path).map_err(|e| format!("读取文件失败 {path}: {e}"))?;
        let content =
            fs::read_to_string(&resolved).map_err(|e| format!("读取文件失败 {path}: {e}"))?;
        let mut lines: Vec<(String, &str)> = split_lines_keep_endings(&content)
            .into_iter()
            .map(|(body, ending)| (body.to_string(), ending))
            .collect();

        for edit in edits.iter().filter(|e| e.path == path) {
            let at_recorded = lines
                .get(edit.line_number - 1)
                .is_some_and(|(body, _)| *body == edit.replacement_line);
            let index = if at_recorded {
                edit.line_number - 1
            } else {
                // 文件在别处被编辑过：按唯一的标记行定位
                let mut matches = lines
                    .iter()
                    .enumerate()
                    .filter(|(_, (body, _))| *body == edit.replacement_line)
                    .map(|(i, _)| i);
                match (matches.next(), matches.next()) {
                    (Some(i), None) => i,
                    _ => {
                        return Err(format!(
                            "无法恢复 {}：{}:{} 处的删除标记已被修改",
                            edit.var_name, path, edit.line_number
                        ))
                    }
                }
            };
            lines[index].0 = edit.original_line.clone();
        }

        let new_content: String = lines
            .iter()
            .map(|(body, ending)| format!("{body}{ending}"))
            .collect();
        writes.push((resolved, new_content));
    }

    for (path, content) in writes {
        write_rc_atomically(&path, content.as_bytes())?;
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

#[cfg(not(target_os = "windows"))]
fn restore_single_env(conflict: &EnvConflict) -> Result<(), String> {
    match conflict.source_type.as_str() {
        // 旧版备份（没有 file_edits）：追加一行带引号的 export
        "file" => {
            let (file_path, _) = parse_rc_source_path(&conflict.source_path)?;
            let resolved = fs::canonicalize(&file_path)
                .map_err(|e| format!("读取文件失败 {file_path}: {e}"))?;
            let mut content = fs::read_to_string(&resolved)
                .map_err(|e| format!("读取文件失败 {file_path}: {e}"))?;
            if !content.is_empty() && !content.ends_with('\n') {
                content.push('\n');
            }
            let quoted = conflict.var_value.replace('\'', r"'\''");
            content.push_str(&format!("export {}='{}'\n", conflict.var_name, quoted));
            write_rc_atomically(&resolved, content.as_bytes())
        }
        // Unix 上删除时未改动进程环境，无需恢复
        "system" => Ok(()),
        _ => Err(format!(
            "无法恢复类型为 {} 的环境变量",
            conflict.source_type
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_backup_dir_creation() {
        let backup_dir = get_backup_dir();
        assert!(backup_dir.is_ok());
    }

    #[cfg(not(target_os = "windows"))]
    mod unix_rc {
        use super::super::*;
        use crate::test_support::TestHome;
        use serial_test::serial;

        fn file_conflict(path: &Path, line: usize, name: &str) -> EnvConflict {
            EnvConflict {
                var_name: name.to_string(),
                var_value: "ignored".to_string(),
                source_type: "file".to_string(),
                source_path: format!("{}:{line}", path.display()),
            }
        }

        const IF_BLOCK: &str = "# keys\nif [ -f ~/.keys ]; then\n  export ANTHROPIC_API_KEY=$(cat ~/.keys)\nfi\nexport PATH=\"$HOME/bin:$PATH\"\n";

        #[test]
        #[serial]
        fn deleting_inside_if_block_keeps_syntax_and_other_bytes() {
            let home = TestHome::new();
            let rc = home.path().join(".bashrc");
            fs::write(&rc, IF_BLOCK).unwrap();

            let info = delete_env_vars(vec![file_conflict(&rc, 3, "ANTHROPIC_API_KEY")]).unwrap();

            let after = fs::read_to_string(&rc).unwrap();
            let before_lines: Vec<&str> = IF_BLOCK.split('\n').collect();
            let after_lines: Vec<&str> = after.split('\n').collect();
            assert_eq!(before_lines.len(), after_lines.len());
            for (i, (b, a)) in before_lines.iter().zip(&after_lines).enumerate() {
                if i == 2 {
                    assert_eq!(*a, "  : # removed by CC Switch (ANTHROPIC_API_KEY)");
                } else {
                    assert_eq!(b, a, "line {} changed", i + 1);
                }
            }
            assert!(after.ends_with('\n'));

            let status = std::process::Command::new("bash")
                .arg("-n")
                .arg(&rc)
                .status();
            if let Ok(status) = status {
                assert!(status.success(), "bash -n failed:\n{after}");
            }

            assert_eq!(info.file_snapshots.len(), 1);
            assert_eq!(info.file_snapshots[0].content, IF_BLOCK);
            assert_eq!(
                info.file_edits[0].original_line,
                "  export ANTHROPIC_API_KEY=$(cat ~/.keys)"
            );
        }

        #[test]
        #[serial]
        fn only_the_selected_line_is_removed_and_restore_is_byte_exact() {
            let home = TestHome::new();
            let rc = home.path().join(".zshrc");
            let mut original = String::new();
            for i in 1..=45 {
                match i {
                    10 => original.push_str("export OPENAI_API_KEY=\"first\" # work\r\n"),
                    42 => original.push_str("export OPENAI_API_KEY=second\n"),
                    _ => original.push_str(&format!("echo line {i}\n")),
                }
            }
            fs::write(&rc, &original).unwrap();

            let info = delete_env_vars(vec![file_conflict(&rc, 10, "OPENAI_API_KEY")]).unwrap();
            let after = fs::read_to_string(&rc).unwrap();
            assert!(after.contains("export OPENAI_API_KEY=second\n"));
            assert!(after.contains(": # removed by CC Switch (OPENAI_API_KEY)\r\n"));
            assert_eq!(after.lines().count(), 45);
            assert_eq!(info.file_edits.len(), 1);

            restore_from_backup(info.backup_path.clone()).unwrap();
            assert_eq!(fs::read_to_string(&rc).unwrap(), original);
        }

        #[test]
        #[serial]
        fn restore_finds_marker_after_lines_shift() {
            let home = TestHome::new();
            let rc = home.path().join(".profile");
            let original = "a\nexport GEMINI_API_KEY=x\nb";
            fs::write(&rc, original).unwrap();
            let info = delete_env_vars(vec![file_conflict(&rc, 2, "GEMINI_API_KEY")]).unwrap();
            let edited = fs::read_to_string(&rc).unwrap();
            assert!(!edited.ends_with('\n'), "no newline was added");
            fs::write(&rc, format!("# prepended\n{edited}")).unwrap();

            restore_from_backup(info.backup_path).unwrap();
            assert_eq!(
                fs::read_to_string(&rc).unwrap(),
                format!("# prepended\n{original}")
            );
        }

        #[test]
        #[serial]
        fn rejects_unscanned_paths_and_stale_lines_without_writing() {
            let home = TestHome::new();
            let rc = home.path().join(".bashrc");
            fs::write(&rc, IF_BLOCK).unwrap();
            let outside = home.path().join("not-an-rc");
            fs::write(&outside, "export ANTHROPIC_API_KEY=x\n").unwrap();

            let err =
                delete_env_vars(vec![file_conflict(&outside, 1, "ANTHROPIC_API_KEY")]).unwrap_err();
            assert!(err.contains("未被扫描"), "{err}");
            assert_eq!(
                fs::read_to_string(&outside).unwrap(),
                "export ANTHROPIC_API_KEY=x\n"
            );

            // 行号与变量名不匹配（文件已变化或前端伪造）：拒绝且不写入任何文件
            for conflict in [
                file_conflict(&rc, 2, "ANTHROPIC_API_KEY"),
                file_conflict(&rc, 3, "OPENAI_API_KEY"),
                file_conflict(&rc, 99, "ANTHROPIC_API_KEY"),
            ] {
                let err =
                    delete_env_vars(vec![file_conflict(&rc, 3, "ANTHROPIC_API_KEY"), conflict])
                        .unwrap_err();
                assert!(err.contains("请重新检测"), "{err}");
            }
            assert_eq!(fs::read_to_string(&rc).unwrap(), IF_BLOCK);
            assert!(
                !get_backup_dir().unwrap().exists()
                    || fs::read_dir(get_backup_dir().unwrap()).unwrap().count() == 0,
                "no backup for a rejected request"
            );

            let backup_elsewhere = home.path().join("env-backup-x.json");
            fs::write(&backup_elsewhere, "{}").unwrap();
            assert!(restore_from_backup(backup_elsewhere.display().to_string()).is_err());
        }

        #[test]
        #[serial]
        fn symlinked_rc_is_edited_through_the_link_and_keeps_permissions() {
            use std::os::unix::fs::PermissionsExt;
            let home = TestHome::new();
            let dotfiles = home.path().join("dotfiles");
            fs::create_dir_all(&dotfiles).unwrap();
            let target = dotfiles.join("zshrc");
            fs::write(&target, "export ANTHROPIC_BASE_URL=x\n").unwrap();
            fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).unwrap();
            let link = home.path().join(".zshrc");
            std::os::unix::fs::symlink(&target, &link).unwrap();

            delete_env_vars(vec![file_conflict(&link, 1, "ANTHROPIC_BASE_URL")]).unwrap();

            assert!(fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink());
            assert_eq!(
                fs::read_to_string(&target).unwrap(),
                ": # removed by CC Switch (ANTHROPIC_BASE_URL)\n"
            );
            let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o640);
            let leftovers: Vec<_> = fs::read_dir(&dotfiles).unwrap().collect();
            assert_eq!(leftovers.len(), 1, "temp file left behind");
        }
    }
}
