use crate::config::get_home_dir;
use crate::error::AppError;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

/// 获取 Gemini 配置目录路径（支持设置覆盖）
pub fn get_gemini_dir() -> PathBuf {
    if let Some(custom) = crate::settings::get_gemini_override_dir() {
        return custom;
    }

    get_home_dir().join(".gemini")
}

/// 获取 Gemini .env 文件路径
pub fn get_gemini_env_path() -> PathBuf {
    get_gemini_dir().join(".env")
}

/// 解析 .env 文件内容为键值对
///
/// 此函数宽松地解析 .env 文件，跳过无效行。
/// 对于需要严格验证的场景，请使用 `parse_env_file_strict`。
///
/// Follows the `dotenv` package Gemini CLI loads the file with (CCS-411):
/// an optional `export ` prefix, single-quoted and backtick-quoted values are
/// literal, double-quoted values expand `\n` / `\r`, unquoted values end at
/// `#` (inline comment) and are trimmed. Later definitions win.
pub fn parse_env_file(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();

    for line in content.lines() {
        if let Some((key, value, _)) = parse_env_line(line) {
            map.insert(key, value);
        }
    }

    map
}

/// Parses one `.env` line into `(key, value, has_export_prefix)`; `None` for
/// blank lines, comments and invalid lines.
fn parse_env_line(line: &str) -> Option<(String, String, bool)> {
    let line = line.trim_start();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (line, exported) = match line.strip_prefix("export") {
        Some(rest) if rest.starts_with([' ', '\t']) => (rest.trim_start(), true),
        _ => (line, false),
    };
    let (key, raw_value) = line.split_once('=')?;
    let key = key.trim();
    // 验证 key 是否有效（不为空，只包含字母、数字和下划线）
    if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    Some((key.to_string(), parse_env_value(raw_value), exported))
}

fn parse_env_value(raw: &str) -> String {
    let raw = raw.trim_start();
    if let Some(quote) = raw.chars().next().filter(|c| matches!(c, '"' | '\'' | '`')) {
        let body = &raw[1..];
        // A backslash-escaped quote does not close the value (dotenv).
        let mut prev_backslash = false;
        for (idx, ch) in body.char_indices() {
            if ch == quote && !prev_backslash {
                let inner = &body[..idx];
                return if quote == '"' {
                    inner.replace("\\n", "\n").replace("\\r", "\r")
                } else {
                    inner.to_string()
                };
            }
            prev_backslash = ch == '\\' && !prev_backslash;
        }
        // Unterminated quote: dotenv treats the text as an unquoted value.
    }
    let unquoted = raw.split('#').next().unwrap_or("");
    unquoted.trim().trim_end_matches('\r').trim().to_string()
}

/// Characters a value may contain without quoting.
fn is_bare_env_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_./:@+-,%~=".contains(c)
}

/// Serializes one value so that [`parse_env_value`] (and dotenv) read it back
/// unchanged. Control characters are rejected: a newline would let a value
/// (e.g. from a deep link) inject further variables.
pub(crate) fn serialize_env_value(key: &str, value: &str) -> Result<String, AppError> {
    if let Some(bad) = value.chars().find(|c| c.is_control()) {
        return Err(AppError::localized(
            "gemini.env.control_character",
            format!(
                "Gemini 环境变量 {key} 的值包含控制字符 (U+{:04X})，已拒绝写入",
                bad as u32
            ),
            format!(
                "Gemini environment variable {key} contains a control character (U+{:04X}); refusing to write it",
                bad as u32
            ),
        ));
    }
    if !value.is_empty() && value.chars().all(is_bare_env_char) {
        return Ok(value.to_string());
    }
    // A backslash right before the closing quote would escape it.
    let quotable = |q: char| {
        !value.contains(q) && !value.ends_with('\\') && !value.contains(&format!("\\{q}"))
    };
    if quotable('\'') {
        return Ok(format!("'{value}'"));
    }
    // Double quotes expand escape sequences: only for backslash-free values.
    if quotable('"') && !value.contains('\\') {
        return Ok(format!("\"{value}\""));
    }
    if quotable('`') {
        return Ok(format!("`{value}`"));
    }
    Err(AppError::localized(
        "gemini.env.unrepresentable",
        format!("Gemini 环境变量 {key} 的值同时包含三种引号，无法安全写入 .env"),
        format!(
            "Gemini environment variable {key} mixes all three quote characters and cannot be written to .env safely"
        ),
    ))
}

