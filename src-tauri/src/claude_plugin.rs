use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::write_text_file;
use crate::error::AppError;

const CLAUDE_CONFIG_FILE: &str = "config.json";

fn claude_dir() -> Result<PathBuf, AppError> {
    // 与其它 Claude 配置一致：优先使用设置中的覆盖目录，否则为 <home>/.claude
    Ok(crate::config::get_claude_config_dir())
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
    match serde_json::from_str::<Value>(content) {
        Ok(value) => value
            .get("primaryApiKey")
            .and_then(|v| v.as_str())
            .map(|val| val == "any")
            .unwrap_or(false),
        Err(_) => false,
    }
}

fn invalid_claude_config(path: &Path, detail: &str) -> AppError {
    AppError::localized(
        "claude.plugin_config.invalid",
        format!(
            "Claude config.json 无法解析或不是 JSON 对象，已跳过写入以免覆盖你的配置：{}\n{detail}",
            path.display()
        ),
        format!(
            "Claude config.json is not a valid JSON object; it was left untouched to avoid overwriting it: {}\n{detail}",
            path.display()
        ),
    )
}

/// 以保持键顺序的格式化 JSON 原子写入 config.json
fn write_config(path: &Path, value: &Value) -> Result<(), AppError> {
    let serialized =
        serde_json::to_string_pretty(value).map_err(|e| AppError::JsonSerialize { source: e })?;
    write_text_file(path, &format!("{serialized}\n"))
}

pub fn write_claude_config() -> Result<bool, AppError> {
    // 增量写入：仅设置 primaryApiKey = "any"，保留其它字段
    let path = claude_config_path()?;
    ensure_claude_dir_exists()?;

    // 读取并解析为对象；无法解析或根节点不是对象时报错，绝不覆盖用户文件
    let mut map = match read_claude_config()? {
        Some(existing) if !existing.trim().is_empty() => {
            match serde_json::from_str::<Value>(&existing) {
                Ok(Value::Object(map)) => map,
                Ok(_) => return Err(invalid_claude_config(&path, "root is not a JSON object")),
                Err(e) => return Err(invalid_claude_config(&path, &e.to_string())),
            }
        }
        _ => Map::new(),
    };

    let cur = map
        .get("primaryApiKey")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let changed = cur != "any";
    if changed {
        map.insert(
            "primaryApiKey".to_string(),
            Value::String("any".to_string()),
        );
    }

    if changed || !path.exists() {
        write_config(&path, &Value::Object(map))?;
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

    let mut value = match serde_json::from_str::<Value>(&content) {
        Ok(value) => value,
        Err(_) => return Ok(false),
    };

    let obj = match value.as_object_mut() {
        Some(obj) => obj,
        None => return Ok(false),
    };

    if obj.shift_remove("primaryApiKey").is_none() {
        return Ok(false);
    }

    write_config(&path, &value)?;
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
    use crate::settings::{reload_settings, update_settings, AppSettings};
    use serial_test::serial;
    use std::ffi::OsString;

    /// 将 CC_SWITCH_TEST_HOME 指向临时目录；析构时恢复默认设置与原环境变量
    struct TestHome {
        dir: tempfile::TempDir,
        original: Option<OsString>,
    }

    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let original = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            reload_settings().expect("reload settings");
            Self { dir, original }
        }

        fn config_path(&self) -> PathBuf {
            self.dir.path().join(".claude").join("config.json")
        }

        fn write_config(&self, content: &str) -> PathBuf {
            let path = self.config_path();
            fs::create_dir_all(path.parent().unwrap()).expect("create .claude dir");
            fs::write(&path, content).expect("write config.json");
            path
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            let _ = update_settings(AppSettings::default());
            match self.original.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn read_value(path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).expect("read config")).expect("parse")
    }

    #[test]
    #[serial]
    fn config_path_resolves_under_test_home() {
        let home = TestHome::new();
        assert_eq!(claude_config_path().unwrap(), home.config_path());
        assert_eq!(claude_config_status().unwrap(), (false, home.config_path()));
    }

    #[test]
    #[serial]
    fn config_path_honours_claude_config_dir_override() {
        let home = TestHome::new();
        let custom = home.dir.path().join("profiles").join("work-claude");
        update_settings(AppSettings {
            claude_config_dir: Some(custom.to_string_lossy().to_string()),
            ..AppSettings::default()
        })
        .expect("set claude config dir override");

        assert_eq!(claude_config_path().unwrap(), custom.join("config.json"));
        assert!(write_claude_config().expect("write config"));
        assert_eq!(
            read_value(&custom.join("config.json")),
            serde_json::json!({ "primaryApiKey": "any" })
        );
        assert!(!home.config_path().exists());
    }

    #[test]
    #[serial]
    fn write_creates_missing_config() {
        let home = TestHome::new();

        assert!(write_claude_config().expect("write config"));
        assert_eq!(
            read_value(&home.config_path()),
            serde_json::json!({ "primaryApiKey": "any" })
        );
        assert!(is_claude_config_applied().unwrap());
    }

    #[test]
    #[serial]
    fn write_merges_into_existing_object_and_skips_noop_writes() {
        let home = TestHome::new();
        let path = home.write_config(r#"{"a":1}"#);

        assert!(write_claude_config().expect("write config"));
        let content = fs::read_to_string(&path).unwrap();
        assert_eq!(
            read_value(&path),
            serde_json::json!({ "a": 1, "primaryApiKey": "any" })
        );
        assert!(content.find("\"a\"").unwrap() < content.find("\"primaryApiKey\"").unwrap());

        assert!(!write_claude_config().expect("second write"));
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
    }

    #[test]
    #[serial]
    fn write_rejects_invalid_or_non_object_config_without_writing() {
        for original in ["[1,2]", "{\"a\": 1,", "// comment\n{}", "42"] {
            let home = TestHome::new();
            let path = home.write_config(original);

            let err = write_claude_config().expect_err("invalid config must error");
            assert!(
                matches!(
                    err,
                    AppError::Localized {
                        key: "claude.plugin_config.invalid",
                        ..
                    }
                ),
                "unexpected error for {original:?}: {err:?}"
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
        }
    }

    #[test]
    #[serial]
    fn clear_removes_only_primary_api_key_and_keeps_key_order() {
        let home = TestHome::new();
        let path = home.write_config(r#"{"z":1,"primaryApiKey":"any","b":{"c":2},"a":3}"#);

        assert!(clear_claude_config().expect("clear config"));
        let content = fs::read_to_string(&path).unwrap();
        let value = read_value(&path);
        assert_eq!(
            value,
            serde_json::json!({ "z": 1, "b": { "c": 2 }, "a": 3 })
        );
        let keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, vec!["z", "b", "a"]);
        assert!(!is_claude_config_applied().unwrap());

        assert!(!clear_claude_config().expect("second clear"));
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
    }

    #[test]
    #[serial]
    fn clear_leaves_invalid_config_untouched() {
        for original in ["not json", "[1,2]"] {
            let home = TestHome::new();
            let path = home.write_config(original);

            assert!(!clear_claude_config().expect("clear must not error"));
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
        }
    }

    #[test]
    #[serial]
    fn clear_without_config_is_noop() {
        let home = TestHome::new();
        assert!(!clear_claude_config().expect("clear config"));
        assert!(!home.config_path().exists());
    }
}
