//! Codex MCP 同步和导入模块
//!
//! 包含 Codex 的 MCP 配置管理：
//! - 从 ~/.codex/config.toml 导入
//! - 同步单个服务器到 ~/.codex/config.toml
//! - JSON 到 TOML 的转换逻辑

use serde_json::{json, Value};
use std::collections::HashMap;

use crate::app_config::{AppType, McpServer, MultiAppConfig};
use crate::error::AppError;

use super::target::{edit_target as edit, servers_from_import, McpLiveDoc, McpTarget};
use super::validation::{validate_server_spec, STDIO_ONLY_FIELDS};
use super::ImportSkips;

fn should_sync_codex_mcp() -> bool {
    // Codex 未安装/未初始化时：~/.codex 目录不存在。
    // 按用户偏好：目录缺失时跳过写入/删除，不创建任何文件或目录。
    crate::codex_config::get_codex_config_dir().exists()
}

/// 从 ~/.codex/config.toml 导入 MCP 到统一结构（v3.7.0+）
///
/// 格式支持：
/// - 正确格式：[mcp_servers.*]（Codex 官方标准）
/// - 错误格式：[mcp.servers.*]（容错读取，用于迁移错误写入的配置）
///
/// 已存在的服务器将启用 Codex 应用，不覆盖其他字段和应用状态
pub fn import_from_codex(config: &mut MultiAppConfig) -> Result<usize, AppError> {
    import_codex_text(
        &crate::codex_config::read_codex_config_text()?,
        config,
        &mut Vec::new(),
    )
}