/// 将键值对序列化为 .env 格式
///
/// Fresh-file rendering; live writes use [`render_env_file`] so an existing
/// file keeps its comments and order.
#[allow(dead_code)]
pub fn serialize_env_file(map: &HashMap<String, String>) -> String {
    render_env_file(None, map).unwrap_or_else(|err| {
        log::warn!("Gemini .env serialization skipped invalid values: {err}");
        let mut keys: Vec<_> = map.keys().collect();
        keys.sort();
        keys.into_iter()
            .filter_map(|key| {
                serialize_env_value(key, &map[key])
                    .ok()
                    .map(|value| format!("{key}={value}"))
            })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// Renders `map` as a `.env` file, keeping `existing`'s comments, blank
/// lines, key order and `export` prefixes (CCS-411). Lines whose value does
/// not change are kept byte for byte; keys not in `map` are removed; new keys
/// are appended in sorted order.
pub(crate) fn render_env_file(
    existing: Option<&str>,
    map: &HashMap<String, String>,
) -> Result<String, AppError> {
    let existing = existing.unwrap_or("");
    let newline = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::with_capacity(existing.len() + 64);
    let mut written: std::collections::HashSet<&str> = std::collections::HashSet::new();

    for segment in existing.split_inclusive('\n') {
        let line = segment.trim_end_matches('\n').trim_end_matches('\r');
        let ending = &segment[line.len()..];
        match parse_env_line(line) {
            Some((key, value, exported)) => {
                let Some((map_key, new_value)) = map.get_key_value(key.as_str()) else {
                    continue; // removed
                };
                if !written.insert(map_key.as_str()) {
                    continue; // duplicate definition: first position wins
                }
                if &value == new_value {
                    out.push_str(segment);
                } else {
                    let prefix = if exported { "export " } else { "" };
                    out.push_str(&format!(
                        "{prefix}{key}={}",
                        serialize_env_value(&key, new_value)?
                    ));
                    out.push_str(if ending.is_empty() { "" } else { ending });
                }
            }
            None => out.push_str(segment),
        }
    }

    let mut new_keys: Vec<&String> = map
        .keys()
        .filter(|key| !written.contains(key.as_str()))
        .collect();
    new_keys.sort();
    let mut appended = Vec::with_capacity(new_keys.len());
    for key in new_keys {
        appended.push(format!("{key}={}", serialize_env_value(key, &map[key])?));
    }
    if !appended.is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(newline);
        }
        out.push_str(&appended.join(newline));
        if !existing.is_empty() {
            out.push_str(newline);
        }
    }
    Ok(out)
}

/// 严格解析 .env 文件内容，返回详细的错误信息
///
/// 与 `parse_env_file` 不同，此函数在遇到无效行时会返回错误，
/// 包含行号和详细的错误信息。
///
/// # 错误
///
/// 返回 `AppError` 如果遇到以下情况：
/// - 行不包含 `=` 分隔符
/// - Key 为空或包含无效字符
/// - Key 不符合环境变量命名规范
///
/// # 使用场景
///
/// 此函数为未来的严格验证场景预留，当前运行时使用宽松的 `parse_env_file`。
/// 可用于：
/// - 配置导入验证
/// - CLI 工具的严格模式
/// - 配置文件错误诊断
///
/// 已有完整的测试覆盖，可直接使用。
#[allow(dead_code)]
pub fn parse_env_file_strict(content: &str) -> Result<HashMap<String, String>, AppError> {
    let mut map = HashMap::new();

    for (line_num, line) in content.lines().enumerate() {
        let line = line.trim();
        let line_number = line_num + 1; // 行号从 1 开始

        // 跳过空行和注释
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        // 检查是否包含 =
        if !line.contains('=') {
            return Err(AppError::localized(
                "gemini.env.parse_error.no_equals",
                format!("Gemini .env 文件格式错误（第 {line_number} 行）：缺少 '=' 分隔符\n行内容: {line}"),
                format!("Invalid Gemini .env format (line {line_number}): missing '=' separator\nLine: {line}"),
            ));
        }

        // 解析 KEY=VALUE
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            let value = value.trim();

            // 验证 key 不为空
            if key.is_empty() {
                return Err(AppError::localized(
                    "gemini.env.parse_error.empty_key",
                    format!("Gemini .env 文件格式错误（第 {line_number} 行）：环境变量名不能为空\n行内容: {line}"),
                    format!("Invalid Gemini .env format (line {line_number}): variable name cannot be empty\nLine: {line}"),
                ));
            }

            // 验证 key 只包含字母、数字和下划线
            if !key.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return Err(AppError::localized(
                    "gemini.env.parse_error.invalid_key",
                    format!("Gemini .env 文件格式错误（第 {line_number} 行）：环境变量名只能包含字母、数字和下划线\n变量名: {key}"),
                    format!("Invalid Gemini .env format (line {line_number}): variable name can only contain letters, numbers, and underscores\nVariable: {key}"),
                ));
            }

            map.insert(key.to_string(), value.to_string());
        }
    }

    Ok(map)
}

