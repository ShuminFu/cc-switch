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

/// 清理供应商名称，确保文件名安全
#[allow(dead_code)]
pub fn sanitize_provider_name(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            _ => c,
        })
        .collect::<String>()
        .to_lowercase()
}

/// 获取供应商配置文件路径
#[allow(dead_code)]
pub fn get_provider_config_path(provider_id: &str, provider_name: Option<&str>) -> PathBuf {
    let base_name = provider_name
        .map(sanitize_provider_name)
        .unwrap_or_else(|| sanitize_provider_name(provider_id));

    get_claude_config_dir().join(format!("settings-{base_name}.json"))
}

/// 读取 JSON 配置文件
pub fn read_json_file<T: for<'a> Deserialize<'a>>(path: &Path) -> Result<T, AppError> {
    if !path.exists() {
        return Err(AppError::Config(format!("文件不存在: {}", path.display())));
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
    write_json_file_with_options(path, data, AtomicWriteOptions::default())
}

/// 写入 JSON 配置文件（键按字母排序），可指定文件权限与持久化策略
pub fn write_json_file_with_options<T: Serialize>(
    path: &Path,
    data: &T,
    opts: AtomicWriteOptions,
) -> Result<(), AppError> {
    // 确保目录存在
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    let value = serde_json::to_value(data).map_err(|e| AppError::JsonSerialize { source: e })?;
    let sorted_value = sort_json_keys(&value);
    let json = serde_json::to_string_pretty(&sorted_value)
        .map_err(|e| AppError::JsonSerialize { source: e })?;

    atomic_write_with_options(path, json.as_bytes(), opts)
}

/// 原子写入文本文件（用于 TOML/纯文本）
pub fn write_text_file(path: &Path, data: &str) -> Result<(), AppError> {
    write_text_file_with_options(path, data, AtomicWriteOptions::default())
}

/// 原子写入文本文件，可指定文件权限与持久化策略
pub fn write_text_file_with_options(
    path: &Path,
    data: &str,
    opts: AtomicWriteOptions,
) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    atomic_write_with_options(path, data.as_bytes(), opts)
}

/// Write options for credential-bearing live files (API keys, tokens): a
/// **new** file is created owner-only (`0600`), an existing file keeps the
/// mode the user (or the owning CLI) gave it.
pub const PRIVATE_NEW_FILE: AtomicWriteOptions = AtomicWriteOptions {
    mode: FileMode::NewFile(0o600),
    durable: true,
};

/// Write options for files that must always be owner-only (`0600`), new or
/// existing (secret stores and backups that cc-switch owns).
pub const OWNER_ONLY_FILE: AtomicWriteOptions = AtomicWriteOptions {
    mode: FileMode::Force(0o600),
    durable: true,
};

/// Write options for secret-bearing files written to a **user-chosen** target
/// outside the app config dir (e.g. "Export SQL"): owner-only (`0600`), new
/// or existing, but a failed final chmod is only logged. Such targets may sit
/// on file systems without unix permissions (SMB/MTP/GVFS FUSE mounts, vfat),
/// where `chmod` always fails. The temp file is still created `0600`.
pub const PREFER_OWNER_ONLY_FILE: AtomicWriteOptions = AtomicWriteOptions {
    mode: FileMode::PreferPrivate(0o600),
    durable: true,
};

/// Like [`write_json_file`], but a newly created file is owner-only (`0600`).
///
/// Use for live files that hold credentials. Existing files keep their mode.
pub fn write_json_file_private<T: Serialize>(path: &Path, data: &T) -> Result<(), AppError> {
    write_json_file_with_options(path, data, PRIVATE_NEW_FILE)
}

/// Like [`write_text_file`], but a newly created file is owner-only (`0600`).
///
/// Use for live files that hold credentials. Existing files keep their mode.
pub fn write_text_file_private(path: &Path, data: &str) -> Result<(), AppError> {
    write_text_file_with_options(path, data, PRIVATE_NEW_FILE)
}

/// Set the unix permission bits of `path`. No-op on other platforms.
pub fn set_unix_mode(path: &Path, mode: u32) -> Result<(), AppError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        #[cfg(test)]
        if FAIL_DIR_CHMOD.with(std::cell::Cell::get) && path.is_dir() {
            return Err(AppError::io(
                path,
                std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "simulated chmod failure",
                ),
            ));
        }
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(|e| AppError::io(path, e))?;
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
    }
    Ok(())
}

/// `create_dir_all(path)`, then restrict `path` itself to the owner (`0700`)
/// on unix. The chmod runs on every call so directories created by older
/// versions are tightened too. Parent directories are left untouched.
pub fn create_private_dir_all(path: &Path) -> Result<(), AppError> {
    fs::create_dir_all(path).map_err(|e| AppError::io(path, e))?;
    set_unix_mode(path, 0o700)
}

/// Whether the app config dir must be owner-only strictly: true for the
/// default dir, false under a user-chosen config-dir override, which may sit
/// on a file system without unix permissions (SMB/vfat/FUSE mounts) where
/// every chmod fails.
fn app_config_dir_is_strict() -> bool {
    crate::app_store::get_app_config_dir_override().is_none()
}

