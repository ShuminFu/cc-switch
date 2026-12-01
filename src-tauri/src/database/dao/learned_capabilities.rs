//! Persisted model-list capabilities per (provider, model) (CCS-1316).

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::params;

/// A stored row: provider id (`""` = model-only), normalized model,
/// capabilities JSON, epoch seconds of the report.
pub type LearnedRow = (String, String, String, i64);

impl Database {
    /// The newest `limit` rows reported at or after `since` (epoch seconds).
    pub fn load_learned_capabilities(
        &self,
        since: i64,
        limit: usize,
    ) -> Result<Vec<LearnedRow>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn.prepare(
            "SELECT provider_id, model, capabilities, updated_at
             FROM learned_model_capabilities WHERE updated_at >= ?1
             ORDER BY updated_at DESC LIMIT ?2",
        )?;
        let rows = stmt
            .query_map(params![since, limit as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<Result<_, _>>()?;
        Ok(rows)
    }

    /// Upserts `rows`, then drops rows older than `expired_before` and all
    /// but the newest `keep`.
    pub fn store_learned_capabilities(
        &self,
        rows: &[LearnedRow],
        expired_before: i64,
        keep: usize,
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn.transaction()?;
        for (provider, model, caps, at) in rows {
            tx.execute(
                "INSERT INTO learned_model_capabilities (provider_id, model, capabilities, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(provider_id, model) DO UPDATE SET
                    capabilities = excluded.capabilities, updated_at = excluded.updated_at",
                params![provider, model, caps, at],
            )?;
        }
        tx.execute(
            "DELETE FROM learned_model_capabilities WHERE updated_at < ?1",
            [expired_before],
        )?;
        tx.execute(
            "DELETE FROM learned_model_capabilities WHERE rowid NOT IN (
                SELECT rowid FROM learned_model_capabilities
                ORDER BY updated_at DESC LIMIT ?1)",
            [keep as i64],
        )?;
        tx.commit()?;
        Ok(())
    }
}
