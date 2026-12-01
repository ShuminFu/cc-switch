//! Private temporary files for terminal launchers.
//!
//! Launch scripts and per-provider config files may contain API keys. They
//! are created with random names inside a user-private directory (0700 on
//! Unix) rather than at predictable paths in the shared system temp dir,
//! which closes symlink/pre-creation races and keeps secrets unreadable by
//! other local users.

use std::path::PathBuf;
use std::time::Duration;

/// Files older than this are removed by [`sweep_stale`].
const STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// Directory holding launcher temp files.
pub fn launch_dir() -> Result<PathBuf, String> {
    let base = dirs::cache_dir().unwrap_or_else(std::env::temp_dir);
    let dir = base.join("cc-switch").join("launch");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建临时目录失败: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("设置临时目录权限失败: {e}"))?;
    }
    Ok(dir)
}

/// Keeps only `[A-Za-z0-9_-]` so identifiers can be embedded in file names.
pub fn sanitize_component(value: &str) -> String {
    let cleaned: String = value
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
        "x".to_string()
    } else {
        cleaned
    }
}

/// Creates a new, empty, uniquely named file (0600 on Unix) and returns its
/// path. The caller owns the file and is responsible for removing it (the
/// launch scripts remove themselves via `trap`; leftovers are swept).
pub fn create_private_file(prefix: &str, suffix: &str) -> Result<PathBuf, String> {
    let dir = launch_dir()?;
    let file = tempfile::Builder::new()
        .prefix(&format!("cc-switch-{prefix}"))
        .suffix(suffix)
        .rand_bytes(12)
        .tempfile_in(&dir)
        .map_err(|e| format!("创建临时文件失败: {e}"))?;
    let (_, path) = file.keep().map_err(|e| format!("保留临时文件失败: {e}"))?;
    Ok(path)
}

/// Removes launcher temp files and directories older than 24 hours. Best
/// effort.
pub fn sweep_stale() {
    let Ok(dir) = launch_dir() else { return };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() && !meta.is_dir() {
            continue;
        }
        let stale = meta
            .modified()
            .ok()
            .and_then(|m| m.elapsed().ok())
            .map(|age| age > STALE_AFTER)
            .unwrap_or(false);
        if stale && meta.is_dir() {
            // Generated `CODEX_HOME` directories (CCS-1024).
            let _ = std::fs::remove_dir_all(entry.path());
        } else if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_ids() {
        assert_eq!(sanitize_component("../../etc/x y"), "______etc_x_y");
        assert_eq!(sanitize_component(""), "x");
    }

    #[cfg(unix)]
    #[test]
    fn private_files_are_unique_and_0600() {
        use std::os::unix::fs::PermissionsExt;
        let a = create_private_file("t_", ".json").unwrap();
        let b = create_private_file("t_", ".json").unwrap();
        assert_ne!(a, b);
        let mode = std::fs::metadata(&a).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let dir_mode = std::fs::metadata(a.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        let _ = std::fs::remove_file(a);
        let _ = std::fs::remove_file(b);
    }
}
