use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use crate::error::AppError;

/// 获取用户主目录，带回退和日志
///
/// ## Windows 注意事项
///
/// - `dirs::home_dir()` 在 Windows 上使用 `SHGetKnownFolderPath(FOLDERID_Profile)`，
///   返回的是真实用户目录（类似 `C:\\Users\\Alice`），与 v3.10.2 行为一致。
/// - 不要直接使用 `HOME` 环境变量：它可能由 Git/Cygwin/MSYS 等第三方工具注入，
///   且不一定等于用户目录，可能导致 `.cc-switch/cc-switch.db` 路径变化，从而“看起来像数据丢失”。
///
/// ## 测试隔离
///
/// 为了让 Windows CI/本地测试能稳定隔离真实用户数据，可通过 `CC_SWITCH_TEST_HOME`
/// 显式覆盖 home dir（仅用于测试/调试场景）。
pub fn get_home_dir() -> PathBuf {
    if let Ok(home) = std::env::var("CC_SWITCH_TEST_HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }

    dirs::home_dir().unwrap_or_else(|| {
        log::warn!("无法获取用户主目录，回退到当前目录");
        PathBuf::from(".")
    })
}

/// 获取 Claude Code 配置目录路径
pub fn get_claude_config_dir() -> PathBuf {
    if let Some(custom) = crate::settings::get_claude_override_dir() {
        return custom;
    }

    get_home_dir().join(".claude")
}

/// 默认 Claude MCP 配置文件路径 (~/.claude.json)
pub fn get_default_claude_mcp_path() -> PathBuf {
    get_home_dir().join(".claude.json")
}

fn normalize_path_lexically(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();

    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    normalized.push(component.as_os_str());
                }
            }
            Component::Normal(part) => normalized.push(part),
            Component::RootDir | Component::Prefix(_) => normalized.push(component.as_os_str()),
        }
    }

    normalized
}

fn comparable_path_key(path: &Path) -> String {
    let mut key = normalize_path_lexically(path).to_string_lossy().to_string();

    #[cfg(windows)]
    {
        key = key.replace('\\', "/");
    }

    while key.len() > 1 && key.ends_with('/') {
        key.pop();
    }

    #[cfg(windows)]
    {
        key.make_ascii_lowercase();
    }

    key
}

fn path_eq_lexical(left: &Path, right: &Path) -> bool {
    comparable_path_key(left) == comparable_path_key(right)
}

#[cfg(windows)]
fn derive_wsl_default_mcp_path(dir: &Path) -> Option<PathBuf> {
    use std::path::Prefix;

    let normalized = normalize_path_lexically(dir);
    let mut components = normalized.components();
    let prefix = match components.next()? {
        Component::Prefix(prefix) => prefix,
        _ => return None,
    };

    let server = match prefix.kind() {
        Prefix::UNC(server, _) | Prefix::VerbatimUNC(server, _) => server.to_string_lossy(),
        _ => return None,
    };

    if !server.eq_ignore_ascii_case("wsl$") && !server.eq_ignore_ascii_case("wsl.localhost") {
        return None;
    }

    let mut parts = Vec::new();
    for component in components {
        match component {
            Component::RootDir | Component::CurDir => {}
            Component::Normal(part) => parts.push(part.to_string_lossy().to_string()),
            Component::ParentDir | Component::Prefix(_) => return None,
        }
    }

    let is_wsl_home_default =
        parts.len() == 3 && parts[0] == "home" && !parts[1].is_empty() && parts[2] == ".claude";
    let is_wsl_root_default = parts.len() == 2 && parts[0] == "root" && parts[1] == ".claude";

    if is_wsl_home_default || is_wsl_root_default {
        return normalized
            .parent()
            .map(|parent| parent.join(".claude.json"));
    }

    None
}

fn default_mcp_path_for_config_dir(dir: &Path) -> Option<PathBuf> {
    let default_config_dir = get_home_dir().join(".claude");
    if path_eq_lexical(dir, &default_config_dir) {
        return Some(get_default_claude_mcp_path());
    }

    #[cfg(windows)]
    {
        if let Some(path) = derive_wsl_default_mcp_path(dir) {
            return Some(path);
        }
    }

    None
}

