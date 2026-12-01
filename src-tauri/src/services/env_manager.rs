use super::env_checker::EnvConflict;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[cfg(target_os = "windows")]
use winreg::enums::*;
#[cfg(target_os = "windows")]
use winreg::RegKey;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub backup_path: String,
    pub timestamp: String,
    pub conflicts: Vec<EnvConflict>,
}

/// Delete environment variables with automatic backup
pub fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, String> {
    // Step 1: Create backup
    let backup_info = create_backup(&conflicts)?;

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

/// Create backup file before deletion
fn create_backup(conflicts: &[EnvConflict]) -> Result<BackupInfo, String> {
    // Get backup directory
    let backup_dir = get_backup_dir()?;
    fs::create_dir_all(&backup_dir).map_err(|e| format!("创建备份目录失败: {e}"))?;

    // Generate backup file name with timestamp
    let timestamp = Utc::now().format("%Y%m%d_%H%M%S").to_string();
    let backup_file = backup_dir.join(format!("env-backup-{timestamp}.json"));

    // Create backup data
    let backup_info = BackupInfo {
        backup_path: backup_file.to_string_lossy().to_string(),
        timestamp: timestamp.clone(),
        conflicts: conflicts.to_vec(),
    };

    // Write backup file
    let json = serde_json::to_string_pretty(&backup_info)
        .map_err(|e| format!("序列化备份数据失败: {e}"))?;

    crate::config::atomic_write(&backup_file, json.as_bytes())
        .map_err(|e| format!("写入备份文件失败: {e}"))?;
    prune_env_backups(
        &backup_dir,
        crate::settings::effective_backup_retain_count(),
    );

    Ok(backup_info)
}

/// Keep only the newest `retain` env backups (FIX-04).
fn prune_env_backups(dir: &std::path::Path, retain: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut backups: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("env-backup-") && n.ends_with(".json"))
        })
        .collect();
    if backups.len() <= retain {
        return;
    }
    // Names embed a sortable timestamp.
    backups.sort();
    let excess = backups.len() - retain;
    for old in backups.into_iter().take(excess) {
        let _ = fs::remove_file(old);
    }
}

/// Get backup directory path
fn get_backup_dir() -> Result<PathBuf, String> {
    Ok(crate::config::cc_switch_data_dir().join("backups"))
}

/// Split `"path:line"` into the file path and optional 1-based line number.
/// Uses the LAST colon so paths that themselves contain ':' still work.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn parse_source_path(source_path: &str) -> (&str, Option<usize>) {
    match source_path.rsplit_once(':') {
        Some((path, line)) if !path.is_empty() => match line.trim().parse::<usize>() {
            Ok(n) => (path, Some(n)),
            Err(_) => (source_path, None),
        },
        _ => (source_path, None),
    }
}

/// Whether a shell rc line assigns `var_name`.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn line_sets_var(line: &str, var_name: &str) -> bool {
    let trimmed = line.trim();
    let export_line = trimmed.strip_prefix("export ").unwrap_or(trimmed);
    export_line
        .find('=')
        .map(|eq| export_line[..eq].trim() == var_name)
        .unwrap_or(false)
}

/// Quote a value for POSIX shells.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Remove the assignment of `var_name` from rc file `content`.
///
/// When the reported line number still holds that assignment only that line
/// is removed; otherwise (file changed since the scan) every assignment of
/// the variable is removed, matching the previous behaviour.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn remove_var_from_content(content: &str, var_name: &str, line: Option<usize>) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let target = line
        .and_then(|n| n.checked_sub(1))
        .filter(|idx| lines.get(*idx).is_some_and(|l| line_sets_var(l, var_name)));
    let kept: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(idx, l)| match target {
            Some(t) => *idx != t,
            None => !line_sets_var(l, var_name),
        })
        .map(|(_, l)| *l)
        .collect();
    let mut out = kept.join("\n");
    if content.ends_with('\n') {
        out.push('\n');
    }
    out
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

#[cfg(not(target_os = "windows"))]
fn delete_single_env(conflict: &EnvConflict) -> Result<(), String> {
    match conflict.source_type.as_str() {
        "file" => {
            let (file_path, line) = parse_source_path(&conflict.source_path);
            let content = fs::read_to_string(file_path)
                .map_err(|e| format!("读取文件失败 {file_path}: {e}"))?;
            let new_content = remove_var_from_content(&content, &conflict.var_name, line);
            crate::config::atomic_write(std::path::Path::new(file_path), new_content.as_bytes())
                .map_err(|e| format!("写入文件失败 {file_path}: {e}"))?;
            Ok(())
        }
        "system" => {
            // On Unix, we can't directly delete process environment variables
            Ok(())
        }
        _ => Err(format!("未知的环境变量来源类型: {}", conflict.source_type)),
    }
}

/// Restore environment variables from backup
pub fn restore_from_backup(backup_path: String) -> Result<(), String> {
    // Read backup file
    let content = fs::read_to_string(&backup_path).map_err(|e| format!("读取备份文件失败: {e}"))?;

    let backup_info: BackupInfo =
        serde_json::from_str(&content).map_err(|e| format!("解析备份文件失败: {e}"))?;

    // Restore each variable
    for conflict in &backup_info.conflicts {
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

#[cfg(not(target_os = "windows"))]
fn restore_single_env(conflict: &EnvConflict) -> Result<(), String> {
    match conflict.source_type.as_str() {
        "file" => {
            let (file_path, _) = parse_source_path(&conflict.source_path);
            let mut content = fs::read_to_string(file_path)
                .map_err(|e| format!("读取文件失败 {file_path}: {e}"))?;
            if !content.is_empty() && !content.ends_with('\n') {
                content.push('\n');
            }
            content.push_str(&format!(
                "export {}={}\n",
                conflict.var_name,
                shell_quote(&conflict.var_value)
            ));
            crate::config::atomic_write(std::path::Path::new(file_path), content.as_bytes())
                .map_err(|e| format!("写入文件失败 {file_path}: {e}"))?;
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

    #[test]
    fn parse_source_path_uses_last_colon() {
        assert_eq!(
            parse_source_path("/home/u/.zshrc:12"),
            ("/home/u/.zshrc", Some(12))
        );
        assert_eq!(
            parse_source_path("C:\\Users\\u\\rc:3"),
            ("C:\\Users\\u\\rc", Some(3))
        );
        assert_eq!(parse_source_path("/odd:name/rc"), ("/odd:name/rc", None));
    }

    #[test]
    fn removes_only_reported_line() {
        let content = "export A=1\nexport B=2\nexport A=3\n";
        assert_eq!(
            remove_var_from_content(content, "A", Some(3)),
            "export A=1\nexport B=2\n"
        );
        // Stale line number: fall back to removing every assignment.
        assert_eq!(
            remove_var_from_content(content, "A", Some(2)),
            "export B=2\n"
        );
    }

    #[test]
    fn shell_quote_handles_special_characters() {
        assert_eq!(shell_quote("a b$c"), "'a b$c'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }

    #[test]
    fn prune_keeps_newest_backups() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..5 {
            fs::write(
                dir.path()
                    .join(format!("env-backup-2026010{i}_000000.json")),
                "{}",
            )
            .unwrap();
        }
        prune_env_backups(dir.path(), 2);
        let mut left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        left.sort();
        assert_eq!(
            left,
            vec![
                "env-backup-20260103_000000.json",
                "env-backup-20260104_000000.json"
            ]
        );
    }

    #[test]
    fn test_backup_dir_creation() {
        let backup_dir = get_backup_dir();
        assert!(backup_dir.is_ok());
    }
}
