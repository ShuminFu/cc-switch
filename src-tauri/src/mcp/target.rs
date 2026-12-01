//! Per-app MCP projection targets (FEAT-11).
//!
//! Every app whose CLI reads MCP servers has exactly one [`McpTarget`]. The
//! service layer dispatches through [`mcp_target`] instead of matching on
//! `AppType`, and `app_adapter` capabilities must agree with this registry
//! (checked by a test), so the UI's enablement matrix can be derived from
//! `get_app_capabilities`.

use serde_json::Value;

use crate::app_config::{AppType, MultiAppConfig};
use crate::error::AppError;

type SyncFn = fn(&MultiAppConfig, &str, &Value) -> Result<(), AppError>;
type RemoveFn = fn(&str) -> Result<(), AppError>;
type ImportFn = fn(&mut MultiAppConfig) -> Result<usize, AppError>;

/// Writes / removes / imports MCP servers in one app's live config.
pub struct McpTarget {
    pub app: AppType,
    sync: SyncFn,
    remove: RemoveFn,
    import: ImportFn,
}

impl McpTarget {
    /// Write (or overwrite) one server in the app's live config.
    pub fn sync_server(&self, id: &str, spec: &Value) -> Result<(), AppError> {
        (self.sync)(&MultiAppConfig::default(), id, spec)
    }

    /// Remove one server from the app's live config.
    pub fn remove_server(&self, id: &str) -> Result<(), AppError> {
        (self.remove)(id)
    }

    /// Import the app's live servers into `config`; returns how many were added.
    pub fn import_into(&self, config: &mut MultiAppConfig) -> Result<usize, AppError> {
        (self.import)(config)
    }
}

static TARGETS: [McpTarget; 8] = [
    McpTarget {
        app: AppType::Claude,
        sync: super::sync_single_server_to_claude,
        remove: super::remove_server_from_claude,
        import: super::import_from_claude,
    },
    // EX-03: stdio only, and only CC Switch-managed entries are removed.
    McpTarget {
        app: AppType::ClaudeDesktop,
        sync: super::claude_desktop::sync_single_server_to_claude_desktop,
        remove: super::claude_desktop::remove_server_from_claude_desktop,
        import: super::claude_desktop::import_from_claude_desktop,
    },
    McpTarget {
        app: AppType::OpenClaw,
        sync: super::openclaw::sync_single_server_to_openclaw,
        remove: super::openclaw::remove_server_from_openclaw,
        import: super::openclaw::import_from_openclaw,
    },
    McpTarget {
        app: AppType::Codex,
        sync: super::sync_single_server_to_codex,
        remove: super::remove_server_from_codex,
        import: super::import_from_codex,
    },
    McpTarget {
        app: AppType::Gemini,
        sync: super::sync_single_server_to_gemini,
        remove: super::remove_server_from_gemini,
        import: super::import_from_gemini,
    },
    McpTarget {
        app: AppType::GrokBuild,
        sync: super::sync_single_server_to_grokbuild,
        remove: super::remove_server_from_grokbuild,
        import: super::import_from_grokbuild,
    },
    McpTarget {
        app: AppType::OpenCode,
        sync: super::sync_single_server_to_opencode,
        remove: super::remove_server_from_opencode,
        import: super::import_from_opencode,
    },
    McpTarget {
        app: AppType::Hermes,
        sync: super::sync_single_server_to_hermes,
        remove: super::remove_server_from_hermes,
        import: super::import_from_hermes,
    },
];

/// The MCP target for `app`, or `None` when its CLI has no MCP support that
/// CC Switch manages.
pub fn mcp_target(app: &AppType) -> Option<&'static McpTarget> {
    TARGETS.iter().find(|t| &t.app == app)
}

