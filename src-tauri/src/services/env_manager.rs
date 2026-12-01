use super::env_checker::EnvConflict;
use crate::services::error::{EnvError, EnvErrorKind};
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
pub fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, EnvError> {
    // Step 1: Create backup
    let backup_info = create_backup(&conflicts)?;

    // Step 2: Delete variables
    for conflict in &conflicts {
        match delete_single_env(conflict) {
            Ok(_) => {}
            Err(e) => {
                // If deletion fails, we keep the backup but return error
                return Err(crate::domain_err!(
                    EnvErrorKind::File,
                    "env.deleteFailed",
                    e,
                    backup_path = backup_info.backup_path
                ));
            }
        }
    }

    Ok(backup_info)
}

/// Create backup file before deletion
fn create_backup(conflicts: &[EnvConflict]) -> Result<BackupInfo, EnvError> {
    // Get backup directory
    let backup_dir = get_backup_dir()?;
    fs::create_dir_all(&backup_dir)
        .map_err(|e| crate::domain_err!(EnvErrorKind::Backup, "env.createBackupDirFailed", e))?;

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
        .map_err(|e| crate::domain_err!(EnvErrorKind::Backup, "env.serializeBackupFailed", e))?;

    crate::config::atomic_write(&backup_file, json.as_bytes())
        .map_err(|e| crate::domain_err!(EnvErrorKind::Backup, "env.writeBackupFailed", e))?;

    Ok(backup_info)
}

/// Get backup directory path
fn get_backup_dir() -> Result<PathBuf, EnvError> {
    let home = dirs::home_dir()
        .ok_or_else(|| crate::domain_err!(EnvErrorKind::Backup, "common.homeDirUnavailable"))?;
    Ok(home.join(".cc-switch").join("backups"))
}

/// Delete a single environment variable
#[cfg(target_os = "windows")]
fn delete_single_env(conflict: &EnvConflict) -> Result<(), EnvError> {
    match conflict.source_type.as_str() {
        "system" => {
            if conflict.source_path.contains("HKEY_CURRENT_USER") {
                let hkcu = RegKey::predef(HKEY_CURRENT_USER)
                    .open_subkey_with_flags("Environment", KEY_ALL_ACCESS)
                    .map_err(|e| {
                        crate::domain_err!(EnvErrorKind::Registry, "env.openRegistryFailed", e)
                    })?;

                hkcu.delete_value(&conflict.var_name).map_err(|e| {
                    crate::domain_err!(EnvErrorKind::Registry, "env.deleteRegistryValueFailed", e)
                })?;
            } else if conflict.source_path.contains("HKEY_LOCAL_MACHINE") {
                let hklm = RegKey::predef(HKEY_LOCAL_MACHINE)
                    .open_subkey_with_flags(
                        "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment",
                        KEY_ALL_ACCESS,
                    )
                    .map_err(|e| {
                        crate::domain_err!(
                            EnvErrorKind::Registry,
                            "env.openSystemRegistryFailed",
                            e
                        )
                    })?;

                hklm.delete_value(&conflict.var_name).map_err(|e| {
                    crate::domain_err!(
                        EnvErrorKind::Registry,
                        "env.deleteSystemRegistryValueFailed",
                        e
                    )
                })?;
            }
            Ok(())
        }
        "file" => Err(crate::domain_err!(
            EnvErrorKind::InvalidInput,
            "env.fileSourceOnWindows"
        )),
        _ => Err(crate::domain_err!(
            EnvErrorKind::InvalidInput,
            "env.unknownSourceType",
            source_type = conflict.source_type
        )),
    }
}

#[cfg(not(target_os = "windows"))]
fn delete_single_env(conflict: &EnvConflict) -> Result<(), EnvError> {
    match conflict.source_type.as_str() {
        "file" => {
            // Parse file path and line number from source_path (format: "path:line")
            let parts: Vec<&str> = conflict.source_path.split(':').collect();
            if parts.len() < 2 {
                return Err(crate::domain_err!(
                    EnvErrorKind::InvalidInput,
                    "env.invalidFilePath"
                ));
            }

            let file_path = parts[0];

            // Read file content
            let content = fs::read_to_string(file_path).map_err(|e| {
                crate::domain_err!(EnvErrorKind::File, "env.readFileFailed", file_path, e)
            })?;

            // Filter out the line containing the environment variable
            let new_content: Vec<String> = content
                .lines()
                .filter(|line| {
                    let trimmed = line.trim();
                    let export_line = trimmed.strip_prefix("export ").unwrap_or(trimmed);

                    // Check if this line sets the target variable
                    if let Some(eq_pos) = export_line.find('=') {
                        let var_name = export_line[..eq_pos].trim();
                        var_name != conflict.var_name
                    } else {
                        true
                    }
                })
                .map(|s| s.to_string())
                .collect();

            // Write back to file（原子写入并保留一份 .cc-switch.bak 备份）
            let mut joined = new_content.join("\n");
            if content.ends_with('\n') {
                joined.push('\n');
            }
            write_rc_file_safely(file_path, &content, &joined)?;

            Ok(())
        }
        "system" => {
            // On Unix, we can't directly delete process environment variables
            Ok(())
        }
        _ => Err(crate::domain_err!(
            EnvErrorKind::InvalidInput,
            "env.unknownSourceType",
            source_type = conflict.source_type
        )),
    }
}

