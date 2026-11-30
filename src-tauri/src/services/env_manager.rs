use super::env_checker::EnvConflict;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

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
    create_backup_in(&get_backup_dir()?, conflicts)
}

/// Write the backup into `backup_dir` (0700). The file holds secret values:
/// it is written atomically as 0600, never chmod-after, and its name carries
/// a random suffix so two runs in the same second cannot overwrite each
/// other (CCS-408).
fn create_backup_in(
    backup_dir: &std::path::Path,
    conflicts: &[EnvConflict],
) -> Result<BackupInfo, String> {
    crate::database::private_fs::create_private_dir_all(backup_dir)
        .map_err(|e| format!("创建备份目录失败: {e}"))?;

    // Generate backup file name with timestamp and a unique suffix
    let timestamp = Utc::now().format("%Y%m%d_%H%M%S").to_string();
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let backup_file = backup_dir.join(format!("env-backup-{timestamp}-{}.json", &suffix[..8]));

    // Create backup data
    let backup_info = BackupInfo {
        backup_path: backup_file.to_string_lossy().to_string(),
        timestamp: timestamp.clone(),
        conflicts: conflicts.to_vec(),
    };

    // Write backup file
    let json = serde_json::to_string_pretty(&backup_info)
        .map_err(|e| format!("序列化备份数据失败: {e}"))?;

    // The backup contains secret values: keep it private to the user.
    crate::config::atomic_write_with_mode(&backup_file, json.as_bytes(), 0o600)
        .map_err(|e| format!("写入备份文件失败: {e}"))?;

    Ok(backup_info)
}

/// Get backup directory path
fn get_backup_dir() -> Result<PathBuf, String> {
    let home = dirs::home_dir().ok_or("无法获取用户主目录")?;
    Ok(home.join(".cc-switch").join("backups"))
}