fn derive_mcp_path_from_override(dir: &Path) -> PathBuf {
    dir.join(".claude.json")
}

/// 获取 Claude MCP 配置文件路径
pub fn get_claude_mcp_path() -> PathBuf {
    if let Some(custom_dir) = crate::settings::get_claude_override_dir() {
        if let Some(path) = default_mcp_path_for_config_dir(&custom_dir) {
            return path;
        }
        return derive_mcp_path_from_override(&custom_dir);
    }
    get_default_claude_mcp_path()
}

/// 获取 Claude Code 主配置文件路径
pub fn get_claude_settings_path() -> PathBuf {
    let dir = get_claude_config_dir();
    let settings = dir.join("settings.json");
    if settings.exists() {
        return settings;
    }
    // 兼容旧版命名：若存在旧文件则继续使用
    let legacy = dir.join("claude.json");
    if legacy.exists() {
        return legacy;
    }
    // 默认新建：回落到标准文件名 settings.json（不再生成 claude.json）
    settings
}

/// Where CC Switch keeps `settings.json` and friends: the portable data dir
/// (PL-09) or `~/.cc-switch`. Unlike [`get_app_config_dir`] this ignores the
/// user's database-location override.
pub fn cc_switch_data_dir() -> PathBuf {
    crate::portable::data_dir().unwrap_or_else(|| get_home_dir().join(".cc-switch"))
}

/// 获取应用配置目录路径 (~/.cc-switch)
pub fn get_app_config_dir() -> PathBuf {
    // PL-09: portable mode keeps everything beside the executable.
    if let Some(dir) = crate::portable::data_dir() {
        return dir;
    }
    if let Some(custom) = crate::app_store::get_app_config_dir_override() {
        return custom;
    }

    let default_dir = get_home_dir().join(".cc-switch");

    // 兼容 v3.10.3：当用户环境存在 `HOME` 且与真实用户目录不同，
    // v3.10.3 可能在 `HOME/.cc-switch/` 下创建/使用了数据库。
    // 这里仅在“默认位置没有数据库”时回退到旧位置，避免再次出现“供应商消失”问题，
    // 同时也避免新安装因为 `HOME` 被设置而写入非预期路径。
    #[cfg(windows)]
    {
        let default_db = default_dir.join("cc-switch.db");
        if !default_db.exists() {
            if let Ok(home_env) = std::env::var("HOME") {
                let trimmed = home_env.trim();
                if !trimmed.is_empty() {
                    let legacy_dir = PathBuf::from(trimmed).join(".cc-switch");
                    if legacy_dir.join("cc-switch.db").exists() {
                        log::info!(
                            "Detected v3.10.3 legacy database at {}, using it instead of {}",
                            legacy_dir.display(),
                            default_dir.display()
                        );
                        return legacy_dir;
                    }
                }
            }
        }
    }

    default_dir
}

/// 获取应用配置文件路径
pub fn get_app_config_path() -> PathBuf {
    get_app_config_dir().join("config.json")
}

/// 读取 JSON 配置文件
pub fn read_json_file<T: for<'a> Deserialize<'a>>(path: &Path) -> Result<T, AppError> {
    if !overlay_exists(path) {
        return Err(AppError::Config(format!("文件不存在: {}", path.display())));
    }

    let content = read_to_string_overlaid(path).map_err(|e| AppError::io(path, e))?;

    serde_json::from_str(&content).map_err(|e| AppError::json(path, e))
}

/// 写入 JSON 配置文件
///
/// Key order is preserved (serde_json `preserve_order`), so a user's
/// hand-edited file keeps its layout and only changed keys show up in diffs
/// (FIX-06). Keys CC Switch inserts are appended in insertion order.
pub fn write_json_file<T: Serialize>(path: &Path, data: &T) -> Result<(), AppError> {
    // 确保目录存在
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    let value = serde_json::to_value(data).map_err(|e| AppError::JsonSerialize { source: e })?;
    let json =
        serde_json::to_string_pretty(&value).map_err(|e| AppError::JsonSerialize { source: e })?;

    atomic_write(path, json.as_bytes())
}

