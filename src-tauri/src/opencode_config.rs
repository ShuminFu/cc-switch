use crate::config::write_text_file;
use crate::error::AppError;
use crate::provider::OpenCodeProviderConfig;
use crate::settings::get_opencode_override_dir;
use indexmap::IndexMap;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::Mutex;

/// 串行化进程内对 opencode.json 的读-改-写（供应商切换与 MCP 同步可能并发）
static OPENCODE_WRITE_LOCK: Mutex<()> = Mutex::new(());

const STANDARD_OMO_PLUGIN_PREFIXES: [&str; 2] = ["oh-my-openagent", "oh-my-opencode"];
const SLIM_OMO_PLUGIN_PREFIXES: [&str; 1] = ["oh-my-opencode-slim"];

fn matches_plugin_prefix(plugin_name: &str, prefix: &str) -> bool {
    plugin_name == prefix
        || plugin_name
            .strip_prefix(prefix)
            .map(|suffix| suffix.starts_with('@'))
            .unwrap_or(false)
}

fn matches_any_plugin_prefix(plugin_name: &str, prefixes: &[&str]) -> bool {
    prefixes
        .iter()
        .any(|prefix| matches_plugin_prefix(plugin_name, prefix))
}

fn canonicalize_plugin_name(plugin_name: &str) -> String {
    if let Some(suffix) = plugin_name.strip_prefix("oh-my-opencode") {
        if suffix.is_empty() || suffix.starts_with('@') {
            return format!("oh-my-openagent{suffix}");
        }
    }
    plugin_name.to_string()
}

pub fn get_opencode_dir() -> PathBuf {
    if let Some(override_dir) = get_opencode_override_dir() {
        return override_dir;
    }

    crate::config::get_home_dir()
        .join(".config")
        .join("opencode")
}

pub fn get_opencode_config_path() -> PathBuf {
    get_opencode_dir().join("opencode.json")
}

/// 获取 OpenCode SQLite 数据库路径
/// 优先级: OPENCODE_DB 环境变量 > XDG_DATA_HOME > ~/.local/share/opencode
pub fn get_opencode_db_path() -> PathBuf {
    // 支持 OPENCODE_DB 环境变量覆盖（忽略空字符串）
    if let Ok(custom_path) = std::env::var("OPENCODE_DB") {
        if !custom_path.is_empty() {
            let path = PathBuf::from(&custom_path);
            if path.is_absolute() {
                return path;
            }
            // 相对路径基于数据目录
            return get_opencode_data_dir().join(path);
        }
    }

    get_opencode_data_dir().join("opencode.db")
}

fn get_opencode_data_dir() -> PathBuf {
    // 尊重 XDG_DATA_HOME（按 XDG 规范，空字符串视为未设置）
    if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
        if !xdg_data.is_empty() {
            return PathBuf::from(xdg_data).join("opencode");
        }
    }

    // OpenCode 使用 xdg-basedir，不遵守 macOS/Windows 平台约定，
    // 所有平台默认都落在 ~/.local/share/opencode
    crate::config::get_home_dir()
        .join(".local")
        .join("share")
        .join("opencode")
}

pub fn read_opencode_config() -> Result<Value, AppError> {
    let path = get_opencode_config_path();

    if !path.exists() {
        return Ok(json!({
            "$schema": "https://opencode.ai/config.json"
        }));
    }

    let content = std::fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?;
    json5::from_str(&content).map_err(|e| {
        AppError::Config(format!(
            "Failed to parse OpenCode config: {}: {e}",
            path.display()
        ))
    })
}

/// 写入 opencode.json，保持传入值的键顺序（不做字母排序）
///
/// 文件按 JSON5 读取，写回时为标准 JSON，原文件中的注释会丢失。
pub fn write_opencode_config(config: &Value) -> Result<(), AppError> {
    let path = get_opencode_config_path();
    let json =
        serde_json::to_string_pretty(config).map_err(|e| AppError::JsonSerialize { source: e })?;
    write_text_file(&path, &json)?;

    log::debug!("OpenCode config written to {path:?}");
    Ok(())
}