/// Restore environment variables from backup
pub fn restore_from_backup(backup_path: String) -> Result<(), EnvError> {
    // Read backup file
    let content = fs::read_to_string(&backup_path)
        .map_err(|e| crate::domain_err!(EnvErrorKind::Backup, "env.readBackupFailed", e))?;

    let backup_info: BackupInfo = serde_json::from_str(&content)
        .map_err(|e| crate::domain_err!(EnvErrorKind::Backup, "env.parseBackupFailed", e))?;

    // Restore each variable
    for conflict in &backup_info.conflicts {
        restore_single_env(conflict)?;
    }

    Ok(())
}

/// Restore a single environment variable
#[cfg(target_os = "windows")]
fn restore_single_env(conflict: &EnvConflict) -> Result<(), EnvError> {
    match conflict.source_type.as_str() {
        "system" => {
            if conflict.source_path.contains("HKEY_CURRENT_USER") {
                let (hkcu, _) = RegKey::predef(HKEY_CURRENT_USER)
                    .create_subkey("Environment")
                    .map_err(|e| {
                        crate::domain_err!(EnvErrorKind::Registry, "env.openRegistryFailed", e)
                    })?;

                hkcu.set_value(&conflict.var_name, &conflict.var_value)
                    .map_err(|e| {
                        crate::domain_err!(
                            EnvErrorKind::Registry,
                            "env.restoreRegistryValueFailed",
                            e
                        )
                    })?;
            } else if conflict.source_path.contains("HKEY_LOCAL_MACHINE") {
                let (hklm, _) = RegKey::predef(HKEY_LOCAL_MACHINE)
                    .create_subkey(
                        "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment",
                    )
                    .map_err(|e| {
                        crate::domain_err!(
                            EnvErrorKind::Registry,
                            "env.openSystemRegistryFailed",
                            e
                        )
                    })?;

                hklm.set_value(&conflict.var_name, &conflict.var_value)
                    .map_err(|e| {
                        crate::domain_err!(
                            EnvErrorKind::Registry,
                            "env.restoreSystemRegistryValueFailed",
                            e
                        )
                    })?;
            }
            Ok(())
        }
        _ => Err(crate::domain_err!(
            EnvErrorKind::InvalidInput,
            "env.cannotRestoreType",
            source_type = conflict.source_type
        )),
    }
}