/// 原子写入文本文件（用于 TOML/纯文本）
pub fn write_text_file(path: &Path, data: &str) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    atomic_write(path, data.as_bytes())
}

/// Deletes the temp file on drop unless disarmed (keeps no `*.tmp.*` litter
/// behind when an atomic write fails half way).
struct TempFileGuard<'a> {
    path: &'a Path,
    armed: bool,
}

impl Drop for TempFileGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(self.path);
        }
    }
}

/// Rename `from` over `to`. `std::fs::rename` replaces an existing target on
/// every platform (Windows uses `MoveFileExW(MOVEFILE_REPLACE_EXISTING)`), so
/// the target is never deleted first. On Windows the rename is retried
/// briefly because editors / antivirus can hold transient sharing locks.
fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let mut last_err = None;
        for delay_ms in [0u64, 50, 100, 200] {
            if delay_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
            match fs::rename(from, to) {
                Ok(()) => return Ok(()),
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.expect("at least one rename attempt"))
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)
    }
}

/// 原子写入：写入临时文件后 rename 替换，避免半写状态
///
/// - The temp file is fsynced before the rename and the parent directory is
///   fsynced afterwards (unix), so a crash cannot leave a truncated file.
/// - The original file is never removed before the replacement succeeds.
/// - Existing files keep their permissions; newly created files are private
///   to the current user (0600 on unix) because most config files written
///   here can contain API keys.
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<(), AppError> {
    // UX-07: a dry run records the bytes instead of touching the disk.
    if capture_write(path, Some(data)) {
        return Ok(());
    }
    atomic_write_to_disk(path, data)?;
    // UX-08: remember what we wrote so the drift watcher ignores our own writes.
    own_writes::record(path, Some(data));
    Ok(())
}

fn atomic_write_to_disk(path: &Path, data: &[u8]) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    let parent = path
        .parent()
        .ok_or_else(|| AppError::Config("无效的路径".to_string()))?;
    let mut tmp = parent.to_path_buf();
    let file_name = path
        .file_name()
        .ok_or_else(|| AppError::Config("无效的文件名".to_string()))?
        .to_string_lossy()
        .to_string();
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    tmp.push(format!("{file_name}.tmp.{ts}"));

    let mut guard = TempFileGuard {
        path: &tmp,
        armed: true,
    };

    {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(path)
                .map(|m| m.permissions().mode() & 0o7777)
                .unwrap_or(0o600);
            opts.mode(mode);
        }
        let mut f = opts.open(&tmp).map_err(|e| AppError::io(&tmp, e))?;
        f.write_all(data).map_err(|e| AppError::io(&tmp, e))?;
        f.flush().map_err(|e| AppError::io(&tmp, e))?;
        f.sync_all().map_err(|e| AppError::io(&tmp, e))?;
    }

    #[cfg(unix)]
    {
        // `mode()` above is filtered by the umask; re-apply the original mode
        // of an existing target so permissions are preserved exactly.
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            let perm = meta.permissions().mode();
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(perm));
        }
    }

    replace_file(&tmp, path).map_err(|e| AppError::IoContext {
        context: format!("原子替换失败: {} -> {}", tmp.display(), path.display()),
        source: e,
    })?;
    guard.armed = false;

    #[cfg(unix)]
    {
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    Ok(())
}

/// Tighten permissions of an existing secret-bearing file to 0600 when it is
/// readable by group/others. Returns `true` when permissions were changed.
#[cfg(unix)]
pub fn tighten_secret_file_permissions(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    let mode = meta.permissions().mode() & 0o777;
    if mode & 0o077 == 0 {
        return false;
    }
    match fs::set_permissions(path, fs::Permissions::from_mode(0o600)) {
        Ok(()) => {
            log::info!(
                "Restricted permissions of {} from {:o} to 600",
                path.display(),
                mode
            );
            true
        }
        Err(e) => {
            log::warn!("Failed to restrict permissions of {}: {e}", path.display());
            false
        }
    }
}

