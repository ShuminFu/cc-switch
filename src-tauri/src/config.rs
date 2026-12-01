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

/// 读取 CLI 自身的配置目录环境变量（如 `CLAUDE_CONFIG_DIR`、`CODEX_HOME`）。
///
/// 用户若通过环境变量把 CLI 指向其他目录，CC Switch 必须写入同一目录，
/// 否则切换看起来“没有生效”（LIVE-14）。优先级：CC Switch 设置覆盖 > 环境变量 > 默认目录。
/// 测试隔离模式（`CC_SWITCH_TEST_HOME`）下忽略这些变量，避免读到开发机环境。
pub fn cli_dir_from_env(var: &str) -> Option<PathBuf> {
    if std::env::var_os("CC_SWITCH_TEST_HOME").is_some() {
        return None;
    }
    let raw = std::env::var(var).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = if let Some(rest) = trimmed.strip_prefix("~/") {
        get_home_dir().join(rest)
    } else {
        PathBuf::from(trimmed)
    };
    path.is_absolute().then_some(path)
}

/// A per-user folder from the environment (`LOCALAPPDATA`, `APPDATA`).
///
/// Like [`cli_dir_from_env`], test isolation (`CC_SWITCH_TEST_HOME`) ignores
/// it, so callers fall back to the folder under the test home. Otherwise
/// tests on Windows wrote the developer's real `%LOCALAPPDATA%\hermes` and
/// `%APPDATA%\Claude-3p` (found running the Windows tests under wine, LIVE-22).
#[cfg(any(windows, test))]
pub fn user_folder_from_env(var: &str) -> Option<std::ffi::OsString> {
    if std::env::var_os("CC_SWITCH_TEST_HOME").is_some() {
        return None;
    }
    std::env::var_os(var)
}

fn claude_dir_override_or_env() -> Option<PathBuf> {
    crate::settings::get_claude_override_dir().or_else(|| cli_dir_from_env("CLAUDE_CONFIG_DIR"))
}

/// 获取 Claude Code 配置目录路径
pub fn get_claude_config_dir() -> PathBuf {
    if let Some(custom) = claude_dir_override_or_env() {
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
    if let Some(custom_dir) = claude_dir_override_or_env() {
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
    // Windows 记事本等编辑器会写入 UTF-8 BOM，serde_json 不接受（LIVE-15）
    let content = content.trim_start_matches('\u{feff}');

    serde_json::from_str(content).map_err(|e| AppError::json(path, e))
}

/// 宽松读取用户可能手工编辑的 JSON 配置（如 Gemini `settings.json`）：
/// 去除 UTF-8 BOM，严格 JSON 解析失败时再按 JSON5/JSONC（注释、尾逗号）解析。
///
/// 仍无法解析时返回错误——调用方**不得**以 `{}` 兜底后写回，否则会清空用户配置。
pub fn read_json_lenient(path: &Path) -> Result<Value, AppError> {
    let content = fs::read_to_string(path).map_err(|e| AppError::io(path, e))?;
    parse_json_lenient(&content).map_err(|e| {
        AppError::Config(format!(
            "无法解析配置文件 {}（为避免覆盖用户配置已中止写入）: {e}",
            path.display()
        ))
    })
}

/// [`read_json_lenient`] 的纯解析部分
pub fn parse_json_lenient(content: &str) -> Result<Value, String> {
    let content = content.trim_start_matches('\u{feff}');
    if content.trim().is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    match serde_json::from_str::<Value>(content) {
        Ok(v) => Ok(v),
        Err(strict_err) => json5::from_str::<Value>(content).map_err(|_| strict_err.to_string()),
    }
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

/// 每个 live 文件保留的覆盖前快照数量
const LIVE_SNAPSHOT_RETAIN: usize = 10;

fn list_live_snapshots(dir: &Path) -> Vec<PathBuf> {
    let mut existing: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("bak"))
                .collect()
        })
        .unwrap_or_default();
    existing.sort();
    existing
}