/// 在进程内写锁下对 opencode.json 读-改-写；内容未变化时不写文件，返回是否写入
///
/// `f` 只能修改传入的配置，不得再调用本模块的写入函数（写锁不可重入）。
fn update_opencode_config(
    f: impl FnOnce(&mut Value) -> Result<(), AppError>,
) -> Result<bool, AppError> {
    let _guard = OPENCODE_WRITE_LOCK.lock().unwrap_or_else(|poisoned| {
        log::warn!("OpenCode config write lock was poisoned; continuing");
        poisoned.into_inner()
    });

    let mut config = read_opencode_config()?;
    if !config.is_object() {
        return Err(AppError::Config(format!(
            "OpenCode config root must be a JSON object: {}",
            get_opencode_config_path().display()
        )));
    }

    let original = config.clone();
    f(&mut config)?;
    if config == original {
        return Ok(false);
    }

    write_opencode_config(&config)?;
    Ok(true)
}

/// 返回根对象下 `key` 对应的对象（缺失或为 null 时创建为空对象）
fn object_section<'a>(
    config: &'a mut Value,
    key: &str,
) -> Result<&'a mut Map<String, Value>, AppError> {
    let section = config
        .as_object_mut()
        .ok_or_else(|| AppError::Config("OpenCode config root must be a JSON object".into()))?
        .entry(key)
        .or_insert(Value::Null);
    if section.is_null() {
        *section = json!({});
    }
    section.as_object_mut().ok_or_else(|| {
        AppError::Config(format!(
            "OpenCode config field `{key}` must be a JSON object"
        ))
    })
}

/// 从根对象下 `key` 对象中删除 `id`（保持其余键的顺序）
fn remove_from_section(config: &mut Value, key: &str, id: &str) {
    if let Some(section) = config.get_mut(key).and_then(Value::as_object_mut) {
        section.shift_remove(id);
    }
}

pub fn get_providers() -> Result<Map<String, Value>, AppError> {
    let config = read_opencode_config()?;
    Ok(config
        .get("provider")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default())
}

pub fn set_provider(id: &str, config: Value) -> Result<(), AppError> {
    update_opencode_config(|full_config| {
        object_section(full_config, "provider")?.insert(id.to_string(), config);
        Ok(())
    })?;
    Ok(())
}

pub fn remove_provider(id: &str) -> Result<(), AppError> {
    update_opencode_config(|config| {
        remove_from_section(config, "provider", id);
        Ok(())
    })?;
    Ok(())
}

pub fn get_typed_providers() -> Result<IndexMap<String, OpenCodeProviderConfig>, AppError> {
    let providers = get_providers()?;
    let mut result = IndexMap::new();

    for (id, value) in providers {
        match serde_json::from_value::<OpenCodeProviderConfig>(value.clone()) {
            Ok(config) => {
                result.insert(id, config);
            }
            Err(e) => {
                log::warn!("Failed to parse provider '{id}': {e}");
            }
        }
    }

    Ok(result)
}

pub fn set_typed_provider(id: &str, config: &OpenCodeProviderConfig) -> Result<(), AppError> {
    let value = serde_json::to_value(config).map_err(|e| AppError::JsonSerialize { source: e })?;
    set_provider(id, value)
}

pub fn get_mcp_servers() -> Result<Map<String, Value>, AppError> {
    let config = read_opencode_config()?;
    Ok(config
        .get("mcp")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default())
}

/// 在同一次加锁的读-改-写中，用 `f(当前 live 条目)` 的结果替换 `mcp.<id>`
pub fn update_mcp_server(
    id: &str,
    f: impl FnOnce(Option<&Value>) -> Value,
) -> Result<(), AppError> {
    update_opencode_config(|config| {
        let mcp = object_section(config, "mcp")?;
        let updated = f(mcp.get(id));
        mcp.insert(id.to_string(), updated);
        Ok(())
    })?;
    Ok(())
}

