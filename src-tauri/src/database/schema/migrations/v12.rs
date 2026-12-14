//! Schema 迁移 v11 -> v12（保留当时的历史 DDL，请勿改写）。

use crate::database::Database;
use crate::error::AppError;
use rusqlite::Connection;

impl Database {
    /// v11 -> v12 迁移：添加项目 Profiles 表
    /// 与 create_tables_on_conn 中的建表语句保持一致（IF NOT EXISTS 保证幂等）
    pub(in crate::database::schema) fn migrate_v11_to_v12(
        conn: &Connection,
    ) -> Result<(), AppError> {
        conn.execute(
            "CREATE TABLE IF NOT EXISTS profiles (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                payload TEXT NOT NULL,
                sort_order INTEGER,
                created_at INTEGER,
                updated_at INTEGER
            )",
            [],
        )
        .map_err(|e| AppError::Database(format!("v11 -> v12 创建 profiles 表失败: {e}")))?;
        Ok(())
    }
}
