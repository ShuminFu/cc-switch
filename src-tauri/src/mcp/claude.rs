//! Claude MCP 同步和导入模块

use indexmap::IndexMap;
use serde_json::Value;
use std::collections::HashMap;

use crate::app_config::{McpApps, McpConfig, McpServer, MultiAppConfig};
use crate::error::AppError;

use super::validation::{extract_server_spec, validate_server_spec};

fn should_sync_claude_mcp() -> bool {
    // Claude 未安装/未初始化时：通常 ~/.claude 目录与 ~/.claude.json 都不存在。
    // 按用户偏好：此时跳过写入/删除，不创建任何文件或目录。
    crate::config::get_claude_config_dir().exists() || crate::config::get_claude_mcp_path().exists()
}

/// 返回已启用的 MCP 服务器（过滤 enabled==true）
fn collect_enabled_servers(cfg: &McpConfig) -> IndexMap<String, Value> {
    let mut out = IndexMap::new();
    let mut entries: Vec<_> = cfg.servers.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    for (id, entry) in entries {
        let enabled = entry
            .get("enabled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !enabled {
            continue;
        }
        match extract_server_spec(entry) {
            Ok(spec) => {
                out.insert(id.clone(), spec);
            }
            Err(err) => {
                log::warn!("跳过无效的 MCP 条目 '{id}': {err}");
            }
        }
    }
    out
}

/// 将 config.json 中 enabled==true 的项投影写入 ~/.claude.json
pub fn sync_enabled_to_claude(config: &MultiAppConfig) -> Result<(), AppError> {
    if !should_sync_claude_mcp() {
        return Ok(());
    }
    let enabled = collect_enabled_servers(&config.mcp.claude);
    crate::claude_mcp::set_mcp_servers_map(&enabled)
}

/// 从 ~/.claude.json 导入 mcpServers 到统一结构（v3.7.0+）
/// 已存在的服务器将启用 Claude 应用，不覆盖其他字段和应用状态
pub fn import_from_claude(config: &mut MultiAppConfig) -> Result<usize, AppError> {
    let text_opt = crate::claude_mcp::read_mcp_json()?;
    let Some(text) = text_opt else { return Ok(0) };

    let v: Value = serde_json::from_str(&text)
        .map_err(|e| AppError::McpValidation(crate::tr!("mcp.parseClaudeJsonFailed", e)))?;
    let Some(map) = v.get("mcpServers").and_then(|x| x.as_object()) else {
        return Ok(0);
    };

    // 确保新结构存在
    let servers = config.mcp.servers.get_or_insert_with(HashMap::new);

    let mut changed = 0;
    let mut errors = Vec::new();

    for (id, spec) in map.iter() {
        // 校验：单项失败不中止，收集错误继续处理
        if let Err(e) = validate_server_spec(spec) {
            log::warn!("跳过无效 MCP 服务器 '{id}': {e}");
            errors.push(format!("{id}: {e}"));
            continue;
        }

        if let Some(existing) = servers.get_mut(id) {
            // 已存在：仅启用 Claude 应用
            if !existing.apps.claude {
                existing.apps.claude = true;
                changed += 1;
                log::info!("MCP 服务器 '{id}' 已启用 Claude 应用");
            }
        } else {
            // 新建服务器：默认仅启用 Claude
            servers.insert(
                id.clone(),
                McpServer {
                    id: id.clone(),
                    name: id.clone(),
                    server: spec.clone(),
                    apps: McpApps {
                        claude: true,
                        codex: false,
                        gemini: false,
                        grokbuild: false,
                        opencode: false,
                        hermes: false,
                        ..Default::default()
                    },
                    description: None,
                    homepage: None,
                    docs: None,
                    tags: Vec::new(),
                },
            );
            changed += 1;
            log::info!("导入新 MCP 服务器 '{id}'");
        }
    }

    if !errors.is_empty() {
        log::warn!("导入完成，但有 {} 项失败: {:?}", errors.len(), errors);
    }

    Ok(changed)
}

/// 将单个 MCP 服务器同步到 Claude live 配置
pub fn sync_single_server_to_claude(
    _config: &MultiAppConfig,
    id: &str,
    server_spec: &Value,
) -> Result<(), AppError> {
    if !should_sync_claude_mcp() {
        return Ok(());
    }
    // 读取现有的 MCP 配置
    let current = crate::claude_mcp::read_mcp_servers_map()?;

    // 创建新的 HashMap，包含现有的所有服务器 + 当前要同步的服务器
    let mut updated = current;
    updated.insert(id.to_string(), server_spec.clone());

    // 写回
    crate::claude_mcp::set_mcp_servers_map(&updated)
}

