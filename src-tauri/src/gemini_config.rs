use crate::config::{atomic_write_private, get_home_dir};
use crate::error::AppError;
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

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

/// 单行 .env 解析失败的原因（严格模式据此生成本地化错误）
#[derive(Debug, PartialEq, Eq)]
enum EnvLineError {
    MissingEquals,
    EmptyKey,
    InvalidKey(String),
}

/// 按 dotenv 语义解析 .env 中的一行
///
/// 空行与 `#` 注释行返回 `None`。规则：
/// - 去掉行首空白与行尾 `\r`，允许可选的 `export ` 前缀；
/// - 以第一个 `=` 分隔，key 只能包含字母、数字和下划线；
/// - 单引号值按字面取到下一个单引号；双引号值取到下一个未转义的双引号，
///   并还原 `\n`、`\r`、`\"`、`\\`；
/// - 未加引号的值在第一个“前面是空白的 `#`”处截断（行内注释），因此 `abc#def` 保持不变。
fn parse_env_line(line: &str) -> Option<Result<(String, String), EnvLineError>> {
    let line = line.strip_suffix('\r').unwrap_or(line).trim_start();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }

    let line = strip_export_prefix(line);
    let Some((key, raw_value)) = line.split_once('=') else {
        return Some(Err(EnvLineError::MissingEquals));
    };

    let key = key.trim();
    if key.is_empty() {
        return Some(Err(EnvLineError::EmptyKey));
    }
    if !key.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Some(Err(EnvLineError::InvalidKey(key.to_string())));
    }

    Some(Ok((key.to_string(), parse_env_value(raw_value))))
}

fn strip_export_prefix(line: &str) -> &str {
    if let Some(rest) = line.strip_prefix("export") {
        if rest.starts_with(char::is_whitespace) {
            let rest = rest.trim_start();
            // `export = value` 中的 export 是变量名本身
            if !rest.starts_with('=') {
                return rest;
            }
        }
    }
    line
}

fn parse_env_value(raw: &str) -> String {
    let trimmed = raw.trim_start();
    if let Some(rest) = trimmed.strip_prefix('\'') {
        if let Some(end) = rest.find('\'') {
            return rest[..end].to_string();
        }
    } else if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some(value) = parse_double_quoted(rest) {
            return value;
        }
    }

    // 未加引号（或引号未闭合）：按字面处理并去掉行内注释
    strip_inline_comment(raw).trim().to_string()
}

/// 解析双引号值（`rest` 不含开头的引号）；引号未闭合时返回 `None`
fn parse_double_quoted(rest: &str) -> Option<String> {
    let mut value = String::with_capacity(rest.len());
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(value),
            '\\' => match chars.next() {
                Some('n') => value.push('\n'),
                Some('r') => value.push('\r'),
                Some(escaped @ ('"' | '\\')) => value.push(escaped),
                Some(other) => {
                    value.push('\\');
                    value.push(other);
                }
                None => return None,
            },
            other => value.push(other),
        }
    }
    None
}

/// 在第一个前面是空白的 `#` 处截断
fn strip_inline_comment(raw: &str) -> &str {
    let mut prev_is_whitespace = false;
    for (idx, c) in raw.char_indices() {
        if c == '#' && prev_is_whitespace {
            return &raw[..idx];
        }
        prev_is_whitespace = c.is_whitespace();
    }
    raw
}

