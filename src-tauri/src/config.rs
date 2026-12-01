use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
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

/// 获取应用配置目录路径 (~/.cc-switch)
pub fn get_app_config_dir() -> PathBuf {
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
    if !path.exists() {
        return Err(AppError::Config(crate::tr!(
            "common.fileNotFound",
            path = path.display()
        )));
    }

    let content = fs::read_to_string(path).map_err(|e| AppError::io(path, e))?;

    serde_json::from_str(&content).map_err(|e| AppError::json(path, e))
}

/// 递归排序 JSON 对象的键（按字母顺序），确保序列化输出是确定性的
fn sort_json_keys(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut sorted_map = Map::new();
            let mut keys: Vec<_> = map.keys().collect();
            keys.sort();
            for key in keys {
                sorted_map.insert(key.clone(), sort_json_keys(&map[key]));
            }
            Value::Object(sorted_map)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(sort_json_keys).collect()),
        other => other.clone(),
    }
}

/// 写入 JSON 配置文件（键按字母排序，确保确定性输出）
pub fn write_json_file<T: Serialize>(path: &Path, data: &T) -> Result<(), AppError> {
    // 确保目录存在
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    let value = serde_json::to_value(data).map_err(|e| AppError::JsonSerialize { source: e })?;
    let sorted_value = sort_json_keys(&value);
    let json = serde_json::to_string_pretty(&sorted_value)
        .map_err(|e| AppError::JsonSerialize { source: e })?;

    // JSON 配置（settings.json / auth.json / .claude.json 等）常含 API Key
    atomic_write_private(path, json.as_bytes())
}

/// 原子写入文本文件（用于 TOML/纯文本）
pub fn write_text_file(path: &Path, data: &str) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    atomic_write(path, data.as_bytes())
}

/// 新建文件时的权限策略
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewFileMode {
    /// 使用进程 umask 默认权限
    Default,
    /// 新文件仅当前用户可读写（0600），已存在文件保留原权限
    Private,
    /// 无论文件是否存在，始终强制 0600（OAuth token 存储等）
    AlwaysPrivate,
}

/// 原子写入：写入临时文件后 rename 替换，避免半写状态
///
/// - 已存在的文件：保留其权限
/// - 新文件：使用默认权限
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<(), AppError> {
    atomic_write_with(path, data, NewFileMode::Default)
}

/// 原子写入可能包含密钥的文件：新文件以 0600 创建，已存在文件保留原权限
pub fn atomic_write_private(path: &Path, data: &[u8]) -> Result<(), AppError> {
    atomic_write_with(path, data, NewFileMode::Private)
}

/// `atomic_write` 内的故障注入点（FIX-02）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultPoint {
    /// 临时文件只写了一半数据
    MidWrite,
    /// 临时文件已写完并 fsync，尚未 rename
    BeforeRename,
}

impl FaultPoint {
    // Justified: only the fault-injection hooks (tests / `test-hooks` feature) read it.
    #[cfg_attr(not(any(test, feature = "test-hooks")), allow(dead_code))]
    fn name(self) -> &'static str {
        match self {
            Self::MidWrite => "atomic_write:mid_write",
            Self::BeforeRename => "atomic_write:before_rename",
        }
    }
}

/// 测试钩子：环境变量 `CC_SWITCH_FAULT_INJECT` 等于该点名称时立即 `abort()`，
/// 模拟进程在写入途中被杀死。仅在单元测试或 `test-hooks` feature 下编译进来。
#[cfg(any(test, feature = "test-hooks"))]
pub fn fault_point(point: FaultPoint) {
    if std::env::var("CC_SWITCH_FAULT_INJECT").ok().as_deref() == Some(point.name()) {
        std::process::abort();
    }
}

#[cfg(not(any(test, feature = "test-hooks")))]
#[inline(always)]
pub fn fault_point(_point: FaultPoint) {}

