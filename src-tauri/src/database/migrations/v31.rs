//! v30 -> v31 (CL-01): stable ids for prompt versions.

use crate::database::Database;
use crate::error::AppError;
use rusqlite::{params, Connection};

impl Database {
    /// `prompt_versions.uid`: a content-derived id, so the same version gets
    /// the same id on every device and the history can be merged record by
    /// record (`prompt_version:<uid>`). Idempotent.
    pub(crate) fn migrate_v30_to_v31(conn: &Connection) -> Result<(), AppError> {
        Self::ensure_prompt_version_uids(conn)
    }

    /// Add the `uid` column if missing, fill it for rows that lack one and
    /// create its unique index. Also run by `create_tables`, before any
    /// migration inserts history rows.
    pub(crate) fn ensure_prompt_version_uids(conn: &Connection) -> Result<(), AppError> {
        if !Self::table_exists(conn, "prompt_versions")? {
            return Ok(());
        }
        Self::add_column_if_missing(conn, "prompt_versions", "uid", "TEXT")?;
        let db_err = |e: rusqlite::Error| AppError::Database(format!("prompt_versions.uid: {e}"));
        type Row = (i64, String, String, String, String, String, i64);
        let missing: Vec<Row> = {
            let mut stmt = conn
                .prepare(
                    "SELECT id, app_type, prompt_id, name, content, source, created_at
                     FROM prompt_versions WHERE uid IS NULL ORDER BY id",
                )
                .map_err(db_err)?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                })
                .map_err(db_err)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(db_err)?
        };
        for (id, app, prompt_id, name, content, source, created_at) in missing {
            let uid = super::super::dao::prompt_versions::prompt_version_uid(
                &app, &prompt_id, &name, &content, &source, created_at,
            );
            let taken: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM prompt_versions WHERE uid = ?1)",
                    params![uid],
                    |r| r.get(0),
                )
                .map_err(db_err)?;
            // Two identical rows (same prompt, content and millisecond).
            let uid = if taken { format!("{uid}-{id}") } else { uid };
            conn.execute(
                "UPDATE prompt_versions SET uid = ?1 WHERE id = ?2",
                params![uid, id],
            )
            .map_err(db_err)?;
        }
        conn.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_prompt_versions_uid ON prompt_versions(uid);",
        )
        .map_err(db_err)
    }
}