/// 覆盖 CLI 的 live 配置前保存一份快照（LIVE-08 / LIVE-07）。
///
/// - 快照位于 `<app config dir>/backups/live/<路径标识>/<时间戳>.bak`，0600
/// - 与最近一份快照内容相同则跳过；每个文件保留最近 [`LIVE_SNAPSHOT_RETAIN`] 份
/// - 新内容与当前文件相同（无实际变更）时不保存
/// - 任何失败只记录警告，不阻断写入
///
/// 返回保存当前内容的快照路径（新建的或与之相同的最近一份），供活动日志
/// （UX-F7）"恢复到此操作之前"使用；当前文件不存在、为空或无变更时返回 `None`。
pub fn snapshot_live_file_before_write(path: &Path, next: &[u8]) -> Option<PathBuf> {
    if crate::live_write::is_capturing() {
        return None;
    }
    let current = fs::read(path).ok()?;
    if current == next || current.is_empty() {
        return None;
    }
    let dir = crate::live_write::backup_dir_for(path);
    if let Err(e) = fs::create_dir_all(&dir) {
        log::warn!("创建 live 配置快照目录失败: {e}");
        return None;
    }
    let existing = list_live_snapshots(&dir);
    if let Some(latest) = existing.last() {
        if fs::read(latest).ok().as_deref() == Some(current.as_slice()) {
            return Some(latest.clone());
        }
    }
    // Names sort chronologically: two snapshots in the same millisecond are
    // ordered by a per-process sequence, not by the random suffix, so "latest"
    // (dedupe) and rotation (drop oldest) stay correct.
    static SNAPSHOT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SNAPSHOT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = format!(
        "{}-{seq:010}-{}.bak",
        chrono::Utc::now().format("%Y%m%dT%H%M%S%3f"),
        &uuid::Uuid::new_v4().simple().to_string()[..6]
    );
    let snapshot = dir.join(name);
    if let Err(e) = atomic_write_secret(&snapshot, &current) {
        log::warn!("保存 live 配置快照失败 ({}): {e}", path.display());
        return None;
    }
    let existing = list_live_snapshots(&dir);
    if existing.len() > LIVE_SNAPSHOT_RETAIN {
        for old in &existing[..existing.len() - LIVE_SNAPSHOT_RETAIN] {
            let _ = fs::remove_file(old);
        }
    }
    Some(snapshot)
}

/// 写入一个 CLI live 配置文件的统一入口（LIVE-08 / LIVE-F2 / LIVE-F5 / UX-F7）：
///
/// 1. 预演（[`crate::live_write::dry_run`]）中只记录、不落盘；
/// 2. 原文件可解析而新内容不可解析时拒绝写入；
/// 3. 覆盖前保存快照，原子写入（新文件 0600）；
/// 4. 读回校验，不一致则回滚并报错；
/// 5. 记录本次写入内容（用于检测外部修改）与写入日志（用于活动日志撤销）。
pub fn write_live_file(path: &Path, data: &[u8]) -> Result<(), AppError> {
    if crate::live_write::capture_write(path, data) {
        return Ok(());
    }
    let previous = fs::read(path).ok();
    crate::live_write::precheck_format(path, previous.as_deref(), data)?;
    let backup = snapshot_live_file_before_write(path, data);
    atomic_write_secret(path, data)?;
    crate::live_write::verify_written(path, data, previous.as_deref())?;
    if previous.as_deref() != Some(data) {
        crate::live_write::journal_push(path, backup, previous.is_some(), data);
    }
    crate::live_write::record_written(path, data);
    Ok(())
}

/// 写入 JSON 配置文件（键按字母排序，确保确定性输出）
/// 写入 JSON 文件，保持键的原有顺序（LIVE-09）。
///
/// 用于各 CLI 的 live 配置：serde_json 启用了 `preserve_order`，读出再写回时
/// 用户文件里的键序（如置顶的 `$schema`）保持不变，dotfile diff 不再整片抖动。
/// CC Switch 自己拥有的文件如需稳定排序，使用 [`write_json_file_sorted`]。
pub fn write_json_file<T: Serialize>(path: &Path, data: &T) -> Result<(), AppError> {
    write_json_file_impl(path, data, false)
}

