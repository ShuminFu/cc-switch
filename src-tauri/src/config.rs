use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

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

/// 将任意可序列化数据转为键排序后的格式化 JSON 文本
fn to_sorted_json_string<T: Serialize>(data: &T) -> Result<String, AppError> {
    let value = serde_json::to_value(data).map_err(|e| AppError::JsonSerialize { source: e })?;
    serde_json::to_string_pretty(&sort_json_keys(&value))
        .map_err(|e| AppError::JsonSerialize { source: e })
}

/// 写入 JSON 配置文件（键按字母排序，确保确定性输出）
///
/// 权限规则同 [`atomic_write`]：unix 下新文件为 0600，已存在的文件保留原有权限。
pub fn write_json_file<T: Serialize>(path: &Path, data: &T) -> Result<(), AppError> {
    let json = to_sorted_json_string(data)?;
    atomic_write(path, json.as_bytes())
}

/// 写入含敏感信息的 JSON 文件（键按字母排序；unix 下文件权限固定为 0600）
pub fn write_json_file_private<T: Serialize>(path: &Path, data: &T) -> Result<(), AppError> {
    let json = to_sorted_json_string(data)?;
    atomic_write_private(path, json.as_bytes())
}

/// 原子写入文本文件（用于 TOML/纯文本）
///
/// 权限规则同 [`atomic_write`]：unix 下新文件为 0600，已存在的文件保留原有权限。
pub fn write_text_file(path: &Path, data: &str) -> Result<(), AppError> {
    atomic_write(path, data.as_bytes())
}

/// 原子写入：写入临时文件后 rename 替换，避免半写状态
///
/// unix 下已存在的目标文件保留原有权限；新建的文件一律为 0600（不受 umask 影响），
/// 因为写入的配置常含 API Key，不能对其他用户可读。
/// 若 `path` 是符号链接，则更新链接指向的真实文件并保留链接本身。
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<(), AppError> {
    atomic_write_with_mode(path, data, false)
}

/// 原子写入敏感文件（API Key 等）：unix 下临时文件自创建起即为 0600，
/// 替换后的文件同样为 0600（无论目标文件原先权限如何）。
pub fn atomic_write_private(path: &Path, data: &[u8]) -> Result<(), AppError> {
    atomic_write_with_mode(path, data, true)
}

/// 临时文件名冲突时的最大重试次数
const MAX_TEMP_FILE_ATTEMPTS: usize = 16;
/// 解析悬空符号链接链时允许的最大跳数
const MAX_SYMLINK_HOPS: usize = 40;

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// 临时文件守卫：除非 rename 成功（`disarm`），否则在 Drop 时删除临时文件
struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn atomic_write_with_mode(path: &Path, data: &[u8], private: bool) -> Result<(), AppError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    if let Some(target) = resolve_symlink_destination(path) {
        let mode = final_file_mode(&target, private);
        match create_temp_file(&target, mode) {
            Ok((file, guard)) => return commit_temp_file(&target, file, guard, data, mode),
            Err(e) => log::warn!(
                "无法在符号链接目标目录中创建临时文件（{}），将直接替换链接 {}: {e}",
                target.display(),
                path.display()
            ),
        }
    }

    let mode = final_file_mode(path, private);
    let (file, guard) = create_temp_file(path, mode)?;
    commit_temp_file(path, file, guard, data, mode)
}

/// 写入后文件应具有的权限（仅 unix，其他平台返回 None）：私有文件固定 0600；
/// 普通文件沿用已存在目标的权限；目标尚不存在（包括悬空符号链接将要创建的目标）时为 0600。
fn final_file_mode(dest: &Path, private: bool) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if private {
            return Some(0o600);
        }
        Some(
            fs::metadata(dest)
                .map(|meta| meta.permissions().mode() & 0o7777)
                .unwrap_or(0o600),
        )
    }
    #[cfg(not(unix))]
    {
        let _ = (dest, private);
        None
    }
}

/// 若 `path` 是符号链接，返回其最终指向的路径（悬空链接返回将要创建的目标路径）
fn resolve_symlink_destination(path: &Path) -> Option<PathBuf> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_symlink() {
        return None;
    }

    if let Ok(canonical) = fs::canonicalize(path) {
        return Some(canonical);
    }

    let mut current = path.to_path_buf();
    for _ in 0..MAX_SYMLINK_HOPS {
        let link_target = fs::read_link(&current).ok()?;
        let next = match current.parent() {
            Some(parent) => parent.join(link_target),
            None => link_target,
        };
        match fs::symlink_metadata(&next) {
            Ok(m) if m.file_type().is_symlink() => current = next,
            _ => return Some(next),
        }
    }

    log::warn!("符号链接层级过深，将直接替换链接: {}", path.display());
    None
}

