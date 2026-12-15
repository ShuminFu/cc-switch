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
    /// A deleted variable is still set in the running session (inherited process
    /// environment), so it stays in effect until the terminal/session restarts.
    #[serde(default)]
    pub restart_required: bool,
    /// Type and raw bytes of every deleted registry value (Windows), so a
    /// restore brings back REG_EXPAND_SZ / REG_MULTI_SZ values exactly (CCS-285).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub registry_values: Vec<RegistryValueBackup>,
}

/// One registry value as it was before deletion (Windows).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RegistryValueBackup {
    /// The conflict's `source_path`: the user or the system environment key.
    pub source_path: String,
    pub var_name: String,
    /// The registry value type (`REG_SZ` = 1, `REG_EXPAND_SZ` = 2, ...).
    pub value_type: u32,
    pub bytes: Vec<u8>,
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

/// Refuse any conflict whose name matches no keyword of its app (CCS-285):
/// the list comes back from the frontend, and deletion must never reach an
/// unrelated variable such as `Path`.
fn ensure_names_match_their_app(conflicts: &[EnvConflict]) -> Result<(), String> {
    for conflict in conflicts {
        let app = conflict.app.as_deref().unwrap_or_default();
        if !super::env_checker::matches_app_keywords(app, &conflict.var_name) {
            return Err(format!(
                "{name} 不是 {app} 相关的环境变量，拒绝删除 / {name} is not an environment variable of {app}; refusing to delete it",
                name = conflict.var_name
            ));
        }
    }
    Ok(())
}

/// Delete environment variables with automatic backup
#[cfg(target_os = "windows")]
pub fn delete_env_vars(conflicts: Vec<EnvConflict>) -> Result<BackupInfo, String> {
    ensure_names_match_their_app(&conflicts)?;

    // Step 1: Re-read every value (it must still be what the scan showed) and
    // back it up with its registry type (CCS-285)
    let registry_values = conflicts
        .iter()
        .map(read_registry_value)
        .collect::<Result<Vec<_>, String>>()?;
    let backup_info = create_backup(&conflicts, Vec::new(), Vec::new(), registry_values)?;

    // Step 2: Delete variables
    let mut result = Ok(());
    let mut changed = false;
    for conflict in &conflicts {
        match delete_single_env(conflict) {
            Ok(_) => {
                changed = true;
                // 当前进程也不再看到该变量
                std::env::remove_var(&conflict.var_name);
            }
            Err(e) => {
                // If deletion fails, we keep the backup but return error
                result = Err(format!(
                    "删除环境变量失败: {}. 备份已保存到: {}",
                    e, backup_info.backup_path
                ));
                break;
            }
        }
    }

    // 通知 Explorer 等进程重新读取环境，之后从开始菜单启动的终端/IDE 不再继承旧值
    if changed {
        broadcast_environment_change();
    }

    result.map(|_| backup_info)
}

/// Broadcast `WM_SETTINGCHANGE("Environment")` so Explorer (and apps it starts
/// afterwards) reload the user/system environment without a sign-out.
#[cfg(target_os = "windows")]
fn broadcast_environment_change() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };
    let area: Vec<u16> = "Environment"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut result: usize = 0;
    // SAFETY: `area` is a NUL-terminated UTF-16 buffer that outlives the call, and
    // `result` is a valid out pointer. SMTO_ABORTIFHUNG bounds the wait per window.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            area.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            5000,
            &mut result,
        );
    }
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
    ensure_names_match_their_app(&conflicts)?;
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
            // 进程环境继承自登录会话（shell profile / launchd），无法在此删除；
            // 绝不对未改动的条目返回成功
            "system" => {
                return Err(format!(
                    "{} 来自进程环境（继承自登录会话），CC Switch 无法删除。请在设置它的位置（如 ~/.profile 或 launchd）移除后重新登录。 / {} comes from the process environment inherited from your login session and cannot be deleted by CC Switch. Remove it where it is set (e.g. ~/.profile or launchd) and sign in again.",
                    conflict.var_name, conflict.var_name
                ))
            }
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
    let mut backup_info = create_backup(&conflicts, edits.concat(), snapshots, Vec::new())?;

    for plan in &plans {
        write_rc_atomically(&plan.resolved_path, plan.new_content.as_bytes()).map_err(|e| {
            format!(
                "删除环境变量失败: {e}. 备份已保存到: {}",
                backup_info.backup_path
            )
        })?;
    }

    // rc 文件已改，但当前会话（及本进程）仍继承旧值：需要重启终端/会话才生效
    backup_info.restart_required = conflicts
        .iter()
        .any(|c| std::env::var_os(&c.var_name).is_some());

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

