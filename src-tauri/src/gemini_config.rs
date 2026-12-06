use crate::config::{get_home_dir, write_text_file};
use crate::error::AppError;
use serde_json::Value;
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

/// 解析 .env 文件内容为键值对
///
/// 此函数宽松地解析 .env 文件，跳过无效行。
/// 对于需要严格验证的场景，请使用 `parse_env_file_strict`。
pub fn parse_env_file(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();

    for line in content.lines() {
        let line = line.trim();

        // 跳过空行和注释
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        // 解析 KEY=VALUE
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim().to_string();
            let value = value.trim().to_string();

            // 验证 key 是否有效（不为空，只包含字母、数字和下划线）
            if !key.is_empty() && key.chars().all(|c| c.is_alphanumeric() || c == '_') {
                map.insert(key, value);
            }
        }
    }

    map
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

/// 将键值对序列化为 .env 格式
pub fn serialize_env_file(map: &HashMap<String, String>) -> String {
    let mut lines = Vec::new();

    // 按键排序以保证输出稳定
    let mut keys: Vec<_> = map.keys().collect();
    keys.sort();

    for key in keys {
        if let Some(value) = map.get(key) {
            lines.push(format!("{key}={value}"));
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

    let content = serialize_env_file(map);
    write_text_file(&path, &content)?;

    // 设置文件权限为 600（仅所有者可读写）
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&path)
            .map_err(|e| AppError::io(&path, e))?
            .permissions();
        perms.set_mode(0o600);
        fs::set_permissions(&path, perms).map_err(|e| AppError::io(&path, e))?;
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

/// `security.auth.selectedType` for API-key based providers (PackyCode / generic).
pub const GEMINI_API_KEY_SELECTED_TYPE: &str = "gemini-api-key";
/// `security.auth.selectedType` for Google Official (OAuth personal login).
pub const GOOGLE_OAUTH_SELECTED_TYPE: &str = "oauth-personal";

/// 获取 Gemini settings.json 文件路径
///
/// 返回路径：`~/.gemini/settings.json`（与 `.env` 文件同级）
pub fn get_gemini_settings_path() -> PathBuf {
    get_gemini_dir().join("settings.json")
}

/// 读取 `~/.gemini/settings.json` 为 JSON 值，绝不在解析失败时返回 `{}`。
///
/// - 文件不存在、或内容为空/仅空白 → `Ok(None)`（视为缺失）；
/// - 严格 JSON 解析成功且根为对象 → `Ok(Some(value))`；
/// - 严格 JSON 失败但 JSON5 解析成功（如包含 `//` 注释或尾随逗号）→ 先将原始字节备份到
///   同目录下的 `settings.json.cc-switch-bak-<YYYYmmdd_HHMMSS>`（不覆盖已有文件，必要时追加 `_N`），
///   因为后续回写会丢失注释，然后返回解析结果；
/// - 两种解析都失败、或根不是对象 → 返回指明路径与解析错误的 `Err`。
pub fn read_gemini_settings_value(path: &Path) -> Result<Option<Value>, AppError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(AppError::io(path, e)),
    };
    let content = std::str::from_utf8(&bytes)
        .map_err(|e| invalid_gemini_settings_error(path, &format!("invalid UTF-8: {e}")))?;
    // Tolerate a UTF-8 BOM written by some editors.
    let text = content.strip_prefix('\u{feff}').unwrap_or(content);
    if text.trim().is_empty() {
        return Ok(None);
    }

    let value = match serde_json::from_str::<Value>(text) {
        Ok(value) => value,
        Err(json_err) => match json5::from_str::<Value>(text) {
            Ok(value) => {
                if !value.is_object() {
                    return Err(non_object_root_error(path));
                }
                // The caller is going to rewrite the file as plain JSON, which drops
                // comments; keep the original bytes next to it first.
                let backup = backup_gemini_settings_bytes(path, &bytes)?;
                log::warn!(
                    "Gemini settings.json at {} is not strict JSON ({json_err}); parsed it as JSON5 and backed up the original to {}",
                    path.display(),
                    backup.display()
                );
                value
            }
            Err(_) => {
                return Err(invalid_gemini_settings_error(path, &json_err.to_string()));
            }
        },
    };

    if !value.is_object() {
        return Err(non_object_root_error(path));
    }
    Ok(Some(value))
}

