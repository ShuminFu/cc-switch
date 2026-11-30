//! MCP 服务器数据访问对象
//!
//! 提供 MCP 服务器的 CRUD 操作。
//!
//! 每个支持 MCP 的应用有一列 `enabled_<app>`（列表来自应用 registry）。

use crate::app_config::{enabled_column, McpApps, McpServer};
use crate::database::{lock_conn, Database};
use crate::error::AppError;
use indexmap::IndexMap;
use rusqlite::params;
use rusqlite::types::Value as SqlValue;

impl Database {
    /// 获取所有 MCP 服务器
    pub fn get_all_mcp_servers(&self) -> Result<IndexMap<String, McpServer>, AppError> {
        let flag_apps = McpApps::db_apps();
        let flag_columns: Vec<String> = flag_apps.iter().map(enabled_column).collect();
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(&format!(
                "SELECT id, name, server_config, description, homepage, docs, tags, {}
             FROM mcp_servers
             ORDER BY name ASC, id ASC",
                flag_columns.join(", ")
            ))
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
                let mut apps = McpApps::default();
                for (offset, app) in flag_apps.iter().enumerate() {
                    apps.set_enabled_for(app, row.get(7 + offset)?);
                }

                let server =
                    serde_json::from_str(&crate::secret_vault::open_json_str(&server_config_str))
                        .unwrap_or_default();
                let tags = serde_json::from_str(&tags_str).unwrap_or_default();

                Ok((
                    id.clone(),
                    McpServer {
                        id,
                        name,
                        server,
                        apps,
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
        Ok(servers)
    }

    /// 保存 MCP 服务器
    pub fn save_mcp_server(&self, server: &McpServer) -> Result<(), AppError> {
        // FEAT-01: env tokens / API keys in server configs go to the vault.
        let server_json = serde_json::to_string(&crate::secret_vault::seal(&server.server))
            .map_err(|e| AppError::Database(format!("Failed to serialize server config: {e}")))?;
        let tags_json = serde_json::to_string(&server.tags)
            .map_err(|e| AppError::Database(format!("Failed to serialize tags: {e}")))?;
        let flag_apps = McpApps::db_apps();
        let columns: Vec<String> = flag_apps.iter().map(enabled_column).collect();

        let mut values: Vec<SqlValue> = vec![
            server.id.clone().into(),
            server.name.clone().into(),
            server_json.into(),
            server.description.clone().into(),
            server.homepage.clone().into(),
            server.docs.clone().into(),
            tags_json.into(),
        ];
        values.extend(
            flag_apps
                .iter()
                .map(|app| SqlValue::from(server.apps.is_enabled_for(app))),
        );
        let placeholders: Vec<String> = (1..=values.len()).map(|i| format!("?{i}")).collect();

        let conn = lock_conn!(self.conn);
        conn.execute(
            &format!(
                "INSERT OR REPLACE INTO mcp_servers (
                id, name, server_config, description, homepage, docs, tags,
                {}
            ) VALUES ({})",
                columns.join(", "),
                placeholders.join(", ")
            ),
            rusqlite::params_from_iter(values),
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