/// 写入 JSON 文件并按键排序（仅用于 CC Switch 自有文件，输出稳定便于比对）。
pub fn write_json_file_sorted<T: Serialize>(path: &Path, data: &T) -> Result<(), AppError> {
    write_json_file_impl(path, data, true)
}

fn write_json_file_impl<T: Serialize>(path: &Path, data: &T, sort: bool) -> Result<(), AppError> {
    // 确保目录存在
    if let Some(parent) = path.parent().filter(|_| !crate::live_write::is_capturing()) {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }

    let value = serde_json::to_value(data).map_err(|e| AppError::JsonSerialize { source: e })?;
    let value = if sort { sort_json_keys(&value) } else { value };
    let json =
        serde_json::to_string_pretty(&value).map_err(|e| AppError::JsonSerialize { source: e })?;
    // LIVE-F5：序列化结果必须能解析回同一个值，否则是序列化 bug，拒绝写入
    match serde_json::from_str::<Value>(&json) {
        Ok(reparsed) if reparsed == value => {}
        _ => {
            return Err(AppError::localized(
                "live.verify_failed",
                format!("拒绝写入 {}：序列化结果与预期不一致", path.display()),
                format!(
                    "Refusing to write {}: the serialized JSON does not match the intended value",
                    path.display()
                ),
            ))
        }
    }
    let json = apply_existing_text_style(path, json);

    // 这些辅助函数主要写入 CLI 的 live 配置（常含 API Key），新建文件默认 0600
    write_live_file(path, json.as_bytes())
}

/// 原子写入文本文件（用于 TOML/纯文本）；新建文件默认 0600
pub fn write_text_file(path: &Path, data: &str) -> Result<(), AppError> {
    if let Some(parent) = path.parent().filter(|_| !crate::live_write::is_capturing()) {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
    }
    let data = apply_existing_text_style(path, data.to_string());
    write_live_file(path, data.as_bytes())
}

/// 沿用目标文件现有的文本风格（LIVE-15）：原文件用 CRLF 换行则新内容也用 CRLF，
/// 原文件带 UTF-8 BOM 则保留 BOM。避免 Windows 用户的 dotfile 每次切换都整篇换行抖动。
fn apply_existing_text_style(path: &Path, text: String) -> String {
    let Ok(existing) = crate::live_write::read(path) else {
        return text;
    };
    let had_bom = existing.starts_with(&[0xEF, 0xBB, 0xBF]);
    let had_crlf = existing.windows(2).any(|w| w == b"\r\n");
    let mut out = text.trim_start_matches('\u{feff}').to_string();
    if had_crlf && !out.contains("\r\n") {
        out = out.replace('\n', "\r\n");
    }
    if had_bom {
        out.insert(0, '\u{feff}');
    }
    out
}

