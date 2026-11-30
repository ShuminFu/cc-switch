//! SEC-04: private temp files for terminal launches.
//!
//! Provider configs (which carry API keys) and launcher scripts are written
//! with unpredictable names, `O_EXCL`, and owner-only modes (0600 for data,
//! 0700 for scripts), under `$XDG_RUNTIME_DIR/cc-switch` when available
//! (a per-user tmpfs) and the system temp dir otherwise. Leftovers from
//! terminals that never ran the script are swept on the next launch.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Every file name written by the launchers starts with one of these.
pub(crate) const LAUNCH_FILE_PREFIX: &str = "cc_switch_";
/// Provider config files (`claude --settings <file>`).
pub(crate) const CONFIG_FILE_PREFIX: &str = "claude_";
/// Launch files older than this are considered abandoned.
pub(crate) const STALE_LAUNCH_FILE_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// 生成不可预测的临时文件 token（SEC-04）
pub(crate) fn secure_temp_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// 清洗用于临时文件名的标签，只保留 [A-Za-z0-9_-]，最长 48 字符
pub(crate) fn sanitize_temp_label(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if cleaned.is_empty() {
        "provider".to_string()
    } else {
        cleaned
    }
}

/// Directory for launch temp files: `$XDG_RUNTIME_DIR/cc-switch` (created
/// 0700) when `XDG_RUNTIME_DIR` is set to an existing absolute directory,
/// otherwise the system temp dir.
pub(crate) fn launch_temp_dir() -> PathBuf {
    launch_temp_dir_from(std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from))
}

pub(crate) fn launch_temp_dir_from(xdg_runtime_dir: Option<PathBuf>) -> PathBuf {
    #[cfg(unix)]
    if let Some(runtime) = xdg_runtime_dir.filter(|p| p.is_absolute() && p.is_dir()) {
        let dir = runtime.join("cc-switch");
        match create_private_dir(&dir) {
            Ok(()) => return dir,
            Err(e) => log::warn!(
                "无法使用 XDG_RUNTIME_DIR 下的临时目录 {}: {e}，回退到系统临时目录",
                dir.display()
            ),
        }
    }
    #[cfg(not(unix))]
    let _ = xdg_runtime_dir;
    std::env::temp_dir()
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            // Refuse a symlink or a directory someone else owns.
            let meta = std::fs::symlink_metadata(dir)?;
            // SAFETY: getuid has no preconditions and cannot fail.
            let uid = unsafe { libc::getuid() };
            if !meta.is_dir() || meta.uid() != uid {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "not a directory owned by the current user",
                ));
            }
            if meta.permissions().mode() & 0o077 != 0 {
                std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
            }
            Ok(())
        }
        Err(e) => Err(e),
    }
}

/// 以独占方式（O_EXCL）创建仅当前用户可读写（0600）的临时文件并写入内容。
/// 目标已存在时直接报错，从而杜绝共享 /tmp 中的符号链接 / 预占攻击。
pub(crate) fn write_private_temp_file(path: &Path, data: &[u8]) -> std::io::Result<()> {
    write_exclusive(path, data, 0o600)
}

/// Like [`write_private_temp_file`], but the file is created owner-executable
/// (0700) so it can run as a launcher script.
#[cfg(unix)]
pub(crate) fn write_private_script(path: &Path, data: &[u8]) -> std::io::Result<()> {
    write_exclusive(path, data, 0o700)
}

fn write_exclusive(path: &Path, data: &[u8], mode: u32) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode; // Windows: the per-user %TEMP% ACL already restricts access.
    let mut f = opts.open(path)?;
    // The process umask can only clear bits, never add group/other access,
    // so the mode above is already at most `mode`.
    f.write_all(data)?;
    f.sync_all()
}

/// Whether `name` looks like a file the launchers wrote.
fn is_launch_file_name(name: &str) -> bool {
    name.starts_with(LAUNCH_FILE_PREFIX)
        || (name.starts_with(CONFIG_FILE_PREFIX) && name.ends_with(".json"))
}