/// 原子写入实现：
/// 1. 在同目录创建唯一临时文件（`create_new`，避免覆盖/符号链接攻击）
/// 2. 写入并 `sync_all`
/// 3. 设置权限（保留旧权限或按策略）
/// 4. rename 覆盖（Windows 上 std::fs::rename 使用 MOVEFILE_REPLACE_EXISTING，无需先删除）
/// 5. Unix 下 fsync 父目录，确保 rename 持久化
pub fn atomic_write_with(path: &Path, data: &[u8], mode: NewFileMode) -> Result<(), AppError> {
    // FIX-23: dotfile managers (stow, chezmoi) symlink config files; write through the
    // link to its target so the link itself survives.
    let resolved = resolve_symlink_target(path);
    let path = resolved.as_path();
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| AppError::Config(crate::tr!("common.invalidPath")))?;
    fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;

    let file_name = path
        .file_name()
        .ok_or_else(|| AppError::Config(crate::tr!("common.invalidFileName")))?
        .to_string_lossy()
        .to_string();

    #[cfg(unix)]
    let existing_mode = {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .ok()
            .map(|m| m.permissions().mode() & 0o7777)
    };

    let mut attempt: u32 = 0;
    let (tmp, mut file) = loop {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let tmp = parent.join(format!(".{file_name}.tmp.{}.{ts}", std::process::id()));
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // 私有文件或覆盖已有文件时先以 0600 创建临时文件，避免写入过程中被他人读取；
            // 默认模式下的新文件交给 umask 决定（与普通 File::create 一致）
            if mode != NewFileMode::Default || existing_mode.is_some() {
                opts.mode(0o600);
            }
        }
        match opts.open(&tmp) {
            Ok(f) => break (tmp, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && attempt < 8 => {
                attempt += 1;
                continue;
            }
            Err(e) => return Err(AppError::io(&tmp, e)),
        }
    };

    let write_result = (|| -> std::io::Result<()> {
        // 分两段写，给故障注入点一个「写到一半」的位置（FIX-02）
        let (head, tail) = data.split_at(data.len() / 2);
        file.write_all(head)?;
        file.flush()?;
        fault_point(FaultPoint::MidWrite);
        file.write_all(tail)?;
        file.flush()?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(e) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(AppError::io(&tmp, e));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let target_mode = match (existing_mode, mode) {
            (_, NewFileMode::AlwaysPrivate) => Some(0o600),
            (Some(m), _) => Some(m),
            (None, NewFileMode::Private) => Some(0o600),
            (None, NewFileMode::Default) => None,
        };
        if let Some(m) = target_mode {
            if let Err(e) = fs::set_permissions(&tmp, fs::Permissions::from_mode(m)) {
                let _ = fs::remove_file(&tmp);
                return Err(AppError::io(&tmp, e));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = mode;

    fault_point(FaultPoint::BeforeRename);
    if let Err(e) = rename_with_retry(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(AppError::IoContext {
            context: crate::tr!(
                "common.atomicReplaceFailed",
                tmp = tmp.display(),
                path = path.display()
            ),
            source: e,
        });
    }

    #[cfg(unix)]
    {
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }

    Ok(())
}

/// Follow a chain of symlinks at `path` (FIX-23) and return the final path to write to.
/// A dangling link resolves to its (not yet existing) target. Relative link targets
/// resolve against the link's directory. Loops stop after 40 hops and fall back to `path`.
pub fn resolve_symlink_target(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    for _ in 0..40 {
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => match fs::read_link(&current) {
                Ok(target) => {
                    current = if target.is_absolute() {
                        target
                    } else {
                        current.parent().map(|p| p.join(&target)).unwrap_or(target)
                    };
                }
                Err(_) => return current,
            },
            _ => return current,
        }
    }
    log::warn!("symlink chain too long or looping: {}", path.display());
    path.to_path_buf()
}

/// `fs::rename` with a short retry for transient Windows sharing violations (an editor or
/// antivirus holding the target open). Other platforms try once.
fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let mut last = None;
        for attempt in 0..5u64 {
            match fs::rename(from, to) {
                Ok(()) => return Ok(()),
                // ERROR_ACCESS_DENIED (5), ERROR_SHARING_VIOLATION (32), ERROR_LOCK_VIOLATION (33)
                Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                    last = Some(e);
                    std::thread::sleep(std::time::Duration::from_millis(20 * (attempt + 1)));
                }
                Err(e) => return Err(e),
            }
        }
        Err(last.unwrap_or_else(|| std::io::Error::other("rename failed")))
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)
    }
}

/// Is `name` an `atomic_write` temp file (`.{file}.tmp.{pid}.{nanos}`)?
fn is_atomic_temp_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix('.') else {
        return false;
    };
    let mut parts = rest.rsplitn(3, '.');
    let (Some(ts), Some(pid), Some(head)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !ts.is_empty()
        && ts.bytes().all(|b| b.is_ascii_digit())
        && !pid.is_empty()
        && pid.bytes().all(|b| b.is_ascii_digit())
        && head.len() > ".tmp".len()
        && head.ends_with(".tmp")
}

