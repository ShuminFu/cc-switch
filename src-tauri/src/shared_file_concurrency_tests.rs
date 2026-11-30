//! CCS-611: one concurrent-edit test per file that another CLI also writes.
//!
//! Each test lets cc-switch start a write, then (through
//! [`super::test_hooks`]) has "the CLI" rewrite the file between cc-switch's
//! read and its atomic replace. The CLI's change must survive: it is either
//! re-read and merged, or (OpenClaw's document editor) the write is refused.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;
use serial_test::serial;

use super::test_hooks::{rewrite_once, set_before_commit};

struct TestHome {
    dir: tempfile::TempDir,
    old_hermes_home: Option<std::ffi::OsString>,
}

impl TestHome {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        let old_hermes_home = std::env::var_os("HERMES_HOME");
        std::env::set_var("HERMES_HOME", dir.path().join(".hermes"));
        Self {
            dir,
            old_hermes_home,
        }
    }

    fn path(&self, rel: &str) -> PathBuf {
        let path = self.dir.path().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        path
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        std::env::remove_var("CC_SWITCH_TEST_HOME");
        match self.old_hermes_home.take() {
            Some(value) => std::env::set_var("HERMES_HOME", value),
            None => std::env::remove_var("HERMES_HOME"),
        }
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

fn stdio_server() -> serde_json::Value {
    json!({"type": "stdio", "command": "npx", "args": ["fs"]})
}

#[test]
#[serial]
fn codex_config_toml_mcp_write_keeps_concurrent_codex_edit() {
    let home = TestHome::new();
    let path = home.path(".codex/config.toml");
    assert_eq!(path, crate::codex_config::get_codex_config_path());
    fs::write(&path, "model = \"gpt-5\"\n").unwrap();
    let _hook = set_before_commit(rewrite_once(
        "model = \"gpt-5\"\n\n[projects.\"/home/u/repo\"]\ntrust_level = \"trusted\"\n".into(),
    ));

    crate::mcp::sync_single_server_to_codex(&Default::default(), "fs", &stdio_server()).unwrap();
    let text = read(&path);
    assert!(text.contains("[projects.\"/home/u/repo\"]"), "{text}");
    assert!(text.contains("[mcp_servers.fs]"), "{text}");
}

#[test]
#[serial]
fn codex_config_toml_mcp_remove_keeps_concurrent_codex_edit() {
    let home = TestHome::new();
    let path = home.path(".codex/config.toml");
    fs::write(
        &path,
        "model = \"gpt-5\"\n\n[mcp_servers.fs]\ncommand = \"npx\"\n",
    )
    .unwrap();
    let _hook = set_before_commit(rewrite_once(
        "model = \"gpt-5\"\nmodel_reasoning_effort = \"high\"\n\n[mcp_servers.fs]\ncommand = \"npx\"\n"
            .into(),
    ));

    crate::mcp::remove_server_from_codex("fs").unwrap();
    let text = read(&path);
    assert!(text.contains("model_reasoning_effort"), "{text}");
    assert!(!text.contains("mcp_servers.fs"), "{text}");
}

#[test]
#[serial]
fn grok_config_toml_mcp_write_keeps_concurrent_grok_edit() {
    let home = TestHome::new();
    let path = crate::grok_config::get_grok_config_path();
    assert!(path.starts_with(home.dir.path()), "{}", path.display());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "model = \"grok-4\"\n").unwrap();
    let _hook = set_before_commit(rewrite_once(
        "model = \"grok-4\"\ntheme = \"dark-concurrent\"\n".into(),
    ));

    crate::mcp::sync_single_server_to_grokbuild(&Default::default(), "fs", &stdio_server())
        .unwrap();
    let text = read(&path);
    assert!(text.contains("dark-concurrent"), "{text}");
    assert!(text.contains("[mcp_servers.fs]"), "{text}");
}