/// 读取 Gemini .env 文件
pub fn read_gemini_env() -> Result<HashMap<String, String>, AppError> {
    let path = get_gemini_env_path();

    if !crate::dry_run::exists(&path) {
        return Ok(HashMap::new());
    }

    let content = crate::dry_run::read_to_string(&path).map_err(|e| AppError::io(&path, e))?;

    Ok(parse_env_file(&content))
}

/// 写入 Gemini .env 文件（原子操作）
///
/// Keeps comments, order and `export` prefixes of the existing file and
/// rejects values with control characters (CCS-411).
pub fn write_gemini_env_atomic(map: &HashMap<String, String>) -> Result<(), AppError> {
    let content = render_gemini_env(map)?;
    write_gemini_env_text(&content)
}

/// The `.env` text [`write_gemini_env_atomic`] would write, without writing.
pub(crate) fn render_gemini_env(map: &HashMap<String, String>) -> Result<String, AppError> {
    let path = get_gemini_env_path();
    let existing = match crate::dry_run::read_to_string(&path) {
        Ok(content) => Some(content),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(AppError::io(&path, err)),
    };
    render_env_file(existing.as_deref(), map)
}

/// Writes already-rendered `.env` text: directory 0700, file created 0600.
pub(crate) fn write_gemini_env_text(content: &str) -> Result<(), AppError> {
    let path = get_gemini_env_path();

    // 确保目录存在
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;

        // 设置目录权限为 700（仅所有者可读写执行）
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(parent)
                .map_err(|e| AppError::io(parent, e))?
                .permissions();
            perms.set_mode(0o700);
            fs::set_permissions(parent, perms).map_err(|e| AppError::io(parent, e))?;
        }
    }

    // 文件权限 600（仅所有者可读写），创建时即设置
    crate::config::atomic_write_with_mode(&path, content.as_bytes(), 0o600)
}

/// 从 .env 格式转换为 Provider.settings_config (JSON Value)
pub fn env_to_json(env_map: &HashMap<String, String>) -> Value {
    let mut json_map = serde_json::Map::new();

    for (key, value) in env_map {
        json_map.insert(key.clone(), Value::String(value.clone()));
    }

    serde_json::json!({ "env": json_map })
}

/// 从 Provider.settings_config (JSON Value) 提取 .env 格式
pub fn json_to_env(settings: &Value) -> Result<HashMap<String, String>, AppError> {
    let mut env_map = HashMap::new();

    if let Some(env_obj) = settings.get("env").and_then(|v| v.as_object()) {
        for (key, value) in env_obj {
            if let Some(val_str) = value.as_str() {
                env_map.insert(key.clone(), val_str.to_string());
            }
        }
    }

    Ok(env_map)
}