pub fn remove_mcp_server(id: &str) -> Result<(), AppError> {
    update_opencode_config(|config| {
        remove_from_section(config, "mcp", id);
        Ok(())
    })?;
    Ok(())
}

pub fn add_plugin(plugin_name: &str) -> Result<(), AppError> {
    let normalized_plugin_name = canonicalize_plugin_name(plugin_name);
    let is_omo_plugin =
        matches_any_plugin_prefix(&normalized_plugin_name, &STANDARD_OMO_PLUGIN_PREFIXES)
            || matches_any_plugin_prefix(&normalized_plugin_name, &SLIM_OMO_PLUGIN_PREFIXES);

    update_opencode_config(|config| {
        match config.get_mut("plugin").and_then(|v| v.as_array_mut()) {
            Some(arr) => {
                // Mutual exclusion: standard OMO and OMO Slim cannot coexist as plugins.
                // The plugin being added keeps its position when it is already present.
                if is_omo_plugin {
                    arr.retain(|v| {
                        v.as_str()
                            .map(|s| {
                                s == normalized_plugin_name
                                    || (!matches_any_plugin_prefix(
                                        s,
                                        &STANDARD_OMO_PLUGIN_PREFIXES,
                                    ) && !matches_any_plugin_prefix(
                                        s,
                                        &SLIM_OMO_PLUGIN_PREFIXES,
                                    ))
                            })
                            .unwrap_or(true)
                    });
                }

                let already_exists = arr
                    .iter()
                    .any(|v| v.as_str() == Some(normalized_plugin_name.as_str()));
                if !already_exists {
                    arr.push(Value::String(normalized_plugin_name));
                }
            }
            None => {
                config["plugin"] = json!([normalized_plugin_name]);
            }
        }
        Ok(())
    })?;
    Ok(())
}

