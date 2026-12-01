//! MCP 服务器数据访问对象
//!
//! 提供 MCP 服务器的 CRUD 操作。
//!
//! FEAT-12：开启系统钥匙串存储后，`server_config` 中的 env / headers 密钥以
//! `secret://mcp/<id>/...` 引用保存；读取时在这里解析，MCP 投影到各应用 live
//! 配置时拿到的仍是真实值。

use crate::app_config::{McpApps, McpServer};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use crate::services::secret_store::{ref_base, KIND_MCP};
use indexmap::IndexMap;
use rusqlite::params;

fn mcp_ref_base(id: &str) -> String {
    ref_base(KIND_MCP, &[id])
}

impl Database {
    /// 获取所有 MCP 服务器
    pub fn get_all_mcp_servers(&self) -> Result<IndexMap<String, McpServer>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn.prepare(
            "SELECT id, name, server_config, description, homepage, docs, tags, enabled_claude, enabled_codex, enabled_gemini, enabled_grokbuild, enabled_opencode, enabled_hermes, enabled_openclaw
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
                let enabled_openclaw: bool = row.get(13)?;

                let server = serde_json::from_str(&server_config_str).unwrap_or_default();
                let tags = serde_json::from_str(&tags_str).unwrap_or_default();

                Ok((
                    id.clone(),
                    McpServer {
                        id,
                        name,
                        server,
                        apps: McpApps {
                            claude: enabled_claude,
                            codex: enabled_codex,
                            gemini: enabled_gemini,
                            grokbuild: enabled_grokbuild,
                            opencode: enabled_opencode,
                            hermes: enabled_hermes,
                            openclaw: enabled_openclaw,
                        },
                        description,
                        homepage,
                        docs,
                        tags,
                    },
                ))
            })
            .map_err(|e| AppError::Database(e.to_string()))?;

        let mut servers = IndexMap::new();
        for server_res in server_iter {
            let (id, server) = server_res.map_err(|e| AppError::Database(e.to_string()))?;
            servers.insert(id, server);
        }
        // 释放数据库锁后再解析钥匙串引用（FEAT-12）
        drop(stmt);
        drop(conn);
        for server in servers.values_mut() {
            self.secrets.resolve_value(&mut server.server);
        }
        Ok(servers)
    }

    /// 保存 MCP 服务器
    pub fn save_mcp_server(&self, server: &McpServer) -> Result<(), AppError> {
        // 开启钥匙串存储时先把密钥写入钥匙串（在拿数据库锁之前，FEAT-12）
        let base = mcp_ref_base(&server.id);
        let server_config = self.encode_secret_json(&base, &server.server)?;
        let conn = lock_conn!(self.conn);
        let old: Option<String> = conn
            .query_row(
                "SELECT server_config FROM mcp_servers WHERE id = ?1",
                params![server.id],
                |row| row.get(0),
            )
            .ok();
        conn.execute(
            "INSERT OR REPLACE INTO mcp_servers (
                id, name, server_config, description, homepage, docs, tags,
                enabled_claude, enabled_codex, enabled_gemini, enabled_grokbuild, enabled_opencode, enabled_hermes,
                enabled_openclaw
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                server.id,
                server.name,
                server_config,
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
                server.apps.openclaw,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        drop(conn);
        self.forget_dropped_secrets(&base, old.as_deref(), Some(&server_config));
        Ok(())
    }

    /// 删除 MCP 服务器
    pub fn delete_mcp_server(&self, id: &str) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        let old: Option<String> = conn
            .query_row(
                "SELECT server_config FROM mcp_servers WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .ok();
        conn.execute("DELETE FROM mcp_servers WHERE id = ?1", params![id])
            .map_err(|e| AppError::Database(e.to_string()))?;
        drop(conn);
        // 删除后清理该服务器在系统钥匙串中的条目（FEAT-12）
        self.forget_dropped_secrets(&mcp_ref_base(id), old.as_deref(), None);
        Ok(())
    }
}