/// Create a backups dir under the app config dir (database, OpenClaw,
/// Hermes and env backups) and restrict it to the owner (`0700`): backups
/// hold provider keys. A failed chmod is fatal for the default config dir and
/// only logged under a config-dir override (see [`ensure_private_backup_dir`]).
pub(crate) fn create_app_backup_dir(dir: &Path) -> Result<(), AppError> {
    ensure_private_backup_dir(dir, app_config_dir_is_strict())
}

/// Create the backups dir `dir` and restrict it to the owner (`0700`).
///
/// - `strict` (the default config dir): a failed chmod is fatal.
/// - not `strict` (a user-chosen config-dir override, which may sit on a file
///   system without unix permissions such as SMB/vfat/FUSE mounts): the dir is
///   restricted best effort and a failure is logged, mirroring how
///   `Database::init` treats the data dir. Otherwise every backup there, and
///   so every SQL import and sync download (both back up first), would fail.
///
/// Callers use [`create_app_backup_dir`], which derives `strict` from the
/// config-dir override; the backup files themselves are created owner-only
/// (`0600`, see [`app_backup_file_options`]).
pub(crate) fn ensure_private_backup_dir(dir: &Path, strict: bool) -> Result<(), AppError> {
    if strict {
        return create_private_dir_all(dir);
    }
    fs::create_dir_all(dir).map_err(|e| AppError::io(dir, e))?;
    if let Err(e) = set_unix_mode(dir, 0o700) {
        log::warn!(
            "无法将备份目录 {} 的权限设置为 700（自定义配置目录所在的文件系统可能不支持 unix 权限）: {e}",
            dir.display()
        );
    }
    Ok(())
}

/// Write options for backup files under the app config dir: owner-only
/// (`0600`), with a failed final chmod only logged under a config-dir
/// override (see [`create_app_backup_dir`]).
pub(crate) fn app_backup_file_options() -> AtomicWriteOptions {
    if app_config_dir_is_strict() {
        OWNER_ONLY_FILE
    } else {
        PREFER_OWNER_ONLY_FILE
    }
}

/// Permission policy applied by [`atomic_write_with_options`].
///
/// Modes are unix permission bits; on other platforms they are ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileMode {
    /// Existing file: keep its mode. New file: `0o666 & !umask` (the kernel
    /// applies the process umask when the file is created).
    #[default]
    Default,
    /// Existing file: keep its mode. New file: exactly this mode.
    NewFile(u32),
    /// Always exactly this mode, for new and existing files.
    Force(u32),
    /// Like `Force`, but best effort: the temp file is created owner-only and
    /// the final chmod is attempted, but a failure is logged instead of
    /// aborting the write. For user-chosen targets that may sit on a file
    /// system without unix permissions.
    PreferPrivate(u32),
}

/// Options for [`atomic_write_with_options`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtomicWriteOptions {
    pub mode: FileMode,
    /// `sync_all()` the data before the rename (and the directory after it on
    /// unix). Bulk rewrites may opt out because a per-file fsync is slow on
    /// some platforms (`F_FULLFSYNC` on macOS).
    pub durable: bool,
}

impl Default for AtomicWriteOptions {
    fn default() -> Self {
        Self {
            mode: FileMode::Default,
            durable: true,
        }
    }
}

/// Maximum number of symlink hops followed when resolving the write target.
const MAX_SYMLINK_HOPS: usize = 8;

/// 原子写入：写入临时文件后 rename 替换，避免半写状态
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<(), AppError> {
    atomic_write_with_options(path, data, AtomicWriteOptions::default())
}

/// Atomically replace `path` with `data`.
///
/// - The data is written to a hidden temp file (`.<name>.XXXXXX.tmp`) in the
///   target's directory, optionally fsynced, given its final permissions and
///   then renamed over the target (`MoveFileExW(REPLACE_EXISTING)` on
///   Windows), so readers see either the old or the new content.
/// - The temp file is removed on every error path.
/// - If `path` is a symlink, the final component is followed (bounded, no
///   directory canonicalization) and the link target is replaced, so the
///   symlink itself is kept. If no temp file can be created next to the
///   target (read-only or foreign directory), the link is replaced instead,
///   as older versions did.
pub fn atomic_write_with_options(
    path: &Path,
    data: &[u8],
    opts: AtomicWriteOptions,
) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }
    }

    let target = resolve_final_symlink(path);
    if target == path {
        return write_via_temp_file(path, data, opts).map_err(AtomicWriteError::into_app_error);
    }

    match write_via_temp_file(&target, data, opts) {
        Ok(()) => Ok(()),
        Err(AtomicWriteError::TempCreate { dir, source }) => {
            log::warn!(
                "无法在符号链接目标目录 {} 中创建临时文件 ({source})，将直接替换符号链接 {}",
                dir.display(),
                path.display()
            );
            write_via_temp_file(path, data, opts).map_err(AtomicWriteError::into_app_error)
        }
        Err(err) => Err(err.into_app_error()),
    }
}