/// 验证 Gemini 配置的基本结构
///
/// 此函数只验证配置的基本格式，不强制要求 GEMINI_API_KEY。
/// 这允许用户先创建供应商配置，稍后再填写 API Key。
///
/// API Key 的验证会在切换供应商时进行（通过 `validate_gemini_settings_strict`）。
pub fn validate_gemini_settings(settings: &Value) -> Result<(), AppError> {
    // 只验证基本结构，不强制要求 GEMINI_API_KEY
    // 如果有 env 字段，验证它是一个对象
    if let Some(env) = settings.get("env") {
        if !env.is_object() {
            return Err(AppError::localized(
                "gemini.validation.invalid_env",
                "Gemini 配置格式错误: env 必须是对象",
                "Gemini config invalid: env must be an object",
            ));
        }
    }

    // 如果有 config 字段，验证它是对象或 null
    if let Some(config) = settings.get("config") {
        if !(config.is_object() || config.is_null()) {
            return Err(AppError::localized(
                "gemini.validation.invalid_config",
                "Gemini 配置格式错误: config 必须是对象",
                "Gemini config invalid: config must be an object",
            ));
        }
    }

    Ok(())
}

/// 严格验证 Gemini 配置（要求必需字段）
///
/// 此函数在切换供应商时使用，确保配置包含所有必需的字段。
/// 对于需要 API Key 的供应商（如 PackyCode），会验证 GEMINI_API_KEY 字段。
pub fn validate_gemini_settings_strict(settings: &Value) -> Result<(), AppError> {
    // 先做基础格式验证（包含 env/config 类型）
    validate_gemini_settings(settings)?;

    let env_map = json_to_env(settings)?;

    // 如果 env 为空，表示使用 OAuth（如 Google 官方），跳过验证
    if env_map.is_empty() {
        return Ok(());
    }

    // 如果 env 不为空，检查必需字段 GEMINI_API_KEY
    if !env_map.contains_key("GEMINI_API_KEY") {
        return Err(AppError::localized(
            "gemini.validation.missing_api_key",
            "Gemini 配置缺少必需字段: GEMINI_API_KEY",
            "Gemini config missing required field: GEMINI_API_KEY",
        ));
    }

    Ok(())
}

/// 获取 Gemini settings.json 文件路径
///
/// 返回路径：`~/.gemini/settings.json`（与 `.env` 文件同级）
pub fn get_gemini_settings_path() -> PathBuf {
    get_gemini_dir().join("settings.json")
}

/// `security.auth.selectedType` for API-key providers.
pub(crate) const GEMINI_SELECTED_TYPE_API_KEY: &str = "gemini-api-key";
/// `security.auth.selectedType` for the Google official (OAuth) provider.
pub(crate) const GEMINI_SELECTED_TYPE_OAUTH: &str = "oauth-personal";

/// Sets `security.auth.selectedType`, keeping every other field.
pub(crate) fn set_selected_type(settings: &mut Value, selected_type: &str) {
    if !settings.is_object() {
        *settings = Value::Object(serde_json::Map::new());
    }
    let Some(obj) = settings.as_object_mut() else {
        return;
    };
    let security = obj
        .entry("security")
        .or_insert_with(|| serde_json::json!({}));
    if !security.is_object() {
        *security = serde_json::json!({});
    }
    let Some(security_obj) = security.as_object_mut() else {
        return;
    };
    let auth = security_obj
        .entry("auth")
        .or_insert_with(|| serde_json::json!({}));
    if !auth.is_object() {
        *auth = serde_json::json!({});
    }
    if let Some(auth_obj) = auth.as_object_mut() {
        auth_obj.insert(
            "selectedType".to_string(),
            Value::String(selected_type.to_string()),
        );
    }
}

