use crate::config::{get_home_dir, write_secret_text_file};
use crate::error::AppError;
use crate::jsonc_document::JsoncDocument;
use serde_json::{Map, Value};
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

/// 尽力将目录权限设为 700（仅所有者可访问）；失败只记录警告，不中断切换。
/// 返回是否设置成功。
fn restrict_dir_best_effort(dir: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = fs::set_permissions(dir, fs::Permissions::from_mode(0o700)) {
            log::warn!("无法将 Gemini 配置目录权限设为 700: {}: {e}", dir.display());
            return false;
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
    true
}

/// 写入 Gemini .env 文件（原子操作）
pub fn write_gemini_env_atomic(map: &HashMap<String, String>) -> Result<(), AppError> {
    let path = get_gemini_env_path();

    // 确保目录存在
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::io(parent, e))?;

        restrict_dir_best_effort(parent);
    }

    // 以 0600 创建临时文件后原子替换，.env 在最终路径上从不以 0644 出现
    let content = serialize_env_file(map);
    write_secret_text_file(&path, &content)?;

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

/// `security.auth.selectedType` for API-key providers.
pub(crate) const GEMINI_AUTH_API_KEY: &str = "gemini-api-key";
/// `security.auth.selectedType` for Google official (OAuth) providers.
pub(crate) const GEMINI_AUTH_OAUTH_PERSONAL: &str = "oauth-personal";

/// 读取 `~/.gemini/settings.json`（按 JSONC 解析，允许注释与尾逗号）
///
/// 文件不存在时返回 `{}`；文件存在但无法解析时返回错误，绝不返回 `{}`，
/// 以免调用方据此覆盖用户配置。
pub fn read_gemini_settings() -> Result<Value, AppError> {
    let doc = JsoncDocument::load(&get_gemini_settings_path())?;
    Ok(Value::Object(doc.root().clone()))
}

/// 深度合并：对象逐键递归合并，其余类型（含数组）由 `patch` 整体替换。
pub fn deep_merge_json(target: &mut Value, patch: &Value) {
    match (target, patch) {
        (Value::Object(target_obj), Value::Object(patch_obj)) => {
            for (key, patch_value) in patch_obj {
                match target_obj.get_mut(key) {
                    Some(existing) if existing.is_object() && patch_value.is_object() => {
                        deep_merge_json(existing, patch_value);
                    }
                    _ => {
                        target_obj.insert(key.clone(), patch_value.clone());
                    }
                }
            }
        }
        (target, patch) => *target = patch.clone(),
    }
}

fn apply_selected_type(root: &mut Map<String, Value>, selected_type: &str) {
    let security = root
        .entry("security")
        .or_insert_with(|| Value::Object(Map::new()));
    if !security.is_object() {
        *security = Value::Object(Map::new());
    }
    let Some(security_obj) = security.as_object_mut() else {
        return;
    };
    let auth = security_obj
        .entry("auth")
        .or_insert_with(|| Value::Object(Map::new()));
    if !auth.is_object() {
        *auth = Value::Object(Map::new());
    }
    if let Some(auth_obj) = auth.as_object_mut() {
        auth_obj.insert(
            "selectedType".to_string(),
            Value::String(selected_type.to_string()),
        );
    }
}