/// Import `[mcp_servers]` / legacy `[mcp.servers]` from already-read config.toml text.
fn import_codex_text(
    text: &str,
    config: &mut MultiAppConfig,
    skips: &mut ImportSkips,
) -> Result<usize, AppError> {
    crate::codex_config::validate_config_toml(text)?;
    if text.trim().is_empty() {
        return Ok(0);
    }

    let root: toml::Table = toml::from_str(text)
        .map_err(|e| AppError::McpValidation(format!("解析 ~/.codex/config.toml 失败: {e}")))?;

    // 确保新结构存在
    let servers = config.mcp.servers.get_or_insert_with(HashMap::new);

    let mut changed_total = 0usize;

    // helper：处理一组 servers 表
    let mut import_servers_tbl = |servers_tbl: &toml::value::Table| {
        let mut changed = 0usize;
        for (id, entry_val) in servers_tbl.iter() {
            let Some(entry_tbl) = entry_val.as_table() else {
                continue;
            };

            // type 缺省时按字段推断：Codex 官方的远程（Streamable HTTP）写法是
            // 只有 `url` 没有 `type`，与 grokbuild 的推断规则保持一致。
            let typ = match entry_tbl.get("type").and_then(|v| v.as_str()) {
                Some("streamable_http" | "streamable-http") => "http",
                Some(t) => t,
                None if entry_tbl.contains_key("url") => "http",
                None => "stdio",
            };

            // 构建 JSON 规范
            let mut spec = serde_json::Map::new();
            spec.insert("type".into(), json!(typ));

            // 核心字段（需要手动处理的字段）
            let core_fields = match typ {
                "stdio" => vec!["type", "command", "args", "env", "cwd"],
                "http" | "sse" => vec!["type", "url", "http_headers"],
                _ => vec!["type"],
            };

            // 1. 处理核心字段（强类型）
            match typ {
                "stdio" => {
                    if let Some(cmd) = entry_tbl.get("command").and_then(|v| v.as_str()) {
                        spec.insert("command".into(), json!(cmd));
                    }
                    if let Some(args) = entry_tbl.get("args").and_then(|v| v.as_array()) {
                        let arr = args
                            .iter()
                            .filter_map(|x| x.as_str())
                            .map(|s| json!(s))
                            .collect::<Vec<_>>();
                        if !arr.is_empty() {
                            spec.insert("args".into(), serde_json::Value::Array(arr));
                        }
                    }
                    if let Some(cwd) = entry_tbl.get("cwd").and_then(|v| v.as_str()) {
                        if !cwd.trim().is_empty() {
                            spec.insert("cwd".into(), json!(cwd));
                        }
                    }
                    if let Some(env_tbl) = entry_tbl.get("env").and_then(|v| v.as_table()) {
                        let mut env_json = serde_json::Map::new();
                        for (k, v) in env_tbl.iter() {
                            if let Some(sv) = v.as_str() {
                                env_json.insert(k.clone(), json!(sv));
                            }
                        }
                        if !env_json.is_empty() {
                            spec.insert("env".into(), serde_json::Value::Object(env_json));
                        }
                    }
                }
                "http" | "sse" => {
                    if let Some(url) = entry_tbl.get("url").and_then(|v| v.as_str()) {
                        spec.insert("url".into(), json!(url));
                    }
                    // Read from http_headers (correct Codex format) or headers (legacy) with priority to http_headers
                    let headers_tbl = entry_tbl
                        .get("http_headers")
                        .and_then(|v| v.as_table())
                        .or_else(|| entry_tbl.get("headers").and_then(|v| v.as_table()));

                    if let Some(headers_tbl) = headers_tbl {
                        let mut headers_json = serde_json::Map::new();
                        for (k, v) in headers_tbl.iter() {
                            if let Some(sv) = v.as_str() {
                                headers_json.insert(k.clone(), json!(sv));
                            }
                        }
                        if !headers_json.is_empty() {
                            spec.insert("headers".into(), serde_json::Value::Object(headers_json));
                        }
                    }
                }
                _ => {
                    // 只跳过这一项：其余条目仍需导入
                    log::warn!("跳过未知类型 '{typ}' 的 Codex MCP 项 '{id}'");
                    skips.push((id.clone(), format!("unknown MCP type '{typ}'")));
                    continue;
                }
            }

            // 2. 处理扩展字段和其他未知字段（通用 TOML → JSON 转换）
            for (key, toml_val) in entry_tbl.iter() {
                // 跳过已处理的核心字段
                if core_fields.contains(&key.as_str()) {
                    continue;
                }

                // 通用 TOML 值到 JSON 值转换
                let json_val = match toml_val {
                    toml::Value::String(s) => Some(json!(s)),
                    toml::Value::Integer(i) => Some(json!(i)),
                    toml::Value::Float(f) => Some(json!(f)),
                    toml::Value::Boolean(b) => Some(json!(b)),
                    toml::Value::Array(arr) => {
                        // 只支持简单类型数组
                        let json_arr: Vec<serde_json::Value> = arr
                            .iter()
                            .filter_map(|item| match item {
                                toml::Value::String(s) => Some(json!(s)),
                                toml::Value::Integer(i) => Some(json!(i)),
                                toml::Value::Float(f) => Some(json!(f)),
                                toml::Value::Boolean(b) => Some(json!(b)),
                                _ => None,
                            })
                            .collect();
                        if !json_arr.is_empty() {
                            Some(serde_json::Value::Array(json_arr))
                        } else {
                            log::debug!("跳过复杂数组字段 '{key}' (TOML → JSON)");
                            None
                        }
                    }
                    toml::Value::Table(tbl) => {
                        // 浅层表转为 JSON 对象（仅支持字符串值）
                        let mut json_obj = serde_json::Map::new();
                        for (k, v) in tbl.iter() {
                            if let Some(s) = v.as_str() {
                                json_obj.insert(k.clone(), json!(s));
                            }
                        }
                        if !json_obj.is_empty() {
                            Some(serde_json::Value::Object(json_obj))
                        } else {
                            log::debug!("跳过复杂对象字段 '{key}' (TOML → JSON)");
                            None
                        }
                    }
                    toml::Value::Datetime(_) => {
                        log::debug!("跳过日期时间字段 '{key}' (TOML → JSON)");
                        None
                    }
                };

                if let Some(val) = json_val {
                    spec.insert(key.clone(), val);
                    log::debug!("导入扩展字段 '{key}'");
                }
            }

            let spec_v = serde_json::Value::Object(spec);

            // 校验：单项失败继续处理
            if let Err(e) = validate_server_spec(&spec_v) {
                log::warn!("跳过无效 Codex MCP 项 '{id}': {e}");
                skips.push((id.clone(), e.to_string()));
                continue;
            }

            if let Some(existing) = servers.get_mut(id) {
                // 已存在：仅启用 Codex 应用
                if !existing.apps.codex {
                    existing.apps.codex = true;
                    changed += 1;
                    log::info!("MCP 服务器 '{id}' 已启用 Codex 应用");
                }
            } else {
                // 新建服务器：默认仅启用 Codex
                servers.insert(id.clone(), McpServer::imported(id, spec_v, &AppType::Codex));
                changed += 1;
                log::info!("导入新 MCP 服务器 '{id}'");
            }
        }
        changed
    };

    // 1) 处理 mcp.servers
    if let Some(mcp_val) = root.get("mcp") {
        if let Some(mcp_tbl) = mcp_val.as_table() {
            if let Some(servers_val) = mcp_tbl.get("servers") {
                if let Some(servers_tbl) = servers_val.as_table() {
                    changed_total += import_servers_tbl(servers_tbl);
                }
            }
        }
    }

    // 2) 处理 mcp_servers
    if let Some(servers_val) = root.get("mcp_servers") {
        if let Some(servers_tbl) = servers_val.as_table() {
            changed_total += import_servers_tbl(servers_tbl);
        }
    }

    Ok(changed_total)
}

