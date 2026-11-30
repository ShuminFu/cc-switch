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
    let home = dirs::home_dir().ok_or_else(|| AppError::Config("无法获取用户主目录".into()))?;
    Ok(home.join(CLAUDE_DIR))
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
    let mut obj = match read_claude_config()? {
        Some(existing) => match serde_json::from_str::<serde_json::Value>(&existing) {
            Ok(serde_json::Value::Object(map)) => serde_json::Value::Object(map),
            _ => serde_json::json!({}),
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
        crate::config::atomic_write_private(&path, format!("{serialized}\n").as_bytes())?;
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

    if obj.remove("primaryApiKey").is_none() {
        return Ok(false);
    }

    let serialized =
        serde_json::to_string_pretty(&value).map_err(|e| AppError::JsonSerialize { source: e })?;
    crate::config::atomic_write_private(&path, format!("{serialized}\n").as_bytes())?;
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

    /// Points HOME / USERPROFILE / CC_SWITCH_TEST_HOME at a temp dir.
    struct TestHome {
        dir: tempfile::TempDir,
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
    }

    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut saved = Vec::new();
            for key in ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"] {
                saved.push((key, std::env::var_os(key)));
                std::env::set_var(key, dir.path());
            }
            Self { dir, saved }
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            for (key, value) in self.saved.drain(..) {
                match value {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
    }

    #[test]
    fn managed_config_detection() {
        assert!(is_managed_config(r#"{"primaryApiKey":"any"}"#));
        assert!(!is_managed_config(r#"{"primaryApiKey":"sk-real"}"#));
        assert!(!is_managed_config(r#"{}"#));
        assert!(!is_managed_config("not json"));
    }

    #[test]
    #[serial_test::serial]
    fn write_and_clear_preserve_other_fields() {
        let home = TestHome::new();
        let path = claude_config_path().unwrap();
        assert!(path.starts_with(home.dir.path()));
        assert!(!is_claude_config_applied().unwrap());
        assert_eq!(claude_config_status().unwrap(), (false, path.clone()));
        assert!(!clear_claude_config().unwrap(), "nothing to clear");

        ensure_claude_dir_exists().unwrap();
        std::fs::write(&path, r#"{"keep": 1}"#).unwrap();
        assert!(write_claude_config().unwrap());
        assert!(is_claude_config_applied().unwrap());
        assert!(!write_claude_config().unwrap(), "second write is a no-op");
        let v: serde_json::Value =
            serde_json::from_str(&read_claude_config().unwrap().unwrap()).unwrap();
        assert_eq!(v["keep"], 1);
        assert_eq!(v["primaryApiKey"], "any");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Existing file keeps its mode; a new one would be 0600.
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert!(
                mode & 0o002 == 0,
                "config must not be world-writable: {mode:o}"
            );
        }

        assert!(clear_claude_config().unwrap());
        assert!(!is_claude_config_applied().unwrap());
        let v: serde_json::Value =
            serde_json::from_str(&read_claude_config().unwrap().unwrap()).unwrap();
        assert_eq!(v, serde_json::json!({"keep": 1}));
        assert!(!clear_claude_config().unwrap(), "already cleared");
    }

    #[test]
    #[serial_test::serial]
    fn invalid_existing_config_is_replaced_on_write_and_left_on_clear() {
        let _home = TestHome::new();
        let path = claude_config_path().unwrap();
        ensure_claude_dir_exists().unwrap();
        std::fs::write(&path, "[1, 2").unwrap();
        // clear: unparseable content is not touched
        assert!(!clear_claude_config().unwrap());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[1, 2");
        // write: falls back to a fresh object
        assert!(write_claude_config().unwrap());
        assert!(is_claude_config_applied().unwrap());
    }

    #[cfg(unix)]
    #[test]
    #[serial_test::serial]
    fn new_config_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let _home = TestHome::new();
        assert!(write_claude_config().unwrap());
        let mode = std::fs::metadata(claude_config_path().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
}