/// 解析 .env 文件内容为键值对
///
/// 此函数宽松地解析 .env 文件（dotenv 语义，见 `parse_env_line`），跳过无效行。
/// 对于需要严格验证的场景，请使用 `parse_env_file_strict`。
pub fn parse_env_file(content: &str) -> HashMap<String, String> {
    content
        .lines()
        .filter_map(parse_env_line)
        .filter_map(Result::ok)
        .collect()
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

    for (line_num, raw_line) in content.lines().enumerate() {
        let line_number = line_num + 1; // 行号从 1 开始

        let Some(parsed) = parse_env_line(raw_line) else {
            continue;
        };
        let line = raw_line.trim();

        match parsed {
            Ok((key, value)) => {
                map.insert(key, value);
            }
            Err(EnvLineError::MissingEquals) => {
                return Err(AppError::localized(
                    "gemini.env.parse_error.no_equals",
                    format!("Gemini .env 文件格式错误（第 {line_number} 行）：缺少 '=' 分隔符\n行内容: {line}"),
                    format!("Invalid Gemini .env format (line {line_number}): missing '=' separator\nLine: {line}"),
                ));
            }
            Err(EnvLineError::EmptyKey) => {
                return Err(AppError::localized(
                    "gemini.env.parse_error.empty_key",
                    format!("Gemini .env 文件格式错误（第 {line_number} 行）：环境变量名不能为空\n行内容: {line}"),
                    format!("Invalid Gemini .env format (line {line_number}): variable name cannot be empty\nLine: {line}"),
                ));
            }
            Err(EnvLineError::InvalidKey(key)) => {
                return Err(AppError::localized(
                    "gemini.env.parse_error.invalid_key",
                    format!("Gemini .env 文件格式错误（第 {line_number} 行）：环境变量名只能包含字母、数字和下划线\n变量名: {key}"),
                    format!("Invalid Gemini .env format (line {line_number}): variable name can only contain letters, numbers, and underscores\nVariable: {key}"),
                ));
            }
        }
    }

    Ok(map)
}

/// 按需为 .env 值加引号，保证 `parse_env_file` 读回原值
///
/// 普通值（API Key、不含空格/`#` 的 URL 等）保持不加引号。Gemini CLI 用 Node dotenv
/// 读取 .env：单引号内按字面读取，双引号内只展开 `\n`/`\r`，所以能用单引号时
/// 优先用单引号；值本身含单引号或换行时才用带转义的双引号。
fn format_env_value(value: &str) -> Cow<'_, str> {
    let needs_quotes = !value.is_empty()
        && (value.starts_with(char::is_whitespace)
            || value.ends_with(char::is_whitespace)
            || value.contains(['#', '\'', '"', '\\', '\n', '\r']));
    if !needs_quotes {
        return Cow::Borrowed(value);
    }

    if !value.contains(['\'', '\n', '\r']) {
        return Cow::Owned(format!("'{value}'"));
    }

    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for c in value.chars() {
        match c {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    Cow::Owned(quoted)
}

/// 将键值对序列化为 .env 格式
pub fn serialize_env_file(map: &HashMap<String, String>) -> String {
    let mut lines = Vec::new();

    // 按键排序以保证输出稳定
    let mut keys: Vec<_> = map.keys().collect();
    keys.sort();

    for key in keys {
        if let Some(value) = map.get(key) {
            lines.push(format!("{key}={}", format_env_value(value)));
        }
    }

    lines.join("\n")
}

/// 读取 Gemini .env 文件
pub fn read_gemini_env() -> Result<HashMap<String, String>, AppError> {
    let path = get_gemini_env_path();

    if !path.exists() {
        return Ok(HashMap::new());
    }

    let content = fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?;

    Ok(parse_env_file(&content))
}

/// 写入 Gemini .env 文件（原子操作）
pub fn write_gemini_env_atomic(map: &HashMap<String, String>) -> Result<(), AppError> {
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

    // 文件自创建起即为 600（仅所有者可读写）
    let content = serialize_env_file(map);
    atomic_write_private(&path, content.as_bytes())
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

/// 宽松读取 Gemini settings.json 为 JSON 对象（文件不存在时返回空对象）
///
/// 解析规则见 [`parse_gemini_settings`]：严格 JSON → JSON5（先备份原文件）→ 报错。
/// 所有准备重写 settings.json 的调用方都应通过它读取，而不是严格解析后回退为 `{}`。
pub(crate) fn read_gemini_settings_object(path: &Path) -> Result<Map<String, Value>, AppError> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let content = fs::read_to_string(path).map_err(|e| AppError::io(path, e))?;
    parse_gemini_settings(path, &content)
}

/// 解析用户的 Gemini settings.json，绝不在解析失败时把整个文件当作 `{}` 覆盖
///
/// 解析规则见 [`parse_gemini_settings_lenient`]。按 JSON5 解析时先把原文件
/// 复制为 `settings.json.bak-<时间戳>`，因为重写后注释会丢失。
/// 无法解析、或根节点不是对象时返回错误，调用方不得写入。
fn parse_gemini_settings(path: &Path, content: &str) -> Result<Map<String, Value>, AppError> {
    let (map, was_json5) = parse_gemini_settings_lenient(path, content)?;
    if was_json5 {
        let backup = backup_gemini_settings(path)?;
        log::warn!(
            "Gemini settings.json 不是严格 JSON，已按 JSON5 解析；重写后注释将丢失，原文件已备份到 {}",
            backup.display()
        );
    }
    Ok(map)
}

/// 宽松解析 Gemini settings.json 内容，不产生任何副作用（不备份、不写入）
///
/// Gemini CLI 加载 settings.json 时会剥离注释，因此先按严格 JSON 解析，
/// 失败后回退到 JSON5（容忍注释与尾逗号）；空白内容视为空对象。
/// 返回的 bool 表示是否按 JSON5 解析：准备重写文件的调用方应先用
/// [`backup_gemini_settings`] 备份原文件。无法解析或根节点不是对象时返回错误。
pub(crate) fn parse_gemini_settings_lenient(
    path: &Path,
    content: &str,
) -> Result<(Map<String, Value>, bool), AppError> {
    if content.trim().is_empty() {
        return Ok((Map::new(), false));
    }

    let (value, was_json5) = match serde_json::from_str::<Value>(content) {
        Ok(value) => (value, false),
        Err(json_err) => match json5::from_str::<Value>(content) {
            Ok(value) => {
                log::debug!("Gemini settings.json 不是严格 JSON（{json_err}），按 JSON5 解析");
                (value, true)
            }
            Err(json5_err) => {
                return Err(invalid_gemini_settings(path, &json5_err.to_string()));
            }
        },
    };

    match value {
        Value::Object(map) => Ok((map, was_json5)),
        _ => Err(invalid_gemini_settings(path, "root is not a JSON object")),
    }
}

fn invalid_gemini_settings(path: &Path, detail: &str) -> AppError {
    AppError::localized(
        "gemini.settings.invalid",
        format!(
            "Gemini settings.json 无法解析或根节点不是 JSON 对象，已跳过写入以免覆盖你的配置：{}\n{detail}",
            path.display()
        ),
        format!(
            "Gemini settings.json is not a valid JSON object; it was left untouched to avoid overwriting your settings: {}\n{detail}",
            path.display()
        ),
    )
}

/// 将原始 settings.json 复制到同目录的 `settings.json.bak-<YYYYmmddHHMMSS>`（冲突时追加 `-N`）
pub(crate) fn backup_gemini_settings(path: &Path) -> Result<PathBuf, AppError> {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "settings.json".to_string());
    let base = format!(
        "{file_name}.bak-{}",
        chrono::Local::now().format("%Y%m%d%H%M%S")
    );

    let mut backup = path.with_file_name(&base);
    let mut counter = 1;
    while backup.exists() {
        backup = path.with_file_name(format!("{base}-{counter}"));
        counter += 1;
    }

    fs::copy(path, &backup).map_err(|e| AppError::io(&backup, e))?;
    Ok(backup)
}