/// Delete a single environment variable
#[cfg(target_os = "windows")]
fn delete_single_env(conflict: &EnvConflict) -> Result<(), String> {
    validate_var_name(&conflict.var_name)?;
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
            let (file_path, line_no) = parse_file_source(&conflict.source_path)?;
            validate_var_name(&conflict.var_name)?;

            let content = fs::read_to_string(&file_path)
                .map_err(|e| format!("读取文件失败 {file_path}: {e}"))?;
            let new_content = remove_assignment_line(&content, line_no, &conflict.var_name)?;

            crate::config::atomic_write(std::path::Path::new(&file_path), new_content.as_bytes())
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

/// Parses a `path:line` source and verifies the path is one of the shell
/// configuration files the conflict checker scans. This prevents the IPC
/// command from being used to rewrite arbitrary files.
#[cfg(not(target_os = "windows"))]
fn parse_file_source(source_path: &str) -> Result<(String, Option<usize>), String> {
    let (path, line) = match source_path.rsplit_once(':') {
        Some((p, l)) if l.chars().all(|c| c.is_ascii_digit()) && !l.is_empty() => {
            (p.to_string(), l.parse::<usize>().ok())
        }
        _ => (source_path.to_string(), None),
    };
    let allowed = super::env_checker::shell_config_files();
    if !allowed.iter().any(|candidate| candidate == &path) {
        return Err(format!("不允许修改该文件: {path}"));
    }
    Ok((path, line))
}

fn validate_var_name(name: &str) -> Result<(), String> {
    let valid = !name.is_empty()
        && name.len() <= 256
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if valid {
        Ok(())
    } else {
        Err(format!("无效的环境变量名: {name}"))
    }
}

/// Returns the name assigned by a shell line (`export NAME=..` or `NAME=..`).
#[cfg(not(target_os = "windows"))]
fn assigned_var_name(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    if trimmed.starts_with('#') {
        return None;
    }
    let export_line = trimmed.strip_prefix("export ").unwrap_or(trimmed);
    export_line.find('=').map(|eq| export_line[..eq].trim())
}

/// Removes exactly the detected assignment line (1-based `line_no`). If the
/// file changed since detection and that line no longer assigns the variable,
/// nothing is removed and an error is returned. Line endings are preserved.
#[cfg(not(target_os = "windows"))]
fn remove_assignment_line(
    content: &str,
    line_no: Option<usize>,
    var_name: &str,
) -> Result<String, String> {
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let index = match line_no {
        Some(n)
            if n >= 1 && n <= lines.len() && assigned_var_name(lines[n - 1]) == Some(var_name) =>
        {
            n - 1
        }
        Some(_) => {
            return Err(format!(
                "文件内容已变化，第 {} 行不再设置 {var_name}，请重新检测",
                line_no.unwrap_or(0)
            ))
        }
        None => lines
            .iter()
            .position(|l| assigned_var_name(l) == Some(var_name))
            .ok_or_else(|| format!("未找到 {var_name} 的定义"))?,
    };
    let mut out = String::with_capacity(content.len());
    for (i, line) in lines.iter().enumerate() {
        if i != index {
            out.push_str(line);
        }
    }
    Ok(out)
}

/// Quotes a value for a POSIX shell assignment.
#[cfg(not(target_os = "windows"))]
fn shell_quote_value(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// Restore environment variables from backup
pub fn restore_from_backup(backup_path: String) -> Result<(), String> {
    // Only backups created by cc-switch may be restored.
    let backup_dir = get_backup_dir()?;
    let canonical = std::path::Path::new(&backup_path)
        .canonicalize()
        .map_err(|e| format!("读取备份文件失败: {e}"))?;
    let canonical_dir = backup_dir.canonicalize().unwrap_or(backup_dir);
    let file_name_ok = canonical
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.starts_with("env-backup-") && n.ends_with(".json"))
        .unwrap_or(false);
    if !canonical.starts_with(&canonical_dir) || !file_name_ok {
        return Err("备份文件路径无效".to_string());
    }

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
    validate_var_name(&conflict.var_name)?;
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
            let (file_path, _) = parse_file_source(&conflict.source_path)?;
            validate_var_name(&conflict.var_name)?;

            let mut content = fs::read_to_string(&file_path).unwrap_or_default();
            if !content.is_empty() && !content.ends_with('\n') {
                content.push('\n');
            }
            content.push_str(&format!(
                "export {}={}\n",
                conflict.var_name,
                shell_quote_value(&conflict.var_value)
            ));

            crate::config::atomic_write(std::path::Path::new(&file_path), content.as_bytes())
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
    fn test_backup_dir_creation() {
        let backup_dir = get_backup_dir();
        assert!(backup_dir.is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn env_backup_is_private_and_never_overwritten() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("backups");
        let a = create_backup_in(&dir, &[]).unwrap();
        let b = create_backup_in(&dir, &[]).unwrap();
        assert_ne!(
            a.backup_path, b.backup_path,
            "same-second runs must not collide"
        );
        for path in [&a.backup_path, &b.backup_path] {
            let mode = fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let dir_mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
    }

    #[test]
    fn rejects_invalid_var_names() {
        assert!(validate_var_name("ANTHROPIC_API_KEY").is_ok());
        for bad in ["", "1ABC", "A B", "A=B", "A;rm", "$(x)"] {
            assert!(validate_var_name(bad).is_err(), "{bad}");
        }
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn rejects_files_outside_allowlist() {
        assert!(parse_file_source("/etc/passwd:1").is_err());
        assert!(parse_file_source("/home/x/project/.env:3").is_err());
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
        let (p, l) = parse_file_source(&format!("{home}/.zshrc:12")).unwrap();
        assert_eq!(p, format!("{home}/.zshrc"));
        assert_eq!(l, Some(12));
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn removes_only_the_detected_line() {
        let content = "export FOO=1\nexport BAR=2\nexport FOO=3\n";
        let out = remove_assignment_line(content, Some(3), "FOO").unwrap();
        assert_eq!(out, "export FOO=1\nexport BAR=2\n");
        // stale line number → refuse
        assert!(remove_assignment_line(content, Some(2), "FOO").is_err());
        // trailing newline and other lines preserved
        let out = remove_assignment_line("a\nFOO=x\nb", Some(2), "FOO").unwrap();
        assert_eq!(out, "a\nb");
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn restored_value_is_quoted_and_sourceable() {
        let v = "it's a $(dangerous) `value` with spaces";
        let line = format!("export X={}", shell_quote_value(v));
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("{line}; printf %s \"$X\""))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), v);
    }
}
