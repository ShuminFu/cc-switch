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

    #[allow(clippy::disallowed_methods)] // 唯一允许直接调用 dirs::home_dir 的位置
    let home = dirs::home_dir();
    home.unwrap_or_else(|| {
        log::warn!("无法获取用户主目录，回退到当前目录");
        PathBuf::from(".")
    })
}

/// 解析以 `~` 开头的路径（`~`、`~/x`、`~\\x`），主目录统一走 [`get_home_dir`]。
pub fn resolve_home_relative_path(raw: &str) -> PathBuf {
    if raw == "~" {
        return get_home_dir();
    }
    if let Some(stripped) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return get_home_dir().join(stripped);
    }
    PathBuf::from(raw)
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

/// 启动时冻结的应用配置目录（见 [`freeze_app_config_dir`]）
static FROZEN_APP_CONFIG_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// bootstrap 专用：在解析完覆盖目录后调用一次，把本次会话的应用配置目录固定下来。
///
/// 之后 [`get_app_config_dir`] 始终返回该值，数据库、备份、Skills SSOT 等目录因此
/// 在整个会话中共用同一个根目录（运行期修改覆盖配置需重启生效）。
pub(crate) fn freeze_app_config_dir() -> PathBuf {
    FROZEN_APP_CONFIG_DIR
        .get_or_init(resolve_app_config_dir)
        .clone()
}

/// 获取应用配置目录路径 (~/.cc-switch)
pub fn get_app_config_dir() -> PathBuf {
    if let Some(frozen) = FROZEN_APP_CONFIG_DIR.get() {
        return frozen.clone();
    }
    resolve_app_config_dir()
}

fn resolve_app_config_dir() -> PathBuf {
    app_config_dir_for(crate::app_store::get_app_config_dir_override())
}

/// The app config dir of a session whose effective override is `override_dir`:
/// that dir, else the default one.
pub(crate) fn app_config_dir_for(override_dir: Option<PathBuf>) -> PathBuf {
    if let Some(custom) = override_dir {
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
    atomic_write(path, serialize_sorted_json(data)?.as_bytes())
}

/// 写入含密钥的 JSON 文件（Unix 上权限为 0600，且不会放宽已有更严格的权限）
pub fn write_secret_json_file<T: Serialize>(path: &Path, data: &T) -> Result<(), AppError> {
    atomic_write_private(path, serialize_sorted_json(data)?.as_bytes())
}

fn serialize_sorted_json<T: Serialize>(data: &T) -> Result<String, AppError> {
    let value = serde_json::to_value(data).map_err(|e| AppError::JsonSerialize { source: e })?;
    let sorted_value = sort_json_keys(&value);
    serde_json::to_string_pretty(&sorted_value).map_err(|e| AppError::JsonSerialize { source: e })
}

/// 原子写入文本文件（用于 TOML/纯文本）
pub fn write_text_file(path: &Path, data: &str) -> Result<(), AppError> {
    atomic_write(path, data.as_bytes())
}

/// 原子写入含密钥的文本文件（Unix 上权限为 0600）
pub fn write_secret_text_file(path: &Path, data: &str) -> Result<(), AppError> {
    atomic_write_private(path, data.as_bytes())
}

/// 新文件的权限策略
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileAccess {
    /// 沿用已有文件的权限；新文件使用 umask 默认值
    Inherit,
    /// 仅所有者可读写：新文件 0600，已有文件收紧为 min(现有, 0600)，绝不放宽
    Private,
}

/// 原子写入：写入同目录临时文件、fsync 后 rename 替换，避免半写状态
///
/// - 临时文件以 `create_new` 创建，任何失败路径都会删除临时文件；
/// - rename 前对临时文件调用 `sync_all`，Unix 上 rename 后尽力 fsync 父目录；
/// - 所有平台都直接 rename 覆盖目标（`std::fs::rename` 在 Windows 上同样会替换已存在的文件），
///   绝不预先删除目标；Windows 上遇到共享冲突/拒绝访问等瞬时错误会短暂重试；
/// - 若目标是符号链接（dotfile 管理器常见用法），则替换其指向的文件，保留链接本身。
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<(), AppError> {
    atomic_write_with_rename(path, data, FileAccess::Inherit, &mut |from, to| {
        fs::rename(from, to)
    })
}

/// 与 [`atomic_write`] 相同，但用于含密钥的文件：Unix 上临时文件以 0600 创建，
/// 最终权限为 min(现有权限, 0600)，因此文件在任何时刻都不会以 0644 出现在最终路径。
pub fn atomic_write_private(path: &Path, data: &[u8]) -> Result<(), AppError> {
    atomic_write_private_with_rename(path, data, &mut |from, to| fs::rename(from, to))
}

/// Save `source` as a rotating backup of a live config file under
/// `<app config dir>/backups/<app>/<app>_<timestamp>[_n].<ext>` and prune to the
/// configured retention (files whose extension is in `prune_exts`).
///
/// The file is written owner-only (0600) and, on Unix, the backup directory is
/// tightened to 0700, because live configs hold API keys.
pub(crate) fn create_live_config_backup(
    app: &str,
    ext: &str,
    prune_exts: &[&str],
    source: impl AsRef<[u8]>,
) -> Result<PathBuf, AppError> {
    let backup_dir = get_app_config_dir().join("backups").join(app);
    fs::create_dir_all(&backup_dir).map_err(|e| AppError::io(&backup_dir, e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&backup_dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| AppError::io(&backup_dir, e))?;
    }

    let base_id = format!("{app}_{}", chrono::Local::now().format("%Y%m%d_%H%M%S"));
    let mut backup_path = backup_dir.join(format!("{base_id}.{ext}"));
    let mut counter = 1;
    while backup_path.exists() {
        backup_path = backup_dir.join(format!("{base_id}_{counter}.{ext}"));
        counter += 1;
    }

    atomic_write_private(&backup_path, source.as_ref())?;
    prune_live_config_backups(&backup_dir, prune_exts);
    Ok(backup_path)
}

fn prune_live_config_backups(dir: &Path, exts: &[&str]) {
    let retain = crate::settings::effective_backup_retain_count();
    let mut entries = match fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| exts.contains(&e))
            })
            .collect::<Vec<_>>(),
        Err(err) => {
            log::warn!("Failed to list config backups in {}: {err}", dir.display());
            return;
        }
    };
    if entries.len() <= retain {
        return;
    }
    entries.sort_by_key(|entry| entry.metadata().and_then(|m| m.modified()).ok());
    let remove_count = entries.len().saturating_sub(retain);
    for entry in entries.into_iter().take(remove_count) {
        if let Err(err) = fs::remove_file(entry.path()) {
            log::warn!(
                "Failed to remove old config backup {}: {err}",
                entry.path().display()
            );
        }
    }
}

