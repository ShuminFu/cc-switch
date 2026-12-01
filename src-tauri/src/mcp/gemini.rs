//! Gemini MCP 同步和导入模块

use serde_json::Value;
use std::collections::HashMap;

use crate::app_config::{McpApps, McpConfig, McpServer, MultiAppConfig};
use crate::error::AppError;

use super::validation::{extract_server_spec, validate_server_spec};

fn should_sync_gemini_mcp() -> bool {
    // Gemini 未安装/未初始化时：~/.gemini 目录不存在。
    // 按用户偏好：目录缺失时跳过写入/删除，不创建任何文件或目录。
    crate::gemini_config::get_gemini_dir().exists()
}

/// 返回已启用的 MCP 服务器（过滤 enabled==true）
fn collect_enabled_servers(cfg: &McpConfig) -> HashMap<String, Value> {
    let mut out = HashMap::new();
    for (id, entry) in cfg.servers.iter() {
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

/// 将 config.json 中 Gemini 的 enabled==true 项写入 Gemini MCP 配置
pub fn sync_enabled_to_gemini(config: &MultiAppConfig) -> Result<(), AppError> {
    if !should_sync_gemini_mcp() {
        return Ok(());
    }
    let enabled = collect_enabled_servers(&config.mcp.gemini);
    crate::gemini_mcp::set_mcp_servers_map(&enabled)
}

/// 从 Gemini MCP 配置导入到统一结构（v3.7.0+）
/// 已存在的服务器将启用 Gemini 应用，不覆盖其他字段和应用状态
pub fn import_from_gemini(config: &mut MultiAppConfig) -> Result<usize, AppError> {
    let map = crate::gemini_mcp::read_mcp_servers_map()?;
    if map.is_empty() {
        return Ok(0);
    }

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
            // 已存在：仅启用 Gemini 应用
            if !existing.apps.gemini {
                existing.apps.gemini = true;
                changed += 1;
                log::info!("MCP 服务器 '{id}' 已启用 Gemini 应用");
            }
        } else {
            // 新建服务器：默认仅启用 Gemini
            servers.insert(
                id.clone(),
                McpServer {
                    id: id.clone(),
                    name: id.clone(),
                    server: spec.clone(),
                    apps: McpApps {
                        claude: false,
                        codex: false,
                        gemini: true,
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

/// 将单个 MCP 服务器同步到 Gemini live 配置
pub fn sync_single_server_to_gemini(
    _config: &MultiAppConfig,
    id: &str,
    server_spec: &Value,
) -> Result<(), AppError> {
    if !should_sync_gemini_mcp() {
        return Ok(());
    }
    // 读取现有的 MCP 配置
    let mut current = crate::gemini_mcp::read_mcp_servers_map()?;

    // 添加/更新当前服务器
    current.insert(id.to_string(), server_spec.clone());

    // 写回
    crate::gemini_mcp::set_mcp_servers_map(&current)
}

/// 从 Gemini live 配置中移除单个 MCP 服务器
pub fn remove_server_from_gemini(id: &str) -> Result<(), AppError> {
    if !should_sync_gemini_mcp() {
        return Ok(());
    }
    // 读取现有的 MCP 配置
    let mut current = crate::gemini_mcp::read_mcp_servers_map()?;

    // 移除指定服务器
    current.remove(id);

    // 写回
    crate::gemini_mcp::set_mcp_servers_map(&current)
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

    fn settings_path() -> std::path::PathBuf {
        crate::gemini_config::get_gemini_settings_path()
    }

    #[test]
    #[serial]
    fn sync_is_a_no_op_when_gemini_is_not_installed() {
        let _home = TestHome::new();
        let mut config = MultiAppConfig::default();
        config
            .mcp
            .gemini
            .servers
            .insert("a".into(), entry(true, json!({"command": "npx"})));
        sync_enabled_to_gemini(&config).unwrap();
        sync_single_server_to_gemini(&config, "a", &json!({"command": "x"})).unwrap();
        remove_server_from_gemini("a").unwrap();
        assert!(!crate::gemini_config::get_gemini_dir().exists());
    }

    #[test]
    #[serial]
    fn sync_writes_only_enabled_valid_servers_and_keeps_other_settings() {
        let _home = TestHome::new();
        std::fs::create_dir_all(crate::gemini_config::get_gemini_dir()).unwrap();
        std::fs::write(settings_path(), json!({"theme": "dark"}).to_string()).unwrap();
        let mut config = MultiAppConfig::default();
        let servers = &mut config.mcp.gemini.servers;
        servers.insert("on".into(), entry(true, json!({"command": "npx"})));
        servers.insert("off".into(), entry(false, json!({"command": "npx"})));
        servers.insert("broken".into(), json!({"enabled": true}));
        sync_enabled_to_gemini(&config).unwrap();
        let written = crate::gemini_mcp::read_mcp_servers_map().unwrap();
        assert_eq!(written.keys().collect::<Vec<_>>(), ["on"]);
        let raw: Value =
            serde_json::from_str(&std::fs::read_to_string(settings_path()).unwrap()).unwrap();
        assert_eq!(raw["theme"], "dark");

        sync_single_server_to_gemini(&config, "extra", &json!({"command": "uvx"})).unwrap();
        remove_server_from_gemini("on").unwrap();
        let written = crate::gemini_mcp::read_mcp_servers_map().unwrap();
        assert_eq!(written.keys().collect::<Vec<_>>(), ["extra"]);
    }

    #[test]
    #[serial]
    fn import_reports_a_corrupt_file_and_skips_invalid_servers() {
        let _home = TestHome::new();
        let mut config = MultiAppConfig::default();
        assert_eq!(import_from_gemini(&mut config).unwrap(), 0);

        std::fs::create_dir_all(crate::gemini_config::get_gemini_dir()).unwrap();
        std::fs::write(settings_path(), "{ not json").unwrap();
        assert!(import_from_gemini(&mut config).is_err());
        assert!(remove_server_from_gemini("x").is_err());

        std::fs::write(
            settings_path(),
            json!({"mcpServers": {
                "http": {"httpUrl": "https://mcp.example/x"},
                "stdio": {"command": "npx"},
                "bad": {"args": ["no command or url"]},
            }})
            .to_string(),
        )
        .unwrap();
        assert_eq!(import_from_gemini(&mut config).unwrap(), 2);
        let servers = config.mcp.servers.as_ref().unwrap();
        assert!(servers["http"].apps.gemini && !servers["http"].apps.claude);
        assert_eq!(servers["http"].server["type"], "http");
        assert!(!servers.contains_key("bad"));
        assert_eq!(import_from_gemini(&mut config).unwrap(), 0);
    }
}