#[cfg(not(unix))]
pub fn tighten_secret_file_permissions(_path: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    // ---- SR-06 ----

    fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut out: Vec<(String, Vec<u8>)> = fs::read_dir(dir)
            .unwrap()
            .map(|e| {
                let e = e.unwrap();
                (
                    e.file_name().to_string_lossy().to_string(),
                    fs::read(e.path()).unwrap(),
                )
            })
            .collect();
        out.sort();
        out
    }

    fn three_writes(dir: &Path) -> Result<(), AppError> {
        write_text_file(&dir.join("settings.json"), "{\"new\":1}")?;
        write_text_file(&dir.join("auth.json"), "{\"OPENAI_API_KEY\":\"new\"}")?;
        write_text_file(&dir.join("created.toml"), "x = 1")?;
        delete_file(&dir.join("obsolete.json"))?;
        Ok(())
    }

    fn seed(dir: &Path) {
        fs::write(dir.join("settings.json"), "{\"old\":1}").unwrap();
        fs::write(dir.join("auth.json"), "{\"OPENAI_API_KEY\":\"old\"}").unwrap();
        fs::write(dir.join("obsolete.json"), "{}").unwrap();
    }

    #[test]
    fn staged_apply_rolls_back_when_the_second_write_fails() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        let before = snapshot(dir.path());

        inject_staged_commit_failure(Some(1));
        let mut report = None;
        let err =
            apply_staged(|| three_writes(dir.path()), |r| report = Some(r.clone())).unwrap_err();
        assert!(err.to_string().contains("auth.json"), "{err}");
        let report = report.expect("rollback reported");
        assert!(report.failed_path.ends_with("auth.json"));
        assert_eq!(report.restored.len(), 1);
        assert!(report.rollback_errors.is_empty());
        // Every file unchanged, nothing created, no temp files left behind.
        assert_eq!(snapshot(dir.path()), before);
    }

    #[test]
    fn staged_apply_rolls_back_creations_and_deletions() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        let before = snapshot(dir.path());
        // Fail the last step (the delete) after a creation went through.
        inject_staged_commit_failure(Some(3));
        assert!(apply_staged(|| three_writes(dir.path()), |_| {}).is_err());
        assert_eq!(snapshot(dir.path()), before);
    }

    #[test]
    fn staged_apply_writes_nothing_when_the_writer_fails() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        let before = snapshot(dir.path());
        let r: Result<(), AppError> = apply_staged(
            || {
                write_text_file(&dir.path().join("settings.json"), "{}")?;
                Err(AppError::Message("boom".into()))
            },
            |_| panic!("nothing to roll back"),
        );
        assert!(r.is_err());
        assert_eq!(snapshot(dir.path()), before);
    }

    #[test]
    fn staged_apply_commits_everything_on_success() {
        let dir = tempfile::tempdir().unwrap();
        seed(dir.path());
        apply_staged(|| three_writes(dir.path()), |_| panic!("no rollback")).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("auth.json")).unwrap(),
            "{\"OPENAI_API_KEY\":\"new\"}"
        );
        assert!(dir.path().join("created.toml").exists());
        assert!(!dir.path().join("obsolete.json").exists());
        let names: Vec<_> = snapshot(dir.path()).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["auth.json", "created.toml", "settings.json"]);
    }

    #[test]
    fn write_json_file_preserves_user_key_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"zeta":1,"env":{"Z":"1","A":"2"},"alpha":true}"#).unwrap();
        let mut value: Value = read_json_file(&path).unwrap();
        value["env"]["NEW"] = Value::String("x".into());
        write_json_file(&path, &value).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let zeta = text.find("zeta").unwrap();
        let alpha = text.find("alpha").unwrap();
        assert!(zeta < alpha, "top-level order kept: {text}");
        assert!(text.find("\"Z\"").unwrap() < text.find("\"A\"").unwrap());
        assert!(text.find("\"A\"").unwrap() < text.find("NEW").unwrap());
    }

    #[test]
    fn atomic_write_replaces_existing_and_leaves_no_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("settings.json");
        atomic_write(&target, b"one").unwrap();
        atomic_write(&target, b"two").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "two");
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn atomic_write_failure_keeps_original() {
        let dir = tempfile::tempdir().unwrap();
        // Target is a non-empty directory: rename must fail, and nothing may be lost.
        let target = dir.path().join("cfg");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep.txt"), "keep").unwrap();
        assert!(atomic_write(&target, b"new").is_err());
        assert_eq!(fs::read_to_string(target.join("keep.txt")).unwrap(), "keep");
        let leftovers = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .count();
        assert_eq!(leftovers, 0);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_new_file_is_private_and_existing_mode_preserved() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let fresh = dir.path().join("auth.json");
        atomic_write(&fresh, b"{}").unwrap();
        assert_eq!(
            fs::metadata(&fresh).unwrap().permissions().mode() & 0o777,
            0o600
        );

        let existing = dir.path().join("public.toml");
        fs::write(&existing, "a").unwrap();
        fs::set_permissions(&existing, fs::Permissions::from_mode(0o644)).unwrap();
        atomic_write(&existing, b"b").unwrap();
        assert_eq!(
            fs::metadata(&existing).unwrap().permissions().mode() & 0o777,
            0o644
        );
    }

    #[cfg(unix)]
    #[test]
    fn tighten_secret_file_permissions_restricts_world_readable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("settings.json");
        fs::write(&f, "{}").unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(tighten_secret_file_permissions(&f));
        assert_eq!(
            fs::metadata(&f).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(!tighten_secret_file_permissions(&f));
    }

    #[test]
    fn derive_mcp_path_from_override_uses_config_dir_for_custom_path() {
        let override_dir = PathBuf::from("/tmp/profile/.claude");
        let derived = derive_mcp_path_from_override(&override_dir);
        assert_eq!(derived, PathBuf::from("/tmp/profile/.claude/.claude.json"));
    }

    #[test]
    fn derive_mcp_path_from_override_uses_config_dir_for_non_hidden_folder() {
        let override_dir = PathBuf::from("/data/claude-config");
        let derived = derive_mcp_path_from_override(&override_dir);
        assert_eq!(derived, PathBuf::from("/data/claude-config/.claude.json"));
    }

    #[test]
    fn derive_mcp_path_from_override_supports_relative_rootless_dir() {
        let override_dir = PathBuf::from("claude");
        let derived = derive_mcp_path_from_override(&override_dir);
        assert_eq!(derived, PathBuf::from("claude/.claude.json"));
    }

    #[test]
    fn derive_mcp_path_from_root_like_dir_uses_root_file() {
        let override_dir = PathBuf::from("/");
        let derived = derive_mcp_path_from_override(&override_dir);
        assert_eq!(derived, PathBuf::from("/.claude.json"));
    }

    #[test]
    fn derive_mcp_path_from_override_preserves_leading_parent_dirs() {
        let override_dir = PathBuf::from("../../profiles/work/.claude");
        let derived = derive_mcp_path_from_override(&override_dir);
        assert_eq!(derived, override_dir.join(".claude.json"));
    }

    #[cfg(windows)]
    #[test]
    fn wsl_unc_home_default_uses_split_mcp_path() {
        let override_dir = PathBuf::from(r"\\wsl$\Ubuntu\home\travis\.claude");
        let derived = default_mcp_path_for_config_dir(&override_dir)
            .expect("WSL home default should use split MCP path");
        assert_eq!(
            derived,
            PathBuf::from(r"\\wsl$\Ubuntu\home\travis\.claude.json")
        );
    }

    #[cfg(windows)]
    #[test]
    fn wsl_unc_root_default_uses_split_mcp_path() {
        let override_dir = PathBuf::from(r"\\wsl.localhost\Ubuntu\root\.claude");
        let derived = default_mcp_path_for_config_dir(&override_dir)
            .expect("WSL root default should use split MCP path");
        assert_eq!(
            derived,
            PathBuf::from(r"\\wsl.localhost\Ubuntu\root\.claude.json")
        );
    }

    #[cfg(windows)]
    #[test]
    fn wsl_unc_custom_dir_uses_nested_mcp_path() {
        let override_dir = PathBuf::from(r"\\wsl$\Ubuntu\opt\claude\.claude");
        assert!(default_mcp_path_for_config_dir(&override_dir).is_none());
        assert_eq!(
            derive_mcp_path_from_override(&override_dir),
            PathBuf::from(r"\\wsl$\Ubuntu\opt\claude\.claude\.claude.json")
        );
    }
}

