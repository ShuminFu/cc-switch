//! Schema 迁移 v15 -> v16（保留当时的历史 DDL，请勿改写）。

use crate::database::Database;
use crate::error::AppError;
use rusqlite::Connection;

impl Database {
    /// v15 -> v16: rewrite `model_pricing.model_id` to the normalized form used by
    /// every pricing lookup (lowercase, provider prefix stripped, ...).
    ///
    /// Before v16 the manual save path stored IDs as typed, so a non-normalized row
    /// can only come from the user. When it collides with an already-normalized row
    /// (a seed or models.dev import), the user's prices win. Zero-cost usage rows are
    /// repriced by the startup cost backfill that runs after migrations.
    pub(in crate::database::schema) fn migrate_v15_to_v16(
        conn: &Connection,
    ) -> Result<(), AppError> {
        if !Self::table_exists(conn, "model_pricing")? {
            return Ok(());
        }
        let rows = {
            let mut stmt = conn
                .prepare("SELECT rowid, model_id FROM model_pricing ORDER BY rowid")
                .map_err(|e| AppError::Database(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|e| AppError::Database(e.to_string()))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| AppError::Database(e.to_string()))?;
            rows
        };

        for (rowid, model_id) in rows {
            let normalized = crate::services::usage_stats::normalize_pricing_model_id(&model_id);
            if normalized == model_id || normalized.is_empty() {
                continue;
            }
            conn.execute(
                "DELETE FROM model_pricing WHERE model_id = ?1 AND rowid <> ?2",
                rusqlite::params![normalized, rowid],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
            conn.execute(
                "UPDATE model_pricing SET model_id = ?1 WHERE rowid = ?2",
                rusqlite::params![normalized, rowid],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
            log::info!("模型定价 ID 已规范化: {model_id} -> {normalized}");
        }
        Ok(())
    }
}