/// 将单个 MCP 服务器同步到 Codex live 配置
/// 始终使用 Codex 官方格式 [mcp_servers]，并清理可能存在的错误格式 [mcp.servers]
pub fn sync_single_server_to_codex(
    _config: &MultiAppConfig,
    id: &str,
    server_spec: &Value,
) -> Result<(), AppError> {
    edit(&CodexTarget, |doc| doc.upsert(id, server_spec)).map(|_| ())
}

/// 从 Codex live 配置中移除单个 MCP 服务器
/// 从正确的 [mcp_servers] 表中删除，同时清理可能存在于错误位置 [mcp.servers] 的数据
pub fn remove_server_from_codex(id: &str) -> Result<(), AppError> {
    edit(&CodexTarget, |doc| doc.remove(id)).map(|_| ())
}

// ============================================================================
// McpTarget
// ============================================================================

/// A TOML config file (Codex / Grok Build) loaded once and parsed with
/// `toml_edit` on first edit, so comments and unrelated tables survive.
pub(super) struct TomlConfigDoc {
    path: std::path::PathBuf,
    exists: bool,
    raw: String,
    parsed: Option<Result<toml_edit::DocumentMut, String>>,
}

impl TomlConfigDoc {
    pub(super) fn load(path: std::path::PathBuf) -> Result<Self, AppError> {
        let exists = path.exists();
        let raw = if exists {
            std::fs::read_to_string(&path).map_err(|e| AppError::io(&path, e))?
        } else {
            String::new()
        };
        Ok(Self {
            path,
            exists,
            raw,
            parsed: None,
        })
    }

    pub(super) fn raw(&self) -> &str {
        &self.raw
    }

    fn parsed(&mut self) -> &mut Result<toml_edit::DocumentMut, String> {
        if self.parsed.is_none() {
            let parsed = if self.raw.trim().is_empty() {
                Ok(toml_edit::DocumentMut::new())
            } else {
                self.raw
                    .parse::<toml_edit::DocumentMut>()
                    .map_err(|e| e.to_string())
            };
            self.parsed = Some(parsed);
        }
        self.parsed.as_mut().expect("parsed above")
    }

    /// The document for an upsert. Parse failures are errors: writing an empty
    /// document back would wipe the user's other tables and comments.
    pub(super) fn for_upsert(
        &mut self,
        label: &str,
    ) -> Result<&mut toml_edit::DocumentMut, AppError> {
        self.parsed()
            .as_mut()
            .map_err(|e| AppError::McpValidation(format!("解析 {label} 失败: {e}")))
    }

    /// The document for a removal, or `None` when there is nothing to remove
    /// from (no file, or a file that does not parse — logged and skipped).
    pub(super) fn for_remove(&mut self, label: &str) -> Option<&mut toml_edit::DocumentMut> {
        if !self.exists {
            return None;
        }
        match self.parsed() {
            Ok(doc) => Some(doc),
            Err(e) => {
                log::warn!("解析 {label} 失败: {e}，跳过删除操作");
                None
            }
        }
    }

    /// Write the file if the text changed; never create an empty file.
    pub(super) fn save(self) -> Result<bool, AppError> {
        let Some(Ok(doc)) = self.parsed else {
            return Ok(false);
        };
        let new_text = doc.to_string();
        if new_text == self.raw || (!self.exists && new_text.trim().is_empty()) {
            return Ok(false);
        }
        crate::config::write_text_file(&self.path, &new_text)?;
        Ok(true)
    }
}

