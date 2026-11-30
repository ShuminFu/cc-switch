//! Persistent session index rows (FEAT-05). Schema v18.

use rusqlite::params;

use crate::database::{lock_conn, Database};
use crate::error::AppError;

/// (provider, path, size, mtime_ns, meta JSON or NULL)
pub type SessionIndexRow = (String, String, u64, u128, Option<String>);

impl Database {
    pub fn load_session_index(&self) -> Result<Vec<SessionIndexRow>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare("SELECT provider, path, size, mtime_ns, meta FROM session_index")
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                let size: i64 = r.get(2)?;
                let mtime: String = r.get(3)?;
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    size.max(0) as u64,
                    mtime.parse::<u128>().unwrap_or(0),
                    r.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(|e| AppError::Database(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(e.to_string()))
    }

    /// Replace the rows of `providers` with `rows` in one transaction.
    pub fn replace_session_index(
        &self,
        providers: &[&str],
        rows: &[SessionIndexRow],
    ) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;
        for p in providers {
            tx.execute("DELETE FROM session_index WHERE provider = ?1", params![p])
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO session_index (provider, path, size, mtime_ns, meta)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(|e| AppError::Database(e.to_string()))?;
            for (provider, path, size, mtime, meta) in rows {
                stmt.execute(params![
                    provider,
                    path,
                    *size as i64,
                    mtime.to_string(),
                    meta
                ])
                .map_err(|e| AppError::Database(e.to_string()))?;
            }
        }
        tx.commit().map_err(|e| AppError::Database(e.to_string()))
    }
}