/// 在目标文件同目录下以 `create_new` 创建唯一的临时文件。
///
/// unix 下创建时即使用最终权限（再经 umask 收窄），使临时文件在任何时刻都不比
/// 目标文件更宽松，其他用户也无法趁 fchmod 之前打开它。
fn create_temp_file(dest: &Path, mode: Option<u32>) -> Result<(fs::File, TempFileGuard), AppError> {
    let parent = dest
        .parent()
        .ok_or_else(|| AppError::Config("无效的路径".to_string()))?;
    let file_name = dest
        .file_name()
        .ok_or_else(|| AppError::Config("无效的文件名".to_string()))?
        .to_string_lossy()
        .to_string();
    let pid = std::process::id();

    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode.map_or(0o666, |mode| mode & 0o777));
    }
    #[cfg(not(unix))]
    let _ = mode;

    let mut last_err = None;
    for _ in 0..MAX_TEMP_FILE_ATTEMPTS {
        let n = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = parent.join(format!(".{file_name}.tmp.{pid}.{n}"));
        match options.open(&tmp) {
            Ok(file) => {
                let guard = TempFileGuard {
                    path: tmp,
                    armed: true,
                };
                return Ok((file, guard));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last_err = Some((tmp, e)),
            Err(e) => return Err(AppError::io(&tmp, e)),
        }
    }

    match last_err {
        Some((tmp, e)) => Err(AppError::io(&tmp, e)),
        None => Err(AppError::Config("无法创建临时文件".to_string())),
    }
}

/// 设置权限、写入并落盘临时文件，再 rename 到目标位置
fn commit_temp_file(
    dest: &Path,
    mut file: fs::File,
    mut guard: TempFileGuard,
    data: &[u8],
    mode: Option<u32>,
) -> Result<(), AppError> {
    let tmp = guard.path.clone();

    // 在写入任何内容之前通过 fchmod 设定精确的最终权限（创建时的权限可能被 umask 收窄）
    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = file.set_permissions(fs::Permissions::from_mode(mode)) {
            log::warn!("设置临时文件权限失败 {}: {e}", tmp.display());
        }
    }
    #[cfg(not(unix))]
    let _ = mode;

    file.write_all(data).map_err(|e| AppError::io(&tmp, e))?;
    file.sync_all().map_err(|e| AppError::io(&tmp, e))?;
    drop(file);

    let rename_err = |e| AppError::IoContext {
        context: format!("原子替换失败: {} -> {}", tmp.display(), dest.display()),
        source: e,
    };

    #[cfg(windows)]
    {
        // std::fs::rename 在 Windows 上会直接替换已存在的文件；仅当目标只读/被占用
        // 导致 PermissionDenied 时才退回到“先删除再重命名”。
        match fs::rename(&tmp, dest) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && dest.exists() => {
                let _ = fs::remove_file(dest);
                fs::rename(&tmp, dest).map_err(rename_err)?;
            }
            other => other.map_err(rename_err)?,
        }
    }

    #[cfg(not(windows))]
    fs::rename(&tmp, dest).map_err(rename_err)?;

    guard.disarm();

    // 同步父目录，确保 rename 本身在崩溃/断电后依然可见（尽力而为）
    #[cfg(unix)]
    {
        let parent = match dest.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }

    Ok(())
}

/// 将目录权限收紧为 0700（仅 unix 生效）。
///
/// 仅当 group/other 拥有任何权限时才修改；路径不存在时静默跳过；
/// chmod 失败只记录警告，不会让调用方（例如启动流程）失败。
pub fn ensure_private_dir(path: &Path) {
    restrict_permissions(path, 0o700);
}

/// 将文件权限收紧为 0600（仅 unix 生效），规则同 [`ensure_private_dir`]。
pub fn ensure_private_file(path: &Path) {
    restrict_permissions(path, 0o600);
}