fn path_write_lock(path: &Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let locks = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = locks.lock().unwrap_or_else(|e| e.into_inner());
    map.entry(path.to_path_buf())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

/// 对 CLI 会并发改写的 JSON 文件做"读-改-写"的比较并交换（LIVE-13）。
///
/// 进程内按路径串行；写入前重新读取文件，若与修改基于的内容不同（例如 Claude Code
/// 刚刚改写了 `~/.claude.json`），就在最新内容上重新执行一次 `mutate`；
/// 仍然冲突则返回 `config_changed_on_disk` 错误，绝不静默覆盖别人的修改。
pub fn update_json_file_cas(
    path: &Path,
    mutate: impl Fn(&mut serde_json::Value) -> Result<(), AppError>,
) -> Result<(), AppError> {
    let lock = path_write_lock(path);
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

    for _attempt in 0..2 {
        let original = crate::live_write::read(path).ok();
        let mut value = match &original {
            Some(bytes) => {
                let text = String::from_utf8_lossy(bytes);
                serde_json::from_str(text.trim_start_matches('\u{feff}'))
                    .map_err(|e| AppError::json(path, e))?
            }
            None => serde_json::json!({}),
        };
        mutate(&mut value)?;
        let json = serde_json::to_string_pretty(&value)
            .map_err(|e| AppError::JsonSerialize { source: e })?;
        let json = apply_existing_text_style(path, json);

        // 比较并交换：基于的内容仍是磁盘上的最新内容才写入
        if crate::live_write::read(path).ok() != original {
            log::warn!("{} 在修改期间被外部改写，基于最新内容重试", path.display());
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }
        return write_live_file(path, json.as_bytes());
    }

    Err(AppError::localized(
        "config_changed_on_disk",
        format!("{} 正在被其他程序频繁修改，请稍后重试", path.display()),
        format!(
            "{} keeps changing on disk; please try again in a moment",
            path.display()
        ),
    ))
}

/// 文本文件版的比较并交换（LIVE-13），用于 `config.toml` 这类 CLI 也会改写的文件。
///
/// `mutate` 收到当前内容（文件不存在时为 `None`），返回新内容；返回 `Ok(None)` 表示无需写入。
/// 写入前重新读取文件，若已被外部改写则基于最新内容重试一次，仍冲突则返回
/// `config_changed_on_disk`。返回值表示是否写入了文件。
pub fn update_text_file_cas(
    path: &Path,
    mutate: impl Fn(Option<&str>) -> Result<Option<String>, AppError>,
) -> Result<bool, AppError> {
    let lock = path_write_lock(path);
    let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());

    for _attempt in 0..2 {
        let original = crate::live_write::read(path).ok();
        let text = original.as_ref().map(|bytes| {
            String::from_utf8_lossy(bytes)
                .trim_start_matches('\u{feff}')
                .to_string()
        });
        let Some(new_text) = mutate(text.as_deref())? else {
            return Ok(false);
        };
        let new_text = apply_existing_text_style(path, new_text);

        if crate::live_write::read(path).ok() != original {
            log::warn!("{} 在修改期间被外部改写，基于最新内容重试", path.display());
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;
        }
        write_live_file(path, new_text.as_bytes())?;
        return Ok(true);
    }

    Err(AppError::localized(
        "config_changed_on_disk",
        format!("{} 正在被其他程序频繁修改，请稍后重试", path.display()),
        format!(
            "{} keeps changing on disk; please try again in a moment",
            path.display()
        ),
    ))
}

/// 多文件写入的简易事务（LIVE-18）：先记录各文件的原始字节，执行 `f`；
/// `f` 返回错误时把每个文件恢复为原状（原本不存在的则删除），再把错误返回。
pub fn with_file_rollback<T>(
    paths: &[&Path],
    f: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    file_rollback_impl(paths, false, f)
}

/// 与 [`with_file_rollback`] 相同，但恢复时用 [`atomic_write_secret`]（新文件 0600），
/// 适用于含密钥的配置文件（如 Claude Desktop）。
pub fn with_secret_file_rollback<T>(
    paths: &[&Path],
    f: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    file_rollback_impl(paths, true, f)
}

fn file_rollback_impl<T>(
    paths: &[&Path],
    secret: bool,
    f: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    let mut snapshots: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::with_capacity(paths.len());
    for p in paths {
        let original = if p.exists() {
            Some(fs::read(p).map_err(|e| AppError::io(p, e))?)
        } else {
            None
        };
        snapshots.push((p.to_path_buf(), original));
    }
    match f() {
        Ok(value) => Ok(value),
        Err(err) => {
            let mut failures = Vec::new();
            for (path, original) in &snapshots {
                let restored = match original {
                    Some(bytes) => {
                        if let Some(parent) = path.parent() {
                            let _ = fs::create_dir_all(parent);
                        }
                        if secret {
                            atomic_write_secret(path, bytes)
                        } else {
                            atomic_write(path, bytes)
                        }
                    }
                    None if path.exists() => {
                        fs::remove_file(path).map_err(|e| AppError::io(path, e))
                    }
                    None => Ok(()),
                };
                if let Err(e) = restored {
                    log::error!("回滚 {} 失败: {e}", path.display());
                    failures.push(e.to_string());
                }
            }
            if failures.is_empty() {
                Err(err)
            } else {
                Err(AppError::Message(format!(
                    "{err}; rollback failed: {}",
                    failures.join("; ")
                )))
            }
        }
    }
}