/// Remove `atomic_write` temp files older than `max_age` left behind in `dir` by a crash
/// (FIX-23). Only `dir` itself is scanned. Returns how many files were removed.
pub fn sweep_stale_temp_files(dir: &Path, max_age: std::time::Duration) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let now = std::time::SystemTime::now();
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !is_atomic_temp_name(name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let old_enough = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age >= max_age);
        if old_enough && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Sweep stale `atomic_write` temp files (older than 1 h) from every directory CC Switch
/// writes configs into (FIX-23). Called once at startup.
pub fn sweep_stale_temp_files_at_startup() {
    const MAX_AGE: std::time::Duration = std::time::Duration::from_secs(3600);
    let home = get_home_dir();
    let mut dirs = vec![
        get_app_config_dir(),
        get_claude_config_dir(),
        crate::codex_config::get_codex_config_dir(),
        crate::gemini_config::get_gemini_dir(),
    ];
    if let Some(parent) = get_claude_settings_path().parent() {
        dirs.push(parent.to_path_buf());
    }
    dirs.push(home.clone());
    let removed = sweep_stale_temp_files_in(dirs, MAX_AGE);
    if removed > 0 {
        log::info!("removed {removed} stale temp file(s) left by interrupted writes");
    }
}

/// Sweep `dirs` and, because writes go through symlinks (dotfile managers),
/// also the directory of every symlinked file's final target in them, where
/// the interrupted write left its temp file (FIX-23).
fn sweep_stale_temp_files_in(mut dirs: Vec<PathBuf>, max_age: std::time::Duration) -> usize {
    let targets: Vec<PathBuf> = dirs.iter().flat_map(|d| symlink_target_dirs(d)).collect();
    dirs.extend(targets);
    dirs.sort();
    dirs.dedup();
    dirs.iter()
        .map(|d| sweep_stale_temp_files(d, max_age))
        .sum()
}

/// Directories holding the final targets of the symlinked files in `dir`.
fn symlink_target_dirs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_symlink()))
        .filter_map(|e| {
            let target = resolve_symlink_target(&e.path());
            if !target.is_file() {
                return None;
            }
            target.parent().map(Path::to_path_buf)
        })
        .collect()
}

/// SEC-12: remove group/other access from `path` (a file or directory). No-op on
/// non-unix platforms and for paths that do not exist. Returns whether it changed.
pub fn restrict_to_owner(path: &Path) -> std::io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        let mode = meta.permissions().mode() & 0o7777;
        if mode & 0o077 == 0 {
            return Ok(false);
        }
        let owner_only = if meta.is_dir() { 0o700 } else { mode & 0o700 };
        fs::set_permissions(path, fs::Permissions::from_mode(owner_only))?;
        Ok(true)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(false)
    }
}

/// SEC-12: create an empty file readable by its owner only, unless it already
/// exists. Used before SQLite opens a new database / backup file, so the file (and
/// the `-wal` / `-shm` files SQLite derives from it) never exist with umask modes.
pub fn create_private_file_if_missing(path: &Path) -> Result<(), AppError> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    match opts.open(path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(AppError::io(path, e)),
    }
}

/// 复制文件
pub fn copy_file(from: &Path, to: &Path) -> Result<(), AppError> {
    fs::copy(from, to).map_err(|e| AppError::IoContext {
        context: crate::tr!(
            "common.copyFileFailed",
            from = from.display(),
            to = to.display()
        ),
        source: e,
    })?;
    Ok(())
}

