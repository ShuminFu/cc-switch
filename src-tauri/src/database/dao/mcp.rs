//! MCP 服务器数据访问对象
//!
//! 提供 MCP 服务器的 CRUD 操作。

use crate::app_config::{McpApps, McpServer};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use indexmap::IndexMap;
use rusqlite::params;

impl Database {
    /// 获取所有 MCP 服务器
    pub fn get_all_mcp_servers(&self) -> Result<IndexMap<String, McpServer>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn.prepare(
            "SELECT id, name, server_config, description, homepage, docs, tags, enabled_claude, enabled_codex, enabled_gemini, enabled_grokbuild, enabled_opencode, enabled_hermes
             FROM mcp_servers
             ORDER BY name ASC, id ASC"
        ).map_err(|e| AppError::Database(e.to_string()))?;

        let server_iter = stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let name: String = row.get(1)?;
                let server_config_str: String = row.get(2)?;
                let description: Option<String> = row.get(3)?;
                let homepage: Option<String> = row.get(4)?;
                let docs: Option<String> = row.get(5)?;
                let tags_str: String = row.get(6)?;
                let enabled_claude: bool = row.get(7)?;
                let enabled_codex: bool = row.get(8)?;
                let enabled_gemini: bool = row.get(9)?;
                let enabled_grokbuild: bool = row.get(10)?;
                let enabled_opencode: bool = row.get(11)?;
                let enabled_hermes: bool = row.get(12)?;

                // 解析失败的行稍后跳过并上报，而不是变成 null 定义阻断整个应用的投影
                let parsed = serde_json::from_str::<serde_json::Value>(&server_config_str)
                    .map_err(|e| e.to_string());
                let tags = serde_json::from_str(&tags_str).unwrap_or_default();

                Ok((
                    parsed,
                    (
                        id.clone(),
                        McpServer {
                            id,
                            name,
                            server: serde_json::Value::Null,
                            apps: McpApps {
                                claude: enabled_claude,
                                codex: enabled_codex,
                                gemini: enabled_gemini,
                                grokbuild: enabled_grokbuild,
                                opencode: enabled_opencode,
                                hermes: enabled_hermes,
                            },
                            description,
                            homepage,
                            docs,
                            tags,
                        },
                    ),
                ))
            })
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut servers = IndexMap::new();
        for server_res in server_iter {
            let (parsed, (id, mut server)) =
                server_res.map_err(|e| AppError::Database(e.to_string()))?;
            match parsed {
                Ok(spec) => {
                    server.server = spec;
                    servers.insert(id, server);
                }
                Err(err) => log::warn!("跳过 server_config 无法解析的 MCP 服务器 '{id}': {err}"),
            }
        }
        Ok(servers)
    }

    /// 保存 MCP 服务器
    pub fn save_mcp_server(&self, server: &McpServer) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT OR REPLACE INTO mcp_servers (
                id, name, server_config, description, homepage, docs, tags,
                enabled_claude, enabled_codex, enabled_gemini, enabled_grokbuild, enabled_opencode, enabled_hermes
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                server.id,
                server.name,
                serde_json::to_string(&server.server).map_err(|e| AppError::Database(format!(
                    "Failed to serialize server config: {e}"
                )))?,
                server.description,
                server.homepage,
                server.docs,
                serde_json::to_string(&server.tags)
                    .map_err(|e| AppError::Database(format!("Failed to serialize tags: {e}")))?,
                server.apps.claude,
                server.apps.codex,
                server.apps.gemini,
                server.apps.grokbuild,
                server.apps.opencode,
                server.apps.hermes,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    /// 删除 MCP 服务器
    pub fn delete_mcp_server(&self, id: &str) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute("DELETE FROM mcp_servers WHERE id = ?1", params![id])
            .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrupt_server_config_row_is_skipped_not_nulled() -> Result<(), AppError> {
        let db = Database::memory()?;
        db.save_mcp_server(&McpServer {
            id: "good".into(),
            name: "good".into(),
            server: serde_json::json!({ "command": "echo" }),
            apps: McpApps::default(),
            description: None,
            homepage: None,
            docs: None,
            tags: Vec::new(),
        })?;
        {
            let conn = lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO mcp_servers (id, name, server_config, tags) VALUES ('bad', 'bad', '{not json', '[]')",
                [],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        }

        let servers = db.get_all_mcp_servers()?;
        assert!(servers.contains_key("good"));
        assert!(!servers.contains_key("bad"));
        Ok(())
    }
}
