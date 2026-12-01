//! MCP 投影目标：每个支持 MCP 的应用一个实现（REF-10 的 MCP 部分）。
//!
//! `McpService` 原先在 upsert / remove / 批量投影三处各写一遍
//! `match app`，并用 `matches!(app, OpenClaw | ClaudeDesktop)` 硬编码跳过。
//! 现在统一由 [`mcp_target`] 分派：不支持 MCP 的应用返回 `None`；
//! 注册表与 `AppType::capabilities().mcp` 由测试保持一致。

use serde_json::Value;

use crate::app_config::AppType;
use crate::error::AppError;
use crate::mcp;

/// 单个应用的 MCP live 配置写入
pub(crate) trait McpTarget: Send + Sync {
    /// 写入/覆盖单个服务器
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError>;
    /// 删除单个服务器
    fn remove(&self, id: &str) -> Result<(), AppError>;
    /// 整批投影：`upserts` 写入，`removes` 删除，其余条目保持不变。
    /// 默认逐个调用；配置为单个 JSON/TOML 文件的应用覆盖为一次读写（MCP-09）。
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        for (id, spec) in upserts {
            self.upsert(id, spec)?;
        }
        for id in removes {
            self.remove(id)?;
        }
        Ok(())
    }
}

struct ClaudeMcp;
struct CodexMcp;
struct GeminiMcp;
struct GrokMcp;
struct OpenCodeMcp;
struct HermesMcp;
struct OpenClawMcp;

impl McpTarget for ClaudeMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_claude(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_claude(id)
    }
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        mcp::project_servers_to_claude(upserts, removes)
    }
}

impl McpTarget for CodexMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        // Codex 使用 TOML 格式
        mcp::sync_single_server_to_codex(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_codex(id)
    }
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        mcp::project_servers_to_codex(upserts, removes)
    }
}

impl McpTarget for GeminiMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_gemini(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_gemini(id)
    }
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        mcp::project_servers_to_gemini(upserts, removes)
    }
}

impl McpTarget for GrokMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_grokbuild(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_grokbuild(id)
    }
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        mcp::project_servers_to_grokbuild(upserts, removes)
    }
}

impl McpTarget for OpenCodeMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_opencode(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_opencode(id)
    }
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        mcp::project_servers_to_opencode(upserts, removes)
    }
}

impl McpTarget for HermesMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_hermes(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_hermes(id)
    }
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        mcp::project_servers_to_hermes(upserts, removes)
    }
}

impl McpTarget for OpenClawMcp {
    fn upsert(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        mcp::sync_single_server_to_openclaw(&Default::default(), id, spec)
    }
    fn remove(&self, id: &str) -> Result<(), AppError> {
        mcp::remove_server_from_openclaw(id)
    }
    fn project(&self, upserts: &[(&str, &Value)], removes: &[&str]) -> Result<(), AppError> {
        mcp::project_servers_to_openclaw(upserts, removes)
    }
}