/// FIX-34: project a whole set of servers into `~/.claude.json` with one
/// read and at most one write. `Some(spec)` upserts a server (in place, so the
/// file's order is kept; new servers are appended), `None` removes it. The
/// file is not rewritten when nothing changes.
pub fn apply_servers_to_claude(updates: &[(String, Option<Value>)]) -> Result<(), AppError> {
    if !should_sync_claude_mcp() {
        return Ok(());
    }
    let mut current = crate::claude_mcp::read_mcp_servers_map()?;
    let mut changed = false;
    for (id, spec) in updates {
        match spec {
            Some(spec) => {
                if current.get(id) != Some(spec) {
                    current.insert(id.clone(), spec.clone());
                    changed = true;
                }
            }
            None => {
                if current.shift_remove(id).is_some() {
                    changed = true;
                }
            }
        }
    }
    if !changed {
        return Ok(());
    }
    crate::claude_mcp::set_mcp_servers_map(&current)
}

/// 从 Claude live 配置中移除单个 MCP 服务器
pub fn remove_server_from_claude(id: &str) -> Result<(), AppError> {
    if !should_sync_claude_mcp() {
        return Ok(());
    }
    // 读取现有的 MCP 配置
    let mut current = crate::claude_mcp::read_mcp_servers_map()?;

    // 移除指定服务器
    current.shift_remove(id);

    // 写回
    crate::claude_mcp::set_mcp_servers_map(&current)
}

// QA-10: unit tests for the sync / import paths, including their error paths.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::test_upstream::TestHome;
    use serde_json::json;
    use serial_test::serial;

    fn entry(enabled: bool, server: Value) -> Value {
        json!({ "enabled": enabled, "server": server })
    }

    fn mcp_path() -> std::path::PathBuf {
        crate::config::get_claude_mcp_path()
    }

    #[test]
    #[serial]
    fn sync_is_a_no_op_when_claude_is_not_installed() {
        let _home = TestHome::new();
        let mut config = MultiAppConfig::default();
        config.mcp.claude.servers.insert(
            "a".into(),
            entry(true, json!({"type": "stdio", "command": "npx"})),
        );
        sync_enabled_to_claude(&config).unwrap();
        sync_single_server_to_claude(&config, "a", &json!({"command": "x"})).unwrap();
        remove_server_from_claude("a").unwrap();
        assert!(
            !mcp_path().exists(),
            "nothing is created for a missing Claude"
        );
        assert!(!crate::config::get_claude_config_dir().exists());
    }

    #[test]
    #[serial]
    fn sync_writes_only_enabled_valid_servers() {
        let _home = TestHome::new();
        std::fs::create_dir_all(crate::config::get_claude_config_dir()).unwrap();
        let mut config = MultiAppConfig::default();
        let servers = &mut config.mcp.claude.servers;
        servers.insert("on".into(), entry(true, json!({"command": "npx"})));
        servers.insert("off".into(), entry(false, json!({"command": "npx"})));
        servers.insert("broken".into(), json!({"enabled": true, "server": "nope"}));
        sync_enabled_to_claude(&config).unwrap();
        let written = crate::claude_mcp::read_mcp_servers_map().unwrap();
        assert_eq!(written.keys().collect::<Vec<_>>(), ["on"]);

        sync_single_server_to_claude(&config, "extra", &json!({"command": "uvx"})).unwrap();
        remove_server_from_claude("on").unwrap();
        let written = crate::claude_mcp::read_mcp_servers_map().unwrap();
        assert_eq!(written.keys().collect::<Vec<_>>(), ["extra"]);
    }

    #[test]
    #[serial]
    fn import_reports_malformed_json_and_skips_invalid_servers() {
        let _home = TestHome::new();
        let mut config = MultiAppConfig::default();
        // Missing file: nothing to import.
        assert_eq!(import_from_claude(&mut config).unwrap(), 0);

        std::fs::write(mcp_path(), "{ not json").unwrap();
        assert!(matches!(
            import_from_claude(&mut config),
            Err(AppError::McpValidation(_))
        ));

        std::fs::write(
            mcp_path(),
            json!({"mcpServers": {
                "good": {"type": "stdio", "command": "npx"},
                "bad-type": {"type": "carrier-pigeon"},
                "no-command": {"type": "stdio"},
            }})
            .to_string(),
        )
        .unwrap();
        assert_eq!(import_from_claude(&mut config).unwrap(), 1);
        let servers = config.mcp.servers.as_ref().unwrap();
        assert!(servers["good"].apps.claude && !servers["good"].apps.codex);
        assert!(!servers.contains_key("bad-type") && !servers.contains_key("no-command"));

        // Importing again changes nothing; an existing server only gains Claude.
        assert_eq!(import_from_claude(&mut config).unwrap(), 0);
        config
            .mcp
            .servers
            .as_mut()
            .unwrap()
            .get_mut("good")
            .unwrap()
            .apps
            .claude = false;
        assert_eq!(import_from_claude(&mut config).unwrap(), 1);
        assert!(config.mcp.servers.as_ref().unwrap()["good"].apps.claude);
    }

    #[test]
    #[serial]
    fn sync_surfaces_a_corrupt_live_file() {
        let _home = TestHome::new();
        std::fs::write(mcp_path(), "{ not json").unwrap();
        let config = MultiAppConfig::default();
        assert!(sync_single_server_to_claude(&config, "a", &json!({"command": "x"})).is_err());
        assert!(remove_server_from_claude("a").is_err());
    }
}