/// Replace `path` through the shared durable writer (temp file in the same directory,
/// fsync, original permissions kept, rename over it), so a crash never leaves a
/// truncated file. Callers pass already-resolved paths of existing rc files.
#[cfg(not(target_os = "windows"))]
fn write_rc_atomically(path: &Path, data: &[u8]) -> Result<(), String> {
    crate::config::atomic_write(path, data)
        .map_err(|e| format!("写入文件失败 {}: {e}", path.display()))
}

/// Create backup file before deletion
fn create_backup(
    conflicts: &[EnvConflict],
    file_edits: Vec<EnvFileEdit>,
    file_snapshots: Vec<EnvFileSnapshot>,
    registry_values: Vec<RegistryValueBackup>,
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
        restart_required: false,
        registry_values,
    };

    // Write backup file
    let json = serde_json::to_string_pretty(&backup_info)
        .map_err(|e| format!("序列化备份数据失败: {e}"))?;

    // 备份含密钥与 rc 文件全文：仅当前用户可读（以 0600 创建，不经过 0644 窗口）
    crate::config::atomic_write_private(&backup_file, json.as_bytes())
        .map_err(|e| format!("写入备份文件失败: {e}"))?;

    Ok(backup_info)
}

/// Get backup directory path
fn get_backup_dir() -> Result<PathBuf, String> {
    let home = crate::config::get_home_dir();
    Ok(home.join(".cc-switch").join("backups"))
}

/// Open the environment key a scanned conflict came from: only the exact user
/// or system environment key is accepted (CCS-285).
#[cfg(target_os = "windows")]
fn open_environment_key(source_path: &str, write: bool) -> Result<RegKey, String> {
    use super::env_checker::{HKCU_ENVIRONMENT, HKLM_ENVIRONMENT, HKLM_ENVIRONMENT_SUBKEY};
    let flags = if write { KEY_ALL_ACCESS } else { KEY_READ };
    match source_path {
        HKCU_ENVIRONMENT => RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags("Environment", flags)
            .map_err(|e| format!("打开注册表失败: {e}")),
        HKLM_ENVIRONMENT => RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(HKLM_ENVIRONMENT_SUBKEY, flags)
            .map_err(|e| format!("打开系统注册表失败 (需要管理员权限): {e}")),
        other => Err(format!("未知的注册表路径: {other}")),
    }
}

/// The registry value of a conflict as it is now, which must still be the
/// value the scan showed (CCS-285).
#[cfg(target_os = "windows")]
fn read_registry_value(conflict: &EnvConflict) -> Result<RegistryValueBackup, String> {
    use std::fmt::Write as _;
    if conflict.source_type != "system" {
        return Err(format!("未知的环境变量来源类型: {}", conflict.source_type));
    }
    let key = open_environment_key(&conflict.source_path, false)?;
    let stale = || format!("{} 已改变，请重新检测后再试", conflict.var_name);
    let value = key.get_raw_value(&conflict.var_name).map_err(|_| stale())?;
    let mut shown = String::new();
    if write!(shown, "{value}").is_err() || shown != conflict.var_value {
        return Err(stale());
    }
    Ok(RegistryValueBackup {
        source_path: conflict.source_path.clone(),
        var_name: conflict.var_name.clone(),
        value_type: value.vtype as u32,
        bytes: value.bytes,
    })
}