/// All MCP targets.
pub fn mcp_targets() -> &'static [McpTarget] {
    &TARGETS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_matches_adapter_capabilities() {
        for app in AppType::all() {
            let caps = crate::app_adapter::adapter(&app).capabilities();
            assert_eq!(
                caps.mcp,
                mcp_target(&app).is_some(),
                "{app:?}: adapter capability and MCP target disagree"
            );
        }
    }

    #[test]
    fn one_target_per_app() {
        let mut apps: Vec<_> = mcp_targets().iter().map(|t| t.app.as_str()).collect();
        apps.sort();
        apps.dedup();
        assert_eq!(apps.len(), mcp_targets().len());
    }

    fn app_dir(app: &AppType) -> std::path::PathBuf {
        match app {
            AppType::Claude => crate::config::get_claude_config_dir(),
            AppType::Codex => crate::codex_config::get_codex_config_dir(),
            AppType::Gemini => crate::gemini_config::get_gemini_dir(),
            AppType::GrokBuild => crate::grok_config::get_grok_config_dir(),
            AppType::OpenCode => crate::opencode_config::get_opencode_dir(),
            AppType::Hermes => crate::hermes_config::get_hermes_dir(),
            AppType::ClaudeDesktop => super::super::claude_desktop_config_path()
                .parent()
                .unwrap()
                .to_path_buf(),
            AppType::OpenClaw => crate::openclaw_config::get_openclaw_dir(),
        }
    }

    fn imported_ids(target: &McpTarget) -> Vec<String> {
        let mut cfg = MultiAppConfig::default();
        target.import_into(&mut cfg).expect("import");
        let mut ids: Vec<String> = cfg
            .mcp
            .servers
            .unwrap_or_default()
            .keys()
            .cloned()
            .collect();
        ids.sort();
        ids
    }

    /// FEAT-11: write → read back → remove, for every app with an MCP target.
    #[test]
    #[serial_test::serial]
    fn every_target_round_trips() {
        let temp = tempfile::tempdir().unwrap();
        let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        let old_home = std::env::var_os("HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());
        std::env::set_var("HOME", temp.path());

        let stdio = serde_json::json!({
            "type": "stdio",
            "command": "npx",
            "args": ["-y", "@modelcontextprotocol/server-everything"],
            "env": {"FOO": "bar"}
        });
        let http = serde_json::json!({"type": "http", "url": "https://mcp.example.com/mcp"});

        let result = std::panic::catch_unwind(|| {
            for target in mcp_targets() {
                let app = target.app.as_str();
                std::fs::create_dir_all(app_dir(&target.app)).unwrap();

                // EX-03: Claude Desktop runs local (stdio) servers only.
                let remote = target.app != AppType::ClaudeDesktop;
                target.sync_server("rt-stdio", &stdio).unwrap();
                target.sync_server("rt-http", &http).unwrap();
                let both = if remote {
                    vec!["rt-http".to_string(), "rt-stdio".to_string()]
                } else {
                    vec!["rt-stdio".to_string()]
                };
                assert_eq!(
                    imported_ids(target),
                    both,
                    "{app}: servers should read back"
                );

                let mut cfg = MultiAppConfig::default();
                target.import_into(&mut cfg).unwrap();
                let servers = cfg.mcp.servers.unwrap_or_default();
                let spec = &servers["rt-stdio"].server;
                assert_eq!(spec["command"], "npx", "{app}: command");
                assert_eq!(spec["args"], stdio["args"], "{app}: args");
                assert_eq!(spec["env"], stdio["env"], "{app}: env");
                assert!(
                    servers["rt-stdio"].apps.is_enabled_for(&target.app),
                    "{app}: imported server is enabled for the app"
                );
                if remote {
                    assert_eq!(servers["rt-http"].server["url"], http["url"], "{app}: url");
                }

                target.remove_server("rt-stdio").unwrap();
                let rest = if remote {
                    vec!["rt-http".to_string()]
                } else {
                    Vec::new()
                };
                assert_eq!(
                    imported_ids(target),
                    rest,
                    "{app}: removed server should be gone"
                );
                target.remove_server("rt-http").unwrap();
                assert!(imported_ids(target).is_empty(), "{app}: all removed");
            }
        });

        match old_test_home {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        match old_home {
            Some(v) => std::env::set_var("HOME", v),
            None => std::env::remove_var("HOME"),
        }
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }

    /// EX-03: enabling writes the server; disabling removes only entries CC
    /// Switch manages, and every other key of the file survives.
    #[test]
    #[serial_test::serial]
    fn claude_desktop_and_openclaw_remove_only_managed_entries() {
        let temp = tempfile::tempdir().unwrap();
        let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        std::env::set_var("CC_SWITCH_TEST_HOME", temp.path());
        let stdio = serde_json::json!({"type": "stdio", "command": "uvx", "args": ["mcp-time"]});

        let result = std::panic::catch_unwind(|| {
            // Claude Desktop: a hand-written server and unrelated preferences.
            let desktop = super::super::claude_desktop_config_path();
            std::fs::create_dir_all(desktop.parent().unwrap()).unwrap();
            std::fs::write(
                &desktop,
                r#"{"globalShortcut": "Alt+Space",
                    "mcpServers": {"mine": {"command": "node", "args": ["mine.js"]}}}"#,
            )
            .unwrap();
            let target = mcp_target(&AppType::ClaudeDesktop).unwrap();
            target.remove_server("mine").unwrap();
            target.sync_server("time", &stdio).unwrap();
            let doc: Value =
                serde_json::from_str(&std::fs::read_to_string(&desktop).unwrap()).unwrap();
            assert_eq!(doc["globalShortcut"], "Alt+Space");
            assert_eq!(doc["mcpServers"]["mine"]["command"], "node");
            assert_eq!(doc["mcpServers"]["time"]["args"][0], "mcp-time");
            assert!(doc["mcpServers"]["time"].get("type").is_none());
            target.remove_server("time").unwrap();
            let doc: Value =
                serde_json::from_str(&std::fs::read_to_string(&desktop).unwrap()).unwrap();
            assert!(doc["mcpServers"].get("time").is_none());
            assert_eq!(doc["mcpServers"]["mine"]["command"], "node");
            // A remote server is never written.
            let http = serde_json::json!({"type": "http", "url": "https://x"});
            target.sync_server("remote", &http).unwrap();
            assert!(!std::fs::read_to_string(&desktop)
                .unwrap()
                .contains("remote"));

            // OpenClaw: JSON5 comments and other sections are kept.
            let oc = crate::openclaw_config::get_openclaw_config_path();
            std::fs::create_dir_all(oc.parent().unwrap()).unwrap();
            std::fs::write(
                &oc,
                "// my openclaw\n{\n  models: { mode: 'merge', providers: {} },\n  mcp: { servers: { mine: { command: 'node' } } },\n}\n",
            )
            .unwrap();
            let target = mcp_target(&AppType::OpenClaw).unwrap();
            target.remove_server("mine").unwrap();
            target.sync_server("time", &stdio).unwrap();
            target.sync_server("remote", &http).unwrap();
            let text = std::fs::read_to_string(&oc).unwrap();
            assert!(text.contains("// my openclaw"), "{text}");
            let servers = crate::openclaw_config::get_mcp_servers().unwrap();
            assert_eq!(servers["mine"]["command"], "node");
            assert_eq!(servers["time"]["command"], "uvx");
            assert_eq!(servers["remote"]["transport"], "streamable-http");
            target.remove_server("time").unwrap();
            target.remove_server("remote").unwrap();
            let servers = crate::openclaw_config::get_mcp_servers().unwrap();
            assert_eq!(servers.keys().collect::<Vec<_>>(), vec!["mine"]);
        });

        match old_test_home {
            Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }
}