/// 应用 → MCP 投影目标；不支持 MCP 的应用返回 `None`
pub(crate) fn mcp_target(app: &AppType) -> Option<&'static dyn McpTarget> {
    match app {
        AppType::Claude => Some(&ClaudeMcp),
        AppType::Codex => Some(&CodexMcp),
        AppType::Gemini => Some(&GeminiMcp),
        AppType::GrokBuild => Some(&GrokMcp),
        AppType::OpenCode => Some(&OpenCodeMcp),
        AppType::Hermes => Some(&HermesMcp),
        // OpenClaw 2026.11 起在 openclaw.json 的 `mcp.servers` 保存 MCP（FEAT-10）
        AppType::OpenClaw => Some(&OpenClawMcp),
        // Claude Desktop 3P 配置不使用 CC Switch 的 MCP 同步
        AppType::ClaudeDesktop => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestHome {
        _dir: tempfile::TempDir,
        prev: Vec<(&'static str, Option<std::ffi::OsString>)>,
    }

    impl TestHome {
        fn new() -> (Self, std::path::PathBuf) {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path().to_path_buf();
            let mut prev = Vec::new();
            for key in ["CC_SWITCH_TEST_HOME", "XDG_CONFIG_HOME", "HERMES_HOME"] {
                prev.push((key, std::env::var_os(key)));
            }
            std::env::set_var("CC_SWITCH_TEST_HOME", &home);
            std::env::remove_var("XDG_CONFIG_HOME");
            std::env::remove_var("HERMES_HOME");
            (Self { _dir: dir, prev }, home)
        }
    }

    impl Drop for TestHome {
        fn drop(&mut self) {
            for (key, value) in self.prev.drain(..) {
                match value {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
    }

    /// MCP-09: Grok / OpenCode / Hermes project the whole batch in one write,
    /// keep unmanaged entries, and leave the file untouched on a no-op run.
    #[test]
    #[serial_test::serial]
    fn batch_projection_writes_once_and_keeps_unmanaged_entries() {
        let (_guard, home) = TestHome::new();

        let grok = home.join(".grok").join("config.toml");
        std::fs::create_dir_all(grok.parent().unwrap()).unwrap();
        std::fs::write(
            &grok,
            "model = \"grok-4\"\n\n[mcp_servers.manual]\ncommand = \"manual\"\n\n[mcp_servers.stale]\ncommand = \"old\"\n",
        )
        .unwrap();

        let opencode = home.join(".config").join("opencode").join("opencode.json");
        std::fs::create_dir_all(opencode.parent().unwrap()).unwrap();
        std::fs::write(
            &opencode,
            r#"{
  // user comment
  "mcp": {
    "manual": {"type": "local", "command": ["manual"]},
    "stale": {"type": "local", "command": ["old"]},
    "managed": {"type": "local", "command": ["prev"], "timeout": 9000}
  }
}
"#,
        )
        .unwrap();

        let hermes = crate::hermes_config::get_hermes_config_path();
        std::fs::create_dir_all(hermes.parent().unwrap()).unwrap();
        std::fs::write(
            &hermes,
            "model:\n  default: x\nmcp_servers:\n  manual:\n    command: manual\n  stale:\n    command: old\n",
        )
        .unwrap();

        let spec = serde_json::json!({"type": "stdio", "command": "npx", "args": ["-y", "pkg"]});
        let spec2 = serde_json::json!({"type": "http", "url": "https://example.com/mcp"});
        let upserts: Vec<(&str, &Value)> = vec![("managed", &spec), ("remote", &spec2)];
        let removes = ["stale"];

        for app in [AppType::GrokBuild, AppType::OpenCode, AppType::Hermes] {
            mcp_target(&app)
                .unwrap()
                .project(&upserts, &removes)
                .unwrap_or_else(|e| panic!("{app:?}: {e}"));
        }

        let grok_text = std::fs::read_to_string(&grok).unwrap();
        let doc: toml::Table = toml::from_str(&grok_text).unwrap();
        let servers = doc["mcp_servers"].as_table().unwrap();
        assert!(servers.contains_key("manual"));
        assert!(servers.contains_key("managed"));
        assert!(servers.contains_key("remote"));
        assert!(!servers.contains_key("stale"));
        assert_eq!(doc["model"].as_str(), Some("grok-4"));

        let oc_text = std::fs::read_to_string(&opencode).unwrap();
        assert!(oc_text.contains("// user comment"), "{oc_text}");
        let oc: Value = json5::from_str(&oc_text).unwrap();
        assert!(oc["mcp"].get("manual").is_some());
        assert!(oc["mcp"].get("stale").is_none());
        assert!(oc["mcp"].get("remote").is_some());
        assert_eq!(oc["mcp"]["managed"]["command"][0], "npx");
        assert_eq!(
            oc["mcp"]["managed"]["timeout"], 9000,
            "OpenCode-only field kept"
        );

        let hermes_text = std::fs::read_to_string(&hermes).unwrap();
        let hy: serde_yaml::Value = serde_yaml::from_str(&hermes_text).unwrap();
        let hs = hy["mcp_servers"].as_mapping().unwrap();
        assert!(hs.contains_key("manual"));
        assert!(hs.contains_key("managed"));
        assert!(hs.contains_key("remote"));
        assert!(!hs.contains_key("stale"));
        assert_eq!(hy["model"]["default"].as_str(), Some("x"));

        // A second, identical projection must not touch any of the files.
        let files = [grok.clone(), opencode.clone(), hermes.clone()];
        let before: Vec<_> = files
            .iter()
            .map(|p| {
                (
                    std::fs::read(p).unwrap(),
                    std::fs::metadata(p).unwrap().modified().unwrap(),
                )
            })
            .collect();
        std::thread::sleep(std::time::Duration::from_millis(20));
        for app in [AppType::GrokBuild, AppType::OpenCode, AppType::Hermes] {
            mcp_target(&app)
                .unwrap()
                .project(&upserts, &removes)
                .unwrap();
        }
        for (path, (bytes, mtime)) in files.iter().zip(before) {
            assert_eq!(std::fs::read(path).unwrap(), bytes, "{path:?}");
            assert_eq!(
                std::fs::metadata(path).unwrap().modified().unwrap(),
                mtime,
                "{path:?} rewritten on a no-op projection"
            );
        }
    }

    /// FEAT-10: OpenClaw `mcp.servers` projection keeps comments, other root
    /// sections, other `mcp` keys, unmanaged servers and OpenClaw-only fields;
    /// import reads the entries back; a no-op projection does not rewrite.
    #[test]
    #[serial_test::serial]
    fn openclaw_projection_round_trips_and_preserves_the_file() {
        let (_guard, home) = TestHome::new();
        let path = crate::openclaw_config::get_openclaw_config_path();
        assert!(path.starts_with(&home), "{path:?}");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"{
  // user comment
  models: { mode: 'merge', providers: {} },
  mcp: {
    sessionIdleTtlMs: 60000,
    servers: {
      manual: { command: 'manual' },
      stale: { command: 'old' },
      managed: { url: 'https://old.example/mcp', transport: 'sse', enabled: false, requestTimeoutMs: 20000, auth: 'oauth' },
    },
  },
}
"#,
        )
        .unwrap();

        let stdio = serde_json::json!({
            "type": "stdio", "command": "npx", "args": ["-y", "pkg"], "env": {"K": "v"}
        });
        let remote = serde_json::json!({
            "type": "http", "url": "https://new.example/mcp", "headers": {"Authorization": "Bearer t"}
        });
        let upserts: Vec<(&str, &Value)> = vec![("local", &stdio), ("managed", &remote)];
        let removes = vec!["stale"];
        let target = mcp_target(&AppType::OpenClaw).unwrap();
        target.project(&upserts, &removes).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("// user comment"), "{text}");
        let cfg: Value = json5::from_str(&text).unwrap();
        assert_eq!(cfg["models"]["mode"], "merge");
        assert_eq!(cfg["mcp"]["sessionIdleTtlMs"], 60000);
        let servers = &cfg["mcp"]["servers"];
        assert_eq!(servers["manual"]["command"], "manual");
        assert!(servers.get("stale").is_none());
        assert_eq!(
            servers["local"],
            serde_json::json!({"command": "npx", "args": ["-y", "pkg"], "env": {"K": "v"}})
        );
        assert_eq!(servers["managed"]["url"], "https://new.example/mcp");
        assert_eq!(servers["managed"]["transport"], "streamable-http");
        assert_eq!(servers["managed"]["headers"]["Authorization"], "Bearer t");
        assert_eq!(
            servers["managed"]["enabled"], false,
            "OpenClaw-only field kept"
        );
        assert_eq!(servers["managed"]["requestTimeoutMs"], 20000);
        assert_eq!(servers["managed"]["auth"], "oauth");
        assert!(servers["managed"].get("type").is_none());
        // Manual check against a real OpenClaw: copy the projected file out and
        // run `openclaw config validate` / `openclaw mcp list` on it.
        if let Some(dump) = std::env::var_os("CC_SWITCH_OPENCLAW_MCP_DUMP") {
            std::fs::copy(&path, dump).unwrap();
        }

        // Import reads the same entries back in the unified format
        let mut config = crate::app_config::MultiAppConfig::default();
        let imported = mcp::import_from_openclaw(&mut config).unwrap();
        assert_eq!(imported, 3);
        let imported = config.mcp.servers.as_ref().unwrap();
        assert_eq!(imported["local"].server, stdio);
        assert_eq!(imported["managed"].server, remote);
        assert!(imported["manual"].apps.openclaw && !imported["manual"].apps.claude);

        // No-op projection leaves the file untouched
        let before = std::fs::read(&path).unwrap();
        let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        target.project(&upserts, &removes).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), mtime);

        target.remove("local").unwrap();
        let cfg: Value = json5::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(cfg["mcp"]["servers"].get("local").is_none());
        assert!(cfg["mcp"]["servers"].get("manual").is_some());
    }

    /// Without an OpenClaw directory nothing is created
    #[test]
    #[serial_test::serial]
    fn openclaw_projection_skips_missing_install() {
        let (_guard, _home) = TestHome::new();
        let stdio = serde_json::json!({"type": "stdio", "command": "x"});
        mcp_target(&AppType::OpenClaw)
            .unwrap()
            .project(&[("a", &stdio)], &[])
            .unwrap();
        assert!(!crate::openclaw_config::get_openclaw_dir().exists());
    }

    #[test]
    fn registry_matches_mcp_capability() {
        for app in AppType::all() {
            assert_eq!(
                mcp_target(&app).is_some(),
                app.capabilities().mcp,
                "{app:?}"
            );
        }
    }
}