/// Delete a single environment variable
#[cfg(target_os = "windows")]
fn delete_single_env(conflict: &EnvConflict) -> Result<(), String> {
    match conflict.source_type.as_str() {
        "system" => open_environment_key(&conflict.source_path, true)?
            .delete_value(&conflict.var_name)
            .map_err(|e| format!("删除注册表项失败: {e}")),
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
        #[cfg(target_os = "windows")]
        restore_windows_env(conflict, &backup_info.registry_values)?;
        #[cfg(not(target_os = "windows"))]
        restore_single_env(conflict)?;
        #[cfg(target_os = "windows")]
        std::env::set_var(&conflict.var_name, &conflict.var_value);
    }

    #[cfg(target_os = "windows")]
    if !backup_info.conflicts.is_empty() {
        broadcast_environment_change();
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

/// Restore one variable from its raw registry value when the backup has it
/// (CCS-285), else from the displayed value as REG_SZ (older backups).
#[cfg(target_os = "windows")]
fn restore_windows_env(
    conflict: &EnvConflict,
    registry_values: &[RegistryValueBackup],
) -> Result<(), String> {
    let raw = registry_values
        .iter()
        .find(|v| v.source_path == conflict.source_path && v.var_name == conflict.var_name);
    let Some(raw) = raw else {
        return restore_single_env(conflict);
    };
    let vtype = [
        REG_NONE,
        REG_SZ,
        REG_EXPAND_SZ,
        REG_BINARY,
        REG_DWORD,
        REG_DWORD_BIG_ENDIAN,
        REG_LINK,
        REG_MULTI_SZ,
        REG_RESOURCE_LIST,
        REG_FULL_RESOURCE_DESCRIPTOR,
        REG_RESOURCE_REQUIREMENTS_LIST,
        REG_QWORD,
    ]
    .into_iter()
    .find(|t| t.clone() as u32 == raw.value_type)
    .ok_or_else(|| format!("未知的注册表值类型: {}", raw.value_type))?;
    let value = winreg::RegValue {
        bytes: raw.bytes.clone(),
        vtype,
    };
    open_environment_key(&raw.source_path, true)?
        .set_raw_value(&raw.var_name, &value)
        .map_err(|e| format!("恢复注册表项失败: {e}"))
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
            let app = ["claude", "codex", "gemini"]
                .into_iter()
                .find(|app| super::super::super::env_checker::matches_app_keywords(app, name));
            EnvConflict {
                var_name: name.to_string(),
                var_value: "ignored".to_string(),
                source_type: "file".to_string(),
                source_path: format!("{}:{line}", path.display()),
                deletable: true,
                app: app.map(str::to_string),
            }
        }

        /// CCS-285: a conflict whose name matches no keyword of its app is
        /// refused before anything is backed up or edited.
        #[test]
        #[serial]
        fn names_that_match_no_keyword_of_their_app_are_rejected() {
            let home = TestHome::new();
            let rc = home.path().join(".profile");
            let content = "export PATH=/x\nexport OPENAI_API_KEY=k\n";
            fs::write(&rc, content).unwrap();

            let unrelated = file_conflict(&rc, 1, "PATH");
            let mut wrong_app = file_conflict(&rc, 2, "OPENAI_API_KEY");
            wrong_app.app = Some("claude".to_string());
            let mut no_app = file_conflict(&rc, 2, "OPENAI_API_KEY");
            no_app.app = None;
            for conflict in [unrelated, wrong_app, no_app] {
                let name = conflict.var_name.clone();
                let err = delete_env_vars(vec![conflict]).unwrap_err();
                assert!(err.contains("refusing to delete"), "{name}: {err}");
            }
            assert_eq!(fs::read_to_string(&rc).unwrap(), content);
            assert!(!get_backup_dir().unwrap().exists());

            delete_env_vars(vec![file_conflict(&rc, 2, "OPENAI_API_KEY")]).unwrap();
        }

        #[test]
        #[serial]
        fn process_env_entries_are_rejected_and_nothing_changes() {
            let home = TestHome::new();
            let rc = home.path().join(".bashrc");
            fs::write(&rc, IF_BLOCK).unwrap();
            let process_entry = EnvConflict {
                var_name: "ANTHROPIC_API_KEY".to_string(),
                var_value: "v".to_string(),
                source_type: "system".to_string(),
                source_path: "Process Environment".to_string(),
                deletable: false,
                app: Some("claude".to_string()),
            };

            let err = delete_env_vars(vec![
                file_conflict(&rc, 3, "ANTHROPIC_API_KEY"),
                process_entry,
            ])
            .unwrap_err();
            assert!(err.contains("cannot be deleted"), "{err}");
            assert_eq!(fs::read_to_string(&rc).unwrap(), IF_BLOCK);
            assert!(!get_backup_dir().unwrap().exists());
        }

        #[test]
        #[serial]
        fn deleting_a_var_still_in_process_env_requires_restart() {
            const NAME: &str = "CCS135_TEST_ANTHROPIC_KEY";
            let home = TestHome::new();
            let rc = home.path().join(".profile");
            fs::write(&rc, format!("export {NAME}=x\nexport OTHER=y\n")).unwrap();

            std::env::remove_var(NAME);
            let info = delete_env_vars(vec![file_conflict(&rc, 1, NAME)]).unwrap();
            assert!(!info.restart_required);

            fs::write(&rc, format!("export {NAME}=x\n")).unwrap();
            std::env::set_var(NAME, "x");
            let info = delete_env_vars(vec![file_conflict(&rc, 1, NAME)]).unwrap();
            std::env::remove_var(NAME);
            assert!(info.restart_required);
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

    #[cfg(target_os = "windows")]
    mod windows_registry {
        use super::super::*;
        use crate::test_support::TestHome;
        use serial_test::serial;
        use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS, REG_EXPAND_SZ};
        use winreg::{RegKey, RegValue};

        /// Deletes the test's registry value when the test ends, also when an
        /// assertion or `expect` panics first.
        struct DeleteValueOnDrop<'a> {
            key: &'a RegKey,
            name: &'a str,
        }

        impl Drop for DeleteValueOnDrop<'_> {
            fn drop(&mut self) {
                let _ = self.key.delete_value(self.name);
            }
        }

        /// CCS-285: deleting and restoring a REG_EXPAND_SZ value brings it
        /// back as REG_EXPAND_SZ with the same bytes.
        #[test]
        #[serial]
        fn deleting_and_restoring_keeps_reg_expand_sz() {
            let _home = TestHome::new();
            let name = format!("CC_SWITCH_TEST_ANTHROPIC_{}", std::process::id());
            let key = RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey_with_flags("Environment", KEY_ALL_ACCESS)
                .expect("open HKCU\\Environment");
            let _cleanup = DeleteValueOnDrop {
                key: &key,
                name: &name,
            };
            let bytes: Vec<u8> = "%USERPROFILE%\\.claude"
                .encode_utf16()
                .chain(std::iter::once(0))
                .flat_map(u16::to_le_bytes)
                .collect();
            key.set_raw_value(
                name.as_str(),
                &RegValue {
                    bytes: bytes.clone(),
                    vtype: REG_EXPAND_SZ,
                },
            )
            .expect("write test value");

            let conflict = crate::services::env_checker::check_env_conflicts("claude")
                .expect("scan")
                .into_iter()
                .find(|c| c.var_name == name)
                .expect("scanned");
            let deleted = delete_env_vars(vec![conflict]);
            let gone = key.get_raw_value(name.as_str()).is_err();
            let restored = deleted
                .and_then(|backup| restore_from_backup(backup.backup_path))
                .and_then(|()| key.get_raw_value(name.as_str()).map_err(|e| e.to_string()));

            assert!(gone, "deleted");
            let restored = restored.expect("restored");
            assert_eq!(restored.vtype, REG_EXPAND_SZ);
            assert_eq!(restored.bytes, bytes);
        }
    }
}