/// 复制文件
pub fn copy_file(from: &Path, to: &Path) -> Result<(), AppError> {
    fs::copy(from, to).map_err(|e| AppError::IoContext {
        context: format!("复制文件失败 ({} -> {})", from.display(), to.display()),
        source: e,
    })?;
    Ok(())
}

/// 删除文件
pub fn delete_file(path: &Path) -> Result<(), AppError> {
    if capture_write(path, None) {
        return Ok(());
    }
    if path.exists() {
        fs::remove_file(path).map_err(|e| AppError::io(path, e))?;
        own_writes::record(path, None);
    }
    Ok(())
}

// ---- UX-07: dry-run write capture -----------------------------------------

/// One file change recorded during [`capture_writes`]: `after` is `None` when
/// the writer deleted the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedWrite {
    pub path: PathBuf,
    pub after: Option<Vec<u8>>,
}

thread_local! {
    static CAPTURE: std::cell::RefCell<Option<Vec<CapturedWrite>>> =
        const { std::cell::RefCell::new(None) };
}

/// Record a write when a capture is active on this thread. Returns `true`
/// when the write was captured (and must not reach the disk).
fn capture_write(path: &Path, data: Option<&[u8]>) -> bool {
    CAPTURE.with(|c| {
        let mut slot = c.borrow_mut();
        let Some(list) = slot.as_mut() else {
            return false;
        };
        let after = data.map(<[u8]>::to_vec);
        match list.iter_mut().find(|w| w.path == path) {
            Some(existing) => existing.after = after,
            None => list.push(CapturedWrite {
                path: path.to_path_buf(),
                after,
            }),
        }
        true
    })
}

