//! Claude MCP 同步和导入模块

use serde_json::Value;
use std::collections::HashMap;

use crate::app_config::{AppType, McpServer, MultiAppConfig};
use crate::error::AppError;

use super::target::{edit_target as edit, servers_from_import, McpLiveDoc, McpTarget};
use super::validation::validate_server_spec;
use super::ImportSkips;

fn should_sync_claude_mcp() -> bool {
    // Claude 未安装/未初始化时：通常 ~/.claude 目录与 ~/.claude.json 都不存在。
    // 按用户偏好：此时跳过写入/删除，不创建任何文件或目录。
    crate::config::get_claude_config_dir().exists() || crate::config::get_claude_mcp_path().exists()
}

/// 从 ~/.claude.json 导入 mcpServers 到统一结构（v3.7.0+）
/// 已存在的服务器将启用 Claude 应用，不覆盖其他字段和应用状态
pub fn import_from_claude(config: &mut MultiAppConfig) -> Result<usize, AppError> {
    import_claude_text(
        crate::claude_mcp::read_mcp_json()?.as_deref(),
        config,
        &mut Vec::new(),
    )
}

/// Import the `mcpServers` of already-read ~/.claude.json text (`None`: no file).
fn import_claude_text(
    text: Option<&str>,
    config: &mut MultiAppConfig,
    skips: &mut ImportSkips,
) -> Result<usize, AppError> {
    let Some(text) = text else { return Ok(0) };

    let v: Value = serde_json::from_str(text)
        .map_err(|e| AppError::McpValidation(format!("解析 ~/.claude.json 失败: {e}")))?;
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
            skips.push((id.clone(), e.to_string()));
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
                // Store the cross-platform form: Claude's Windows `cmd /c`
                // wrapper is re-added at write time on Windows only.
                McpServer::imported(id, super::unwrap_windows_cmd(spec), &AppType::Claude),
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
    edit(&ClaudeTarget, |doc| doc.upsert(id, server_spec)).map(|_| ())
}

/// 从 Claude live 配置中移除单个 MCP 服务器
pub fn remove_server_from_claude(id: &str) -> Result<(), AppError> {
    edit(&ClaudeTarget, |doc| doc.remove(id)).map(|_| ())
}

// ============================================================================
// McpTarget
// ============================================================================

pub(crate) struct ClaudeTarget;

impl McpTarget for ClaudeTarget {
    fn app(&self) -> AppType {
        AppType::Claude
    }

    fn should_sync(&self) -> bool {
        should_sync_claude_mcp()
    }

    fn load(&self) -> Result<Box<dyn McpLiveDoc>, AppError> {
        Ok(Box::new(ClaudeDoc {
            raw: crate::claude_mcp::read_mcp_json()?,
            parsed: None,
        }))
    }
}

/// ~/.claude.json, parsed lazily so import errors keep their own wording.
struct ClaudeDoc {
    raw: Option<String>,
    /// `(original root, mcpServers as edited, dirty)`
    parsed: Option<(Value, HashMap<String, Value>, bool)>,
}

impl ClaudeDoc {
    fn parsed(&mut self) -> Result<&mut (Value, HashMap<String, Value>, bool), AppError> {
        if self.parsed.is_none() {
            let root = match self.raw.as_deref() {
                Some(text) => crate::claude_mcp::parse_user_config(text)?,
                None => serde_json::json!({}),
            };
            let servers = root
                .get("mcpServers")
                .and_then(|v| v.as_object())
                .map(|obj| obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default();
            self.parsed = Some((root, servers, false));
        }
        Ok(self.parsed.as_mut().expect("parsed above"))
    }
}

impl McpLiveDoc for ClaudeDoc {
    fn read_servers(&self, skips: &mut ImportSkips) -> Result<Vec<McpServer>, AppError> {
        servers_from_import(|cfg| import_claude_text(self.raw.as_deref(), cfg, skips))
    }

    fn upsert(&mut self, id: &str, spec: &Value) -> Result<(), AppError> {
        let (_, servers, dirty) = self.parsed()?;
        servers.insert(id.to_string(), spec.clone());
        *dirty = true;
        Ok(())
    }

    fn remove(&mut self, id: &str) -> Result<(), AppError> {
        let (_, servers, dirty) = self.parsed()?;
        if servers.remove(id).is_some() {
            *dirty = true;
        }
        Ok(())
    }

    fn save(self: Box<Self>) -> Result<bool, AppError> {
        let raw_exists = self.raw.is_some();
        let Some((original, servers, true)) = self.parsed else {
            return Ok(false);
        };
        let mut root = original.clone();
        root.as_object_mut()
            .ok_or_else(|| AppError::Config("~/.claude.json 根必须是对象".into()))?
            .insert(
                "mcpServers".into(),
                Value::Object(crate::claude_mcp::mcp_servers_object(&servers)?),
            );
        if raw_exists && root == original {
            return Ok(false);
        }
        crate::claude_mcp::write_user_config(&root)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::import_claude_text;
    use crate::app_config::MultiAppConfig;
    use serde_json::json;

    fn import(text: &str) -> serde_json::Value {
        let mut config = MultiAppConfig::default();
        import_claude_text(Some(text), &mut config, &mut Vec::new()).expect("import");
        config.mcp.servers.expect("servers")["srv"].server.clone()
    }

    #[test]
    fn import_unwraps_windows_cmd_wrapper_on_every_os() {
        let text = json!({ "mcpServers": { "srv": {
            "type": "stdio", "command": "cmd", "args": ["/c", "npx", "-y", "foo"]
        } } })
        .to_string();
        let spec = import(&text);
        assert_eq!(spec["command"], "npx");
        assert_eq!(spec["args"], json!(["-y", "foo"]));
        assert_eq!(spec["type"], "stdio");
    }

    #[test]
    fn import_keeps_cmd_for_commands_outside_the_wrap_list() {
        let text = json!({ "mcpServers": { "srv": {
            "command": "cmd", "args": ["/c", "mytool.bat", "--x"]
        } } })
        .to_string();
        let spec = import(&text);
        assert_eq!(spec["command"], "cmd");
        assert_eq!(spec["args"], json!(["/c", "mytool.bat", "--x"]));
    }
}