/// 计算写入后的 `~/.gemini/settings.json`，但暂不落盘。
///
/// 1. 以现有 settings.json（JSONC）为基础；无法解析时直接返回错误，文件保持不变；
/// 2. 深度合并供应商 config（`mcpServers` 由 MCP 同步负责，这里跳过）；
/// 3. 设置 `security.auth.selectedType`。
///
/// 返回的文档调用 `save()` 时只改写发生变化的顶层键，注释与键顺序保持不变。
pub(crate) fn prepare_gemini_settings(
    provider_config: Option<&Map<String, Value>>,
    selected_type: Option<&str>,
) -> Result<JsoncDocument, AppError> {
    let mut doc = JsoncDocument::load(&get_gemini_settings_path())?;
    let mut root = Value::Object(doc.root().clone());

    if let Some(config) = provider_config {
        let patch: Map<String, Value> = config
            .iter()
            .filter(|(key, _)| key.as_str() != "mcpServers")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        deep_merge_json(&mut root, &Value::Object(patch));
    }

    let Value::Object(mut root) = root else {
        unreachable!("deep merge of two objects yields an object");
    };
    if let Some(selected_type) = selected_type {
        apply_selected_type(&mut root, selected_type);
    }

    doc.replace_root(&root)?;
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    #[serial_test::serial]
    fn gemini_env_is_written_private() {
        use std::os::unix::fs::PermissionsExt;
        crate::config::set_umask_022_for_tests();
        let _home = crate::test_support::TestHome::new();
        let mut map = HashMap::new();
        map.insert("GEMINI_API_KEY".to_string(), "secret".to_string());
        write_gemini_env_atomic(&map).expect("write env");
        let path = get_gemini_env_path();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
    }

    #[test]
    fn restrict_dir_failure_is_not_fatal() {
        let dir = tempfile::tempdir().unwrap();
        // 目录不存在时 chmod 失败，只返回 false 而不 panic / 报错
        let missing = dir.path().join("missing");
        if cfg!(unix) {
            assert!(!restrict_dir_best_effort(&missing));
        }
        assert!(restrict_dir_best_effort(dir.path()));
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

    const JSONC_FIXTURE: &str = r#"{
  // keep my theme
  "ui": { "theme": "GitHub" },
  "mcpServers": {
    "local": { "command": "node", "args": ["server.js"] }
  },
  "security": {
    "folderTrust": { "enabled": true }
  },
  "model": { "name": "gemini-2.5-pro" },
}
"#;

    fn write_settings(text: &str) -> std::path::PathBuf {
        let path = get_gemini_settings_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn set_selected_type(selected_type: &str) -> Result<(), AppError> {
        prepare_gemini_settings(None, Some(selected_type))?.save()?;
        Ok(())
    }

    #[test]
    #[serial_test::serial]
    fn selected_type_update_keeps_jsonc_content_and_top_level_keys() {
        let _home = crate::test_support::TestHome::new();
        let path = write_settings(JSONC_FIXTURE);

        set_selected_type(GEMINI_AUTH_API_KEY).expect("update selectedType");

        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("// keep my theme"), "{text}");
        let after = read_gemini_settings().unwrap();
        for key in ["ui", "mcpServers", "security", "model"] {
            assert!(after.get(key).is_some(), "lost top-level key {key}: {text}");
        }
        assert_eq!(after["security"]["auth"]["selectedType"], "gemini-api-key");
        assert_eq!(after["security"]["folderTrust"]["enabled"], true);
        assert_eq!(after["mcpServers"]["local"]["command"], "node");

        set_selected_type(GEMINI_AUTH_OAUTH_PERSONAL).unwrap();
        assert_eq!(
            read_gemini_settings().unwrap()["security"]["auth"]["selectedType"],
            "oauth-personal"
        );
    }

    #[test]
    #[serial_test::serial]
    fn selected_type_update_on_missing_file_creates_it() {
        let _home = crate::test_support::TestHome::new();
        set_selected_type(GEMINI_AUTH_API_KEY).unwrap();
        let after: Value =
            serde_json::from_str(&fs::read_to_string(get_gemini_settings_path()).unwrap()).unwrap();
        assert_eq!(after["security"]["auth"]["selectedType"], "gemini-api-key");
    }

    #[test]
    #[serial_test::serial]
    fn selected_type_update_rejects_unparsable_file_without_touching_it() {
        let _home = crate::test_support::TestHome::new();
        let broken = "{ \"ui\": { \"theme\": \"GitHub\" }, oops }";
        let path = write_settings(broken);

        let err = set_selected_type(GEMINI_AUTH_API_KEY).expect_err("must fail");
        assert!(matches!(
            err,
            AppError::Localized {
                key: "jsonc.parse_failed",
                ..
            }
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        assert!(read_gemini_settings().is_err());
    }

    #[test]
    #[serial_test::serial]
    fn non_object_root_is_an_error_not_a_panic() {
        let _home = crate::test_support::TestHome::new();
        let path = write_settings("[\"not\", \"an object\"]");
        assert!(set_selected_type(GEMINI_AUTH_API_KEY).is_err());
        assert!(read_gemini_settings().is_err());
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "[\"not\", \"an object\"]"
        );
    }

    #[test]
    #[serial_test::serial]
    fn provider_config_is_deep_merged_and_skips_mcp_servers() {
        let _home = crate::test_support::TestHome::new();
        write_settings(JSONC_FIXTURE);

        let provider_config = serde_json::json!({
            "general": { "previewFeatures": true },
            "mcpServers": {},
            "security": { "auth": { "selectedType": "gemini-api-key" } },
            "model": { "maxSessionTurns": 10 }
        });
        prepare_gemini_settings(provider_config.as_object(), Some(GEMINI_AUTH_API_KEY))
            .unwrap()
            .save()
            .unwrap();

        let after = read_gemini_settings().unwrap();
        assert_eq!(after["security"]["folderTrust"]["enabled"], true);
        assert_eq!(after["security"]["auth"]["selectedType"], "gemini-api-key");
        assert_eq!(after["mcpServers"]["local"]["command"], "node");
        assert_eq!(after["model"]["name"], "gemini-2.5-pro");
        assert_eq!(after["model"]["maxSessionTurns"], 10);
        assert_eq!(after["general"]["previewFeatures"], true);
        assert_eq!(after["ui"]["theme"], "GitHub");
    }

    #[test]
    fn deep_merge_keeps_sibling_objects() {
        let mut base = serde_json::json!({
            "security": { "folderTrust": { "enabled": true } },
            "list": [1, 2]
        });
        deep_merge_json(
            &mut base,
            &serde_json::json!({
                "security": { "auth": { "selectedType": "gemini-api-key" } },
                "list": [3]
            }),
        );
        assert_eq!(
            base,
            serde_json::json!({
                "security": {
                    "folderTrust": { "enabled": true },
                    "auth": { "selectedType": "gemini-api-key" }
                },
                "list": [3]
            })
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