/// [`atomic_write_private`] 的可注入 rename 版本（供调用方测试失败路径）
pub(crate) fn atomic_write_private_with_rename(
    path: &Path,
    data: &[u8],
    rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), AppError> {
    atomic_write_with_rename(path, data, FileAccess::Private, rename)
}

/// 原子写入的核心实现（可注入 rename，便于测试失败路径）
fn atomic_write_with_rename(
    path: &Path,
    data: &[u8],
    access: FileAccess,
    rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), AppError> {
    let target = resolve_write_target(path);
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    fs::create_dir_all(&parent).map_err(|e| AppError::io(&parent, e))?;

    let file_name = target
        .file_name()
        .ok_or_else(|| AppError::Config("无效的文件名".to_string()))?
        .to_string_lossy()
        .to_string();
    let tmp = parent.join(format!("{file_name}.tmp.{}", uuid::Uuid::new_v4().simple()));

    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    let (create_mode, final_mode) = unix_modes(&target, access);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(create_mode);
    }
    #[cfg(not(unix))]
    let _ = access;
    let mut f = options.open(&tmp).map_err(|e| AppError::io(&tmp, e))?;
    let mut guard = TempFileGuard::new(tmp.clone());
    {
        #[cfg(unix)]
        if let Some(mode) = final_mode {
            use std::os::unix::fs::PermissionsExt;
            let result = f.set_permissions(fs::Permissions::from_mode(mode));
            if access == FileAccess::Private {
                result.map_err(|e| AppError::io(&tmp, e))?;
            }
        }

        f.write_all(data).map_err(|e| AppError::io(&tmp, e))?;
        f.sync_all().map_err(|e| AppError::io(&tmp, e))?;
        drop(f);
    }

    rename_with_retry(&tmp, &target, rename, is_transient_rename_error, |d| {
        std::thread::sleep(d)
    })
    .map_err(|e| AppError::IoContext {
        context: format!("原子替换失败: {} -> {}", tmp.display(), target.display()),
        source: e,
    })?;
    guard.disarm();

    #[cfg(unix)]
    {
        // 尽力持久化 rename 本身
        if let Ok(dir) = fs::File::open(&parent) {
            let _ = dir.sync_all();
        }
    }

    Ok(())
}