fn captured(path: &Path) -> Option<Option<Vec<u8>>> {
    CAPTURE.with(|c| {
        c.borrow()
            .as_ref()
            .and_then(|list| list.iter().find(|w| w.path == path))
            .map(|w| w.after.clone())
    })
}

/// Run `f` with every `atomic_write` / `delete_file` on this thread recorded
/// instead of performed (UX-07). Readers that go through
/// [`read_to_string_overlaid`] / [`overlay_exists`] see the captured state,
/// so a writer that rewrites a file in several steps previews correctly.
/// Captures do not nest: an inner call runs inside the outer capture.
pub fn capture_writes<R>(f: impl FnOnce() -> R) -> (R, Vec<CapturedWrite>) {
    let nested = CAPTURE.with(|c| c.borrow().is_some());
    if nested {
        return (f(), Vec::new());
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            CAPTURE.with(|c| *c.borrow_mut() = None);
        }
    }
    CAPTURE.with(|c| *c.borrow_mut() = Some(Vec::new()));
    let reset = Reset;
    let result = f();
    let writes = CAPTURE.with(|c| c.borrow_mut().take()).unwrap_or_default();
    drop(reset);
    (result, writes)
}

/// `path.exists()`, honouring an active write capture.
pub fn overlay_exists(path: &Path) -> bool {
    match captured(path) {
        Some(after) => after.is_some(),
        None => path.exists(),
    }
}

/// `fs::read_to_string`, honouring an active write capture.
pub fn read_to_string_overlaid(path: &Path) -> std::io::Result<String> {
    match captured(path) {
        Some(Some(bytes)) => String::from_utf8(bytes)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
        Some(None) => Err(std::io::Error::from(std::io::ErrorKind::NotFound)),
        None => fs::read_to_string(path),
    }
}

// ---- SR-06: staged multi-file apply with rollback ---------------------------

