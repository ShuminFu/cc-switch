//! Gemini MCP 同步和导入模块

use serde_json::{Map, Value};
use std::collections::HashMap;

use crate::app_config::{AppType, McpServer, MultiAppConfig};
use crate::error::AppError;
use crate::jsonc_document::JsoncDocument;

use super::target::{edit_target as edit, servers_from_import, McpLiveDoc, McpTarget};
use super::validation::validate_server_spec;
use super::ImportSkips;

fn should_sync_gemini_mcp() -> bool {
    // Gemini 未安装/未初始化时：~/.gemini 目录不存在。
    // 按用户偏好：目录缺失时跳过写入/删除，不创建任何文件或目录。
    crate::gemini_config::get_gemini_dir().exists()
}

/// 从 Gemini MCP 配置导入到统一结构（v3.7.0+）
/// 已存在的服务器将启用 Gemini 应用，不覆盖其他字段和应用状态
pub fn import_from_gemini(config: &mut MultiAppConfig) -> Result<usize, AppError> {
    import_gemini_map(
        &crate::gemini_mcp::read_mcp_servers_map()?,
        config,
        &mut Vec::new(),
    )
}

/// Import already-read (unified-format) Gemini `mcpServers` entries.
fn import_gemini_map(
    map: &HashMap<String, Value>,
    config: &mut MultiAppConfig,
    skips: &mut ImportSkips,
) -> Result<usize, AppError> {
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
            skips.push((id.clone(), e.to_string()));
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
                McpServer::imported(id, spec.clone(), &AppType::Gemini),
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

/// 将单个 MCP 服务器同步到 Gemini live 配置（只改这一条，其他条目原样保留）
pub fn sync_single_server_to_gemini(
    _config: &MultiAppConfig,
    id: &str,
    server_spec: &Value,
) -> Result<(), AppError> {
    edit(&GeminiTarget, |doc| doc.upsert(id, server_spec)).map(|_| ())
}

/// 从 Gemini live 配置中移除单个 MCP 服务器（只删这一条）
pub fn remove_server_from_gemini(id: &str) -> Result<(), AppError> {
    edit(&GeminiTarget, |doc| doc.remove(id)).map(|_| ())
}

// ============================================================================
// McpTarget
// ============================================================================

pub(crate) struct GeminiTarget;

impl McpTarget for GeminiTarget {
    fn app(&self) -> AppType {
        AppType::Gemini
    }

    fn should_sync(&self) -> bool {
        should_sync_gemini_mcp()
    }

    fn config_path(&self) -> std::path::PathBuf {
        crate::gemini_mcp::user_config_path()
    }

    fn load(&self) -> Result<Box<dyn McpLiveDoc>, AppError> {
        // JSONC-aware: comments and unrelated keys in settings.json survive the
        // sync, and an unparsable file is reported instead of being overwritten.
        let doc = JsoncDocument::load(&crate::gemini_mcp::user_config_path())?;
        let original = doc
            .root()
            .get("mcpServers")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        Ok(Box::new(GeminiDoc {
            servers: original.clone(),
            original,
            doc,
        }))
    }
}

/// settings.json; `servers` holds Gemini-native entries, edited one by one so
/// other entries (and their own `timeout` etc.) are kept verbatim.
struct GeminiDoc {
    doc: JsoncDocument,
    original: Map<String, Value>,
    servers: Map<String, Value>,
}

impl McpLiveDoc for GeminiDoc {
    fn read_servers(&self, skips: &mut ImportSkips) -> Result<Vec<McpServer>, AppError> {
        let map = crate::gemini_mcp::unified_servers_from_root(self.doc.root());
        servers_from_import(|cfg| import_gemini_map(&map, cfg, skips))
    }

    fn upsert(&mut self, id: &str, spec: &Value) -> Result<(), AppError> {
        let entry = crate::gemini_mcp::to_gemini_entry(id, spec)?;
        self.servers.insert(id.to_string(), entry);
        Ok(())
    }

    fn remove(&mut self, id: &str) -> Result<(), AppError> {
        self.servers.remove(id);
        Ok(())
    }

    fn save(self: Box<Self>) -> Result<bool, AppError> {
        let GeminiDoc {
            mut doc,
            original,
            servers,
        } = *self;
        if servers == original {
            return Ok(false);
        }
        doc.set_root_entry("mcpServers", &Value::Object(servers))?;
        doc.save()
    }
}