fn invalid_gemini_settings_error(path: &Path, detail: &str) -> AppError {
    AppError::localized(
        "gemini.settings.invalid_json",
        format!(
            "Gemini 配置文件 {} 不是有效的 JSON/JSON5，已停止写入以免覆盖其内容（请先修复该文件）: {detail}",
            path.display()
        ),
        format!(
            "Gemini settings file {} is not valid JSON/JSON5; refusing to overwrite it (fix the file first): {detail}",
            path.display()
        ),
    )
}

fn non_object_root_error(path: &Path) -> AppError {
    invalid_gemini_settings_error(path, "root value must be a JSON object")
}

/// 将 settings.json 原始字节复制到同目录下唯一命名的备份文件，返回备份路径。
fn backup_gemini_settings_bytes(path: &Path, bytes: &[u8]) -> Result<PathBuf, AppError> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "settings.json".to_string());
    let base = format!(
        "{file_name}.cc-switch-bak-{}",
        chrono::Local::now().format("%Y%m%d_%H%M%S")
    );

    let mut counter = 0u32;
    loop {
        let candidate = if counter == 0 {
            dir.join(&base)
        } else {
            dir.join(format!("{base}_{counter}"))
        };
        // `create_new` never overwrites an existing backup, even under a race.
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut file) => {
                use std::io::Write;
                file.write_all(bytes)
                    .and_then(|_| file.sync_all())
                    .map_err(|e| AppError::io(&candidate, e))?;
                return Ok(candidate);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                counter += 1;
            }
            Err(e) => return Err(AppError::io(&candidate, e)),
        }
    }
}