pub fn remove_plugins_by_prefixes(prefixes: &[&str]) -> Result<(), AppError> {
    update_opencode_config(|config| {
        let Some(arr) = config.get_mut("plugin").and_then(|v| v.as_array_mut()) else {
            return Ok(());
        };
        let before = arr.len();
        arr.retain(|v| {
            v.as_str()
                .map(|s| !matches_any_plugin_prefix(s, prefixes))
                .unwrap_or(true)
        });

        // Only drop the key when this call emptied it: a user's own `"plugin": []`
        // is no reason to rewrite the file (which would also drop its comments).
        if arr.is_empty() && before > 0 {
            if let Some(obj) = config.as_object_mut() {
                obj.shift_remove("plugin");
            }
        }
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;
    use std::fs;
    use std::path::Path;

    /// 将 CC_SWITCH_TEST_HOME 指向临时目录；析构时恢复设置与原环境变量
    struct TestHome {
        dir: tempfile::TempDir,
        original: Option<std::ffi::OsString>,
    }

    impl TestHome {
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let original = std::env::var_os("CC_SWITCH_TEST_HOME");
            std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            crate::settings::reload_settings().expect("reload settings");
            Self { dir, original }
        }

        fn config_path(&self) -> PathBuf {
            let path = self
                .dir
                .path()
                .join(".config")
                .join("opencode")
                .join("opencode.json");
            assert_eq!(get_opencode_config_path(), path);
            path
        }

        fn write(&self, content: &str) -> PathBuf {
            let path = self.config_path();
            fs::create_dir_all(path.parent().unwrap()).expect("create opencode dir");
            fs::write(&path, content).expect("seed opencode.json");
            path
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            let _ = crate::settings::update_settings(crate::settings::AppSettings::default());
            match self.original.take() {
                Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
                None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    fn read_value(path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).expect("read file")).expect("parse")
    }

    fn keys(value: &Value) -> Vec<&str> {
        value
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect()
    }

    /// 内容、修改时间与 inode（unix）：write_text_file 的原子替换总会换成新 inode
    fn snapshot(path: &Path) -> (Vec<u8>, std::time::SystemTime, Option<u64>) {
        let meta = fs::metadata(path).expect("metadata");
        #[cfg(unix)]
        let ino = {
            use std::os::unix::fs::MetadataExt;
            Some(meta.ino())
        };
        #[cfg(not(unix))]
        let ino = None;
        (
            fs::read(path).expect("read file"),
            meta.modified().expect("mtime"),
            ino,
        )
    }

    const SEED: &str = r#"{
  // user config
  "theme": "tokyonight",
  "provider": {
    "zeta": { "npm": "@ai-sdk/openai-compatible", "options": { "baseURL": "https://z" } },
    "alpha": { "npm": "@ai-sdk/anthropic" },
  },
  "mcp": {
    "m-srv": { "type": "local", "command": ["m"], "enabled": false, "timeout": 9000 },
  },
  "plugin": ["oh-my-openagent@1.0.0", "other-plugin"],
  "agent": { "build": { "model": "x" }, "plan": { "model": "y" } },
}"#;

    #[test]
    #[serial]
    fn set_provider_keeps_user_key_order_and_appends_new_provider() {
        let home = TestHome::new();
        let path = home.write(SEED);

        set_provider("new", json!({ "npm": "@ai-sdk/openai", "name": "New" })).unwrap();
        let written = read_value(&path);
        assert_eq!(
            keys(&written),
            vec!["theme", "provider", "mcp", "plugin", "agent"]
        );
        assert_eq!(keys(&written["provider"]), vec!["zeta", "alpha", "new"]);
        assert_eq!(keys(&written["provider"]["new"]), vec!["npm", "name"]);
        assert_eq!(keys(&written["agent"]), vec!["build", "plan"]);

        set_provider("zeta", json!({ "npm": "@ai-sdk/openai-compatible" })).unwrap();
        let written = read_value(&path);
        assert_eq!(keys(&written["provider"]), vec!["zeta", "alpha", "new"]);

        remove_provider("zeta").unwrap();
        let written = read_value(&path);
        assert_eq!(keys(&written["provider"]), vec!["alpha", "new"]);
    }

    #[test]
    #[serial]
    fn noop_updates_do_not_touch_the_file() {
        let home = TestHome::new();
        let path = home.write(SEED);
        let before = snapshot(&path);

        remove_provider("missing").unwrap();
        remove_mcp_server("missing").unwrap();
        add_plugin("other-plugin").unwrap();
        // An OMO plugin that is already present must not be moved to the end.
        add_plugin("oh-my-openagent@1.0.0").unwrap();
        remove_plugins_by_prefixes(&["not-installed"]).unwrap();
        set_provider("alpha", json!({ "npm": "@ai-sdk/anthropic" })).unwrap();

        assert_eq!(snapshot(&path), before);
    }

    #[test]
    #[serial]
    fn removing_plugins_from_an_empty_plugin_list_does_not_write() {
        let home = TestHome::new();
        let path = home.write("{\n  // keep me\n  \"plugin\": [],\n}");
        let before = snapshot(&path);

        remove_plugins_by_prefixes(&["oh-my-openagent"]).unwrap();
        assert_eq!(snapshot(&path), before);
    }

    #[test]
    #[serial]
    fn removals_without_a_config_file_do_not_create_it() {
        let home = TestHome::new();
        let path = home.config_path();

        remove_provider("missing").unwrap();
        remove_mcp_server("missing").unwrap();
        remove_plugins_by_prefixes(&["oh-my-openagent"]).unwrap();
        assert!(!path.exists());

        set_provider("p", json!({ "npm": "x" })).unwrap();
        assert_eq!(
            read_value(&path),
            json!({
                "$schema": "https://opencode.ai/config.json",
                "provider": { "p": { "npm": "x" } }
            })
        );
    }

    #[test]
    #[serial]
    fn add_plugin_enforces_omo_mutual_exclusion() {
        let home = TestHome::new();
        let path = home.write(SEED);

        add_plugin("oh-my-opencode-slim").unwrap();
        assert_eq!(
            read_value(&path)["plugin"],
            json!(["other-plugin", "oh-my-opencode-slim"])
        );

        add_plugin("oh-my-opencode@2.0.0").unwrap();
        assert_eq!(
            read_value(&path)["plugin"],
            json!(["other-plugin", "oh-my-openagent@2.0.0"])
        );

        remove_plugins_by_prefixes(&["oh-my-openagent", "other-plugin"]).unwrap();
        assert!(read_value(&path).get("plugin").is_none());
    }

    #[test]
    #[serial]
    fn update_mcp_server_passes_the_live_entry() {
        let home = TestHome::new();
        let path = home.write(SEED);

        update_mcp_server("m-srv", |existing| {
            let existing = existing.expect("live entry is passed to the closure");
            assert_eq!(existing["timeout"], json!(9000));
            json!({ "type": "local", "command": ["m2"], "enabled": existing["enabled"].clone() })
        })
        .unwrap();
        update_mcp_server("fresh", |existing| {
            assert!(existing.is_none());
            json!({ "type": "remote", "url": "https://f" })
        })
        .unwrap();

        let written = read_value(&path);
        assert_eq!(
            written["mcp"]["m-srv"],
            json!({ "type": "local", "command": ["m2"], "enabled": false })
        );
        assert_eq!(keys(&written["mcp"]), vec!["m-srv", "fresh"]);
    }

    #[test]
    #[serial]
    fn typed_provider_round_trip_keeps_map_order() {
        let home = TestHome::new();
        let path = home.write(SEED);

        let model_ids = ["zeta", "alpha", "mike", "bravo", "quebec", "delta", "kilo"];
        let models: Map<String, Value> = model_ids
            .iter()
            .map(|id| {
                (
                    id.to_string(),
                    json!({ "name": id, "zz": 1, "aa": 2, "options": { "z": 1, "a": 2 } }),
                )
            })
            .collect();
        let typed: OpenCodeProviderConfig = serde_json::from_value(json!({
            "npm": "@ai-sdk/openai-compatible",
            "options": {
                "baseURL": "https://x",
                "headers": { "X-Z": "1", "X-A": "2", "X-M": "3" },
                "timeout": 1,
                "setCacheKey": true,
                "zz": 1,
                "aa": 2
            },
            "models": models
        }))
        .expect("typed provider");

        set_typed_provider("typed", &typed).unwrap();
        let written = read_value(&path);
        let entry = &written["provider"]["typed"];
        assert_eq!(keys(&entry["models"]), model_ids);
        assert_eq!(
            keys(&entry["models"]["mike"]),
            vec!["name", "options", "zz", "aa"]
        );
        assert_eq!(keys(&entry["models"]["mike"]["options"]), vec!["z", "a"]);
        assert_eq!(
            keys(&entry["options"]),
            vec!["baseURL", "headers", "timeout", "setCacheKey", "zz", "aa"]
        );
        assert_eq!(
            keys(&entry["options"]["headers"]),
            vec!["X-Z", "X-A", "X-M"]
        );

        let read_back = get_typed_providers().unwrap();
        assert_eq!(
            read_back["typed"]
                .models
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            model_ids
        );
    }

    #[test]
    #[serial]
    fn concurrent_set_provider_calls_do_not_lose_updates() {
        let home = TestHome::new();
        let path = home.write(SEED);

        let handles: Vec<_> = ["a", "b"]
            .into_iter()
            .map(|prefix| {
                std::thread::spawn(move || {
                    for i in 0..20 {
                        set_provider(&format!("{prefix}-{i}"), json!({ "npm": prefix }))
                            .expect("set provider");
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("writer thread");
        }

        let written = read_value(&path);
        let providers = written["provider"].as_object().expect("provider map");
        for prefix in ["a", "b"] {
            for i in 0..20 {
                assert!(
                    providers.contains_key(&format!("{prefix}-{i}")),
                    "{prefix}-{i} was lost"
                );
            }
        }
        assert_eq!(providers.len(), 42);
    }

    #[test]
    #[serial]
    fn non_object_root_is_rejected_without_writing() {
        let home = TestHome::new();
        let path = home.write("[1, 2]");

        assert!(set_provider("p", json!({})).is_err());
        assert!(add_plugin("x").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "[1, 2]");
    }
}