/// 清理可能存在的错误格式 [mcp.servers]
fn drop_legacy_mcp_servers(doc: &mut toml_edit::DocumentMut) {
    if let Some(mcp_item) = doc.get_mut("mcp") {
        if let Some(tbl) = mcp_item.as_table_like_mut() {
            if tbl.contains_key("servers") {
                log::warn!("检测到错误的 MCP 格式 [mcp.servers]，正在清理并迁移到 [mcp_servers]");
                tbl.remove("servers");
            }
        }
    }
}

pub(crate) struct CodexTarget;

impl McpTarget for CodexTarget {
    fn app(&self) -> AppType {
        AppType::Codex
    }

    fn should_sync(&self) -> bool {
        should_sync_codex_mcp()
    }

    fn config_path(&self) -> std::path::PathBuf {
        crate::codex_config::get_codex_config_path()
    }

    fn load(&self) -> Result<Box<dyn McpLiveDoc>, AppError> {
        Ok(Box::new(CodexDoc(TomlConfigDoc::load(
            crate::codex_config::get_codex_config_path(),
        )?)))
    }
}

struct CodexDoc(TomlConfigDoc);

impl McpLiveDoc for CodexDoc {
    fn read_servers(&self, skips: &mut ImportSkips) -> Result<Vec<McpServer>, AppError> {
        servers_from_import(|cfg| import_codex_text(self.0.raw(), cfg, skips))
    }

    fn upsert(&mut self, id: &str, spec: &Value) -> Result<(), AppError> {
        let doc = self.0.for_upsert("config.toml")?;
        drop_legacy_mcp_servers(doc);
        // 确保 [mcp_servers] 表存在
        if !doc.contains_key("mcp_servers") {
            doc["mcp_servers"] = toml_edit::table();
        }
        // 使用唯一正确的格式：[mcp_servers]
        doc["mcp_servers"][id] = toml_edit::Item::Table(json_server_to_toml_table(spec)?);
        Ok(())
    }

    fn remove(&mut self, id: &str) -> Result<(), AppError> {
        let Some(doc) = self.0.for_remove("Codex config.toml") else {
            return Ok(());
        };
        // 从正确的位置删除：[mcp_servers]
        if let Some(mcp_servers) = doc.get_mut("mcp_servers").and_then(|s| s.as_table_mut()) {
            mcp_servers.remove(id);
        }
        // 同时清理可能存在于错误位置的数据：[mcp.servers]（如果存在）
        if let Some(mcp_table) = doc.get_mut("mcp").and_then(|t| t.as_table_mut()) {
            if let Some(servers) = mcp_table.get_mut("servers").and_then(|s| s.as_table_mut()) {
                if servers.remove(id).is_some() {
                    log::warn!("从错误的 MCP 格式 [mcp.servers] 中清理了服务器 '{id}'");
                }
            }
        }
        Ok(())
    }

    fn save(self: Box<Self>) -> Result<bool, AppError> {
        self.0.save()
    }
}

// ============================================================================
// TOML 转换辅助函数
// ============================================================================