/// 计算临时文件的创建权限与最终权限（Unix）。
///
/// - Inherit：目标存在时沿用其权限，否则使用 0666 & ~umask；
/// - Private：以 0600 创建；目标存在时最终权限为 `现有 & 0600`（只收紧、不放宽）。
#[cfg(unix)]
fn unix_modes(target: &Path, access: FileAccess) -> (u32, Option<u32>) {
    use std::os::unix::fs::PermissionsExt;
    let existing = fs::metadata(target)
        .ok()
        .map(|m| m.permissions().mode() & 0o7777);
    match access {
        FileAccess::Inherit => (existing.map_or(0o666, |m| m & 0o777), existing),
        FileAccess::Private => (0o600, Some(existing.map_or(0o600, |m| m & 0o600))),
    }
}

/// 测试辅助：把进程 umask 设为常见的 022，使权限断言与运行环境无关。
#[cfg(all(test, unix))]
pub(crate) fn set_umask_022_for_tests() {
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
    type ModeT = u16;
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")))]
    type ModeT = u32;
    extern "C" {
        fn umask(mask: ModeT) -> ModeT;
    }
    // SAFETY: umask 只修改进程的文件创建掩码，没有内存安全方面的前置条件。
    unsafe {
        umask(0o022);
    }
}

/// 若 `path` 是符号链接，返回其最终指向的路径（悬空链接按 read_link 逐级解析），否则原样返回。
fn resolve_write_target(path: &Path) -> PathBuf {
    let is_symlink = fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false);
    if !is_symlink {
        return path.to_path_buf();
    }
    if let Ok(canonical) = fs::canonicalize(path) {
        return canonical;
    }
    // 悬空链接：手动跟随（限制层数防止循环）
    let mut current = path.to_path_buf();
    for _ in 0..40 {
        match fs::read_link(&current) {
            Ok(link) => {
                current = if link.is_absolute() {
                    link
                } else {
                    current.parent().map(|p| p.join(&link)).unwrap_or(link)
                };
            }
            Err(_) => return current,
        }
    }
    path.to_path_buf()
}

/// 判断 rename 失败是否为可重试的瞬时错误（仅 Windows：拒绝访问 / 共享冲突 / 锁冲突）
fn is_transient_rename_error(err: &std::io::Error) -> bool {
    #[cfg(windows)]
    {
        // ERROR_ACCESS_DENIED = 5, ERROR_SHARING_VIOLATION = 32, ERROR_LOCK_VIOLATION = 33
        matches!(err.raw_os_error(), Some(5) | Some(32) | Some(33))
    }
    #[cfg(not(windows))]
    {
        let _ = err;
        false
    }
}

const RENAME_RETRY_DELAYS_MS: [u64; 5] = [10, 25, 50, 100, 200];

/// 执行 rename，遇到瞬时错误时按退避重试；最终失败返回最后一次的错误（目标文件保持不变）。
fn rename_with_retry(
    from: &Path,
    to: &Path,
    rename: &mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
    is_transient: impl Fn(&std::io::Error) -> bool,
    mut sleep: impl FnMut(std::time::Duration),
) -> std::io::Result<()> {
    let mut attempt = 0;
    loop {
        match rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if attempt < RENAME_RETRY_DELAYS_MS.len() && is_transient(&e) => {
                sleep(std::time::Duration::from_millis(
                    RENAME_RETRY_DELAYS_MS[attempt],
                ));
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

/// 失败路径上自动删除临时文件
struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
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

/// 复制含密钥的文件（如迁移备份）：目标在 Unix 上以 0600 创建，复制过程中不会以更宽的权限出现。
pub fn copy_file_private(from: &Path, to: &Path) -> Result<(), AppError> {
    let ctx = |e: std::io::Error| AppError::IoContext {
        context: format!("复制文件失败 ({} -> {})", from.display(), to.display()),
        source: e,
    };
    let mut src = fs::File::open(from).map_err(ctx)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut dst = options.open(to).map_err(ctx)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // 目标已存在时 mode() 不生效，显式收紧
        dst.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(ctx)?;
    }
    std::io::copy(&mut src, &mut dst).map_err(ctx)?;
    dst.sync_all().map_err(ctx)?;
    Ok(())
}

/// 若文件不存在，则以仅所有者可读写（Unix 0600）的权限创建一个空文件。
///
/// 用于 SQLite 数据库等由第三方库创建的敏感文件：预先创建后，库打开时沿用该权限
/// （SQLite 的 -wal/-shm/-journal 也会继承数据库文件的权限）。已存在的文件保持不变。
pub fn ensure_private_file(path: &Path) -> Result<(), AppError> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(AppError::io(path, e)),
    }
}

