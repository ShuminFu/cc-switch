//! Session full-text index rows (UX-11). Schema v23.

use std::collections::HashMap;

use rusqlite::{params, params_from_iter};

use crate::database::{lock_conn, Database};
use crate::error::AppError;

/// One indexed session: its messages as `(index, role, masked text)`.
#[derive(Debug, Clone)]
pub struct FtsSessionDoc {
    pub provider: String,
    pub source_path: String,
    pub session_id: String,
    pub stamp: String,
    pub messages: Vec<(i64, String, String)>,
}

/// A matching message, best first.
#[derive(Debug, Clone)]
pub struct FtsRawHit {
    pub provider: String,
    pub source_path: String,
    pub msg_index: i64,
    pub role: String,
    /// Snippet with `\u{1}` / `\u{2}` around the matches (FTS queries) or
    /// the whole message (LIKE-only queries).
    pub snippet: String,
}

/// `(provider, source_path) -> (session_id, stamp)`
pub type FtsState = HashMap<(String, String), (String, String)>;

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::Database(e.to_string())
}

impl Database {
    pub fn fts_load_state(&self) -> Result<FtsState, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare("SELECT provider, source_path, session_id, stamp FROM session_fts_state")
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
                    (r.get::<_, String>(2)?, r.get::<_, String>(3)?),
                ))
            })
            .map_err(db_err)?;
        rows.collect::<Result<FtsState, _>>().map_err(db_err)
    }

    /// Replace the indexed messages of `docs` in one transaction.
    pub fn fts_apply(&self, docs: &[FtsSessionDoc], now: i64) -> Result<(), AppError> {
        let mut conn = lock_conn!(self.conn);
        let tx = conn.transaction().map_err(db_err)?;
        {
            let mut del = tx
                .prepare("DELETE FROM session_fts WHERE provider = ?1 AND source_path = ?2")
                .map_err(db_err)?;
            let mut ins = tx
                .prepare(
                    "INSERT INTO session_fts (content, provider, source_path, msg_index, role)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(db_err)?;
            let mut state = tx
                .prepare(
                    "INSERT OR REPLACE INTO session_fts_state
                     (provider, source_path, session_id, stamp, indexed_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(db_err)?;
            for doc in docs {
                del.execute(params![doc.provider, doc.source_path])
                    .map_err(db_err)?;
                for (idx, role, content) in &doc.messages {
                    ins.execute(params![content, doc.provider, doc.source_path, idx, role])
                        .map_err(db_err)?;
                }
                state
                    .execute(params![
                        doc.provider,
                        doc.source_path,
                        doc.session_id,
                        doc.stamp,
                        now
                    ])
                    .map_err(db_err)?;
            }
        }
        tx.commit().map_err(db_err)
    }

    /// Drop sessions (deleted or no longer listed) from the index.
    pub fn fts_remove(&self, keys: &[(String, String)]) -> Result<(), AppError> {
        if keys.is_empty() {
            return Ok(());
        }
        let mut conn = lock_conn!(self.conn);
        let tx = conn.transaction().map_err(db_err)?;
        for (provider, path) in keys {
            tx.execute(
                "DELETE FROM session_fts WHERE provider = ?1 AND source_path = ?2",
                params![provider, path],
            )
            .map_err(db_err)?;
            tx.execute(
                "DELETE FROM session_fts_state WHERE provider = ?1 AND source_path = ?2",
                params![provider, path],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)
    }

    /// Remove every indexed message (index disabled).
    pub fn fts_clear(&self) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute_batch(
            "DELETE FROM session_fts; DELETE FROM session_fts_state;
             INSERT INTO session_fts(session_fts) VALUES ('optimize');",
        )
        .map_err(db_err)
    }

    pub fn fts_session_count(&self) -> Result<u32, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row("SELECT COUNT(*) FROM session_fts_state", [], |r| {
            r.get::<_, i64>(0)
        })
        .map(|n| n.max(0) as u32)
        .map_err(db_err)
    }

    /// Run a search. `match_expr` is an FTS5 query (trigram phrases) or
    /// `None` when every term is shorter than three characters; `like` are
    /// extra `content LIKE` patterns that must all match.
    pub fn fts_search(
        &self,
        match_expr: Option<&str>,
        like: &[String],
        max_rows: u32,
    ) -> Result<Vec<FtsRawHit>, AppError> {
        let conn = lock_conn!(self.conn);
        let like_sql: String = (0..like.len())
            .map(|i| format!(" AND content LIKE ?{} ESCAPE '\\'", i + 2))
            .collect();
        let (sql, mut values): (String, Vec<String>) = match match_expr {
            Some(expr) => (
                format!(
                    "SELECT provider, source_path, msg_index, role,
                            snippet(session_fts, 0, char(1), char(2), '…', 24)
                     FROM session_fts WHERE session_fts MATCH ?1{like_sql}
                     ORDER BY rank LIMIT {max_rows}"
                ),
                vec![expr.to_string()],
            ),
            None => (
                format!(
                    "SELECT provider, source_path, msg_index, role, content
                     FROM session_fts WHERE ?1 = ?1{like_sql}
                     LIMIT {max_rows}"
                ),
                vec![String::new()],
            ),
        };
        values.extend(like.iter().cloned());
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let rows = stmt
            .query_map(params_from_iter(values.iter()), |r| {
                Ok(FtsRawHit {
                    provider: r.get(0)?,
                    source_path: r.get(1)?,
                    msg_index: r.get(2)?,
                    role: r.get(3)?,
                    snippet: r.get(4)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }
}