#[test]
#[serial]
fn opencode_json_write_keeps_concurrent_opencode_edit() {
    let home = TestHome::new();
    let path = crate::opencode_config::get_opencode_config_path();
    assert!(path.starts_with(home.dir.path()), "{}", path.display());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{\n  // mine\n  \"theme\": \"dark\"\n}\n").unwrap();
    let _hook = set_before_commit(rewrite_once(
        "{\n  // mine\n  \"theme\": \"light\",\n  \"autoupdate\": false\n}\n".into(),
    ));

    crate::opencode_config::set_mcp_server("fs", json!({"type": "local", "command": ["npx"]}))
        .unwrap();
    let text = read(&path);
    let value = crate::json5_doc::parse_value(&text).unwrap();
    assert_eq!(value["theme"], "light", "{text}");
    assert_eq!(value["autoupdate"], false, "{text}");
    assert_eq!(value["mcp"]["fs"]["type"], "local", "{text}");
    assert!(text.contains("// mine"), "{text}");
}

#[test]
#[serial]
fn hermes_config_yaml_write_keeps_concurrent_hermes_edit() {
    let home = TestHome::new();
    let path = crate::hermes_config::get_hermes_config_path();
    assert!(path.starts_with(home.dir.path()), "{}", path.display());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "display:\n  skin: default\n").unwrap();
    let _hook = set_before_commit(rewrite_once(
        "display:\n  skin: concurrent-skin\nterminal:\n  backend: local\n".into(),
    ));

    let outcome =
        crate::hermes_config::set_model_config(&crate::hermes_config::HermesModelConfig {
            default: Some("m-1".to_string()),
            provider: Some("p".to_string()),
            ..Default::default()
        })
        .unwrap();
    let text = read(&path);
    assert!(text.contains("concurrent-skin"), "{text}");
    assert!(text.contains("backend: local"), "{text}");
    assert!(text.contains("m-1"), "{text}");
    // The backup holds the bytes that were actually replaced.
    let backup = outcome.backup_path.expect("backup of replaced config");
    assert!(read(Path::new(&backup)).contains("concurrent-skin"));
}

#[test]
#[serial]
fn openclaw_json_write_refuses_concurrent_openclaw_edit() {
    let home = TestHome::new();
    let path = crate::openclaw_config::get_openclaw_config_path();
    assert!(path.starts_with(home.dir.path()), "{}", path.display());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{\n  models: { mode: 'merge', providers: {} },\n}\n").unwrap();
    let concurrent = "{\n  models: { mode: 'merge', providers: {} },\n  gateway: { port: 1 },\n}\n";
    let _hook = set_before_commit(rewrite_once(concurrent.into()));

    let mut env = std::collections::HashMap::new();
    env.insert("TOKEN".to_string(), json!("v"));
    let err = crate::openclaw_config::set_env_config(&crate::openclaw_config::OpenClawEnvConfig {
        vars: env,
    })
    .unwrap_err();
    assert!(err.to_string().contains("changed on disk"), "{err}");
    assert_eq!(
        read(&path),
        concurrent,
        "the CLI's edit is never overwritten"
    );
}

#[test]
#[serial]
fn gemini_settings_mcp_write_keeps_concurrent_gemini_edit() {
    let home = TestHome::new();
    let path = home.path(".gemini/settings.json");
    assert_eq!(path, crate::gemini_config::get_gemini_settings_path());
    fs::write(&path, "{ \"ui\": { \"theme\": \"dark\" } }\n").unwrap();
    let _hook = set_before_commit(rewrite_once(
        "{ \"ui\": { \"theme\": \"light\" } }\n".into(),
    ));
    crate::mcp::sync_single_server_to_gemini(&Default::default(), "fs", &stdio_server()).unwrap();
    let value = crate::json5_doc::parse_value(&read(&path)).unwrap();
    assert_eq!(value["ui"]["theme"], "light");
    assert_eq!(value["mcpServers"]["fs"]["command"], "npx");
}

#[test]
#[serial]
fn claude_json_mcp_write_keeps_concurrent_claude_edit() {
    let home = TestHome::new();
    let path = crate::config::get_claude_mcp_path();
    assert!(path.starts_with(home.dir.path()), "{}", path.display());
    fs::write(&path, "{\"numStartups\": 1}").unwrap();
    let _hook = set_before_commit(rewrite_once(
        "{\"numStartups\": 2, \"tipsHistory\": {\"a\": 1}}".into(),
    ));
    crate::claude_mcp::upsert_mcp_server("fs", stdio_server()).unwrap();
    let value: serde_json::Value = serde_json::from_str(&read(&path)).unwrap();
    assert_eq!(value["numStartups"], 2);
    assert_eq!(value["tipsHistory"]["a"], 1);
    assert_eq!(value["mcpServers"]["fs"]["command"], "npx");
}
