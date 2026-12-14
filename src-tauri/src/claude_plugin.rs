use std::fs;
use std::path::PathBuf;

use crate::config::atomic_write;
use crate::error::AppError;

const CLAUDE_CONFIG_FILE: &str = "config.json";
const PRIMARY_API_KEY: &str = "primaryApiKey";
const PLUGIN_API_KEY: &str = "any";
/// cc-switch-owned key holding a user's own `primaryApiKey` while the plugin
/// integration replaces it with `"any"`; restored by [`clear_claude_config`].
const SAVED_PRIMARY_API_KEY: &str = "ccSwitchSavedPrimaryApiKey";

fn claude_dir() -> PathBuf {
    // 设置中的覆盖目录 / CC_SWITCH_TEST_HOME 均由共享 helper 处理
    crate::config::get_claude_config_dir()
}

pub fn claude_config_path() -> Result<PathBuf, AppError> {
    Ok(claude_dir().join(CLAUDE_CONFIG_FILE))
}

pub fn ensure_claude_dir_exists() -> Result<PathBuf, AppError> {
    let dir = claude_dir();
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

/// Parse config.json as a JSON object. A malformed or non-object file is an
/// error: rewriting it from `{}` would silently drop every other key.
fn parse_config_object(
    path: &std::path::Path,
    content: &str,
) -> Result<serde_json::Map<String, serde_json::Value>, AppError> {
    match serde_json::from_str::<serde_json::Value>(content) {
        Ok(serde_json::Value::Object(map)) => Ok(map),
        Ok(_) => Err(AppError::localized(
            "claude_plugin.config_not_object",
            format!("{} 不是 JSON 对象，未做修改", path.display()),
            format!(
                "{} is not a JSON object; it was left unchanged.",
                path.display()
            ),
        )),
        Err(err) => Err(AppError::localized(
            "claude_plugin.config_invalid",
            format!("{} 解析失败，未做修改: {err}", path.display()),
            format!(
                "{} could not be parsed and was left unchanged: {err}",
                path.display()
            ),
        )),
    }
}

fn write_config_object(
    path: &std::path::Path,
    map: serde_json::Map<String, serde_json::Value>,
) -> Result<(), AppError> {
    let serialized = serde_json::to_string_pretty(&serde_json::Value::Object(map))
        .map_err(|e| AppError::JsonSerialize { source: e })?;
    atomic_write(path, format!("{serialized}\n").as_bytes())
}

pub fn write_claude_config() -> Result<bool, AppError> {
    // 增量写入：仅设置 primaryApiKey = "any"，保留其它字段
    let path = claude_config_path()?;
    ensure_claude_dir_exists()?;

    let mut map = match read_claude_config()? {
        Some(existing) => parse_config_object(&path, &existing)?,
        None => serde_json::Map::new(),
    };

    let current = map.get(PRIMARY_API_KEY).cloned();
    let changed = current.as_ref().and_then(|v| v.as_str()) != Some(PLUGIN_API_KEY);
    if changed {
        // Keep a user's own key so disabling the integration can restore it.
        if let Some(previous) = current {
            map.insert(SAVED_PRIMARY_API_KEY.to_string(), previous);
        }
        map.insert(
            PRIMARY_API_KEY.to_string(),
            serde_json::Value::String(PLUGIN_API_KEY.to_string()),
        );
    }

    if changed || !path.exists() {
        write_config_object(&path, map)?;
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

    let mut map = match serde_json::from_str::<serde_json::Value>(&content) {
        Ok(serde_json::Value::Object(map)) => map,
        _ => return Ok(false),
    };

    let saved = map.remove(SAVED_PRIMARY_API_KEY);
    let ours = map.get(PRIMARY_API_KEY).and_then(|v| v.as_str()) == Some(PLUGIN_API_KEY);
    if ours {
        match saved {
            Some(previous) => {
                map.insert(PRIMARY_API_KEY.to_string(), previous);
            }
            None => {
                map.remove(PRIMARY_API_KEY);
            }
        }
    } else if saved.is_none() {
        // Not set by the integration (or already cleared): leave the file alone.
        return Ok(false);
    }

    write_config_object(&path, map)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestHome;
    use serial_test::serial;

    /// Whether config.json currently carries the plugin integration's key.
    fn is_claude_config_applied() -> bool {
        read_claude_config()
            .ok()
            .flatten()
            .and_then(|content| serde_json::from_str::<serde_json::Value>(&content).ok())
            .and_then(|value| {
                value
                    .get(PRIMARY_API_KEY)
                    .and_then(|v| v.as_str())
                    .map(|key| key == PLUGIN_API_KEY)
            })
            .unwrap_or(false)
    }

    fn setup() -> (TestHome, PathBuf) {
        let home = TestHome::new();
        crate::settings::reload_settings().expect("reload settings");
        let path = home.path().join(".claude").join(CLAUDE_CONFIG_FILE);
        (home, path)
    }

    fn read(path: &std::path::Path) -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    #[serial]
    fn uses_test_home_claude_dir() {
        let (_home, path) = setup();
        assert_eq!(claude_config_path().unwrap(), path);
    }

    #[test]
    #[serial]
    fn respects_claude_override_dir() {
        let (home, _path) = setup();
        let custom = home.path().join("custom-claude");
        crate::settings::update_settings(crate::settings::AppSettings {
            claude_config_dir: Some(custom.display().to_string()),
            ..Default::default()
        })
        .expect("set override");
        assert!(write_claude_config().unwrap());
        assert!(custom.join(CLAUDE_CONFIG_FILE).exists());
        crate::settings::update_settings(Default::default()).expect("reset settings");
    }

    #[test]
    #[serial]
    fn first_write_then_repeat_then_clear() {
        let (_home, path) = setup();
        assert!(!is_claude_config_applied());

        assert!(write_claude_config().unwrap(), "first write creates file");
        assert_eq!(read(&path)["primaryApiKey"], "any");
        assert!(is_claude_config_applied());

        assert!(!write_claude_config().unwrap(), "repeat write is a no-op");

        assert!(clear_claude_config().unwrap());
        assert!(read(&path).get("primaryApiKey").is_none());
        assert!(!is_claude_config_applied());
        assert!(!clear_claude_config().unwrap(), "second clear is a no-op");
    }

    #[test]
    #[serial]
    fn malformed_config_is_an_error_and_left_byte_identical() {
        let (_home, path) = setup();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        for content in ["{\"keep\": 1, ", "[1, 2]"] {
            fs::write(&path, content).unwrap();
            assert!(write_claude_config().is_err(), "{content}");
            assert_eq!(fs::read_to_string(&path).unwrap(), content);
        }
    }

    #[test]
    #[serial]
    fn enable_then_disable_restores_previous_primary_api_key() {
        let (_home, path) = setup();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"primaryApiKey": "sk-user", "other": true}"#).unwrap();

        assert!(write_claude_config().unwrap());
        let applied = read(&path);
        assert_eq!(applied["primaryApiKey"], "any");
        assert_eq!(applied["other"], true);

        assert!(clear_claude_config().unwrap());
        let restored = read(&path);
        assert_eq!(restored["primaryApiKey"], "sk-user");
        assert_eq!(restored["other"], true);
        assert!(restored.get(SAVED_PRIMARY_API_KEY).is_none());
    }
}