/// Follow only the final path component while it is a symlink.
///
/// Relative link targets are joined to the link's parent directory. A
/// dangling link resolves to its (non-existent) target path. When the chain
/// is longer than [`MAX_SYMLINK_HOPS`] (or cannot be read), the original path
/// is returned so the caller replaces the link itself.
fn resolve_final_symlink(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    for _ in 0..MAX_SYMLINK_HOPS {
        let is_symlink = fs::symlink_metadata(&current)
            .map(|meta| meta.file_type().is_symlink())
            .unwrap_or(false);
        if !is_symlink {
            return current;
        }
        let link_target = match fs::read_link(&current) {
            Ok(target) => target,
            Err(err) => {
                log::warn!("读取符号链接失败 {}: {err}", current.display());
                return path.to_path_buf();
            }
        };
        current = if link_target.is_absolute() {
            link_target
        } else {
            match current.parent() {
                Some(parent) => parent.join(link_target),
                None => link_target,
            }
        };
    }

    let still_symlink = fs::symlink_metadata(&current)
        .map(|meta| meta.file_type().is_symlink())
        .unwrap_or(false);
    if still_symlink {
        log::warn!(
            "符号链接层级超过 {MAX_SYMLINK_HOPS}，将直接替换 {}",
            path.display()
        );
        return path.to_path_buf();
    }
    current
}

enum AtomicWriteError {
    /// The temp file could not be created in `dir` (eligible for fallback).
    TempCreate {
        dir: PathBuf,
        source: std::io::Error,
    },
    Other(AppError),
}

impl AtomicWriteError {
    fn into_app_error(self) -> AppError {
        match self {
            Self::TempCreate { dir, source } => AppError::IoContext {
                context: format!("创建临时文件失败: {}", dir.display()),
                source,
            },
            Self::Other(err) => err,
        }
    }
}

/// Permission bits of an existing regular file at `path` (unix only).
#[cfg(unix)]
fn existing_file_mode(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .ok()
        .filter(|meta| meta.is_file())
        .map(|meta| meta.permissions().mode() & 0o7777)
}

/// Mode the temp file is created with: `0o666` (umask applies) only for a new
/// file with [`FileMode::Default`], otherwise owner-only until the final chmod.
#[cfg(unix)]
fn temp_create_mode(mode: FileMode, existing: Option<u32>) -> u32 {
    match (mode, existing) {
        (FileMode::Default, None) => 0o666,
        _ => 0o600,
    }
}

/// Final mode to apply to the temp file before the rename, or `None` to keep
/// the mode it was created with.
#[cfg(unix)]
fn final_file_mode(mode: FileMode, existing: Option<u32>) -> Option<u32> {
    match (mode, existing) {
        (FileMode::Force(m), _) | (FileMode::PreferPrivate(m), _) => Some(m),
        (_, Some(existing)) => Some(existing),
        (FileMode::NewFile(m), None) => Some(m),
        (FileMode::Default, None) => None,
    }
}

/// Whether a failed final chmod must abort the write.
///
/// Only a mode cc-switch asks for is mandatory: `Force(_)` always, and
/// `NewFile(_)` when the write creates the file. Keeping an existing file's
/// mode (`Default`, or `NewFile` on an existing target) is best effort, as it
/// always was: file systems without unix permissions (SMB/CIFS, vfat, some
/// FUSE mounts) reject chmod, and every write to them would fail otherwise.
/// `PreferPrivate(_)` is best effort by definition.
#[cfg(unix)]
fn chmod_failure_is_fatal(mode: FileMode, existing: Option<u32>) -> bool {
    match (mode, existing) {
        (FileMode::Force(_), _) | (FileMode::NewFile(_), None) => true,
        (FileMode::NewFile(_), Some(_))
        | (FileMode::Default, _)
        | (FileMode::PreferPrivate(_), _) => false,
    }
}