#[cfg(not(target_os = "windows"))]
fn restore_single_env(conflict: &EnvConflict) -> Result<(), EnvError> {
    match conflict.source_type.as_str() {
        "file" => {
            // Parse file path from source_path
            let parts: Vec<&str> = conflict.source_path.split(':').collect();
            if parts.is_empty() {
                return Err(crate::domain_err!(
                    EnvErrorKind::InvalidInput,
                    "env.invalidFilePath"
                ));
            }

            let file_path = parts[0];

            // Read file content
            let mut content = fs::read_to_string(file_path).map_err(|e| {
                crate::domain_err!(EnvErrorKind::File, "env.readFileFailed", file_path, e)
            })?;

            if !is_valid_env_var_name(&conflict.var_name) {
                return Err(crate::domain_err!(
                    EnvErrorKind::InvalidInput,
                    "env.invalidName",
                    var_name = conflict.var_name
                ));
            }
            let original = content.clone();

            // Append the environment variable line（值使用单引号转义，避免空格 / $ 展开破坏 rc 文件）
            if !content.is_empty() && !content.ends_with('\n') {
                content.push('\n');
            }
            content.push_str(&format!(
                "export {}={}\n",
                conflict.var_name,
                shell_single_quote(&conflict.var_value)
            ));

            write_rc_file_safely(file_path, &original, &content)?;

            Ok(())
        }
        _ => Err(crate::domain_err!(
            EnvErrorKind::InvalidInput,
            "env.cannotRestoreType",
            source_type = conflict.source_type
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
}

/// 判断是否为合法的 shell 变量名
#[cfg(any(not(target_os = "windows"), test))]
fn is_valid_env_var_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c == '_' || c.is_ascii_alphabetic() => {}
        _ => return false,
    }
    chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// POSIX shell 单引号转义：'abc' / 'it'"'"'s'
#[cfg(any(not(target_os = "windows"), test))]
fn shell_single_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

/// 写 shell rc 文件：先写 `<file>.cc-switch.bak` 备份原内容，再原子替换
#[cfg(any(not(target_os = "windows"), test))]
fn write_rc_file_safely(
    file_path: &str,
    original: &str,
    new_content: &str,
) -> Result<(), EnvError> {
    let path = std::path::Path::new(file_path);
    let backup = std::path::PathBuf::from(format!("{file_path}.cc-switch.bak"));
    crate::config::atomic_write(&backup, original.as_bytes()).map_err(|e| {
        crate::domain_err!(
            EnvErrorKind::File,
            "env.backupFileFailed",
            backup = backup.display(),
            e
        )
    })?;
    crate::config::atomic_write(path, new_content.as_bytes())
        .map_err(|e| crate::domain_err!(EnvErrorKind::File, "env.writeFileFailed", file_path, e))
}

#[cfg(test)]
mod quoting_tests {
    use super::*;

    #[test]
    fn single_quote_escapes_quotes_and_keeps_dollar_literal() {
        assert_eq!(shell_single_quote("a b"), "'a b'");
        assert_eq!(shell_single_quote("$HOME"), "'$HOME'");
        assert_eq!(shell_single_quote("it's"), "'it'\"'\"'s'");
    }

    #[test]
    fn env_var_name_validation() {
        assert!(is_valid_env_var_name("ANTHROPIC_API_KEY"));
        assert!(is_valid_env_var_name("_X1"));
        assert!(!is_valid_env_var_name("1X"));
        assert!(!is_valid_env_var_name("A;rm -rf"));
        assert!(!is_valid_env_var_name(""));
    }

    /// FIX-02：真实 `$HOME` 下的 rc 文件往返——检测 → 删除（带备份）→ 恢复，
    /// 含空格和 `$HOME` 的值必须按字面值回到 shell 里。
    #[cfg(unix)]
    #[test]
    #[serial_test::serial]
    fn home_rc_file_round_trips_value_with_spaces_and_dollar_home() {
        struct HomeGuard(Option<std::ffi::OsString>);
        impl Drop for HomeGuard {
            fn drop(&mut self) {
                match self.0.take() {
                    Some(v) => std::env::set_var("HOME", v),
                    None => std::env::remove_var("HOME"),
                }
            }
        }

        let home = tempfile::tempdir().unwrap();
        let _guard = HomeGuard(std::env::var_os("HOME"));
        std::env::set_var("HOME", home.path());

        let value = "https://proxy.example/a b/$HOME/x";
        let rc = home.path().join(".zshrc");
        let original = format!(
            "# user config\nexport PATH=\"$PATH:/opt/bin\"\nexport ANTHROPIC_BASE_URL={}\n",
            shell_single_quote(value)
        );
        std::fs::write(&rc, &original).unwrap();

        let rc_conflicts = || -> Vec<EnvConflict> {
            crate::services::env_checker::check_env_conflicts("claude")
                .unwrap()
                .into_iter()
                .filter(|c| {
                    c.source_type == "file" && c.source_path.starts_with(rc.to_str().unwrap())
                })
                .collect()
        };

        let found = rc_conflicts();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].var_value, value);

        let backup = delete_env_vars(found.clone()).expect("delete");
        assert!(
            std::path::Path::new(&backup.backup_path).starts_with(home.path()),
            "backup must live under $HOME"
        );
        let after_delete = std::fs::read_to_string(&rc).unwrap();
        assert!(!after_delete.contains("ANTHROPIC_BASE_URL"));
        assert!(after_delete.contains("export PATH=\"$PATH:/opt/bin\""));
        assert_eq!(
            std::fs::read_to_string(home.path().join(".zshrc.cc-switch.bak")).unwrap(),
            original
        );
        assert!(rc_conflicts().is_empty());

        restore_from_backup(backup.backup_path).expect("restore");
        let restored = rc_conflicts();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].var_value, value);

        // 让真正的 shell 读取 rc：值必须按字面值保留（不展开 $HOME，不按空格拆分）
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(". \"$HOME/.zshrc\"; printf '%s' \"$ANTHROPIC_BASE_URL\"")
            .env("HOME", home.path())
            .output()
            .expect("run sh");
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout), value);
    }

    #[test]
    fn rc_write_creates_backup_and_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let rc = dir.path().join(".zshrc");
        std::fs::write(&rc, "old\n").unwrap();
        write_rc_file_safely(rc.to_str().unwrap(), "old\n", "new\n").unwrap();
        assert_eq!(std::fs::read_to_string(&rc).unwrap(), "new\n");
        assert_eq!(
            std::fs::read_to_string(dir.path().join(".zshrc.cc-switch.bak")).unwrap(),
            "old\n"
        );
    }
}