/// Remove launch files in `dir` older than `max_age` (scripts whose terminal
/// never started, or configs left behind by a killed shell). Only regular
/// files owned by the current user with a launcher name are touched. Returns
/// how many were removed.
pub(crate) fn sweep_stale_launch_files(dir: &Path, max_age: Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !is_launch_file_name(name) {
            continue;
        }
        let Ok(meta) = entry.path().symlink_metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: getuid has no preconditions and cannot fail.
            if meta.uid() != unsafe { libc::getuid() } {
                continue;
            }
        }
        let old_enough = meta
            .modified()
            .ok()
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|age| age >= max_age);
        if old_enough && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    /// SEC-04 AC: data files are 0600, scripts 0700, names unpredictable.
    #[cfg(unix)]
    #[test]
    fn launch_files_are_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join(format!(
            "{CONFIG_FILE_PREFIX}p_{}.json",
            secure_temp_token()
        ));
        let script = dir.path().join(format!(
            "{LAUNCH_FILE_PREFIX}launcher_{}.sh",
            secure_temp_token()
        ));
        write_private_temp_file(&data, b"{\"env\":{}}").unwrap();
        write_private_script(&script, b"#!/bin/sh\n").unwrap();
        assert_eq!(mode_of(&data), 0o600);
        assert_eq!(mode_of(&script), 0o700);
        assert_ne!(secure_temp_token(), secure_temp_token());
        assert_eq!(secure_temp_token().len(), 32);
    }

    #[test]
    fn exclusive_create_refuses_existing_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("taken");
        std::fs::write(&path, b"x").unwrap();
        assert!(write_private_temp_file(&path, b"secret").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"x");
    }

    #[cfg(unix)]
    #[test]
    fn exclusive_create_refuses_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(write_private_temp_file(&link, b"secret").is_err());
        assert!(!target.exists());
    }

    #[cfg(unix)]
    #[test]
    fn uses_private_dir_under_xdg_runtime_dir() {
        let runtime = tempfile::tempdir().unwrap();
        let dir = launch_temp_dir_from(Some(runtime.path().to_path_buf()));
        assert_eq!(dir, runtime.path().join("cc-switch"));
        assert_eq!(mode_of(&dir), 0o700);
        // A loosened existing dir is tightened again.
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert_eq!(
            launch_temp_dir_from(Some(runtime.path().to_path_buf())),
            dir
        );
        assert_eq!(mode_of(&dir), 0o700);
    }

    #[test]
    fn falls_back_to_temp_dir_without_usable_xdg_runtime_dir() {
        assert_eq!(launch_temp_dir_from(None), std::env::temp_dir());
        assert_eq!(
            launch_temp_dir_from(Some(PathBuf::from("relative/dir"))),
            std::env::temp_dir()
        );
        let missing =
            std::env::temp_dir().join(format!("cc-switch-missing-{}", secure_temp_token()));
        assert_eq!(launch_temp_dir_from(Some(missing)), std::env::temp_dir());
    }

    #[test]
    fn sweep_removes_only_stale_launch_files() {
        let dir = tempfile::tempdir().unwrap();
        let stale_script = dir
            .path()
            .join(format!("{LAUNCH_FILE_PREFIX}launcher_a.sh"));
        let stale_config = dir.path().join(format!("{CONFIG_FILE_PREFIX}p_a.json"));
        let unrelated = dir.path().join("notes.txt");
        let unrelated_json = dir.path().join("claude_settings.toml");
        for p in [&stale_script, &stale_config, &unrelated, &unrelated_json] {
            std::fs::write(p, b"x").unwrap();
        }
        // Nothing is old enough yet.
        assert_eq!(
            sweep_stale_launch_files(dir.path(), STALE_LAUNCH_FILE_AGE),
            0
        );
        assert!(stale_script.exists());
        // With a zero age every launcher file counts as stale.
        assert_eq!(sweep_stale_launch_files(dir.path(), Duration::ZERO), 2);
        assert!(!stale_script.exists());
        assert!(!stale_config.exists());
        assert!(unrelated.exists());
        assert!(unrelated_json.exists());
    }
}