#[cfg(all(unix, test))]
thread_local! {
    /// Test hook: make the final chmod fail the way it does on file systems
    /// without unix permissions.
    static FAIL_FINAL_CHMOD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Test hook: make [`set_unix_mode`] fail for directories the way it does
    /// on file systems without unix permissions.
    static FAIL_DIR_CHMOD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` with every [`set_unix_mode`] call on a directory on this thread
/// failing with `PermissionDenied` (test-only). Independent of
/// [`with_failing_final_chmod`].
#[cfg(all(unix, test))]
pub(crate) fn with_failing_dir_chmod<T>(f: impl FnOnce() -> T) -> T {
    FAIL_DIR_CHMOD.with(|fail| fail.set(true));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    FAIL_DIR_CHMOD.with(|fail| fail.set(false));
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// Run `f` with the app config dir overridden to `dir` on this thread
/// (test-only), as a user-chosen config-dir override does.
#[cfg(all(unix, test))]
pub(crate) fn with_app_config_dir_override<T>(dir: PathBuf, f: impl FnOnce() -> T) -> T {
    crate::app_store::set_app_config_dir_override_for_test(Some(dir));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    crate::app_store::set_app_config_dir_override_for_test(None);
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// Run `f` with every final chmod of an atomic write on this thread failing
/// with `PermissionDenied` (test-only).
#[cfg(all(unix, test))]
pub(crate) fn with_failing_final_chmod<T>(f: impl FnOnce() -> T) -> T {
    FAIL_FINAL_CHMOD.with(|fail| fail.set(true));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    FAIL_FINAL_CHMOD.with(|fail| fail.set(false));
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

#[cfg(unix)]
fn set_final_mode(file: &fs::File, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    #[cfg(test)]
    if FAIL_FINAL_CHMOD.with(std::cell::Cell::get) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "simulated chmod failure",
        ));
    }
    file.set_permissions(fs::Permissions::from_mode(mode))
}

/// Whether a failed `sync_all` means "this file system cannot flush" rather
/// than a real I/O error (`ENOTSUP`/`EOPNOTSUPP`/`ENOSYS` map to
/// `Unsupported`, `EINVAL` to `InvalidInput`; Windows `ERROR_INVALID_FUNCTION`
/// maps to `Unsupported`).
fn is_sync_unsupported(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::Unsupported | std::io::ErrorKind::InvalidInput
    )
}

fn write_via_temp_file(
    target: &Path,
    data: &[u8],
    opts: AtomicWriteOptions,
) -> Result<(), AtomicWriteError> {
    let file_name = target
        .file_name()
        .ok_or_else(|| AtomicWriteError::Other(AppError::Config("无效的文件名".to_string())))?
        .to_string_lossy()
        .to_string();
    let dir = match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };

    let prefix = format!(".{file_name}.");
    let mut builder = tempfile::Builder::new();
    builder.prefix(&prefix).suffix(".tmp");

    #[cfg(unix)]
    let existing_mode = existing_file_mode(target);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(temp_create_mode(
            opts.mode,
            existing_mode,
        )));
    }

    let mut tmp = builder
        .tempfile_in(&dir)
        .map_err(|source| AtomicWriteError::TempCreate {
            dir: dir.clone(),
            source,
        })?;

    let tmp_path = tmp.path().to_path_buf();
    let io_err = |e: std::io::Error| AtomicWriteError::Other(AppError::io(&tmp_path, e));
    tmp.as_file_mut().write_all(data).map_err(io_err)?;
    if opts.durable {
        if let Err(err) = tmp.as_file().sync_all() {
            // Some file systems (SMB/NFS volumes, FUSE mounts; `F_FULLFSYNC` on
            // macOS network or external volumes) do not implement the flush at
            // all. Durability is best effort there: still replace atomically
            // instead of failing every config write.
            if !is_sync_unsupported(&err) {
                return Err(io_err(err));
            }
            log::warn!(
                "文件系统不支持 fsync，跳过持久化同步: {} ({err})",
                target.display()
            );
        }
    }

    #[cfg(unix)]
    if let Some(mode) = final_file_mode(opts.mode, existing_mode) {
        if let Err(err) = set_final_mode(tmp.as_file(), mode) {
            // Keeping an existing file's mode (`Default`, or `NewFile` on an
            // existing target) and `PreferPrivate` are best effort: file
            // systems without unix permissions reject chmod. The temp file was
            // created 0600 in those cases, so it is never looser than the file
            // system allows. `Force`, and `NewFile` creating the file, are
            // security requirements and must apply.
            if chmod_failure_is_fatal(opts.mode, existing_mode) {
                return Err(io_err(err));
            }
            if matches!(opts.mode, FileMode::PreferPrivate(_)) {
                log::warn!(
                    "无法将 {} 的权限设置为 {:o}（文件系统可能不支持 unix 权限），文件可能对其他用户可读 ({err})",
                    target.display(),
                    mode
                );
            } else {
                log::warn!(
                    "无法保留原文件权限 {:o}: {} ({err})",
                    mode,
                    target.display()
                );
            }
        }
    }

    tmp.persist(target).map_err(|e| {
        AtomicWriteError::Other(AppError::IoContext {
            context: format!(
                "原子替换失败: {} -> {}",
                e.file.path().display(),
                target.display()
            ),
            source: e.error,
        })
    })?;

    #[cfg(unix)]
    if opts.durable {
        // Make the rename itself durable; best effort (not every FS supports it).
        if let Ok(dir_handle) = fs::File::open(&dir) {
            let _ = dir_handle.sync_all();
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Live backup batches
// ---------------------------------------------------------------------------

/// State of the [`LiveBackupBatch`] scopes open on the current thread.
#[derive(Default)]
struct LiveBackupBatchState {
    /// Number of open (nested) scopes.
    depth: usize,
    /// Labels whose pre-batch backup was already taken in the current batch.
    taken: std::collections::HashSet<&'static str>,
}

thread_local! {
    static LIVE_BACKUP_BATCH: std::cell::RefCell<LiveBackupBatchState> =
        std::cell::RefCell::new(LiveBackupBatchState::default());
}

/// RAII scope for a bulk live sync: while it is open, each live config file
/// (identified by a label such as `"openclaw"` or `"hermes"`) is backed up at
/// most once, by its first changing write. That backup holds the file as it
/// was before the batch, so a bulk rewrite of many entries cannot evict the
/// pre-sync snapshot from the backup rotation. A batch in which nothing
/// changes creates no backup.
///
/// Scopes nest (a depth counter); the recorded labels are cleared when the
/// outermost scope drops, also on unwind.
///
/// The scope is **thread-local**: it only affects writes made on the thread
/// that opened it, and writes from other threads keep backing up as usual.
/// It relies on the bulk sync running on a single thread, so never hold it
/// across an `.await` or expect it to cover work handed to other threads.
/// The guard is `!Send` to make that hard to get wrong.
#[must_use = "the batch ends when the guard is dropped"]
pub struct LiveBackupBatch {
    _not_send: std::marker::PhantomData<*const ()>,
}

impl LiveBackupBatch {
    /// Open a (possibly nested) batch scope on the current thread.
    pub fn begin() -> Self {
        LIVE_BACKUP_BATCH.with(|state| state.borrow_mut().depth += 1);
        Self {
            _not_send: std::marker::PhantomData,
        }
    }
}

impl Drop for LiveBackupBatch {
    fn drop(&mut self) {
        LIVE_BACKUP_BATCH.with(|state| {
            let mut state = state.borrow_mut();
            state.depth = state.depth.saturating_sub(1);
            if state.depth == 0 {
                state.taken.clear();
            }
        });
    }
}

/// Whether a changing write to the live file `label` should back the file up
/// first. Always `true` outside a [`LiveBackupBatch`]. Inside a batch it is
/// `true` the first time per label (and records the label), `false` after.
pub fn live_backup_allowed(label: &'static str) -> bool {
    LIVE_BACKUP_BATCH.with(|state| {
        let mut state = state.borrow_mut();
        state.depth == 0 || state.taken.insert(label)
    })
}

/// Run `backup` before a changing write to the live file `label`, unless the
/// open [`LiveBackupBatch`] already holds that file's pre-batch state (then
/// `Ok(None)`). `backup` returns `Ok(None)` when there is nothing to back up
/// (no file yet); that still counts as the batch's pre-batch state. A failed
/// backup does not count, so the next write in the batch tries again.
pub fn backup_live_file_once(
    label: &'static str,
    backup: impl FnOnce() -> Result<Option<PathBuf>, AppError>,
) -> Result<Option<PathBuf>, AppError> {
    if !live_backup_allowed(label) {
        return Ok(None);
    }
    backup().inspect_err(|_| {
        LIVE_BACKUP_BATCH.with(|state| {
            state.borrow_mut().taken.remove(label);
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn temp_entries(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.ends_with(".tmp") || name.contains(".tmp."))
            .collect()
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).unwrap().permissions().mode() & 0o7777
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn atomic_write_replaces_existing_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, "old content that is longer").unwrap();

        atomic_write(&path, b"new").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert!(temp_entries(dir.path()).is_empty());
    }

    #[test]
    fn atomic_write_creates_missing_parent_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a").join("b").join("config.toml");

        atomic_write(&path, b"x = 1").unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "x = 1");
    }

    #[test]
    fn atomic_write_cleans_temp_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("occupied");
        fs::create_dir(&target).unwrap();

        let result = atomic_write(&target, b"data");

        assert!(result.is_err(), "replacing a directory must fail");
        assert!(target.is_dir(), "the directory must be left alone");
        assert!(
            temp_entries(dir.path()).is_empty(),
            "temp files left behind: {:?}",
            temp_entries(dir.path())
        );
    }

    #[test]
    fn atomic_write_non_durable_writes_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.jsonl");
        atomic_write_with_options(
            &path,
            b"{}\n",
            AtomicWriteOptions {
                mode: FileMode::Default,
                durable: false,
            },
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "{}\n");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_follows_symlink_to_target() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let managed_dir = dir.path().join("dotfiles");
        let live_dir = dir.path().join("live");
        fs::create_dir_all(&managed_dir).unwrap();
        fs::create_dir_all(&live_dir).unwrap();
        let target = managed_dir.join("settings.json");
        fs::write(&target, "old").unwrap();
        let link = live_dir.join("settings.json");
        symlink(&target, &link).unwrap();

        atomic_write(&link, b"new").unwrap();

        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_link(&link).unwrap(), target);
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        assert!(temp_entries(&managed_dir).is_empty());
        assert!(temp_entries(&live_dir).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_follows_relative_and_dangling_symlink() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let managed_dir = dir.path().join("dotfiles");
        let live_dir = dir.path().join("live");
        fs::create_dir_all(&managed_dir).unwrap();
        fs::create_dir_all(&live_dir).unwrap();

        // Relative link to an existing file, through a second (relative) hop.
        let target = managed_dir.join("config.toml");
        fs::write(&target, "old").unwrap();
        let hop = managed_dir.join("current.toml");
        symlink(Path::new("config.toml"), &hop).unwrap();
        let link = live_dir.join("config.toml");
        symlink(Path::new("../dotfiles/current.toml"), &link).unwrap();

        atomic_write(&link, b"relative").unwrap();

        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(fs::symlink_metadata(&hop).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&target).unwrap(), "relative");

        // Dangling link: the target is created, the link is kept.
        let dangling_target = managed_dir.join("auth.json");
        let dangling = live_dir.join("auth.json");
        symlink(Path::new("../dotfiles/auth.json"), &dangling).unwrap();
        assert!(!dangling_target.exists());

        atomic_write(&dangling, b"{}").unwrap();

        assert!(fs::symlink_metadata(&dangling)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&dangling_target).unwrap(), "{}");
        assert_eq!(fs::read_to_string(&dangling).unwrap(), "{}");
        assert!(temp_entries(&managed_dir).is_empty());
        assert!(temp_entries(&live_dir).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_falls_back_to_replacing_link_when_target_dir_unusable() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("settings.json");
        // The link points into a directory that does not exist, so no temp file
        // can be created next to the target: the link itself is replaced.
        symlink(dir.path().join("missing").join("settings.json"), &link).unwrap();

        atomic_write(&link, b"fallback").unwrap();

        assert!(!fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&link).unwrap(), "fallback");
        assert!(!dir.path().join("missing").exists());
        assert!(temp_entries(dir.path()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_replaces_symlink_loop_instead_of_failing() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.json");
        let b = dir.path().join("b.json");
        symlink(&b, &a).unwrap();
        symlink(&a, &b).unwrap();

        atomic_write(&a, b"loop").unwrap();

        assert!(!fs::symlink_metadata(&a).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&a).unwrap(), "loop");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_preserves_existing_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auth.json");
        fs::write(&path, "old").unwrap();
        set_mode(&path, 0o640);

        atomic_write(&path, b"new").unwrap();
        assert_eq!(mode_of(&path), 0o640);

        atomic_write_with_options(
            &path,
            b"newer",
            AtomicWriteOptions {
                mode: FileMode::NewFile(0o600),
                durable: true,
            },
        )
        .unwrap();
        assert_eq!(mode_of(&path), 0o640, "NewFile must keep an existing mode");
        assert_eq!(fs::read_to_string(&path).unwrap(), "newer");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_force_mode_applies_to_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("settings.json");
        fs::write(&existing, "old").unwrap();
        set_mode(&existing, 0o644);
        let force = AtomicWriteOptions {
            mode: FileMode::Force(0o600),
            durable: true,
        };

        atomic_write_with_options(&existing, b"new", force).unwrap();
        assert_eq!(mode_of(&existing), 0o600);

        let fresh = dir.path().join("fresh.json");
        atomic_write_with_options(&fresh, b"new", force).unwrap();
        assert_eq!(mode_of(&fresh), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_newfile_mode_only_applies_to_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let opts = AtomicWriteOptions {
            mode: FileMode::NewFile(0o600),
            durable: true,
        };

        let fresh = dir.path().join("fresh.json");
        atomic_write_with_options(&fresh, b"{}", opts).unwrap();
        assert_eq!(mode_of(&fresh), 0o600);

        let existing = dir.path().join("existing.json");
        fs::write(&existing, "old").unwrap();
        set_mode(&existing, 0o664);
        atomic_write_with_options(&existing, b"{}", opts).unwrap();
        assert_eq!(mode_of(&existing), 0o664);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_default_mode_new_file_uses_umask_mode() {
        let dir = tempfile::tempdir().unwrap();
        // A plain create through std uses 0o666 & !umask, which is today's behavior.
        let reference = dir.path().join("reference");
        fs::File::create(&reference).unwrap();
        let expected = mode_of(&reference);

        let path = dir.path().join("new.json");
        atomic_write(&path, b"{}").unwrap();

        assert_eq!(mode_of(&path), expected);
    }

    #[cfg(unix)]
    #[test]
    fn mode_policy_never_creates_permissive_temp_except_default_new_file() {
        assert_eq!(temp_create_mode(FileMode::Default, None), 0o666);
        assert_eq!(temp_create_mode(FileMode::Default, Some(0o644)), 0o600);
        assert_eq!(temp_create_mode(FileMode::NewFile(0o644), None), 0o600);
        assert_eq!(temp_create_mode(FileMode::Force(0o644), Some(0o600)), 0o600);

        assert_eq!(final_file_mode(FileMode::Default, None), None);
        assert_eq!(final_file_mode(FileMode::Default, Some(0o640)), Some(0o640));
        assert_eq!(final_file_mode(FileMode::NewFile(0o600), None), Some(0o600));
        assert_eq!(
            final_file_mode(FileMode::NewFile(0o600), Some(0o644)),
            Some(0o644)
        );
        assert_eq!(
            final_file_mode(FileMode::Force(0o600), Some(0o644)),
            Some(0o600)
        );
        assert_eq!(final_file_mode(FileMode::Force(0o600), None), Some(0o600));

        assert_eq!(
            temp_create_mode(FileMode::PreferPrivate(0o600), None),
            0o600
        );
        assert_eq!(
            temp_create_mode(FileMode::PreferPrivate(0o600), Some(0o644)),
            0o600
        );
        assert_eq!(
            final_file_mode(FileMode::PreferPrivate(0o600), None),
            Some(0o600)
        );
        assert_eq!(
            final_file_mode(FileMode::PreferPrivate(0o600), Some(0o644)),
            Some(0o600)
        );
    }

    #[cfg(unix)]
    #[test]
    fn chmod_failure_is_fatal_only_for_requested_private_modes() {
        assert!(chmod_failure_is_fatal(FileMode::Force(0o600), None));
        assert!(chmod_failure_is_fatal(FileMode::Force(0o600), Some(0o644)));
        assert!(chmod_failure_is_fatal(FileMode::NewFile(0o600), None));
        // Only keeping an existing file's mode: best effort.
        assert!(!chmod_failure_is_fatal(
            FileMode::NewFile(0o600),
            Some(0o644)
        ));
        assert!(!chmod_failure_is_fatal(FileMode::Default, Some(0o644)));
        assert!(!chmod_failure_is_fatal(FileMode::Default, None));
        // User-chosen targets (SQL export): owner-only when possible.
        assert!(!chmod_failure_is_fatal(
            FileMode::PreferPrivate(0o600),
            None
        ));
        assert!(!chmod_failure_is_fatal(
            FileMode::PreferPrivate(0o600),
            Some(0o644)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn existing_file_write_survives_failed_chmod_for_default_and_newfile() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "old").unwrap();
        set_mode(&path, 0o644);

        with_failing_final_chmod(|| {
            atomic_write(&path, b"default").expect("Default write keeps the mode best effort");
            assert_eq!(fs::read_to_string(&path).unwrap(), "default");

            write_text_file_private(&path, "private")
                .expect("NewFile on an existing target keeps the mode best effort");
            assert_eq!(fs::read_to_string(&path).unwrap(), "private");
        });
        // The temp file was created 0600; a failed chmod never leaves it looser.
        assert_eq!(mode_of(&path) & 0o077, 0);
    }

    #[cfg(unix)]
    #[test]
    fn failed_chmod_still_fails_newfile_creation_and_force_writes() {
        let dir = tempfile::tempdir().unwrap();
        let fresh = dir.path().join("auth.json");
        let existing = dir.path().join(".env");
        fs::write(&existing, "old").unwrap();
        set_mode(&existing, 0o644);

        with_failing_final_chmod(|| {
            assert!(write_text_file_private(&fresh, "secret").is_err());
            assert!(
                atomic_write_with_options(&existing, b"secret", OWNER_ONLY_FILE).is_err(),
                "Force(0o600) must apply or fail"
            );
        });
        assert!(
            !fresh.exists(),
            "no file may be created without its 0600 mode"
        );
        assert_eq!(fs::read_to_string(&existing).unwrap(), "old");
        assert_eq!(mode_of(&existing), 0o644);
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name.to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp files left behind: {leftovers:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn prefer_private_write_survives_failed_chmod() {
        let dir = tempfile::tempdir().unwrap();
        let fresh = dir.path().join("export.sql");
        let existing = dir.path().join("existing.sql");
        fs::write(&existing, "old").unwrap();
        set_mode(&existing, 0o644);

        with_failing_final_chmod(|| {
            atomic_write_with_options(&fresh, b"dump", PREFER_OWNER_ONLY_FILE)
                .expect("PreferPrivate on a new file is best effort");
            atomic_write_with_options(&existing, b"dump", PREFER_OWNER_ONLY_FILE)
                .expect("PreferPrivate on an existing file is best effort");
        });
        assert_eq!(fs::read_to_string(&fresh).unwrap(), "dump");
        assert_eq!(fs::read_to_string(&existing).unwrap(), "dump");
        // The temp file was created 0600, so a failed chmod is never looser.
        assert_eq!(mode_of(&fresh) & 0o077, 0);
        assert_eq!(mode_of(&existing) & 0o077, 0);

        // With a working chmod it is exactly owner-only, like `Force`.
        set_mode(&existing, 0o644);
        atomic_write_with_options(&existing, b"again", PREFER_OWNER_ONLY_FILE).unwrap();
        assert_eq!(mode_of(&existing), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn failing_dir_chmod_hook_only_affects_directories() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("backups");
        let file = dir.path().join("file");
        fs::write(&file, "x").unwrap();

        with_failing_dir_chmod(|| {
            assert!(create_private_dir_all(&sub).is_err());
            assert!(sub.is_dir(), "the dir itself is still created");
            set_unix_mode(&file, 0o600).expect("files are not affected");
            // The final-chmod hook of atomic writes is independent.
            atomic_write_with_options(&file, b"y", OWNER_ONLY_FILE).unwrap();
        });
        create_private_dir_all(&sub).unwrap();
        assert_eq!(mode_of(&sub), 0o700);
    }

    #[test]
    fn sync_unsupported_is_tolerated_but_real_io_errors_are_not() {
        use std::io::{Error, ErrorKind};

        assert!(is_sync_unsupported(&Error::from(ErrorKind::Unsupported)));
        assert!(is_sync_unsupported(&Error::from(ErrorKind::InvalidInput)));
        assert!(!is_sync_unsupported(&Error::other("EIO")));
        assert!(!is_sync_unsupported(&Error::from(
            ErrorKind::PermissionDenied
        )));
        #[cfg(target_os = "linux")]
        {
            // EOPNOTSUPP (95), ENOSYS (38, FUSE without fsync), EINVAL (22).
            for errno in [95, 38, 22] {
                assert!(is_sync_unsupported(&Error::from_raw_os_error(errno)));
            }
            // EIO (5) is a real failure.
            assert!(!is_sync_unsupported(&Error::from_raw_os_error(5)));
        }
    }

    #[cfg(unix)]
    #[test]
    fn private_writers_create_0600_and_keep_existing_mode() {
        let dir = tempfile::tempdir().unwrap();

        let json_path = dir.path().join("nested").join("auth.json");
        write_json_file_private(&json_path, &serde_json::json!({ "k": "v" })).unwrap();
        assert_eq!(mode_of(&json_path), 0o600);

        let text_path = dir.path().join("config.toml");
        write_text_file_private(&text_path, "a = 1\n").unwrap();
        assert_eq!(mode_of(&text_path), 0o600);

        set_mode(&text_path, 0o640);
        write_text_file_private(&text_path, "a = 2\n").unwrap();
        assert_eq!(mode_of(&text_path), 0o640, "existing mode must be kept");
        assert_eq!(fs::read_to_string(&text_path).unwrap(), "a = 2\n");
    }

    #[cfg(unix)]
    #[test]
    fn create_private_dir_all_is_0700_and_tightens_existing_dir() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("backups");
        let leaf = parent.join("openclaw");

        create_private_dir_all(&leaf).unwrap();
        assert_eq!(mode_of(&leaf), 0o700);

        set_mode(&leaf, 0o755);
        create_private_dir_all(&leaf).unwrap();
        assert_eq!(mode_of(&leaf), 0o700);
    }

    #[test]
    fn live_backup_batch_is_thread_local_and_nests() {
        // Outside a batch every changing write backs up.
        assert!(live_backup_allowed("openclaw"));
        assert!(live_backup_allowed("openclaw"));

        {
            let _outer = LiveBackupBatch::begin();
            assert!(live_backup_allowed("openclaw"), "first write backs up");
            assert!(!live_backup_allowed("openclaw"), "later writes skip");
            assert!(live_backup_allowed("hermes"), "labels are independent");

            {
                let _inner = LiveBackupBatch::begin();
                assert!(
                    !live_backup_allowed("openclaw"),
                    "a nested scope shares the outer batch"
                );
                assert!(live_backup_allowed("opencode"));
            }
            assert!(
                !live_backup_allowed("opencode"),
                "closing an inner scope keeps the batch open"
            );

            // Another thread is never part of this thread's batch.
            std::thread::spawn(|| {
                assert!(live_backup_allowed("openclaw"));
                assert!(live_backup_allowed("openclaw"));
            })
            .join()
            .expect("other thread");
            assert!(!live_backup_allowed("openclaw"));
        }

        // The outermost drop clears the batch.
        assert!(live_backup_allowed("openclaw"));
        let _next = LiveBackupBatch::begin();
        assert!(live_backup_allowed("openclaw"), "a new batch starts fresh");
    }

    #[test]
    fn live_backup_batch_is_cleared_on_unwind() {
        let result = std::panic::catch_unwind(|| {
            let _batch = LiveBackupBatch::begin();
            assert!(live_backup_allowed("hermes"));
            panic!("boom");
        });
        assert!(result.is_err());
        assert!(live_backup_allowed("hermes"));
        let _batch = LiveBackupBatch::begin();
        assert!(live_backup_allowed("hermes"), "no label leaks past a panic");
    }

    #[test]
    fn backup_live_file_once_retries_after_a_failed_backup() {
        let _batch = LiveBackupBatch::begin();
        let failed =
            backup_live_file_once("hermes", || Err(AppError::Message("disk full".to_string())));
        assert!(failed.is_err());

        let taken = backup_live_file_once("hermes", || Ok(Some(PathBuf::from("b1"))))
            .expect("second attempt");
        assert_eq!(
            taken,
            Some(PathBuf::from("b1")),
            "a failed backup does not count"
        );

        let skipped = backup_live_file_once("hermes", || -> Result<Option<PathBuf>, AppError> {
            panic!("must not back up twice in one batch")
        })
        .expect("skipped");
        assert_eq!(skipped, None);

        // "Nothing to back up" (no file yet) is the batch's pre-batch state.
        assert_eq!(
            backup_live_file_once("openclaw", || Ok(None)).expect("no file"),
            None
        );
        assert!(!live_backup_allowed("openclaw"));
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
    if path.exists() {
        fs::remove_file(path).map_err(|e| AppError::io(path, e))?;
    }
    Ok(())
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