/// 原子写入：写入临时文件后 rename 替换，避免半写状态
///
/// 保证：
/// - 先写临时文件并 `fsync`，再 rename 覆盖目标；Unix 上随后 `fsync` 父目录，掉电后
///   不会出现零长度/截断的配置文件。
/// - Windows 上直接 rename 覆盖（`MoveFileExW(MOVEFILE_REPLACE_EXISTING)`），不再先删除
///   目标文件——旧实现中 rename 失败会导致原配置丢失。
/// - 目标是符号链接时写入其真实目标，保留链接本身（stow/chezmoi/home-manager 场景）。
/// - 失败时清理临时文件。
/// - 已存在的文件保留原权限；新文件使用系统默认权限（见 [`atomic_write_secret`]）。
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<(), AppError> {
    atomic_write_impl(path, data, false)
}

/// 与 [`atomic_write`] 相同，但新建文件时使用仅所有者可读写的权限（Unix 0600）。
/// 用于可能包含 API Key / Token 的文件。已存在文件的权限保持不变。
pub fn atomic_write_secret(path: &Path, data: &[u8]) -> Result<(), AppError> {
    atomic_write_impl(path, data, true)
}

/// 解析符号链接，返回真正应被替换的文件路径
fn resolve_write_target(path: &Path) -> PathBuf {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => match fs::canonicalize(path) {
            Ok(real) => real,
            Err(_) => match fs::read_link(path) {
                // 悬空链接：按链接指向的位置创建
                Ok(target) if target.is_absolute() => target,
                Ok(target) => path.parent().map(|p| p.join(&target)).unwrap_or(target),
                Err(_) => path.to_path_buf(),
            },
        },
        _ => path.to_path_buf(),
    }
}

fn atomic_write_impl(path: &Path, data: &[u8], secret: bool) -> Result<(), AppError> {
    // 预演（LIVE-F1）：只记录不落盘
    if crate::live_write::capture_write(path, data) {
        return Ok(());
    }
    let target = resolve_write_target(path);
    let parent = target
        .parent()
        .ok_or_else(|| AppError::Config("无效的路径".to_string()))?
        .to_path_buf();
    fs::create_dir_all(&parent).map_err(|e| AppError::io(&parent, e))?;

    let file_name = target
        .file_name()
        .ok_or_else(|| AppError::Config("无效的文件名".to_string()))?
        .to_string_lossy()
        .to_string();
    let tmp = parent.join(format!(
        ".{file_name}.tmp.{}",
        uuid::Uuid::new_v4().simple()
    ));

    // 临时文件守卫：任何失败路径都会删除临时文件（其中可能含密钥）
    struct TmpGuard<'a>(&'a Path, bool);
    impl Drop for TmpGuard<'_> {
        fn drop(&mut self) {
            if self.1 {
                let _ = fs::remove_file(self.0);
            }
        }
    }
    let mut guard = TmpGuard(&tmp, true);

    {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let mode = match fs::metadata(&target) {
                Ok(meta) => meta.permissions().mode() & 0o7777,
                Err(_) if secret => 0o600,
                Err(_) => 0o666, // 受 umask 约束
            };
            opts.mode(mode);
        }
        #[cfg(not(unix))]
        let _ = secret;
        let mut f = opts.open(&tmp).map_err(|e| AppError::io(&tmp, e))?;
        f.write_all(data).map_err(|e| AppError::io(&tmp, e))?;
        f.sync_all().map_err(|e| AppError::io(&tmp, e))?;
    }

    #[cfg(unix)]
    {
        // create_new 的 mode 受 umask 影响；已存在文件需精确保留原权限
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&target) {
            let perm = meta.permissions().mode() & 0o7777;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(perm));
        }
    }

    rename_replace(&tmp, &target).map_err(|e| AppError::IoContext {
        context: format!("原子替换失败: {} -> {}", tmp.display(), target.display()),
        source: e,
    })?;
    guard.1 = false;

    #[cfg(unix)]
    {
        if let Ok(dir) = fs::File::open(&parent) {
            let _ = dir.sync_all();
        }
    }
    Ok(())
}