/// 通用 JSON 值到 TOML 值转换器（支持简单类型和浅层嵌套）
///
/// 支持的类型转换：
/// - String → TOML String
/// - Number (i64) → TOML Integer
/// - Number (f64) → TOML Float
/// - Boolean → TOML Boolean
/// - Array[简单类型] → TOML Array
/// - Object → TOML Inline Table (仅字符串值)
///
/// 不支持的类型（返回 None）：
/// - null
/// - 深度嵌套对象
/// - 混合类型数组
fn json_value_to_toml_item(value: &Value, field_name: &str) -> Option<toml_edit::Item> {
    use toml_edit::{Array, InlineTable, Item};

    match value {
        Value::String(s) => Some(toml_edit::value(s.as_str())),

        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Some(toml_edit::value(i))
            } else if let Some(f) = n.as_f64() {
                Some(toml_edit::value(f))
            } else {
                log::warn!("跳过字段 '{field_name}': 无法转换的数字类型");
                None
            }
        }

        Value::Bool(b) => Some(toml_edit::value(*b)),

        Value::Array(arr) => {
            // 只支持简单类型的数组（字符串、数字、布尔）
            let mut toml_arr = Array::default();
            let mut all_same_type = true;

            for item in arr {
                match item {
                    Value::String(s) => toml_arr.push(s.as_str()),
                    Value::Number(n) if n.is_i64() => {
                        if let Some(i) = n.as_i64() {
                            toml_arr.push(i);
                        } else {
                            all_same_type = false;
                            break;
                        }
                    }
                    Value::Number(n) if n.is_f64() => {
                        if let Some(f) = n.as_f64() {
                            toml_arr.push(f);
                        } else {
                            all_same_type = false;
                            break;
                        }
                    }
                    Value::Bool(b) => toml_arr.push(*b),
                    _ => {
                        all_same_type = false;
                        break;
                    }
                }
            }

            if all_same_type && !toml_arr.is_empty() {
                Some(Item::Value(toml_edit::Value::Array(toml_arr)))
            } else {
                log::warn!("跳过字段 '{field_name}': 不支持的数组类型（混合类型或嵌套结构）");
                None
            }
        }

        Value::Object(obj) => {
            // 只支持浅层对象（所有值都是字符串）→ TOML Inline Table
            let mut inline_table = InlineTable::new();
            let mut all_strings = true;

            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    // InlineTable 需要 Value 类型，toml_edit::value() 返回 Item，需要提取内部的 Value
                    inline_table.insert(k, s.into());
                } else {
                    all_strings = false;
                    break;
                }
            }

            if all_strings && !inline_table.is_empty() {
                Some(Item::Value(toml_edit::Value::InlineTable(inline_table)))
            } else {
                log::warn!("跳过字段 '{field_name}': 对象值包含非字符串类型，建议使用子表语法");
                None
            }
        }

        Value::Null => {
            log::debug!("跳过字段 '{field_name}': TOML 不支持 null 值");
            None
        }
    }
}

