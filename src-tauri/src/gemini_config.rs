use crate::config::get_home_dir;
use crate::error::AppError;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Gemini config directory and where it came from (CFG-12).
///
/// cc-switch override → `$GEMINI_CLI_HOME/.gemini` (Gemini CLI's own home
/// override) → `~/.gemini`.
pub fn resolve_gemini_dir() -> (PathBuf, crate::config::ConfigDirSource) {
    crate::config::resolve_tool_dir(
        crate::settings::get_gemini_override_dir(),
        crate::config::tool_env_dir("GEMINI_CLI_HOME")
            .map(|home| ("GEMINI_CLI_HOME", home.join(".gemini"))),
        || get_home_dir().join(".gemini"),
    )
}

/// 获取 Gemini 配置目录路径（设置覆盖 → `GEMINI_CLI_HOME` → `~/.gemini`）
pub fn get_gemini_dir() -> PathBuf {
    resolve_gemini_dir().0
}

/// 获取 Gemini .env 文件路径
pub fn get_gemini_env_path() -> PathBuf {
    get_gemini_dir().join(".env")
}

/// 解析 .env 文件内容为键值对
///
/// 此函数宽松地解析 .env 文件，跳过无效行。
/// 对于需要严格验证的场景，请使用 `parse_env_file_strict`。
pub fn parse_env_file(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();

    for line in content.lines() {
        if let Some(entry) = parse_env_line(line) {
            map.insert(entry.key, entry.value);
        }
    }

    map
}

/// Quoting used for a value in the `.env` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnvQuote {
    None,
    Single,
    Double,
}

/// One `KEY=VALUE` assignment of a `.env` file (dotenv semantics, as read by
/// Gemini CLI): optional `export ` prefix, matching quotes stripped, `\"`/`\n`
/// escapes in double quotes, ` # comment` after unquoted values (CFG-13).
#[derive(Debug, Clone)]
struct EnvLine {
    key: String,
    value: String,
    export: bool,
    quote: EnvQuote,
}

fn is_env_key(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn parse_env_line(line: &str) -> Option<EnvLine> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (export, rest) = match line.strip_prefix("export ") {
        Some(rest) => (true, rest.trim_start()),
        None => (false, line),
    };
    let (key, raw) = rest.split_once('=')?;
    let key = key.trim();
    if !is_env_key(key) {
        return None;
    }
    let raw = raw.trim();
    let (value, quote) = if raw.len() >= 2 && raw.starts_with('"') && raw[1..].contains('"') {
        let mut out = String::new();
        let mut chars = raw[1..].chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some(other) => out.push(other),
                    None => out.push('\\'),
                },
                '"' => break,
                other => out.push(other),
            }
        }
        (out, EnvQuote::Double)
    } else if raw.len() >= 2 && raw.starts_with('\'') && raw[1..].contains('\'') {
        let end = raw[1..].find('\'').unwrap_or(raw.len() - 1) + 1;
        (raw[1..end].to_string(), EnvQuote::Single)
    } else {
        let value = match raw.find(" #") {
            Some(idx) => raw[..idx].trim_end(),
            None => raw,
        };
        (value.to_string(), EnvQuote::None)
    };
    Some(EnvLine {
        key: key.to_string(),
        value,
        export,
        quote,
    })
}

fn env_value_needs_quotes(value: &str) -> bool {
    value.is_empty()
        || value
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '#' | '"' | '\'' | '\\' | '$' | '`'))
}

fn render_env_assignment(key: &str, value: &str, export: bool, quote: EnvQuote) -> String {
    let quote = match quote {
        EnvQuote::Single if !value.contains('\'') && !value.contains('\n') => EnvQuote::Single,
        EnvQuote::None if !env_value_needs_quotes(value) => EnvQuote::None,
        EnvQuote::None if value.is_empty() => EnvQuote::None,
        _ => EnvQuote::Double,
    };
    let rendered = match quote {
        EnvQuote::None => value.to_string(),
        EnvQuote::Single => format!("'{value}'"),
        EnvQuote::Double => {
            let escaped = value
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n")
                .replace('\r', "\\r");
            format!("\"{escaped}\"")
        }
    };
    let prefix = if export { "export " } else { "" };
    format!("{prefix}{key}={rendered}")
}