#[cfg(unix)]
fn restrict_permissions(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;

    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.permissions().mode() & 0o077 == 0 {
        return;
    }
    if let Err(e) = fs::set_permissions(path, fs::Permissions::from_mode(mode)) {
        log::warn!("收紧权限失败 {} -> {mode:o}: {e}", path.display());
    }
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path, _mode: u32) {}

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
            .expect("read dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .filter(|name| name.contains(".tmp."))
            .collect()
    }

    #[cfg(unix)]
    fn file_mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).expect("metadata").permissions().mode() & 0o777
    }

    #[cfg(unix)]
    fn set_file_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
    }

    #[test]
    fn atomic_write_creates_parent_dirs_and_replaces_content() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("config.json");

        atomic_write(&path, b"first").expect("first write");
        atomic_write(&path, b"second").expect("second write");

        assert_eq!(fs::read(&path).expect("read"), b"second");
        assert!(temp_entries(path.parent().unwrap()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_private_creates_owner_only_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("auth.json");

        atomic_write_private(&path, b"{\"key\":\"secret\"}").expect("write");

        assert_eq!(file_mode(&path), 0o600);
        assert_eq!(fs::read(&path).expect("read"), b"{\"key\":\"secret\"}");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_private_tightens_existing_world_readable_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("auth.json");
        fs::write(&path, b"old").expect("seed");
        set_file_mode(&path, 0o644);

        atomic_write_private(&path, b"new").expect("write");

        assert_eq!(file_mode(&path), 0o600);
        assert_eq!(fs::read(&path).expect("read"), b"new");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_preserves_existing_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        for mode in [0o644, 0o640, 0o600] {
            let path = dir.path().join(format!("settings-{mode:o}.json"));
            fs::write(&path, b"old").expect("seed");
            set_file_mode(&path, mode);

            atomic_write(&path, b"new").expect("write");

            assert_eq!(file_mode(&path), mode);
            assert_eq!(fs::read(&path).expect("read"), b"new");
        }
    }

    #[cfg(unix)]
    #[test]
    fn temp_file_is_created_with_existing_target_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        fs::write(&path, b"{\"token\":\"secret\"}").expect("seed");
        set_file_mode(&path, 0o600);

        // 临时文件刚创建（尚未 fchmod、尚未写入）时就不能比目标更宽松
        let (_file, guard) =
            create_temp_file(&path, final_file_mode(&path, false)).expect("create temp file");

        assert_eq!(file_mode(&guard.path), 0o600);
        drop(guard);
        assert!(temp_entries(dir.path()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_new_file_is_owner_only() {
        let dir = tempfile::tempdir().expect("tempdir");

        let path = dir.path().join("new.json");
        atomic_write(&path, b"{}").expect("write");
        assert_eq!(file_mode(&path), 0o600);

        let json = dir.path().join("settings.json");
        write_json_file(&json, &serde_json::json!({ "token": "secret" })).expect("write json");
        assert_eq!(file_mode(&json), 0o600);

        let toml = dir.path().join("nested").join("config.toml");
        write_text_file(&toml, "token = \"secret\"\n").expect("write text");
        assert_eq!(file_mode(&toml), 0o600);

        // Rewriting keeps the mode, also once the user loosened it on purpose.
        set_file_mode(&path, 0o644);
        atomic_write(&path, b"{\"a\":1}").expect("rewrite");
        assert_eq!(file_mode(&path), 0o644);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_through_symlink_updates_target_and_keeps_link() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dotfiles = dir.path().join("dotfiles");
        fs::create_dir_all(&dotfiles).expect("create dotfiles");
        let target = dotfiles.join("target.json");
        fs::write(&target, b"old").expect("seed target");
        set_file_mode(&target, 0o644);
        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink(&target, &link).expect("symlink");

        atomic_write(&link, b"new").expect("write through link");

        assert!(fs::symlink_metadata(&link)
            .expect("link metadata")
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&target).expect("read target"), b"new");
        assert_eq!(file_mode(&target), 0o644);
        assert!(temp_entries(dir.path()).is_empty());
        assert!(temp_entries(&dotfiles).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_through_dangling_symlink_creates_target() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("missing-target.json");
        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink("missing-target.json", &link).expect("symlink");

        atomic_write(&link, b"created").expect("write through dangling link");

        assert!(fs::symlink_metadata(&link)
            .expect("link metadata")
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&target).expect("read target"), b"created");
        assert_eq!(file_mode(&target), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_replaces_link_when_target_dir_is_read_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = dir.path().join("store");
        fs::create_dir_all(&store).expect("create store");
        let target = store.join("target.json");
        fs::write(&target, b"immutable").expect("seed target");
        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink(&target, &link).expect("symlink");
        set_file_mode(&store, 0o555);

        // Privileged users (e.g. root in CI containers) bypass directory permissions,
        // so the read-only fallback cannot be exercised there.
        let probe = store.join("probe");
        if fs::File::create(&probe).is_ok() {
            let _ = fs::remove_file(&probe);
            set_file_mode(&store, 0o755);
            return;
        }

        let result = atomic_write(&link, b"replacement");
        set_file_mode(&store, 0o755);
        result.expect("fallback write should succeed");

        assert!(!fs::symlink_metadata(&link)
            .expect("link metadata")
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&link).expect("read link path"), b"replacement");
        assert_eq!(fs::read(&target).expect("read target"), b"immutable");
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_replaces_link_when_target_parent_is_unusable() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join("not-a-dir"), b"file").expect("seed file");
        let link = dir.path().join("link.json");
        std::os::unix::fs::symlink("not-a-dir/target.json", &link).expect("symlink");

        atomic_write(&link, b"replacement").expect("fallback write should succeed");

        assert!(!fs::symlink_metadata(&link)
            .expect("link metadata")
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&link).expect("read link path"), b"replacement");
        assert!(temp_entries(dir.path()).is_empty());
    }

    #[test]
    fn atomic_write_cleans_up_temp_file_when_rename_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("occupied");
        fs::create_dir_all(path.join("child")).expect("create non-empty dir");

        let result = atomic_write(&path, b"data");

        assert!(result.is_err(), "rename onto a non-empty dir must fail");
        assert!(temp_entries(dir.path()).is_empty());
        assert!(path.is_dir());
    }

    #[test]
    fn atomic_write_concurrent_writers_never_interleave() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("shared.json");
        let payloads: Vec<Vec<u8>> = (0..8u8)
            .map(|i| vec![b'a' + i; 64 * 1024 + usize::from(i)])
            .collect();

        let path_ref = path.as_path();
        std::thread::scope(|scope| {
            let handles: Vec<_> = payloads
                .iter()
                .map(|payload| scope.spawn(move || atomic_write(path_ref, payload)))
                .collect();
            for handle in handles {
                handle.join().expect("thread").expect("write");
            }
        });

        let content = fs::read(&path).expect("read");
        assert!(
            payloads.contains(&content),
            "content must match one payload"
        );
        assert!(temp_entries(dir.path()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn ensure_private_dir_restricts_group_and_other_access() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data_dir = dir.path().join("data");
        fs::create_dir_all(&data_dir).expect("create dir");
        set_file_mode(&data_dir, 0o755);

        ensure_private_dir(&data_dir);

        assert_eq!(file_mode(&data_dir), 0o700);
    }

    #[cfg(unix)]
    #[test]
    fn ensure_private_file_restricts_group_and_other_access() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("cc-switch.db");
        fs::write(&file, b"db").expect("seed file");
        set_file_mode(&file, 0o644);

        ensure_private_file(&file);

        assert_eq!(file_mode(&file), 0o600);
    }

    #[cfg(unix)]
    #[test]
    fn ensure_private_helpers_leave_already_private_paths_untouched() {
        let dir = tempfile::tempdir().expect("tempdir");
        let data_dir = dir.path().join("data");
        fs::create_dir_all(&data_dir).expect("create dir");
        set_file_mode(&data_dir, 0o500);
        let file = dir.path().join("readonly.db");
        fs::write(&file, b"db").expect("seed file");
        set_file_mode(&file, 0o400);

        ensure_private_dir(&data_dir);
        ensure_private_file(&file);

        assert_eq!(file_mode(&data_dir), 0o500);
        assert_eq!(file_mode(&file), 0o400);
        set_file_mode(&data_dir, 0o700);
    }

    #[test]
    fn ensure_private_helpers_ignore_missing_paths() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing");

        ensure_private_dir(&missing);
        ensure_private_file(&missing.join("cc-switch.db"));

        assert!(!missing.exists());
    }

    #[cfg(unix)]
    #[test]
    fn write_json_file_private_sorts_keys_and_is_owner_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("auth.json");

        write_json_file_private(&path, &serde_json::json!({"b": 1, "a": 2})).expect("write");

        assert_eq!(file_mode(&path), 0o600);
        let text = fs::read_to_string(&path).expect("read");
        assert!(text.find("\"a\"").unwrap() < text.find("\"b\"").unwrap());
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