/// rename 覆盖目标；Windows 上对杀毒软件/编辑器造成的瞬时共享冲突做有限重试
fn rename_replace(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        let mut last_err = None;
        for attempt in 0..4u64 {
            match fs::rename(from, to) {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    last_err = Some(e);
                    std::thread::sleep(std::time::Duration::from_millis(50 * (attempt + 1)));
                }
                Err(e) => return Err(e),
            }
        }
        Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains(".tmp."))
            .collect()
    }

    #[test]
    fn parse_json_lenient_accepts_bom_comments_and_rejects_garbage() {
        assert_eq!(
            parse_json_lenient("\u{feff}{\"a\":1}").unwrap(),
            serde_json::json!({"a": 1})
        );
        assert_eq!(
            parse_json_lenient("{\n  // comment\n  \"a\": 1,\n}").unwrap(),
            serde_json::json!({"a": 1})
        );
        assert_eq!(parse_json_lenient("  ").unwrap(), serde_json::json!({}));
        assert!(parse_json_lenient("{not json").is_err());
    }

    #[test]
    #[serial_test::serial]
    fn cli_dir_env_is_ignored_in_test_isolation_and_requires_absolute_paths() {
        let old_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", "/tmp/cc-switch-test-home");
        // An absolute path on every platform ("/opt/custom" is relative on Windows).
        let custom = std::env::temp_dir().join("cc-switch-custom");
        std::env::set_var("CC_SWITCH_DEMO_DIR", &custom);
        assert_eq!(cli_dir_from_env("CC_SWITCH_DEMO_DIR"), None);
        std::env::remove_var("CC_SWITCH_TEST_HOME");
        assert_eq!(cli_dir_from_env("CC_SWITCH_DEMO_DIR"), Some(custom));
        std::env::set_var("CC_SWITCH_DEMO_DIR", "relative/dir");
        assert_eq!(cli_dir_from_env("CC_SWITCH_DEMO_DIR"), None);
        std::env::remove_var("CC_SWITCH_DEMO_DIR");
        if let Some(v) = old_home {
            std::env::set_var("CC_SWITCH_TEST_HOME", v);
        }
    }

    #[test]
    #[serial_test::serial]
    fn user_folder_env_is_ignored_in_test_isolation() {
        let old_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_DEMO_FOLDER", "C:\\Users\\dev\\AppData\\Local");
        std::env::set_var("CC_SWITCH_TEST_HOME", "/tmp/cc-switch-test-home");
        assert_eq!(user_folder_from_env("CC_SWITCH_DEMO_FOLDER"), None);
        std::env::remove_var("CC_SWITCH_TEST_HOME");
        assert_eq!(
            user_folder_from_env("CC_SWITCH_DEMO_FOLDER"),
            Some("C:\\Users\\dev\\AppData\\Local".into())
        );
        std::env::remove_var("CC_SWITCH_DEMO_FOLDER");
        if let Some(v) = old_home {
            std::env::set_var("CC_SWITCH_TEST_HOME", v);
        }
    }

    #[test]
    #[serial_test::serial]
    fn live_snapshots_dedupe_and_rotate() {
        let dir = tempfile::tempdir().unwrap();
        let old = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        let target = dir.path().join(".claude").join("settings.json");
        for i in 0..(LIVE_SNAPSHOT_RETAIN + 3) {
            write_text_file(&target, &format!("v{i}")).unwrap();
            // 相同内容重写不应产生新快照
            write_text_file(&target, &format!("v{i}")).unwrap();
        }
        // 只统计本文件的快照目录：并行测试可能在同一测试 home 下为其他文件留下快照
        let snaps: Vec<_> = std::fs::read_dir(crate::live_write::backup_dir_for(&target))
            .unwrap()
            .collect();
        assert_eq!(snaps.len(), LIVE_SNAPSHOT_RETAIN);
        match old {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    /// Snapshots taken within the same millisecond must still dedupe against
    /// and rotate by real write order.
    #[test]
    #[serial_test::serial]
    fn live_snapshots_keep_write_order_within_a_millisecond() {
        let dir = tempfile::tempdir().unwrap();
        let old = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        let target = dir.path().join(".claude").join("settings.json");
        for i in 0..20 {
            write_text_file(&target, &format!("v{i}")).unwrap();
        }
        let snap_root = get_app_config_dir().join("backups").join("live");
        let mut snaps: Vec<_> = std::fs::read_dir(&snap_root)
            .unwrap()
            .flat_map(|d| std::fs::read_dir(d.unwrap().path()).unwrap())
            .map(|e| e.unwrap().path())
            .collect();
        snaps.sort();
        let contents: Vec<String> = snaps
            .iter()
            .map(|p| std::fs::read_to_string(p).unwrap())
            .collect();
        // the newest snapshots are the contents before the last writes, in order
        let expected: Vec<String> = (19 - LIVE_SNAPSHOT_RETAIN..19)
            .map(|i| format!("v{i}"))
            .collect();
        assert_eq!(contents, expected);
        match old {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    #[test]
    fn atomic_write_replaces_content_and_leaves_no_tmp() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.json");
        atomic_write(&p, b"one").unwrap();
        atomic_write(&p, b"two").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "two");
        assert!(tmp_leftovers(dir.path()).is_empty());
    }

    #[test]
    fn atomic_write_cleans_tmp_when_rename_fails() {
        let dir = tempfile::tempdir().unwrap();
        // 目标是一个非空目录 -> rename 失败
        let p = dir.path().join("target");
        fs::create_dir_all(p.join("child")).unwrap();
        assert!(atomic_write(&p, b"data").is_err());
        assert!(tmp_leftovers(dir.path()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_secret_creates_0600_and_preserves_existing_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("auth.json");
        atomic_write_secret(&p, b"{}").unwrap();
        let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let q = dir.path().join("existing.json");
        fs::write(&q, b"x").unwrap();
        fs::set_permissions(&q, fs::Permissions::from_mode(0o640)).unwrap();
        atomic_write_secret(&q, b"y").unwrap();
        let mode = fs::metadata(&q).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_preserves_symlink_and_updates_target() {
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("dotfiles");
        fs::create_dir_all(&real_dir).unwrap();
        let real = real_dir.join("settings.json");
        fs::write(&real, b"old").unwrap();
        let link = dir.path().join("settings.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        atomic_write(&link, b"new").unwrap();

        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "new");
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
    if crate::live_write::capture_delete(path) {
        return Ok(());
    }
    if path.exists() {
        fs::remove_file(path).map_err(|e| AppError::io(path, e))?;
    }
    Ok(())
}

/// 检查 Claude Code 配置状态
#[derive(Serialize, Deserialize, specta::Type)]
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

#[cfg(test)]
mod rollback_tests {
    use super::*;

    #[test]
    fn failed_multi_file_write_restores_every_file() {
        let dir = tempfile::tempdir().unwrap();
        let env = dir.path().join(".env");
        let settings = dir.path().join("settings.json");
        fs::write(&env, "GEMINI_API_KEY=old\n").unwrap();

        let result: Result<(), AppError> = with_file_rollback(&[&env, &settings], || {
            atomic_write(&env, b"GEMINI_API_KEY=new\n")?;
            atomic_write(&settings, b"{}")?;
            Err(AppError::Config("injected settings.json failure".into()))
        });

        assert!(result.is_err());
        assert_eq!(fs::read_to_string(&env).unwrap(), "GEMINI_API_KEY=old\n");
        assert!(
            !settings.exists(),
            "file created during the failed write is removed"
        );
    }

    #[test]
    fn live_json_writes_keep_key_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let value: serde_json::Value = serde_json::from_str(r#"{"z":1,"a":2}"#).unwrap();
        let mut value = value;
        value["env"] = serde_json::json!({"K": "v"});
        write_json_file(&path, &value).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let z = text.find("\"z\"").unwrap();
        let a = text.find("\"a\"").unwrap();
        assert!(z < a, "z must stay before a: {text}");

        write_json_file_sorted(&path, &value).unwrap();
        let sorted = fs::read_to_string(&path).unwrap();
        assert!(sorted.find("\"a\"").unwrap() < sorted.find("\"z\"").unwrap());
    }

    #[test]
    fn writes_keep_crlf_and_bom_of_the_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, b"\xEF\xBB\xBF{\r\n  \"a\": 1\r\n}").unwrap();
        write_json_file(&path, &serde_json::json!({"a": 2, "b": 3})).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]), "BOM kept");
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("\r\n"));
        assert!(
            !text.replace("\r\n", "").contains('\n'),
            "every newline is CRLF"
        );
        // Still readable by our own reader.
        let back: serde_json::Value = read_json_file(&path).unwrap();
        assert_eq!(back["b"], 3);

        // LF files stay LF.
        let lf = dir.path().join("lf.toml");
        fs::write(&lf, "a = 1\n").unwrap();
        write_text_file(&lf, "a = 2\nb = 3\n").unwrap();
        assert!(!fs::read_to_string(&lf).unwrap().contains('\r'));
    }

    #[test]
    fn cas_update_reapplies_on_concurrent_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".claude.json");
        fs::write(&path, r#"{"projects": {"a": 1}}"#).unwrap();

        let calls = std::sync::atomic::AtomicUsize::new(0);
        update_json_file_cas(&path, |v| {
            // Simulate Claude Code writing the file between our read and write
            // on the first attempt only.
            if calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                fs::write(&path, r#"{"projects": {"a": 1, "b": 2}}"#).unwrap();
            }
            v["mcpServers"] = serde_json::json!({"x": {"command": "echo"}});
            Ok(())
        })
        .unwrap();

        let back: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back["projects"]["b"], 2, "concurrent change not lost");
        assert_eq!(back["mcpServers"]["x"]["command"], "echo");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn cas_update_errors_when_the_file_keeps_changing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".claude.json");
        fs::write(&path, "{}").unwrap();
        let n = std::sync::atomic::AtomicUsize::new(0);
        let result = update_json_file_cas(&path, |v| {
            let i = n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            fs::write(&path, format!(r#"{{"tick": {i}}}"#)).unwrap();
            v["mine"] = serde_json::json!(true);
            Ok(())
        });
        assert!(result.is_err());
        let back: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(back.get("mine").is_none(), "never silently overwrote");
    }

    #[test]
    fn text_cas_update_reapplies_on_concurrent_change_and_skips_noops() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "model = \"a\"\n").unwrap();

        let calls = std::sync::atomic::AtomicUsize::new(0);
        let wrote = update_text_file_cas(&path, |content| {
            if calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                // Codex adds a trust entry between our read and write.
                fs::write(
                    &path,
                    "model = \"a\"\n[projects.\"/x\"]\ntrust_level = \"trusted\"\n",
                )
                .unwrap();
            }
            Ok(Some(format!(
                "{}[mcp_servers.s]\ncommand = \"echo\"\n",
                content.unwrap()
            )))
        })
        .unwrap();
        assert!(wrote);
        let back = fs::read_to_string(&path).unwrap();
        assert!(back.contains("trust_level"), "concurrent change not lost");
        assert!(back.contains("[mcp_servers.s]"));
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);

        let missing = dir.path().join("missing.toml");
        assert!(!update_text_file_cas(&missing, |_| Ok(None)).unwrap());
        assert!(!missing.exists());
    }

    #[test]
    fn successful_multi_file_write_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        with_file_rollback(&[&a], || atomic_write(&a, b"x")).unwrap();
        assert_eq!(fs::read(&a).unwrap(), b"x");
    }
}