/// 在 settings 值上设置 `security.auth.selectedType`，保留其他所有字段。
///
/// `security`/`auth` 缺失时会创建为对象；若它们（或根）存在但不是对象，则保持不变。
pub fn set_selected_type(value: &mut Value, selected_type: &str) {
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    let security = obj
        .entry("security")
        .or_insert_with(|| serde_json::json!({}));
    let Some(security_obj) = security.as_object_mut() else {
        return;
    };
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

/// 更新 Gemini 目录 settings.json 中的 security.auth.selectedType 字段
///
/// 此函数会：
/// 1. 通过 `read_gemini_settings_value` 读取现有的 settings.json（无法解析时返回错误，绝不清空文件）
/// 2. 只更新 `security.auth.selectedType` 字段，保留其他所有字段
/// 3. 原子性写入文件
///
/// # 参数
/// - `selected_type`: 要设置的 selectedType 值（如 "gemini-api-key" 或 "oauth-personal"）
fn update_selected_type(selected_type: &str) -> Result<(), AppError> {
    let settings_path = get_gemini_settings_path();
    let mut settings_content =
        read_gemini_settings_value(&settings_path)?.unwrap_or_else(|| serde_json::json!({}));
    set_selected_type(&mut settings_content, selected_type);
    crate::config::write_json_file(&settings_path, &settings_content)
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
///
/// 切换供应商时 `write_gemini_live` 会在同一次写入中设置该字段；此函数保留为独立入口，
/// 同样不会在 settings.json 无法解析时清空文件。
#[allow(dead_code)]
pub fn write_packycode_settings() -> Result<(), AppError> {
    update_selected_type(GEMINI_API_KEY_SELECTED_TYPE)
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
///
/// 切换供应商时 `write_gemini_live` 会在同一次写入中设置该字段；此函数保留为独立入口，
/// 同样不会在 settings.json 无法解析时清空文件。
#[allow(dead_code)]
pub fn write_google_oauth_settings() -> Result<(), AppError> {
    update_selected_type(GOOGLE_OAUTH_SELECTED_TYPE)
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
    fn set_selected_type_preserves_siblings() {
        let mut value = serde_json::json!({
            "mcpServers": { "a": { "command": "x" } },
            "theme": "dark",
            "security": {
                "otherSetting": "also-kept",
                "auth": { "otherAuth": "preserved", "selectedType": "oauth-personal" }
            }
        });
        set_selected_type(&mut value, GEMINI_API_KEY_SELECTED_TYPE);
        assert_eq!(value["mcpServers"]["a"]["command"], "x");
        assert_eq!(value["theme"], "dark");
        assert_eq!(value["security"]["otherSetting"], "also-kept");
        assert_eq!(value["security"]["auth"]["otherAuth"], "preserved");
        assert_eq!(value["security"]["auth"]["selectedType"], "gemini-api-key");

        // Missing security/auth objects are created.
        let mut empty = serde_json::json!({ "theme": "light" });
        set_selected_type(&mut empty, GOOGLE_OAUTH_SELECTED_TYPE);
        assert_eq!(
            empty,
            serde_json::json!({
                "theme": "light",
                "security": { "auth": { "selectedType": "oauth-personal" } }
            })
        );

        // Non-object `security` / `auth` / root values are left untouched.
        let mut odd_security = serde_json::json!({ "security": "keep-me" });
        set_selected_type(&mut odd_security, GEMINI_API_KEY_SELECTED_TYPE);
        assert_eq!(odd_security, serde_json::json!({ "security": "keep-me" }));
        let mut odd_auth = serde_json::json!({ "security": { "auth": [1] } });
        set_selected_type(&mut odd_auth, GEMINI_API_KEY_SELECTED_TYPE);
        assert_eq!(odd_auth, serde_json::json!({ "security": { "auth": [1] } }));
        let mut root_array = serde_json::json!([1, 2]);
        set_selected_type(&mut root_array, GEMINI_API_KEY_SELECTED_TYPE);
        assert_eq!(root_array, serde_json::json!([1, 2]));
    }

    fn settings_backups(dir: &Path) -> Vec<PathBuf> {
        let mut backups: Vec<PathBuf> = fs::read_dir(dir)
            .expect("read dir")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("settings.json.cc-switch-bak-"))
            })
            .collect();
        backups.sort();
        backups
    }

    #[test]
    fn read_gemini_settings_value_rejects_non_object_root() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");

        for content in ["[1, 2]", "\"text\"", "42", "null", "[1, 2,]"] {
            fs::write(&path, content).expect("write settings");
            let err = read_gemini_settings_value(&path)
                .expect_err(&format!("non-object root {content:?} must be rejected"));
            let msg = err.to_string();
            assert!(
                msg.contains(&path.display().to_string()),
                "error should name the file, got: {msg}"
            );
            assert_eq!(
                fs::read_to_string(&path).expect("read back"),
                content,
                "file must be left untouched"
            );
        }
        assert!(
            settings_backups(dir.path()).is_empty(),
            "a rejected file must not be backed up"
        );
    }

    #[test]
    fn read_gemini_settings_value_handles_missing_empty_invalid_and_json5() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");

        // Missing → None
        assert!(read_gemini_settings_value(&path)
            .expect("missing")
            .is_none());

        // Empty / whitespace-only → None, no backup
        fs::write(&path, "").expect("write empty");
        assert!(read_gemini_settings_value(&path).expect("empty").is_none());
        fs::write(&path, "  \n\t ").expect("write whitespace");
        assert!(read_gemini_settings_value(&path).expect("blank").is_none());

        // Strict JSON → Some, no backup
        fs::write(&path, r#"{"theme":"dark"}"#).expect("write json");
        assert_eq!(
            read_gemini_settings_value(&path).expect("json"),
            Some(serde_json::json!({ "theme": "dark" }))
        );
        assert!(settings_backups(dir.path()).is_empty());

        // Neither JSON nor JSON5 → error naming the file
        fs::write(&path, r#"{"mcpServers":{"a":{}},"#).expect("write broken");
        let err = read_gemini_settings_value(&path).expect_err("broken must error");
        assert!(err.to_string().contains(&path.display().to_string()));
        assert!(settings_backups(dir.path()).is_empty());

        // JSON5 (comments + trailing comma) → Some, original bytes backed up
        let jsonc = "{\n  // my servers\n  \"mcpServers\": {\"a\": {},},\n}\n";
        fs::write(&path, jsonc).expect("write jsonc");
        let value = read_gemini_settings_value(&path)
            .expect("jsonc parses")
            .expect("some");
        assert_eq!(value, serde_json::json!({ "mcpServers": { "a": {} } }));
        let backups = settings_backups(dir.path());
        assert_eq!(backups.len(), 1, "exactly one backup expected");
        assert_eq!(fs::read_to_string(&backups[0]).expect("backup"), jsonc);

        // A second read in the same second never overwrites the first backup.
        read_gemini_settings_value(&path).expect("jsonc parses again");
        let backups = settings_backups(dir.path());
        assert_eq!(backups.len(), 2, "second backup gets a unique name");
        for backup in &backups {
            assert_eq!(fs::read_to_string(backup).expect("backup"), jsonc);
        }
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