/// Render `map` as a `.env` file, editing `existing` in place: comments,
/// blank lines, key order, `export` prefixes and quoting style are kept;
/// unchanged assignments stay byte-identical, removed keys are dropped and
/// new keys are appended (sorted). The result ends with a newline and uses
/// the existing file's line ending (CFG-13).
pub fn render_env_file(existing: Option<&str>, map: &HashMap<String, String>) -> String {
    let existing = existing.unwrap_or("");
    let eol = if existing.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = String::with_capacity(existing.len() + 64);
    let mut seen = std::collections::HashSet::new();

    for line in existing.lines() {
        match parse_env_line(line) {
            Some(entry) => {
                if seen.contains(&entry.key) {
                    // duplicate assignment: the first one is rewritten, drop the rest
                    continue;
                }
                let Some(new_value) = map.get(&entry.key) else {
                    continue;
                };
                seen.insert(entry.key.clone());
                if *new_value == entry.value {
                    out.push_str(line);
                } else {
                    out.push_str(&render_env_assignment(
                        &entry.key,
                        new_value,
                        entry.export,
                        entry.quote,
                    ));
                }
            }
            None => out.push_str(line),
        }
        out.push_str(eol);
    }

    let mut new_keys: Vec<_> = map.keys().filter(|k| !seen.contains(*k)).collect();
    new_keys.sort();
    for key in new_keys {
        out.push_str(&render_env_assignment(
            key,
            &map[key],
            false,
            EnvQuote::None,
        ));
        out.push_str(eol);
    }
    out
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
#[cfg(test)]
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

/// 将键值对序列化为新的 .env 文件（键排序、以换行结尾）
#[cfg(test)]
pub fn serialize_env_file(map: &HashMap<String, String>) -> String {
    render_env_file(None, map)
}

/// 读取 Gemini .env 文件
pub fn read_gemini_env() -> Result<HashMap<String, String>, AppError> {
    let path = get_gemini_env_path();

    if !path.exists() {
        return Ok(HashMap::new());
    }

    let content = crate::adapters::live_file::read_text_lenient(&path)?
        .map(|live| live.text)
        .unwrap_or_default();

    Ok(parse_env_file(&content))
}

/// 从 .env 原文中按「键名 + 值」双匹配删除若干行，其余内容逐字保留
///
/// 不走 `parse_env_file` → `serialize_env_file` 的往返：那对函数会丢掉注释、空行、
/// 无法识别的行和重复定义，并按键名重排整个文件。全量投影时这无所谓（本来就要重写
/// 整份），但用来做**定向**清理就等于顺手把用户手写的东西一起删了。
///
/// 按值匹配而非按键名：只清掉扩散出去的那一份，用户自己写的同名不同值的行保留。
/// 同一个键有重复定义时也只删命中的那条，被它遮住的上一条会重新生效——这正是想要的
/// 结果，因为遮住它的恰恰是泄漏值。
///
/// 匹配走与读取端相同的 dotenv 解析（`parse_env_line`）：`export ` 前缀、引号和
/// 未加引号值后的 ` # 注释` 都不影响命中——写入端会保留/添加这些写法，按原始文本
/// 比较会漏删泄漏值。未命中的行逐字保留。
///
/// 返回 `None` 表示没有任何一行命中，调用方据此跳过写盘。
pub fn remove_env_entries_preserving_layout(
    content: &str,
    doomed: &HashMap<String, String>,
) -> Option<String> {
    let mut removed = false;
    let mut kept: Vec<&str> = Vec::new();

    for line in content.split('\n') {
        let hit = parse_env_line(line).is_some_and(|entry| {
            doomed
                .get(&entry.key)
                .is_some_and(|doomed_value| *doomed_value == entry.value)
        });

        if hit {
            removed = true;
        } else {
            kept.push(line);
        }
    }

    removed.then(|| kept.join("\n"))
}

/// 对已解码的 live `.env` 做定向删除，并按原文件的 BOM / 换行风格还原
fn remove_env_entries_from_live(
    live: &crate::adapters::live_file::LiveText,
    doomed: &HashMap<String, String>,
) -> Option<String> {
    remove_env_entries_preserving_layout(&live.text, doomed).map(|text| live.style.apply(&text))
}

/// 从 `~/.gemini/.env` 中定向删除「键=值」完全匹配的行，返回是否真的改了文件
///
/// 读取走 `read_text_lenient`（BOM、UTF-16 都能读），写回时保留原文件风格。
pub fn remove_gemini_env_entries(doomed: &HashMap<String, String>) -> Result<bool, AppError> {
    let path = get_gemini_env_path();
    let Some(live) = crate::adapters::live_file::read_text_lenient(&path)? else {
        return Ok(false);
    };
    match remove_env_entries_from_live(&live, doomed) {
        Some(cleaned) => {
            write_gemini_env_text_atomic(&cleaned)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// 写入 Gemini .env 文件（原子操作）
///
/// 在原文件上逐行编辑（保留注释、顺序、引号风格），内容未变化时不写；
/// 写入前备份旧文件，文件权限为 0600。只有目录由 cc-switch 新建时才收紧
/// 目录权限为 0700，不再修改用户已有的 `~/.gemini` 目录（CFG-13）。
pub fn write_gemini_env_atomic(map: &HashMap<String, String>) -> Result<(), AppError> {
    let path = get_gemini_env_path();
    let existing = crate::adapters::live_file::read_text_lenient(&path)?;
    let content = render_env_file(existing.as_ref().map(|live| live.text.as_str()), map);
    let content = match &existing {
        Some(live) => live.style.apply(&content),
        None => content,
    };
    write_gemini_env_text_atomic(&content)
}

/// 写入 Gemini .env 文件（原子操作，内容逐字落盘）
///
/// 与 `write_gemini_env_atomic` 共用目录/文件权限处理与备份，区别只在于内容不经
/// `render_env_file` 重新渲染——供保序的定向删除使用。内容未变化时不写盘。
pub fn write_gemini_env_text_atomic(content: &str) -> Result<(), AppError> {
    let path = get_gemini_env_path();

    // 确保目录存在
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;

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
    }

    crate::adapters::live_file::write_live_text(
        &path,
        content,
        crate::adapters::live_file::WriteOptions::backup("gemini").secret(),
    )?;

    // 设置文件权限为 600（仅所有者可读写）
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&path)
            .map_err(|e| AppError::io(&path, e))?
            .permissions();
        if perms.mode() & 0o777 != 0o600 {
            perms.set_mode(0o600);
            fs::set_permissions(&path, perms).map_err(|e| AppError::io(&path, e))?;
        }
    }

    Ok(())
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

/// 读取 Gemini `settings.json` 为 JSON 对象
///
/// - 文件不存在或内容为空：返回 `{}`；
/// - Gemini CLI 允许 `//` 注释（strip-json-comments），严格 JSON 解析失败时回退到 JSON5；
/// - 仍无法解析或顶层不是对象：返回错误，**绝不**以 `{}` 代替用户文件，
///   避免切换供应商时清空 mcpServers、主题等用户设置。
pub fn read_gemini_settings_value(path: &Path) -> Result<Value, AppError> {
    if !path.exists() {
        return Ok(serde_json::json!({}));
    }
    let raw = fs::read_to_string(path).map_err(|e| AppError::io(path, e))?;
    let content = raw.trim_start_matches('\u{feff}');
    if content.trim().is_empty() {
        return Ok(serde_json::json!({}));
    }

    let value = match serde_json::from_str::<Value>(content) {
        Ok(v) => v,
        Err(strict_err) => match json_five::from_str::<Value>(content) {
            Ok(v) => {
                log::warn!(
                    "Gemini settings.json 不是严格 JSON（可能含注释），已按 JSON5 解析: {}",
                    path.display()
                );
                v
            }
            Err(_) => {
                return Err(AppError::localized(
                    "gemini.settings.unparsable",
                    format!(
                        "无法解析 Gemini 配置文件 {}: {strict_err}。请修复该文件后重试，文件未被修改。",
                        path.display()
                    ),
                    format!(
                        "Failed to parse Gemini settings file {}: {strict_err}. Fix the file and retry; it was not modified.",
                        path.display()
                    ),
                ));
            }
        },
    };

    if !value.is_object() {
        return Err(AppError::localized(
            "gemini.settings.not_object",
            format!(
                "Gemini 配置文件 {} 的顶层必须是 JSON 对象，文件未被修改。",
                path.display()
            ),
            format!(
                "Gemini settings file {} must contain a JSON object at the top level; it was not modified.",
                path.display()
            ),
        ));
    }
    Ok(value)
}

/// 更新 Gemini 目录 settings.json 中的 security.auth.selectedType 字段
///
/// 此函数会：
/// 1. 读取现有的 settings.json（如果存在；无法解析时返回错误且不修改文件）
/// 2. 只更新 `security.auth.selectedType` 字段，保留其他所有字段
/// 3. 备份旧文件后原子性写入（值未变化时不写入）
///
/// # 参数
/// - `selected_type`: 要设置的 selectedType 值（如 "gemini-api-key" 或 "oauth-personal"）
fn update_selected_type(selected_type: &str) -> Result<(), AppError> {
    update_selected_type_at(&get_gemini_settings_path(), selected_type, true)
}

fn update_selected_type_at(
    settings_path: &Path,
    selected_type: &str,
    backup: bool,
) -> Result<(), AppError> {
    let mut settings_content = read_gemini_settings_value(settings_path)?;

    let current = settings_content
        .pointer("/security/auth/selectedType")
        .and_then(|v| v.as_str());
    if settings_path.exists() && current == Some(selected_type) {
        return Ok(());
    }

    // 只更新 security.auth.selectedType 字段
    if let Some(obj) = settings_content.as_object_mut() {
        let security = obj
            .entry("security")
            .or_insert_with(|| serde_json::json!({}));
        if !security.is_object() {
            *security = serde_json::json!({});
        }

        if let Some(security_obj) = security.as_object_mut() {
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
    }

    // Gemini CLI allows comments in settings.json: patch the document in
    // place instead of re-serialising it (comments and key order survive).
    let opts = if backup {
        crate::adapters::live_file::WriteOptions::backup("gemini")
    } else {
        crate::adapters::live_file::WriteOptions::default()
    };
    crate::adapters::live_file::write_json_preserving(settings_path, &settings_content, opts)?;

    Ok(())
}

/// 为 Packycode Gemini 供应商写入 settings.json
///
/// 设置 `~/.gemini/settings.json` 中的：
/// ```json
/// {
///   "security": {
///     "auth": {
///       "selectedType": "gemini-api-key"
///     }
///   }
/// }
/// ```
///
/// 保留文件中的其他所有字段。
pub fn write_packycode_settings() -> Result<(), AppError> {
    update_selected_type("gemini-api-key")
}

/// 为 Google 官方 Gemini 供应商写入 settings.json（OAuth 模式）
///
/// 设置 `~/.gemini/settings.json` 中的：
/// ```json
/// {
///   "security": {
///     "auth": {
///       "selectedType": "oauth-personal"
///     }
///   }
/// }
/// ```
///
/// 保留文件中的其他所有字段。
pub fn write_google_oauth_settings() -> Result<(), AppError> {
    update_selected_type("oauth-personal")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_gemini_settings_value_rejects_unparsable_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{").unwrap();

        let err = read_gemini_settings_value(&path).unwrap_err();
        assert!(err.to_string().contains("settings.json"), "{err}");
    }

    #[test]
    fn read_gemini_settings_value_accepts_comments_and_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(
            read_gemini_settings_value(&path).unwrap(),
            serde_json::json!({})
        );

        fs::write(&path, "// comment\n{ \"mcpServers\": { \"a\": {} } }").unwrap();
        let value = read_gemini_settings_value(&path).unwrap();
        assert!(value.get("mcpServers").is_some());

        fs::write(&path, "[1, 2]").unwrap();
        assert!(read_gemini_settings_value(&path).is_err());
    }

    #[test]
    fn update_selected_type_keeps_unparsable_file_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{ not json").unwrap();

        assert!(update_selected_type_at(&path, "gemini-api-key", false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ not json");
    }

    #[test]
    fn update_selected_type_preserves_other_keys_and_skips_noop_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            "// keep\n{ \"mcpServers\": { \"x\": { \"command\": \"x\" } }, \"theme\": \"dark\" }",
        )
        .unwrap();

        update_selected_type_at(&path, "gemini-api-key", false).unwrap();
        let written = fs::read_to_string(&path).unwrap();
        // the JSONC comment survives the in-place edit
        assert!(written.starts_with("// keep\n"), "{written}");
        let value: Value = json_five::from_str(&written).unwrap();
        assert_eq!(value["theme"], "dark");
        assert_eq!(value["mcpServers"]["x"]["command"], "x");
        assert_eq!(value["security"]["auth"]["selectedType"], "gemini-api-key");

        // 值未变化时不重写文件
        let before = fs::read_to_string(&path).unwrap();
        let commented = format!("// user note\n{before}");
        fs::write(&path, &commented).unwrap();
        update_selected_type_at(&path, "gemini-api-key", false).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), commented);
    }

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
    fn remove_env_entries_matches_through_dotenv_parsing() {
        let mut doomed = HashMap::new();
        doomed.insert("GEMINI_API_KEY".to_string(), "abc".to_string());
        let content = "# keep me\nGEMINI_API_KEY=\"abc\"\nexport GEMINI_API_KEY=abc\nGEMINI_API_KEY=abc # note\nGEMINI_API_KEY='abc'\nGEMINI_API_KEY=other\n  export   OTHER=\"abc\"  \n";
        let out = remove_env_entries_preserving_layout(content, &doomed).expect("hits");
        assert_eq!(
            out,
            "# keep me\nGEMINI_API_KEY=other\n  export   OTHER=\"abc\"  \n"
        );
        // nothing doomed -> no rewrite
        let mut miss = HashMap::new();
        miss.insert("GEMINI_API_KEY".to_string(), "zzz".to_string());
        assert!(remove_env_entries_preserving_layout(content, &miss).is_none());
    }

    #[test]
    fn remove_env_entries_handles_bom_crlf_and_utf16_files() {
        use crate::adapters::live_file::decode_text;
        let mut doomed = HashMap::new();
        doomed.insert("GEMINI_API_KEY".to_string(), "abc".to_string());
        let path = std::path::Path::new(".env");

        // UTF-8 BOM + CRLF: the leaked key is the first line.
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(b"GEMINI_API_KEY=\"abc\"\r\nGEMINI_MODEL=pro\r\n");
        let live = decode_text(&bytes, path);
        let out = remove_env_entries_from_live(&live, &doomed).expect("BOM line matched");
        assert_eq!(out, "\u{FEFF}GEMINI_MODEL=pro\r\n");

        // UTF-16 LE with BOM is decoded instead of failing to read.
        let text = "export GEMINI_API_KEY=abc\nKEEP=1\n";
        let mut utf16 = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        let live = decode_text(&utf16, path);
        let out = remove_env_entries_from_live(&live, &doomed).expect("UTF-16 line matched");
        assert_eq!(out.trim_start_matches('\u{FEFF}'), "KEEP=1\n");
    }

    #[test]
    fn parse_env_file_follows_dotenv_quoting() {
        let content = "export GEMINI_API_KEY=\"abc\"\nGEMINI_MODEL='gemini-pro' \nURL=https://x # note\nESC=\"a\\\"b\"\n";
        let map = parse_env_file(content);
        assert_eq!(map["GEMINI_API_KEY"], "abc");
        assert_eq!(map["GEMINI_MODEL"], "gemini-pro");
        assert_eq!(map["URL"], "https://x");
        assert_eq!(map["ESC"], "a\"b");
    }

    #[test]
    fn render_env_file_edits_in_place() {
        let existing = "# my gemini env\r\nexport GEMINI_API_KEY=\"old\"\r\n\r\n# model\r\nGEMINI_MODEL=gemini-pro\r\nSTALE=1\r\n";
        let mut map = HashMap::new();
        map.insert("GEMINI_API_KEY".to_string(), "new key".to_string());
        map.insert("GEMINI_MODEL".to_string(), "gemini-pro".to_string());
        map.insert(
            "GOOGLE_GEMINI_BASE_URL".to_string(),
            "https://g".to_string(),
        );
        let out = render_env_file(Some(existing), &map);
        assert_eq!(
            out,
            "# my gemini env\r\nexport GEMINI_API_KEY=\"new key\"\r\n\r\n# model\r\nGEMINI_MODEL=gemini-pro\r\nGOOGLE_GEMINI_BASE_URL=https://g\r\n"
        );
        // re-parsing gives back exactly the map
        assert_eq!(parse_env_file(&out), map);
        // unchanged map -> identical text
        assert_eq!(render_env_file(Some(&out), &map), out);
        // new file: sorted, trailing newline
        assert_eq!(
            render_env_file(None, &map),
            "GEMINI_API_KEY=\"new key\"\nGEMINI_MODEL=gemini-pro\nGOOGLE_GEMINI_BASE_URL=https://g\n"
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