/// 删除文件
pub fn delete_file(path: &Path) -> Result<(), AppError> {
    if path.exists() {
        fs::remove_file(path).map_err(|e| AppError::io(path, e))?;
    }
    Ok(())
}

// ============================================================================
// Per-file lock for live config read-modify-write (CCS-251)
// ============================================================================

type FileLock = std::sync::Mutex<()>;

/// One lock per live config file, keyed by [`config_lock_key`]. Entries are
/// never removed: there is one per file CC Switch edits.
static CONFIG_FILE_LOCKS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<PathBuf, &'static FileLock>>,
> = std::sync::LazyLock::new(Default::default);

thread_local! {
    /// Keys of the file locks this thread holds, so that a locked
    /// read-modify-write calling a writer that locks the same file again does
    /// not deadlock.
    static HELD_CONFIG_LOCKS: std::cell::RefCell<Vec<PathBuf>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Holds the lock of one live config file; see [`lock_config_file`].
#[must_use = "the file lock is released when the guard is dropped"]
pub(crate) struct ConfigFileGuard {
    key: PathBuf,
    /// `None` for a nested acquisition by the thread that already holds it.
    guard: Option<std::sync::MutexGuard<'static, ()>>,
}

impl Drop for ConfigFileGuard {
    fn drop(&mut self) {
        if self.guard.is_some() {
            HELD_CONFIG_LOCKS.with(|held| held.borrow_mut().retain(|key| key != &self.key));
        }
    }
}

/// Serialize read-modify-writes of one live config file (~/.claude.json,
/// Gemini settings.json, Codex and Grok config.toml, opencode.json, Hermes
/// config.yaml, openclaw.json) across threads: hold the guard from the read
/// through the write, so two writers never both start from the same content
/// and drop each other's change (CCS-251).
///
/// - Keyed by canonical path, so two spellings of one file share the lock.
/// - Re-entrant: a nested call for the same file on the same thread returns
///   at once.
/// - A lock poisoned by a panicking holder is recovered. It guards no data,
///   only the order of file I/O, so later writes go ahead.
///
/// Lock order: the per-app switch lock (`ProxyService::lock_switch_for_app`)
/// is taken before a file lock, never while one is held, and a thread holds
/// one file's lock at a time. Keep the guarded section to the file I/O.
pub(crate) fn lock_config_file(path: &Path) -> ConfigFileGuard {
    let key = config_lock_key(path);
    let nested = HELD_CONFIG_LOCKS.with(|held| {
        let held = held.borrow();
        debug_assert!(
            held.iter().all(|other| other == &key),
            "config file lock for {} taken while holding {held:?}",
            key.display(),
        );
        held.contains(&key)
    });
    if nested {
        return ConfigFileGuard { key, guard: None };
    }
    let lock = {
        let mut locks = CONFIG_FILE_LOCKS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = locks
            .entry(key.clone())
            .or_insert_with(|| Box::leak(Box::<FileLock>::default()));
        *entry
    };
    let guard = lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    HELD_CONFIG_LOCKS.with(|held| held.borrow_mut().push(key.clone()));
    ConfigFileGuard {
        key,
        guard: Some(guard),
    }
}

/// The lock key of `path`: its canonical form or, while the file (or its
/// directory) does not exist yet, the canonical form of the deepest existing
/// ancestor plus the rest, so the key stays the same once it is created.
fn config_lock_key(path: &Path) -> PathBuf {
    let absolute =
        normalize_path_lexically(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()));
    let mut missing = Vec::new();
    let mut current = absolute.as_path();
    loop {
        if let Ok(canonical) = current.canonicalize() {
            return missing
                .iter()
                .rev()
                .fold(canonical, |key, part| key.join(part));
        }
        match (current.parent(), current.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                current = parent;
            }
            _ => return absolute,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod config_file_lock {
        use super::*;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use std::time::Duration;

        /// Whether another thread can take the lock for `path` within `wait`.
        fn taken_by_another_thread_within(path: &Path, wait: Duration) -> bool {
            let acquired = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&acquired);
            let path = path.to_path_buf();
            let handle = std::thread::spawn(move || {
                let _guard = lock_config_file(&path);
                flag.store(true, Ordering::SeqCst);
            });
            std::thread::sleep(wait);
            let result = acquired.load(Ordering::SeqCst);
            if result {
                handle.join().unwrap();
            } else {
                // Let the waiter finish once the caller releases the lock.
                std::mem::forget(handle);
            }
            result
        }

        #[test]
        fn a_held_lock_blocks_other_threads_until_dropped() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.json");

            let guard = lock_config_file(&path);
            assert!(!taken_by_another_thread_within(
                &path,
                Duration::from_millis(150)
            ));
            drop(guard);
            assert!(taken_by_another_thread_within(
                &path,
                Duration::from_millis(500)
            ));
        }

        #[test]
        fn a_nested_lock_on_the_same_thread_does_not_deadlock() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("config.toml");

            let outer = lock_config_file(&path);
            let inner = lock_config_file(&dir.path().join("./config.toml"));
            drop(inner);
            // Dropping the nested guard keeps the outer one's lock.
            assert!(!taken_by_another_thread_within(
                &path,
                Duration::from_millis(150)
            ));
            drop(outer);
            assert!(taken_by_another_thread_within(
                &path,
                Duration::from_millis(500)
            ));
        }

        #[test]
        fn a_poisoned_lock_is_recovered() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("opencode.json");

            let panicking = path.clone();
            let result = std::thread::spawn(move || {
                let _guard = lock_config_file(&panicking);
                panic!("writer panicked while holding the lock");
            })
            .join();
            assert!(result.is_err());

            let _guard = lock_config_file(&path);
            write_text_file(&path, "{}").expect("later writes still work");
        }

        #[cfg(unix)]
        #[test]
        fn the_key_is_the_canonical_path_even_before_the_file_exists() {
            let dir = tempfile::tempdir().unwrap();
            let real = dir.path().join("real");
            std::fs::create_dir(&real).unwrap();
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&real, &link).unwrap();

            let via_link = config_lock_key(&link.join(".codex/config.toml"));
            assert_eq!(via_link, config_lock_key(&real.join(".codex/config.toml")));
            std::fs::create_dir(real.join(".codex")).unwrap();
            std::fs::write(real.join(".codex/config.toml"), "").unwrap();
            assert_eq!(config_lock_key(&link.join(".codex/config.toml")), via_link);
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

    fn tmp_leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains(".tmp."))
            .collect()
    }

    #[test]
    fn atomic_write_creates_new_file_and_parent_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("settings.json");
        atomic_write(&path, b"hello").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"hello");
        assert!(tmp_leftovers(path.parent().unwrap()).is_empty());
    }

    #[test]
    fn atomic_write_overwrites_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "old contents that are longer").unwrap();
        atomic_write(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert!(tmp_leftovers(dir.path()).is_empty());
    }

    #[test]
    fn atomic_write_failed_rename_removes_temp_and_keeps_original() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auth.json");
        fs::write(&path, "original").unwrap();

        let mut calls = 0;
        let err =
            atomic_write_with_rename(&path, b"replacement", FileAccess::Inherit, &mut |_, _| {
                calls += 1;
                Err(std::io::Error::other("rename failed"))
            })
            .unwrap_err();
        assert!(matches!(err, AppError::IoContext { .. }));
        // 非瞬时错误不重试
        assert_eq!(calls, 1);
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        assert!(tmp_leftovers(dir.path()).is_empty());
    }

    #[test]
    fn atomic_write_fails_cleanly_when_target_is_a_directory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("occupied");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("keep"), "x").unwrap();
        assert!(atomic_write(&path, b"data").is_err());
        assert!(path.join("keep").exists());
        assert!(tmp_leftovers(dir.path()).is_empty());
    }

    #[test]
    fn rename_with_retry_retries_transient_errors_then_succeeds() {
        let mut calls = 0;
        let mut sleeps = Vec::new();
        rename_with_retry(
            Path::new("a"),
            Path::new("b"),
            &mut |_, _| {
                calls += 1;
                if calls < 3 {
                    Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
                } else {
                    Ok(())
                }
            },
            |e| e.kind() == std::io::ErrorKind::PermissionDenied,
            |d| sleeps.push(d),
        )
        .unwrap();
        assert_eq!(calls, 3);
        assert_eq!(sleeps.len(), 2);
    }

    #[test]
    fn rename_with_retry_gives_up_after_bounded_attempts() {
        let mut calls = 0;
        let err = rename_with_retry(
            Path::new("a"),
            Path::new("b"),
            &mut |_, _| {
                calls += 1;
                Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            },
            |_| true,
            |_| {},
        )
        .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(calls, RENAME_RETRY_DELAYS_MS.len() + 1);
    }

    #[test]
    fn transient_rename_errors_are_windows_only() {
        let err = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        #[cfg(not(windows))]
        assert!(!is_transient_rename_error(&err));
        #[cfg(windows)]
        assert!(is_transient_rename_error(
            &std::io::Error::from_raw_os_error(32)
        ));
        let _ = err;
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_keeps_symlink_and_updates_pointee() {
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("dotfiles");
        fs::create_dir(&real_dir).unwrap();
        let real = real_dir.join("settings.json");
        fs::write(&real, "old").unwrap();
        let link = dir.path().join("settings.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        atomic_write(&link, b"new").unwrap();

        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "new");
        assert!(tmp_leftovers(dir.path()).is_empty());
        assert!(tmp_leftovers(&real_dir).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_follows_dangling_relative_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join(".env");
        std::os::unix::fs::symlink("real.env", &link).unwrap();
        atomic_write(&link, b"K=v").unwrap();
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(
            fs::read_to_string(dir.path().join("real.env")).unwrap(),
            "K=v"
        );
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_preserves_existing_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("script.sh");
        fs::write(&path, "a").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
        atomic_write(&path, b"b").unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o750
        );
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_private_creates_new_file_as_0600() {
        set_umask_022_for_tests();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".codex").join("auth.json");
        write_secret_json_file(&path, &serde_json::json!({"OPENAI_API_KEY": "sk"})).unwrap();
        assert_eq!(mode_of(&path), 0o600);
        let text = dir.path().join("grok.toml");
        write_secret_text_file(&text, "api_key = \"x\"").unwrap();
        assert_eq!(mode_of(&text), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_private_keeps_0600_and_tightens_wider_modes() {
        use std::os::unix::fs::PermissionsExt;
        set_umask_022_for_tests();
        let dir = tempfile::tempdir().unwrap();
        let kept = dir.path().join("kept");
        fs::write(&kept, "a").unwrap();
        fs::set_permissions(&kept, fs::Permissions::from_mode(0o600)).unwrap();
        atomic_write_private(&kept, b"b").unwrap();
        assert_eq!(mode_of(&kept), 0o600);

        let wide = dir.path().join("wide");
        fs::write(&wide, "a").unwrap();
        fs::set_permissions(&wide, fs::Permissions::from_mode(0o644)).unwrap();
        atomic_write_private(&wide, b"b").unwrap();
        assert_eq!(mode_of(&wide), 0o600);

        // 更严格的权限不会被放宽
        let narrow = dir.path().join("narrow");
        fs::write(&narrow, "a").unwrap();
        fs::set_permissions(&narrow, fs::Permissions::from_mode(0o400)).unwrap();
        atomic_write_private(&narrow, b"b").unwrap();
        assert_eq!(mode_of(&narrow), 0o400);
        assert_eq!(fs::read(&narrow).unwrap(), b"b");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_private_temp_is_0600_before_rename() {
        set_umask_022_for_tests();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        let mut seen = None;
        atomic_write_private_with_rename(&path, b"K=v", &mut |from, to| {
            seen = Some(mode_of(from));
            fs::rename(from, to)
        })
        .unwrap();
        assert_eq!(seen, Some(0o600));
        assert_eq!(mode_of(&path), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_inherit_new_file_uses_umask_default() {
        set_umask_022_for_tests();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plain.json");
        atomic_write(&path, b"{}").unwrap();
        assert_eq!(mode_of(&path), 0o644);
    }
}
