use std::fs;
use std::path::PathBuf;

use crate::error::AppError;

const CLAUDE_DIR: &str = ".claude";
const CLAUDE_CONFIG_FILE: &str = "config.json";

fn claude_dir() -> Result<PathBuf, AppError> {
    // 优先使用设置中的覆盖目录
    if let Some(dir) = crate::settings::get_claude_override_dir() {
        return Ok(dir);
    }
    // 走统一的 get_home_dir()，支持测试隔离（CC_SWITCH_TEST_HOME）
    Ok(crate::config::get_home_dir().join(CLAUDE_DIR))
}

pub fn claude_config_path() -> Result<PathBuf, AppError> {
    Ok(claude_dir()?.join(CLAUDE_CONFIG_FILE))
}

pub fn ensure_claude_dir_exists() -> Result<PathBuf, AppError> {
    let dir = claude_dir()?;
    if !dir.exists() {
        fs::create_dir_all(&dir).map_err(|e| AppError::io(&dir, e))?;
    }
    Ok(dir)
}

pub fn read_claude_config() -> Result<Option<String>, AppError> {
    let path = claude_config_path()?;
    if path.exists() {
        let content = fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?;
        Ok(Some(content))
    } else {
        Ok(None)
    }
}

fn is_managed_config(content: &str) -> bool {
    match serde_json::from_str::<serde_json::Value>(content) {
        Ok(value) => value
            .get("primaryApiKey")
            .and_then(|v| v.as_str())
            .map(|val| val == "any")
            .unwrap_or(false),
        Err(_) => false,
    }
}

pub fn write_claude_config() -> Result<bool, AppError> {
    // 增量写入：仅设置 primaryApiKey = "any"，保留其它字段
    let path = claude_config_path()?;
    ensure_claude_dir_exists()?;

    // 尝试读取并解析为对象
    // 无法解析或不是对象时报错，不能以 {} 覆盖用户的 config.json（PROMPT-03）
    let mut obj = match read_claude_config()? {
        Some(existing) if existing.trim().is_empty() => serde_json::json!({}),
        Some(existing) => match crate::config::parse_json_lenient(&existing) {
            Ok(serde_json::Value::Object(map)) => serde_json::Value::Object(map),
            Ok(_) => {
                return Err(AppError::Config(format!(
                    "{} 不是 JSON 对象，已中止写入以免覆盖",
                    path.display()
                )))
            }
            Err(e) => {
                return Err(AppError::Config(format!(
                    "无法解析 {}（已中止写入以免覆盖）: {e}",
                    path.display()
                )))
            }
        },
        None => serde_json::json!({}),
    };

    let mut changed = false;
    if let Some(map) = obj.as_object_mut() {
        let cur = map
            .get("primaryApiKey")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if cur != "any" {
            map.insert(
                "primaryApiKey".to_string(),
                serde_json::Value::String("any".to_string()),
            );
            changed = true;
        }
    }

    if changed || !path.exists() {
        let serialized = serde_json::to_string_pretty(&obj)
            .map_err(|e| AppError::JsonSerialize { source: e })?;
        crate::config::atomic_write(&path, format!("{serialized}\n").as_bytes())?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn clear_claude_config() -> Result<bool, AppError> {
    let path = claude_config_path()?;
    if !path.exists() {
        return Ok(false);
    }

    let content = match read_claude_config()? {
        Some(content) => content,
        None => return Ok(false),
    };

    let mut value = match serde_json::from_str::<serde_json::Value>(&content) {
        Ok(value) => value,
        Err(_) => return Ok(false),
    };

    let obj = match value.as_object_mut() {
        Some(obj) => obj,
        None => return Ok(false),
    };

    // 只清除由 CC Switch 写入的占位值 "any"，用户自己的 key 必须保留
    if obj.get("primaryApiKey").and_then(|v| v.as_str()) != Some("any") {
        return Ok(false);
    }
    obj.remove("primaryApiKey");

    let serialized =
        serde_json::to_string_pretty(&value).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write(&path, format!("{serialized}\n").as_bytes())?;
    Ok(true)
}

pub fn claude_config_status() -> Result<(bool, PathBuf), AppError> {
    let path = claude_config_path()?;
    Ok((path.exists(), path))
}

pub fn is_claude_config_applied() -> Result<bool, AppError> {
    match read_claude_config()? {
        Some(content) => Ok(is_managed_config(&content)),
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_home<F: FnOnce(&std::path::Path)>(f: F) {
        let dir = tempfile::tempdir().unwrap();
        let old = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        f(dir.path());
        match old {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }

    #[test]
    #[serial_test::serial]
    fn write_refuses_to_clobber_unparseable_config() {
        with_home(|home| {
            let p = home.join(".claude").join("config.json");
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, "{ broken").unwrap();
            assert!(write_claude_config().is_err());
            assert_eq!(fs::read_to_string(&p).unwrap(), "{ broken");
        });
    }

    #[test]
    #[serial_test::serial]
    fn clear_keeps_user_owned_primary_api_key() {
        with_home(|home| {
            let p = home.join(".claude").join("config.json");
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, r#"{"primaryApiKey":"sk-user","other":1}"#).unwrap();
            assert!(!clear_claude_config().unwrap());
            assert!(fs::read_to_string(&p).unwrap().contains("sk-user"));

            fs::write(&p, r#"{"primaryApiKey":"any","other":1}"#).unwrap();
            assert!(clear_claude_config().unwrap());
            let after = fs::read_to_string(&p).unwrap();
            assert!(!after.contains("primaryApiKey") && after.contains("other"));
        });
    }
}