/// What happened when a staged apply had to roll back.
#[derive(Debug, Clone)]
pub struct RollbackReport {
    /// The file whose replacement failed.
    pub failed_path: PathBuf,
    pub error: String,
    /// Files that had already been replaced and were restored.
    pub restored: Vec<PathBuf>,
    /// Restores that failed (the file may be left changed).
    pub rollback_errors: Vec<String>,
}

#[cfg(test)]
thread_local! {
    /// Fault injection: fail the n-th (0-based) replacement of the next
    /// staged commit on this thread.
    static FAIL_COMMIT_AT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Make the `index`-th file replacement of the next staged commit on this
/// thread fail (tests only).
#[cfg(test)]
pub(crate) fn inject_staged_commit_failure(index: Option<usize>) {
    FAIL_COMMIT_AT.with(|c| c.set(index));
}

fn injected_failure(_index: usize) -> Option<std::io::Error> {
    #[cfg(test)]
    {
        if FAIL_COMMIT_AT.with(|c| c.get()) == Some(_index) {
            FAIL_COMMIT_AT.with(|c| c.set(None));
            return Some(std::io::Error::other("injected staged write failure"));
        }
    }
    None
}

/// Run `f` with its file writes staged, then apply them all or none (SR-06).
///
/// Every `atomic_write` / `delete_file` inside `f` is captured (UX-07), so a
/// failing `f` leaves the disk untouched. The captured writes are then staged
/// as temp files next to their targets and renamed in sequence; when a rename
/// fails, the files already replaced are restored from their snapshots and
/// `on_rollback` is called with a report. Inside an outer capture (a preview)
/// `f` just runs and its writes join that capture.
pub fn apply_staged<R>(
    f: impl FnOnce() -> Result<R, AppError>,
    on_rollback: impl FnOnce(&RollbackReport),
) -> Result<R, AppError> {
    if CAPTURE.with(|c| c.borrow().is_some()) {
        return f();
    }
    let (result, writes) = capture_writes(f);
    let value = result?;
    if let Err(failure) = commit_staged(&writes) {
        let (err, report) = *failure;
        log::error!(
            "[apply] write of {} failed, rolled back {} file(s): {}",
            report.failed_path.display(),
            report.restored.len(),
            report.error
        );
        on_rollback(&report);
        return Err(err);
    }
    Ok(value)
}

struct StagedFile<'a> {
    write: &'a CapturedWrite,
    original: Option<Vec<u8>>,
    tmp: Option<PathBuf>,
}

fn stage_temp(path: &Path, data: &[u8], seq: usize) -> Result<PathBuf, AppError> {
    let parent = path
        .parent()
        .ok_or_else(|| AppError::Config(format!("invalid path: {}", path.display())))?;
    fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    let file_name = path
        .file_name()
        .ok_or_else(|| AppError::Config(format!("invalid path: {}", path.display())))?
        .to_string_lossy()
        .to_string();
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = parent.join(format!("{file_name}.staged.{ts}.{seq}"));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o7777)
            .unwrap_or(0o600);
        opts.mode(mode);
    }
    let write = || -> std::io::Result<()> {
        let mut f = opts.open(&tmp)?;
        f.write_all(data)?;
        f.flush()?;
        f.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = fs::metadata(path) {
                fs::set_permissions(&tmp, fs::Permissions::from_mode(meta.permissions().mode()))?;
            }
        }
        Ok(())
    };
    if let Err(e) = write() {
        let _ = fs::remove_file(&tmp);
        return Err(AppError::io(&tmp, e));
    }
    Ok(tmp)
}