/// 更新 Gemini 目录 settings.json 中的 security.auth.selectedType 字段
///
/// 此函数会：
/// 1. 读取现有的 settings.json（如果存在；无法解析时报错且不写入）
/// 2. 只更新 `security.auth.selectedType` 字段，保留其他所有字段及其顺序
/// 3. 原子性写入文件
///
/// # 参数
/// - `selected_type`: 要设置的 selectedType 值（如 "gemini-api-key" 或 "oauth-personal"）
fn update_selected_type(selected_type: &str) -> Result<(), AppError> {
    let settings_path = get_gemini_settings_path();

    let mut settings = read_gemini_settings_object(&settings_path)?;

    // 只更新 security.auth.selectedType 字段
    let security = settings
        .entry("security")
        .or_insert_with(|| serde_json::json!({}));

    if let Some(security_obj) = security.as_object_mut() {
        let auth = security_obj
            .entry("auth")
            .or_insert_with(|| serde_json::json!({}));

        if let Some(auth_obj) = auth.as_object_mut() {
            auth_obj.insert(
                "selectedType".to_string(),
                Value::String(selected_type.to_string()),
            );
        }
    }

    // 保持用户原有的键顺序（serde_json 启用了 preserve_order），不做字母排序
    let json = serde_json::to_string_pretty(&Value::Object(settings))
        .map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::write_text_file(&settings_path, &json)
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

    #[cfg(unix)]
    #[test]
    #[serial_test::serial]
    fn write_gemini_env_atomic_creates_owner_only_env_file() {
        use std::os::unix::fs::PermissionsExt;

        struct RestoreTestHome(Option<std::ffi::OsString>);
        impl Drop for RestoreTestHome {
            fn drop(&mut self) {
                match self.0.take() {
                    Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                    None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
                }
            }
        }

        let temp = tempfile::tempdir().expect("tempdir");
        let _restore = RestoreTestHome(std::env::var_os("CC_SWITCH_TEST_HOME"));
        std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());

        let env_path = get_gemini_env_path();
        assert_eq!(env_path, temp.path().join(".gemini").join(".env"));

        let mut map = HashMap::new();
        map.insert("GEMINI_API_KEY".to_string(), "k".to_string());
        write_gemini_env_atomic(&map).expect("write gemini env");

        let mode = fs::metadata(&env_path)
            .expect(".env metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(read_gemini_env().expect("read env"), map);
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

    /// 将 CC_SWITCH_TEST_HOME 指向临时目录，并从该目录重新加载（默认）设置
    struct GeminiTestHome {
        dir: tempfile::TempDir,
        original: Option<std::ffi::OsString>,
    }

    impl GeminiTestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let original = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            crate::settings::reload_settings().expect("reload settings");
            Self { dir, original }
        }

        fn settings_path(&self) -> PathBuf {
            let path = self.dir.path().join(".gemini").join("settings.json");
            assert_eq!(get_gemini_settings_path(), path);
            path
        }

        fn write_settings(&self, content: &str) -> PathBuf {
            let path = self.settings_path();
            fs::create_dir_all(path.parent().unwrap()).expect("create .gemini dir");
            fs::write(&path, content).expect("write settings.json");
            path
        }

        fn backups(&self) -> Vec<PathBuf> {
            let mut backups: Vec<PathBuf> = fs::read_dir(self.dir.path().join(".gemini"))
                .expect("read .gemini dir")
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with("settings.json.bak-"))
                })
                .collect();
            backups.sort();
            backups
        }
    }

    impl Drop for GeminiTestHome {
        fn drop(&mut self) {
            match self.original.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn object_keys(value: &Value) -> Vec<&str> {
        value
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect()
    }

    #[test]
    #[serial_test::serial]
    fn update_selected_type_creates_missing_settings_file() {
        let home = GeminiTestHome::new();
        let path = home.settings_path();

        write_packycode_settings().expect("write packycode settings");

        let written: Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read settings")).unwrap();
        assert_eq!(
            written,
            serde_json::json!({ "security": { "auth": { "selectedType": "gemini-api-key" } } })
        );
        assert!(home.backups().is_empty());
    }

    #[test]
    #[serial_test::serial]
    fn update_selected_type_treats_blank_file_as_empty_object() {
        let home = GeminiTestHome::new();
        let path = home.write_settings("  \n");

        write_google_oauth_settings().expect("write oauth settings");

        let written: Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read settings")).unwrap();
        assert_eq!(
            written["security"]["auth"]["selectedType"],
            "oauth-personal"
        );
        assert!(home.backups().is_empty());
    }

    #[test]
    #[serial_test::serial]
    fn update_selected_type_accepts_json5_and_backs_up_original() {
        let home = GeminiTestHome::new();
        let original = r#"// managed by me
{
  "theme": "x",
  /* servers */
  "mcpServers": { "srv": { "command": "npx", "args": ["-y", "pkg"] } },
  "retries": 3,
}
"#;
        let path = home.write_settings(original);

        write_packycode_settings().expect("json5 settings should be updated");

        let written: Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read settings")).unwrap();
        assert_eq!(written["theme"], "x");
        assert_eq!(
            written["mcpServers"],
            serde_json::json!({ "srv": { "command": "npx", "args": ["-y", "pkg"] } })
        );
        assert_eq!(written["retries"], serde_json::json!(3));
        assert_eq!(
            written["security"]["auth"]["selectedType"],
            "gemini-api-key"
        );
        assert_eq!(
            object_keys(&written),
            vec!["theme", "mcpServers", "retries", "security"]
        );

        let backups = home.backups();
        assert_eq!(backups.len(), 1, "expected exactly one backup: {backups:?}");
        assert_eq!(
            fs::read(&backups[0]).expect("read backup"),
            original.as_bytes()
        );
    }

    #[test]
    #[serial_test::serial]
    fn update_selected_type_rejects_unparseable_settings_without_writing() {
        // 最后两项只有 JSON5 能解析，但根节点不是对象：同样报错且不留备份
        for original in [
            "this is { not json",
            "[1]",
            "\"just a string\"",
            "[1,]",
            "// c\n42",
        ] {
            let home = GeminiTestHome::new();
            let path = home.write_settings(original);

            let err = write_packycode_settings().expect_err("invalid settings must error");
            assert!(
                matches!(
                    err,
                    AppError::Localized {
                        key: "gemini.settings.invalid",
                        ..
                    }
                ),
                "unexpected error for {original:?}: {err:?}"
            );
            assert!(err.to_string().contains("settings.json"));
            assert_eq!(fs::read(&path).expect("read settings"), original.as_bytes());
            assert!(home.backups().is_empty());
        }
    }

    #[test]
    #[serial_test::serial]
    fn update_selected_type_preserves_key_order() {
        let home = GeminiTestHome::new();
        let path = home.write_settings(
            r#"{
  "zeta": 1,
  "alpha": { "b": 1, "a": 2 },
  "security": { "other": true, "auth": { "z": 1, "selectedType": "old" } },
  "beta": []
}"#,
        );

        write_packycode_settings().expect("write packycode settings");

        let content = fs::read_to_string(&path).expect("read settings");
        let written: Value = serde_json::from_str(&content).unwrap();
        assert_eq!(
            object_keys(&written),
            vec!["zeta", "alpha", "security", "beta"]
        );
        assert_eq!(object_keys(&written["alpha"]), vec!["b", "a"]);
        assert_eq!(object_keys(&written["security"]), vec!["other", "auth"]);
        assert_eq!(
            object_keys(&written["security"]["auth"]),
            vec!["z", "selectedType"]
        );
        assert_eq!(
            written["security"]["auth"]["selectedType"],
            "gemini-api-key"
        );
        assert!(home.backups().is_empty());
    }

    #[test]
    #[serial_test::serial]
    fn backup_gemini_settings_never_overwrites_existing_backup() {
        let home = GeminiTestHome::new();
        let path = home.write_settings("{ // c\n}");

        let first = backup_gemini_settings(&path).expect("first backup");
        let second = backup_gemini_settings(&path).expect("second backup");

        assert_ne!(first, second);
        assert_eq!(home.backups().len(), 2);
        for backup in [first, second] {
            assert_eq!(fs::read(&backup).expect("read backup"), b"{ // c\n}");
        }
    }

    fn env_map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn parse_env_line_follows_dotenv_semantics() {
        let cases: &[(&str, Option<(&str, &str)>)] = &[
            ("", None),
            ("   ", None),
            ("\r", None),
            ("# comment", None),
            ("   # indented comment", None),
            ("KEY=value", Some(("KEY", "value"))),
            ("  KEY = value  ", Some(("KEY", "value"))),
            ("export GEMINI_API_KEY=abc", Some(("GEMINI_API_KEY", "abc"))),
            ("export\t KEY=v", Some(("KEY", "v"))),
            ("export=1", Some(("export", "1"))),
            ("export = 1", Some(("export", "1"))),
            ("exportKEY=1", Some(("exportKEY", "1"))),
            ("KEY=\"a b\"", Some(("KEY", "a b"))),
            ("KEY= \"a b\"  # c", Some(("KEY", "a b"))),
            ("KEY='a#b'", Some(("KEY", "a#b"))),
            ("KEY='lit \\n \"x\"' # c", Some(("KEY", "lit \\n \"x\""))),
            ("KEY=val # comment", Some(("KEY", "val"))),
            ("KEY=val\t# comment", Some(("KEY", "val"))),
            ("KEY=abc#def", Some(("KEY", "abc#def"))),
            ("KEY= # only a comment", Some(("KEY", ""))),
            ("KEY=", Some(("KEY", ""))),
            ("KEY=value\r", Some(("KEY", "value"))),
            ("KEY=\"quoted\"\r", Some(("KEY", "quoted"))),
            ("KEY=\"l1\\nl2\"", Some(("KEY", "l1\nl2"))),
            (
                "KEY=\"say \\\"hi\\\" \\\\ ok \\t\" # c",
                Some(("KEY", "say \"hi\" \\ ok \\t")),
            ),
            ("KEY=\"unterminated", Some(("KEY", "\"unterminated"))),
            ("KEY='unterminated", Some(("KEY", "'unterminated"))),
            (
                "GOOGLE_GEMINI_BASE_URL=https://example.com/v1?a=b&c=d",
                Some(("GOOGLE_GEMINI_BASE_URL", "https://example.com/v1?a=b&c=d")),
            ),
        ];

        for (line, expected) in cases {
            let actual = parse_env_line(line).map(|parsed| parsed.expect("valid line"));
            let expected = expected.map(|(k, v)| (k.to_string(), v.to_string()));
            assert_eq!(actual, expected, "line: {line:?}");
        }
    }

    #[test]
    fn parse_env_line_reports_invalid_lines() {
        assert_eq!(
            parse_env_line("NO_EQUALS"),
            Some(Err(EnvLineError::MissingEquals))
        );
        assert_eq!(
            parse_env_line("export ONLY_KEY"),
            Some(Err(EnvLineError::MissingEquals))
        );
        assert_eq!(parse_env_line(" =value"), Some(Err(EnvLineError::EmptyKey)));
        assert_eq!(
            parse_env_line("BAD-KEY=v"),
            Some(Err(EnvLineError::InvalidKey("BAD-KEY".to_string())))
        );
    }

    #[test]
    fn parse_env_file_handles_crlf_export_quotes_and_comments() {
        let content = "# header\r\n\
            export GEMINI_API_KEY=\"sk-quoted\"\r\n\
            GOOGLE_GEMINI_BASE_URL=https://proxy.example.com # proxy\r\n\
            GEMINI_MODEL='gemini-3.5-flash'\r\n\
            BROKEN LINE\r\n";

        let expected = env_map(&[
            ("GEMINI_API_KEY", "sk-quoted"),
            ("GOOGLE_GEMINI_BASE_URL", "https://proxy.example.com"),
            ("GEMINI_MODEL", "gemini-3.5-flash"),
        ]);
        assert_eq!(parse_env_file(content), expected);

        let strict_content = content.replace("BROKEN LINE\r\n", "");
        assert_eq!(
            parse_env_file_strict(&strict_content).expect("strict parse"),
            expected
        );
    }

    #[test]
    fn serialize_env_file_round_trips_tricky_values() {
        let values = [
            "a b",
            "x#y",
            "q\"q",
            "s'q",
            "l1\nl2",
            " lead",
            "trail ",
            "  ",
            "#start",
            "back\\slash",
            "mixed ' \" \\ \n end",
            "cr\rlf",
            "tab\tinside",
            "",
        ];

        for value in values {
            let map = env_map(&[("KEY", value), ("OTHER", "plain")]);
            let content = serialize_env_file(&map);
            assert_eq!(
                parse_env_file(&content),
                map,
                "value {value:?} serialized as {content:?}"
            );
            assert_eq!(
                parse_env_file_strict(&content).expect("strict parse"),
                map,
                "value {value:?} serialized as {content:?}"
            );
        }
    }

    #[test]
    fn serialize_env_file_keeps_simple_values_unquoted() {
        let map = env_map(&[
            ("GEMINI_API_KEY", "sk-abc_123.XYZ"),
            (
                "GOOGLE_GEMINI_BASE_URL",
                "https://proxy.example.com/v1beta?x=1&y=2",
            ),
            ("GEMINI_MODEL", "gemini-3.5-flash"),
            ("EMPTY", ""),
        ]);

        assert_eq!(
            serialize_env_file(&map),
            "EMPTY=\n\
             GEMINI_API_KEY=sk-abc_123.XYZ\n\
             GEMINI_MODEL=gemini-3.5-flash\n\
             GOOGLE_GEMINI_BASE_URL=https://proxy.example.com/v1beta?x=1&y=2"
        );
    }

    #[test]
    fn format_env_value_prefers_dotenv_compatible_quoting() {
        assert_eq!(format_env_value("a b"), "a b");
        assert_eq!(format_env_value("x#y"), "'x#y'");
        assert_eq!(format_env_value(" lead"), "' lead'");
        assert_eq!(format_env_value("q\"q"), "'q\"q'");
        assert_eq!(format_env_value("back\\slash"), "'back\\slash'");
        assert_eq!(format_env_value("s'q"), "\"s'q\"");
        assert_eq!(format_env_value("l1\nl2"), "\"l1\\nl2\"");
        assert_eq!(format_env_value("it's \"x\" \\"), "\"it's \\\"x\\\" \\\\\"");
    }
}