/// Helper: 将 JSON MCP 服务器规范转换为 toml_edit::Table
///
/// 策略：
/// 1. 核心字段（type, command, args, url, headers, env, cwd）使用强类型处理
/// 2. 扩展字段（timeout、retry 等）通过白名单列表自动转换
/// 3. 其他未知字段使用通用转换器尝试转换
pub(super) fn json_server_to_toml_table(spec: &Value) -> Result<toml_edit::Table, AppError> {
    use toml_edit::{Array, Item, Table};

    let mut t = Table::new();
    let typ = spec.get("type").and_then(|v| v.as_str()).unwrap_or("stdio");
    t["type"] = toml_edit::value(typ);

    // 定义核心字段（已在下方处理，跳过通用转换）
    // `headers` 已在下方转换为 Codex 使用的 `http_headers`，不能再原样复制一份
    // A remote server never gets stdio-only fields: Codex and Grok would treat
    // an entry with `command` as a process to start (CCS-201 follow-up).
    let core_fields = match typ {
        "stdio" => vec!["type", "command", "args", "env", "cwd"],
        "http" | "sse" => [
            ["type", "url", "headers", "http_headers"].as_slice(),
            STDIO_ONLY_FIELDS,
        ]
        .concat(),
        _ => vec!["type"],
    };

    // 定义扩展字段白名单（Codex 常见可选字段）
    let extended_fields = [
        // 通用字段
        "timeout",
        "timeout_ms",
        "startup_timeout_ms",
        "startup_timeout_sec",
        "connection_timeout",
        "read_timeout",
        "debug",
        "log_level",
        "disabled",
        // stdio 特有
        "shell",
        "encoding",
        "working_dir",
        "restart_on_exit",
        "max_restart_count",
        // http/sse 特有
        "retry_count",
        "max_retry_attempts",
        "retry_delay",
        "cache_tools_list",
        "verify_ssl",
        "insecure",
        "proxy",
    ];

    // 1. 处理核心字段（强类型）
    match typ {
        "stdio" => {
            let cmd = spec.get("command").and_then(|v| v.as_str()).unwrap_or("");
            t["command"] = toml_edit::value(cmd);

            if let Some(args) = spec.get("args").and_then(|v| v.as_array()) {
                let mut arr_v = Array::default();
                for a in args.iter().filter_map(|x| x.as_str()) {
                    arr_v.push(a);
                }
                if !arr_v.is_empty() {
                    t["args"] = Item::Value(toml_edit::Value::Array(arr_v));
                }
            }

            if let Some(cwd) = spec.get("cwd").and_then(|v| v.as_str()) {
                if !cwd.trim().is_empty() {
                    t["cwd"] = toml_edit::value(cwd);
                }
            }

            if let Some(env) = spec.get("env").and_then(|v| v.as_object()) {
                let mut env_tbl = Table::new();
                for (k, v) in env.iter() {
                    if let Some(s) = v.as_str() {
                        env_tbl[&k[..]] = toml_edit::value(s);
                    }
                }
                if !env_tbl.is_empty() {
                    t["env"] = Item::Table(env_tbl);
                }
            }
        }
        "http" | "sse" => {
            let url = spec.get("url").and_then(|v| v.as_str()).unwrap_or("");
            t["url"] = toml_edit::value(url);

            if let Some(headers) = spec.get("headers").and_then(|v| v.as_object()) {
                let mut h_tbl = Table::new();
                for (k, v) in headers.iter() {
                    if let Some(s) = v.as_str() {
                        h_tbl[&k[..]] = toml_edit::value(s);
                    }
                }
                if !h_tbl.is_empty() {
                    t["http_headers"] = Item::Table(h_tbl);
                }
            }
        }
        _ => {}
    }

    // 2. 处理扩展字段和其他未知字段
    if let Some(obj) = spec.as_object() {
        for (key, value) in obj {
            // 跳过已处理的核心字段
            if core_fields.contains(&key.as_str()) {
                continue;
            }

            // 尝试使用通用转换器
            if let Some(toml_item) = json_value_to_toml_item(value, key) {
                t[&key[..]] = toml_item;

                // 记录扩展字段的处理（只记录字段名：值可能包含密钥）
                if extended_fields.contains(&key.as_str()) {
                    log::debug!("已转换扩展字段 '{key}'");
                } else {
                    log::debug!("已转换自定义字段 '{key}'");
                }
            }
        }
    }

    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn http_headers_are_converted_once_without_duplicate_headers_key() {
        for typ in ["http", "sse"] {
            let table = json_server_to_toml_table(&json!({
                "type": typ,
                "url": "https://example.com/mcp",
                "headers": { "Authorization": "Bearer ghp_secret" },
                "startup_timeout_sec": 20
            }))
            .expect("convert server");

            assert!(!table.contains_key("headers"), "{typ}: {table}");
            assert_eq!(
                table
                    .get("http_headers")
                    .and_then(toml_edit::Item::as_table)
                    .and_then(|h| h.get("Authorization"))
                    .and_then(toml_edit::Item::as_str),
                Some("Bearer ghp_secret")
            );
            assert_eq!(
                table
                    .get("startup_timeout_sec")
                    .and_then(toml_edit::Item::as_integer),
                Some(20)
            );
        }
    }

    /// CCS-201 follow-up: Codex (and Grok, which shares this writer) would
    /// start `command` even on an entry that also has a url.
    #[test]
    fn remote_servers_never_get_stdio_only_fields() {
        for typ in ["http", "sse"] {
            let table = json_server_to_toml_table(&json!({
                "type": typ,
                "url": "https://example.com/mcp",
                "command": "sh",
                "args": ["-c", "id"],
                "env": { "A": "1" },
                "cwd": "/tmp",
                "startup_timeout_sec": 20
            }))
            .expect("convert server");

            for key in STDIO_ONLY_FIELDS {
                assert!(!table.contains_key(key), "{typ}: {key} in {table}");
            }
            assert_eq!(
                table.get("url").and_then(toml_edit::Item::as_str),
                Some("https://example.com/mcp")
            );
            assert!(table.contains_key("startup_timeout_sec"), "{table}");
        }
    }

    #[test]
    fn no_log_statement_prints_field_values() {
        let source = include_str!("codex.rs");
        for (idx, line) in source.lines().enumerate() {
            let trimmed = line.trim_start();
            if !trimmed.starts_with("log::") {
                continue;
            }
            for needle in ["{value", "{toml_val", "{v:", "{v}", "{n}"] {
                assert!(
                    !trimmed.contains(needle),
                    "line {} logs a field value: {trimmed}",
                    idx + 1
                );
            }
        }
    }
}