/// 删除文件
pub fn delete_file(path: &Path) -> Result<(), AppError> {
    if path.exists() {
        fs::remove_file(path).map_err(|e| AppError::io(path, e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn fix23_atomic_write_through_symlink_keeps_link_and_updates_target() {
        let dir = tempfile::tempdir().unwrap();
        let dotfiles = dir.path().join("dotfiles");
        fs::create_dir_all(&dotfiles).unwrap();
        let target = dotfiles.join("settings.json");
        fs::write(&target, b"old").unwrap();
        let cfg = dir.path().join("cfg");
        fs::create_dir_all(&cfg).unwrap();
        let link = cfg.join("settings.json");
        // relative link, like stow creates
        std::os::unix::fs::symlink("../dotfiles/settings.json", &link).unwrap();

        atomic_write(&link, b"new").unwrap();

        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(fs::read(&link).unwrap(), b"new");
        // no temp files left next to the link or the target
        for d in [&cfg, &dotfiles] {
            let names: Vec<_> = fs::read_dir(d).unwrap().flatten().collect();
            assert_eq!(names.len(), 1, "{names:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn fix23_dangling_and_looping_links() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("a.json");
        let target = dir.path().join("real.json");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        atomic_write(&link, b"x").unwrap();
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&target).unwrap(), b"x");

        let l1 = dir.path().join("l1");
        let l2 = dir.path().join("l2");
        std::os::unix::fs::symlink(&l2, &l1).unwrap();
        std::os::unix::fs::symlink(&l1, &l2).unwrap();
        assert_eq!(resolve_symlink_target(&l1), l1);
    }

    #[test]
    fn fix23_sweep_removes_only_stale_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let stale = dir
            .path()
            .join(".settings.json.tmp.1234.1700000000000000000");
        let fresh = dir.path().join(".config.toml.tmp.99.1800000000000000000");
        let unrelated = dir.path().join(".settings.json.tmp.bak");
        let user = dir.path().join("settings.json");
        for p in [&stale, &fresh, &unrelated, &user] {
            fs::write(p, b"x").unwrap();
        }
        let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
        for p in [&stale, &unrelated, &user] {
            fs::File::options()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(two_hours_ago)
                .unwrap();
        }

        let removed = sweep_stale_temp_files(dir.path(), std::time::Duration::from_secs(3600));

        assert_eq!(removed, 1);
        assert!(!stale.exists());
        assert!(fresh.exists(), "younger than 1 h");
        assert!(unrelated.exists());
        assert!(user.exists());
    }

    /// FIX-23: a write through a symlink leaves its temp file next to the
    /// target, so the sweep covers the target's directory too.
    #[cfg(unix)]
    #[test]
    fn fix23_sweep_covers_symlink_target_dirs() {
        let config = tempfile::tempdir().unwrap();
        let dotfiles = tempfile::tempdir().unwrap();
        let target = dotfiles.path().join("settings.json");
        fs::write(&target, b"{}").unwrap();
        std::os::unix::fs::symlink(&target, config.path().join("settings.json")).unwrap();
        let stale = dotfiles
            .path()
            .join(".settings.json.tmp.1234.1700000000000000000");
        fs::write(&stale, b"x").unwrap();
        let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
        fs::File::options()
            .write(true)
            .open(&stale)
            .unwrap()
            .set_modified(two_hours_ago)
            .unwrap();

        let removed = sweep_stale_temp_files_in(
            vec![config.path().to_path_buf()],
            std::time::Duration::from_secs(3600),
        );

        assert_eq!(removed, 1);
        assert!(!stale.exists());
        assert!(target.exists());
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_private_creates_0600_and_preserves_existing_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("auth.json");
        atomic_write_private(&p, b"{}").unwrap();
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );

        fs::set_permissions(&p, fs::Permissions::from_mode(0o640)).unwrap();
        atomic_write_private(&p, b"{\"a\":1}").unwrap();
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert_eq!(fs::read(&p).unwrap(), b"{\"a\":1}");
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        atomic_write(&p, b"a").unwrap();
        atomic_write(&p, b"b").unwrap();
        assert_eq!(fs::read(&p).unwrap(), b"b");
        let entries: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(entries.len(), 1);
    }

    /// FIX-02：子进程在 `atomic_write` 中途被杀死（abort）后，旧文件必须完好。
    ///
    /// 父测试以 `CC_SWITCH_FAULT_INJECT=<point>` 重新运行本测试二进制里的
    /// `fault_injection_child`，子进程在注入点 abort。
    fn run_fault_child(point: FaultPoint, target: &Path) -> std::process::ExitStatus {
        let exe = std::env::current_exe().expect("test binary");
        std::process::Command::new(exe)
            .args([
                "--exact",
                "config::tests::fault_injection_child",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("CC_SWITCH_FAULT_INJECT", point.name())
            .env("CC_SWITCH_FAULT_TARGET", target)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("spawn child")
    }

    /// 只在父测试设置了目标路径时才做事；正常测试运行中是空操作。
    #[test]
    fn fault_injection_child() {
        let Ok(target) = std::env::var("CC_SWITCH_FAULT_TARGET") else {
            return;
        };
        let new_data = vec![b'N'; 64 * 1024];
        atomic_write(Path::new(&target), &new_data).expect("write");
        // 走到这里说明注入点没生效：以特殊退出码告诉父进程
        std::process::exit(42);
    }

    #[test]
    fn killed_mid_write_leaves_old_file_intact() {
        for point in [FaultPoint::MidWrite, FaultPoint::BeforeRename] {
            let dir = tempfile::tempdir().unwrap();
            let target = dir.path().join("settings.json");
            let old = br#"{"webdavPassword":"old-value","n":1}"#;
            fs::write(&target, old).unwrap();

            let status = run_fault_child(point, &target);
            assert!(!status.success(), "{point:?}: child must die");
            assert_ne!(
                status.code(),
                Some(42),
                "{point:?}: fault point not reached"
            );

            assert_eq!(
                fs::read(&target).unwrap(),
                old,
                "{point:?}: old file must survive a kill mid-write"
            );
            // 留下的只可能是隐藏临时文件，目标文件本身没被截断
            for entry in fs::read_dir(dir.path()).unwrap() {
                let name = entry.unwrap().file_name().to_string_lossy().to_string();
                assert!(
                    name == "settings.json" || name.starts_with(".settings.json.tmp."),
                    "{point:?}: unexpected file {name}"
                );
            }

            // 进程恢复后再写一次能成功
            atomic_write(&target, b"{}").unwrap();
            assert_eq!(fs::read(&target).unwrap(), b"{}");
        }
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

    #[test]
    fn sort_json_keys_sorts_top_level_object() {
        let input = serde_json::json!({
            "z": 1,
            "a": 2,
            "m": 3,
        });
        let sorted = sort_json_keys(&input);
        let serialized = serde_json::to_string(&sorted).unwrap();
        assert_eq!(serialized, r#"{"a":2,"m":3,"z":1}"#);
    }

    #[test]
    fn sort_json_keys_recurses_into_nested_objects() {
        let input = serde_json::json!({
            "outer_b": {"z": 1, "a": 2},
            "outer_a": {"y": 3, "b": 4},
        });
        let sorted = sort_json_keys(&input);
        let serialized = serde_json::to_string(&sorted).unwrap();
        assert_eq!(
            serialized,
            r#"{"outer_a":{"b":4,"y":3},"outer_b":{"a":2,"z":1}}"#
        );
    }

    #[test]
    fn sort_json_keys_preserves_array_order() {
        let input = serde_json::json!([3, 1, 2]);
        let sorted = sort_json_keys(&input);
        let serialized = serde_json::to_string(&sorted).unwrap();
        assert_eq!(serialized, "[3,1,2]");
    }

    #[test]
    fn sort_json_keys_sorts_objects_inside_arrays_but_keeps_array_order() {
        let input = serde_json::json!([
            {"z": 1, "a": 2},
            {"y": 3, "b": 4},
        ]);
        let sorted = sort_json_keys(&input);
        let serialized = serde_json::to_string(&sorted).unwrap();
        assert_eq!(serialized, r#"[{"a":2,"z":1},{"b":4,"y":3}]"#);
    }

    #[test]
    fn sort_json_keys_passes_through_primitives() {
        let cases = vec![
            serde_json::json!("hello"),
            serde_json::json!(42),
            serde_json::json!(3.5),
            serde_json::json!(true),
            serde_json::json!(null),
        ];
        for value in cases {
            let sorted = sort_json_keys(&value);
            assert_eq!(sorted, value);
        }
    }

    #[test]
    fn sort_json_keys_handles_empty_collections() {
        let empty_obj = serde_json::json!({});
        assert_eq!(
            serde_json::to_string(&sort_json_keys(&empty_obj)).unwrap(),
            "{}"
        );

        let empty_arr = serde_json::json!([]);
        assert_eq!(
            serde_json::to_string(&sort_json_keys(&empty_arr)).unwrap(),
            "[]"
        );
    }

    #[test]
    fn sort_json_keys_produces_identical_output_for_different_insertion_orders() {
        // 核心保证：同一逻辑配置无论键的插入顺序如何，写出的字节序列必须一致。
        let mut a = Map::new();
        a.insert("env".to_string(), serde_json::json!({"PATH": "/usr/bin"}));
        a.insert("model".to_string(), serde_json::json!("claude-sonnet-4-5"));
        a.insert("permissions".to_string(), serde_json::json!({"allow": []}));

        let mut b = Map::new();
        b.insert("permissions".to_string(), serde_json::json!({"allow": []}));
        b.insert("model".to_string(), serde_json::json!("claude-sonnet-4-5"));
        b.insert("env".to_string(), serde_json::json!({"PATH": "/usr/bin"}));

        let sorted_a = sort_json_keys(&Value::Object(a));
        let sorted_b = sort_json_keys(&Value::Object(b));

        assert_eq!(
            serde_json::to_string(&sorted_a).unwrap(),
            serde_json::to_string(&sorted_b).unwrap(),
        );
    }
}