/// Raw text of `~/.gemini/settings.json`, `None` when it does not exist.
pub(crate) fn read_gemini_settings_source() -> Result<Option<String>, AppError> {
    let path = get_gemini_settings_path();
    match crate::dry_run::read_to_string(&path) {
        Ok(content) => Ok(Some(content)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(AppError::io(&path, err)),
    }
}

/// Parses `settings.json` the way Gemini CLI accepts it (JSON with comments;
/// JSON5 is a superset). A file that does not parse is never replaced by an
/// empty object: the caller aborts and the user fixes or resets the file
/// (CCS-411).
pub(crate) fn parse_gemini_settings(source: &str) -> Result<Value, AppError> {
    if source.trim().is_empty() {
        return Ok(Value::Object(serde_json::Map::new()));
    }
    let path = get_gemini_settings_path();
    let value = crate::json5_doc::parse_value(source).map_err(|e| {
        AppError::localized(
            "gemini.settings.invalid",
            format!(
                "Gemini 配置文件 {} 无法解析（{e}）。为避免覆盖其中的 mcpServers 等设置，已中止切换；请修复该文件，或将其删除/重命名以重置后再切换。",
                path.display()
            ),
            format!(
                "Gemini settings file {} could not be parsed ({e}). The switch was stopped so its mcpServers and other settings are not overwritten; fix the file, or delete/rename it to reset, then switch again.",
                path.display()
            ),
        )
    })?;
    if !value.is_object() {
        return Err(AppError::localized(
            "gemini.settings.invalid",
            format!(
                "Gemini 配置文件 {} 顶层不是对象，已中止切换",
                path.display()
            ),
            format!(
                "Gemini settings file {} is not a JSON object; the switch was stopped",
                path.display()
            ),
        ));
    }
    Ok(value)
}

/// State of `~/.gemini/settings.json` for the "fix or reset" dialog shown
/// when a switch stops with `gemini.settings.invalid` (CCS-411).
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct GeminiSettingsDiagnosis {
    pub path: String,
    pub exists: bool,
    pub valid: bool,
    pub message: Option<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

pub fn diagnose_gemini_settings() -> Result<GeminiSettingsDiagnosis, AppError> {
    let path = get_gemini_settings_path();
    let mut diagnosis = GeminiSettingsDiagnosis {
        path: path.to_string_lossy().to_string(),
        exists: false,
        valid: true,
        message: None,
        line: None,
        column: None,
    };
    let Some(source) = read_gemini_settings_source()? else {
        return Ok(diagnosis);
    };
    diagnosis.exists = true;
    if source.trim().is_empty() {
        return Ok(diagnosis);
    }
    match crate::json5_doc::parse_value_located(&source) {
        Ok(value) if value.is_object() => {}
        Ok(_) => {
            diagnosis.valid = false;
            diagnosis.message = Some("top-level value is not an object".to_string());
        }
        Err(failure) => {
            diagnosis.valid = false;
            diagnosis.message = Some(failure.message);
            diagnosis.line = failure.line;
            diagnosis.column = failure.column;
        }
    }
    Ok(diagnosis)
}

/// Resets `settings.json` to an empty object after copying the current file
/// next to it (`settings.json.invalid-<timestamp>.bak`). The backup is
/// written and flushed first; if it fails nothing is reset. Returns the
/// backup path (`None` when there was no file to back up).
pub fn reset_gemini_settings() -> Result<Option<String>, AppError> {
    let path = get_gemini_settings_path();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%.3f");
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "settings.json".to_string());
    let backup = path.with_file_name(format!("{file_name}.invalid-{stamp}.bak"));
    reset_settings_file_with_backup(&path, &backup)
        .map(|backed_up| backed_up.then(|| backup.to_string_lossy().to_string()))
}

/// Backs `path` up to `backup` (0600) and only then replaces it with `{}`.
/// Returns whether a backup was written (`false`: there was no file).
pub(crate) fn reset_settings_file_with_backup(
    path: &std::path::Path,
    backup: &std::path::Path,
) -> Result<bool, AppError> {
    let backed_up = match crate::dry_run::read(path) {
        Ok(bytes) => {
            crate::config::atomic_write_with_mode(backup, &bytes, 0o600)?;
            true
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(err) => return Err(AppError::io(path, err)),
    };
    crate::config::write_text_file(path, "{}\n")?;
    Ok(backed_up)
}

/// Text for `settings.json`: comment- and order-preserving edit of the
/// existing file, or pretty JSON for a new one.
pub(crate) fn render_gemini_settings(
    source: Option<&str>,
    value: &Value,
) -> Result<String, AppError> {
    match source {
        Some(text) if !text.trim().is_empty() => {
            crate::json5_doc::rewrite_preserving(text, value, crate::json5_doc::KeyStyle::Quoted)
        }
        _ => {
            let mut text = serde_json::to_string_pretty(value)
                .map_err(|e| AppError::JsonSerialize { source: e })?;
            text.push('\n');
            Ok(text)
        }
    }
}

/// Where the `settings.json` key paths written from the current provider's
/// `config` are remembered, so the next switch can remove them (CCS-411).
pub(crate) fn gemini_provider_keys_path() -> PathBuf {
    crate::config::get_app_config_dir().join("gemini-provider-settings-keys.json")
}

pub(crate) fn load_gemini_provider_paths() -> Vec<Vec<String>> {
    let path = gemini_provider_keys_path();
    let Ok(text) = crate::dry_run::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|value| value.get("paths").cloned())
        .and_then(|paths| serde_json::from_value(paths).ok())
        .unwrap_or_default()
}

pub(crate) fn render_gemini_provider_paths(paths: &[Vec<String>]) -> Result<String, AppError> {
    serde_json::to_string_pretty(&serde_json::json!({ "paths": paths }))
        .map_err(|e| AppError::JsonSerialize { source: e })
}

/// Paths of the leaves of `value` (non-object values and empty objects).
pub(crate) fn json_leaf_paths(value: &Value) -> Vec<Vec<String>> {
    fn walk(value: &Value, path: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
        match value.as_object() {
            Some(map) if !map.is_empty() => {
                for (key, child) in map {
                    path.push(key.clone());
                    walk(child, path, out);
                    path.pop();
                }
            }
            _ if !path.is_empty() => out.push(path.clone()),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(value, &mut Vec::new(), &mut out);
    out
}

/// Removes the value at `path`, then any parent object that became empty.
pub(crate) fn remove_json_leaf(value: &mut Value, path: &[String]) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    let Some(map) = value.as_object_mut() else {
        return;
    };
    if rest.is_empty() {
        map.remove(first);
        return;
    }
    if let Some(child) = map.get_mut(first) {
        remove_json_leaf(child, rest);
        if child.as_object().is_some_and(|m| m.is_empty()) {
            map.remove(first);
        }
    }
}

/// 更新 Gemini 目录 settings.json 中的 security.auth.selectedType 字段
///
/// Only `security.auth.selectedType` changes; comments and every other field
/// are kept. A file that does not parse is an error, never replaced by `{}`
/// (CCS-411).
fn update_selected_type(selected_type: &str) -> Result<(), AppError> {
    let settings_path = get_gemini_settings_path();
    let source = read_gemini_settings_source()?;
    let mut settings = match source.as_deref() {
        Some(text) => parse_gemini_settings(text)?,
        None => Value::Object(serde_json::Map::new()),
    };
    set_selected_type(&mut settings, selected_type);
    let text = render_gemini_settings(source.as_deref(), &settings)?;
    if source.as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    crate::config::write_text_file(&settings_path, &text)
}

/// 为 Packycode Gemini 供应商写入 settings.json（`gemini-api-key`），保留其他字段。
#[allow(dead_code)]
pub fn write_packycode_settings() -> Result<(), AppError> {
    update_selected_type(GEMINI_SELECTED_TYPE_API_KEY)
}

/// 为 Google 官方 Gemini 供应商写入 settings.json（OAuth 模式，`oauth-personal`），保留其他字段。
pub fn write_google_oauth_settings() -> Result<(), AppError> {
    update_selected_type(GEMINI_SELECTED_TYPE_OAUTH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_env_file() {
        let content = r#"
# Comment line
GOOGLE_GEMINI_BASE_URL=https://example.com
GEMINI_API_KEY=sk-test123
GEMINI_MODEL=gemini-3.5-flash

# Another comment
"#;

        let map = parse_env_file(content);

        assert_eq!(map.len(), 3);
        assert_eq!(
            map.get("GOOGLE_GEMINI_BASE_URL"),
            Some(&"https://example.com".to_string())
        );
        assert_eq!(map.get("GEMINI_API_KEY"), Some(&"sk-test123".to_string()));
        assert_eq!(
            map.get("GEMINI_MODEL"),
            Some(&"gemini-3.5-flash".to_string())
        );
    }

    #[test]
    fn test_serialize_env_file() {
        let mut map = HashMap::new();
        map.insert("GEMINI_API_KEY".to_string(), "sk-test".to_string());
        map.insert("GEMINI_MODEL".to_string(), "gemini-3.5-flash".to_string());

        let content = serialize_env_file(&map);

        assert!(content.contains("GEMINI_API_KEY=sk-test"));
        assert!(content.contains("GEMINI_MODEL=gemini-3.5-flash"));
    }

    #[test]
    fn test_env_json_conversion() {
        let mut env_map = HashMap::new();
        env_map.insert("GEMINI_API_KEY".to_string(), "test-key".to_string());

        let json = env_to_json(&env_map);
        let converted = json_to_env(&json).unwrap();

        assert_eq!(
            converted.get("GEMINI_API_KEY"),
            Some(&"test-key".to_string())
        );
    }

    #[test]
    fn test_parse_env_file_strict_success() {
        // 测试严格模式下正常解析
        let content = r#"
# Comment line
GOOGLE_GEMINI_BASE_URL=https://example.com
GEMINI_API_KEY=sk-test123
GEMINI_MODEL=gemini-3.5-flash

# Another comment
"#;

        let result = parse_env_file_strict(content);
        assert!(result.is_ok());

        let map = result.unwrap();
        assert_eq!(map.len(), 3);
        assert_eq!(
            map.get("GOOGLE_GEMINI_BASE_URL"),
            Some(&"https://example.com".to_string())
        );
        assert_eq!(map.get("GEMINI_API_KEY"), Some(&"sk-test123".to_string()));
        assert_eq!(
            map.get("GEMINI_MODEL"),
            Some(&"gemini-3.5-flash".to_string())
        );
    }

    #[test]
    fn test_parse_env_file_strict_missing_equals() {
        // 测试严格模式下检测缺少 = 的行
        let content = "GOOGLE_GEMINI_BASE_URL=https://example.com
INVALID_LINE_WITHOUT_EQUALS
GEMINI_API_KEY=sk-test123";

        let result = parse_env_file_strict(content);
        assert!(result.is_err());

        let err = result.unwrap_err();
        let err_msg = format!("{err:?}");
        assert!(err_msg.contains("第 2 行") || err_msg.contains("line 2"));
        assert!(err_msg.contains("INVALID_LINE_WITHOUT_EQUALS"));
    }

    #[test]
    fn test_parse_env_file_strict_empty_key() {
        // 测试严格模式下检测空 key
        let content = "GOOGLE_GEMINI_BASE_URL=https://example.com
=value_without_key
GEMINI_API_KEY=sk-test123";

        let result = parse_env_file_strict(content);
        assert!(result.is_err());

        let err = result.unwrap_err();
        let err_msg = format!("{err:?}");
        assert!(err_msg.contains("第 2 行") || err_msg.contains("line 2"));
        assert!(err_msg.contains("empty") || err_msg.contains("空"));
    }

    #[test]
    fn test_parse_env_file_strict_invalid_key_characters() {
        // 测试严格模式下检测无效字符（如空格、特殊符号）
        let content = "GOOGLE_GEMINI_BASE_URL=https://example.com
INVALID KEY WITH SPACES=value
GEMINI_API_KEY=sk-test123";

        let result = parse_env_file_strict(content);
        assert!(result.is_err());

        let err = result.unwrap_err();
        let err_msg = format!("{err:?}");
        assert!(err_msg.contains("第 2 行") || err_msg.contains("line 2"));
        assert!(err_msg.contains("INVALID KEY WITH SPACES"));
    }

    #[test]
    fn test_parse_env_file_lax_vs_strict() {
        // 测试宽松模式和严格模式的差异
        let content = "VALID_KEY=value
INVALID LINE
KEY_WITH-DASH=value";

        // 宽松模式：跳过无效行，继续解析
        let lax_result = parse_env_file(content);
        assert_eq!(lax_result.len(), 1); // 只有 VALID_KEY
        assert_eq!(lax_result.get("VALID_KEY"), Some(&"value".to_string()));

        // 严格模式：遇到无效行立即返回错误
        let strict_result = parse_env_file_strict(content);
        assert!(strict_result.is_err());
    }

    #[test]
    fn test_packycode_settings_structure() {
        // 验证 Packycode settings.json 的结构正确
        let settings_content = serde_json::json!({
            "security": {
                "auth": {
                    "selectedType": "gemini-api-key"
                }
            }
        });

        assert_eq!(
            settings_content["security"]["auth"]["selectedType"],
            "gemini-api-key"
        );
    }

    #[test]
    fn test_packycode_settings_merge() {
        // 测试合并逻辑：应该保留其他字段
        let mut existing_settings = serde_json::json!({
            "otherField": "should-be-kept",
            "security": {
                "otherSetting": "also-kept",
                "auth": {
                    "otherAuth": "preserved"
                }
            }
        });

        // 模拟更新 selectedType
        if let Some(obj) = existing_settings.as_object_mut() {
            let security = obj
                .entry("security")
                .or_insert_with(|| serde_json::json!({}));

            if let Some(security_obj) = security.as_object_mut() {
                let auth = security_obj
                    .entry("auth")
                    .or_insert_with(|| serde_json::json!({}));

                if let Some(auth_obj) = auth.as_object_mut() {
                    auth_obj.insert(
                        "selectedType".to_string(),
                        Value::String("gemini-api-key".to_string()),
                    );
                }
            }
        }

        // 验证所有字段都被保留
        assert_eq!(existing_settings["otherField"], "should-be-kept");
        assert_eq!(existing_settings["security"]["otherSetting"], "also-kept");
        assert_eq!(
            existing_settings["security"]["auth"]["otherAuth"],
            "preserved"
        );
        assert_eq!(
            existing_settings["security"]["auth"]["selectedType"],
            "gemini-api-key"
        );
    }

    #[test]
    fn test_google_oauth_settings_structure() {
        // 验证 Google OAuth settings.json 的结构正确
        let settings_content = serde_json::json!({
            "security": {
                "auth": {
                    "selectedType": "oauth-personal"
                }
            }
        });

        assert_eq!(
            settings_content["security"]["auth"]["selectedType"],
            "oauth-personal"
        );
    }

    #[test]
    fn test_validate_empty_env_for_oauth() {
        // 测试空 env（Google 官方 OAuth）可以通过基本验证
        let settings = serde_json::json!({
            "env": {}
        });

        assert!(validate_gemini_settings(&settings).is_ok());
        // 严格验证也应该通过（空 env 表示 OAuth）
        assert!(validate_gemini_settings_strict(&settings).is_ok());
    }

    #[test]
    fn test_validate_env_with_api_key() {
        // 测试有 API Key 的配置可以通过验证
        let settings = serde_json::json!({
            "env": {
                "GEMINI_API_KEY": "sk-test123",
                "GEMINI_MODEL": "gemini-3.5-flash"
            }
        });

        assert!(validate_gemini_settings(&settings).is_ok());
        assert!(validate_gemini_settings_strict(&settings).is_ok());
    }

    #[test]
    fn test_validate_env_without_api_key_relaxed() {
        // 测试缺少 API Key 的非空配置在基本验证中可以通过（用户稍后填写）
        let settings = serde_json::json!({
            "env": {
                "GEMINI_MODEL": "gemini-3.5-flash"
            }
        });

        // 基本验证应该通过（允许稍后填写 API Key）
        assert!(validate_gemini_settings(&settings).is_ok());
        // 严格验证应该失败（切换时要求完整配置）
        assert!(validate_gemini_settings_strict(&settings).is_err());
    }

    #[test]
    fn test_validate_invalid_env_type() {
        // 测试 env 不是对象时会失败
        let settings = serde_json::json!({
            "env": "invalid_string"
        });

        assert!(validate_gemini_settings(&settings).is_err());
    }
}