fn cleanup_temps(staged: &[StagedFile<'_>]) {
    for s in staged {
        if let Some(tmp) = &s.tmp {
            let _ = fs::remove_file(tmp);
        }
    }
}

/// The error of a failed [`commit_staged`] and what was rolled back.
pub type StagedFailure = Box<(AppError, RollbackReport)>;

/// Apply captured writes all-or-nothing. On failure returns the error and a
/// rollback report (files already replaced are restored).
pub fn commit_staged(writes: &[CapturedWrite]) -> Result<(), StagedFailure> {
    let fail_early = |path: &Path, err: AppError| {
        let report = RollbackReport {
            failed_path: path.to_path_buf(),
            error: err.to_string(),
            restored: Vec::new(),
            rollback_errors: Vec::new(),
        };
        Box::new((err, report))
    };

    // 1. Snapshot the originals and skip no-op writes.
    let mut staged: Vec<StagedFile<'_>> = Vec::new();
    for w in writes {
        let original = match fs::read(&w.path) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(fail_early(&w.path, AppError::io(&w.path, e))),
        };
        if original == w.after {
            continue;
        }
        staged.push(StagedFile {
            write: w,
            original,
            tmp: None,
        });
    }

    // 2. Stage every new content as a temp file next to its target.
    for i in 0..staged.len() {
        let Some(after) = staged[i].write.after.as_deref() else {
            continue;
        };
        match stage_temp(&staged[i].write.path, after, i) {
            Ok(tmp) => staged[i].tmp = Some(tmp),
            Err(e) => {
                cleanup_temps(&staged);
                return Err(fail_early(&staged[i].write.path, e));
            }
        }
    }

    // 3. Replace in sequence; roll back on the first failure.
    for i in 0..staged.len() {
        let path = &staged[i].write.path;
        let outcome = match injected_failure(i) {
            Some(e) => Err(e),
            None => match &staged[i].tmp {
                Some(tmp) => replace_file(tmp, path),
                None => match fs::remove_file(path) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    other => other,
                },
            },
        };
        if let Err(e) = outcome {
            let err = AppError::IoContext {
                context: format!("staged write failed: {}", path.display()),
                source: e,
            };
            let mut report = RollbackReport {
                failed_path: path.clone(),
                error: err.to_string(),
                restored: Vec::new(),
                rollback_errors: Vec::new(),
            };
            for done in staged[..i].iter().rev() {
                let p = &done.write.path;
                let restore = match &done.original {
                    Some(bytes) => atomic_write_to_disk(p, bytes),
                    None => fs::remove_file(p).map_err(|e| AppError::io(p, e)),
                };
                match restore {
                    Ok(()) => {
                        own_writes::record(p, done.original.as_deref());
                        report.restored.push(p.clone());
                    }
                    Err(e) => report.rollback_errors.push(format!("{}: {e}", p.display())),
                }
            }
            cleanup_temps(&staged[i..]);
            return Err(Box::new((err, report)));
        }
        own_writes::record(path, staged[i].write.after.as_deref());
    }

    #[cfg(unix)]
    {
        let mut dirs: Vec<&Path> = staged
            .iter()
            .filter_map(|s| s.write.path.parent())
            .collect();
        dirs.dedup();
        for d in dirs {
            if let Ok(dir) = fs::File::open(d) {
                let _ = dir.sync_all();
            }
        }
    }
    Ok(())
}

// ---- UX-08: write-generation tracking ---------------------------------------

/// Fingerprints of the files CC Switch itself wrote, so the live-config drift
/// watcher can tell its own writes from a user's edits.
pub mod own_writes {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    /// `None` = CC Switch deleted the file.
    static WRITES: Mutex<Option<HashMap<PathBuf, Option<u64>>>> = Mutex::new(None);

    /// Stable content fingerprint (FNV-1a, 64 bit).
    pub fn fingerprint(data: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in data {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    pub fn record(path: &Path, data: Option<&[u8]>) {
        let mut guard = WRITES.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get_or_insert_with(HashMap::new)
            .insert(path.to_path_buf(), data.map(fingerprint));
    }

    /// The fingerprint of CC Switch's last write to `path`: `Some(None)` when
    /// it deleted the file, `None` when it never touched it.
    pub fn last(path: &Path) -> Option<Option<u64>> {
        let guard = WRITES.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().and_then(|m| m.get(path).copied())
    }
}

/// 检查 Claude Code 配置状态
#[derive(Serialize, Deserialize)]
pub struct ConfigStatus {
    pub exists: bool,
    pub path: String,
}

/// 获取 Claude Code 配置状态
pub fn get_claude_config_status() -> ConfigStatus {
    let path = get_claude_settings_path();
    ConfigStatus {
        exists: path.exists(),
        path: path.to_string_lossy().to_string(),
    }
}
