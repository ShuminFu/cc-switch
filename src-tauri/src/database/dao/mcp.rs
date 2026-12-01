//! MCP 服务器数据访问对象
//!
//! 提供 MCP 服务器的 CRUD 操作。

use crate::app_config::{McpApps, McpServer};
use crate::database::dao::enablement;
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use indexmap::IndexMap;
use rusqlite::params;

impl Database {
    /// 获取所有 MCP 服务器
    pub fn get_all_mcp_servers(&self) -> Result<IndexMap<String, McpServer>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT id, name, server_config, description, homepage, docs, tags
             FROM mcp_servers
             ORDER BY name ASC, id ASC",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        let server_iter = stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let name: String = row.get(1)?;
                let server_config_str: String = row.get(2)?;
                let description: Option<String> = row.get(3)?;
                let homepage: Option<String> = row.get(4)?;
                let docs: Option<String> = row.get(5)?;
                let tags_str: String = row.get(6)?;

                let mut server: serde_json::Value =
                    serde_json::from_str(&server_config_str).unwrap_or_default();
                // EX-01: env / headers secrets live in the keychain.
                crate::secrets::reveal_mcp_spec(&mut server);
                let tags = serde_json::from_str(&tags_str).unwrap_or_default();

                Ok((
                    id.clone(),
                    McpServer {
                        id,
                        name,
                        server,
                        // Filled from resource_app_enablement below.
                        apps: McpApps::default(),
                        description,
                        homepage,
                        docs,
                        tags,
                    },
                ))
            })
            .map_err(|e| AppError::Database(e.to_string()))?;

        let enablement = enablement::load(&conn, enablement::RESOURCE_MCP)?;
        let mut servers = IndexMap::new();
        for server_res in server_iter {
            let (id, mut server) = server_res.map_err(|e| AppError::Database(e.to_string()))?;
            // REF-02/NX-04: the enablement table is the only source; a
            // server without rows is disabled everywhere.
            if let Some(apps) = enablement.get(&id) {
                enablement::apply(apps, |app, on| server.apps.set_enabled_for(app, on));
            }
            servers.insert(id, server);
        }
        Ok(servers)
    }

    /// 保存 MCP 服务器
    pub fn save_mcp_server(&self, server: &McpServer) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        let old_refs = stored_refs(&conn, &server.id);
        // EX-01: secret env / headers values go to the keychain.
        let mut spec = server.server.clone();
        crate::secrets::protect_mcp_spec(&mut spec, &server.id);
        conn.execute(
            "INSERT OR REPLACE INTO mcp_servers (
                id, name, server_config, description, homepage, docs, tags
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                server.id,
                server.name,
                serde_json::to_string(&spec).map_err(|e| AppError::Database(format!(
                    "Failed to serialize server config: {e}"
                )))?,
                server.description,
                server.homepage,
                server.docs,
                serde_json::to_string(&server.tags)
                    .map_err(|e| AppError::Database(format!("Failed to serialize tags: {e}")))?,
            ],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        enablement::store(&conn, enablement::RESOURCE_MCP, &server.id, |app| {
            server.apps.is_enabled_for(app)
        })?;
        let new_refs = crate::secrets::mcp_refs(&spec);
        for r in old_refs.iter().filter(|r| !new_refs.contains(r)) {
            crate::secrets::forget(r);
        }
        Ok(())
    }

    /// 删除 MCP 服务器
    pub fn delete_mcp_server(&self, id: &str) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        let refs = stored_refs(&conn, id);
        conn.execute("DELETE FROM mcp_servers WHERE id = ?1", params![id])
            .map_err(|e| AppError::Database(e.to_string()))?;
        enablement::delete(&conn, enablement::RESOURCE_MCP, id)?;
        for r in refs {
            crate::secrets::forget(&r);
        }
        Ok(())
    }
}

/// Keychain references in the stored spec of server `id` (EX-01).
fn stored_refs(conn: &rusqlite::Connection, id: &str) -> Vec<String> {
    conn.query_row(
        "SELECT server_config FROM mcp_servers WHERE id = ?1",
        params![id],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
    .map(|v| crate::secrets::mcp_refs(&v))
    .unwrap_or_default()
}
