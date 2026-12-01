//! Prompt edit history (PL-14, schema v24).
//!
//! Every saved change of a prompt's name or content appends a row to
//! `prompt_versions`; consecutive identical saves are collapsed. Only the
//! newest [`MAX_VERSIONS_PER_PROMPT`] rows per prompt are kept.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::database::{lock_conn, Database};
use crate::error::AppError;

/// Older versions beyond this count are pruned on insert.
pub const MAX_VERSIONS_PER_PROMPT: i64 = 50;

/// One saved state of a prompt.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptVersion {
    #[cfg_attr(test, ts(type = "number"))]
    pub id: i64,
    pub prompt_id: String,
    pub name: String,
    pub content: String,
    /// `edit`, `restore`, `import` or `initial` (rows seeded by the v24 migration).
    pub source: String,
    #[cfg_attr(test, ts(type = "number"))]
    pub created_at: i64,
}

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::Database(e.to_string())
}

fn row_to_version(row: &rusqlite::Row<'_>) -> rusqlite::Result<PromptVersion> {
    Ok(PromptVersion {
        id: row.get(0)?,
        prompt_id: row.get(1)?,
        name: row.get(2)?,
        content: row.get(3)?,
        source: row.get(4)?,
        created_at: row.get(5)?,
    })
}

const SELECT_COLS: &str = "id, prompt_id, name, content, source, created_at";

/// CL-01 (v31): stable id of a version, the same on every device (versions
/// never change once written), so the history syncs record by record.
pub(crate) fn prompt_version_uid(
    app_type: &str,
    prompt_id: &str,
    name: &str,
    content: &str,
    source: &str,
    created_at: i64,
) -> String {
    let text = format!("{app_type}\n{prompt_id}\n{created_at}\n{source}\n{name}\n{content}");
    let mut hex = crate::services::sync_protocol::sha256_hex(text.as_bytes());
    hex.truncate(32);
    hex
}

impl Database {
    /// Append a version unless it equals the newest one. Returns the new row id.
    pub(crate) fn insert_prompt_version_on_conn(
        conn: &Connection,
        app_type: &str,
        prompt_id: &str,
        name: &str,
        content: &str,
        source: &str,
        created_at: i64,
    ) -> Result<Option<i64>, AppError> {
        let latest: Option<(String, String)> = conn
            .query_row(
                "SELECT name, content FROM prompt_versions
                 WHERE app_type = ?1 AND prompt_id = ?2 ORDER BY created_at DESC, id DESC LIMIT 1",
                params![app_type, prompt_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)?;
        if latest.as_ref().map(|(n, c)| (n.as_str(), c.as_str())) == Some((name, content)) {
            return Ok(None);
        }
        let uid = prompt_version_uid(app_type, prompt_id, name, content, source, created_at);
        conn.execute(
            "INSERT OR IGNORE INTO prompt_versions
               (app_type, prompt_id, name, content, source, created_at, uid)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![app_type, prompt_id, name, content, source, created_at, uid],
        )
        .map_err(db_err)?;
        if conn.changes() == 0 {
            return Ok(None); // the same version already exists
        }
        let id = conn.last_insert_rowid();
        // Synced versions keep their own timestamps: newest by time, not id.
        conn.execute(
            "DELETE FROM prompt_versions WHERE app_type = ?1 AND prompt_id = ?2 AND id NOT IN (
                SELECT id FROM prompt_versions WHERE app_type = ?1 AND prompt_id = ?2
                ORDER BY created_at DESC, id DESC LIMIT ?3)",
            params![app_type, prompt_id, MAX_VERSIONS_PER_PROMPT],
        )
        .map_err(db_err)?;
        Ok(Some(id))
    }

    pub fn add_prompt_version(
        &self,
        app_type: &str,
        prompt_id: &str,
        name: &str,
        content: &str,
        source: &str,
    ) -> Result<Option<i64>, AppError> {
        let conn = lock_conn!(self.conn);
        Self::insert_prompt_version_on_conn(
            &conn,
            app_type,
            prompt_id,
            name,
            content,
            source,
            chrono::Utc::now().timestamp_millis(),
        )
    }

    /// Versions of a prompt, newest first.
    pub fn list_prompt_versions(
        &self,
        app_type: &str,
        prompt_id: &str,
    ) -> Result<Vec<PromptVersion>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {SELECT_COLS} FROM prompt_versions
                 WHERE app_type = ?1 AND prompt_id = ?2 ORDER BY created_at DESC, id DESC"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![app_type, prompt_id], row_to_version)
            .map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn get_prompt_version(
        &self,
        app_type: &str,
        version_id: i64,
    ) -> Result<Option<PromptVersion>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            &format!("SELECT {SELECT_COLS} FROM prompt_versions WHERE app_type = ?1 AND id = ?2"),
            params![app_type, version_id],
            row_to_version,
        )
        .optional()
        .map_err(db_err)
    }

    /// PL-14 (v24): create the history table and seed one `initial` version
    /// per existing prompt, so the first edit after the upgrade has a base.
    pub(crate) fn migrate_v23_to_v24(conn: &Connection) -> Result<(), AppError> {
        Self::create_prompt_versions_table(conn)?;
        Self::ensure_prompt_version_uids(conn)?;
        if !Self::table_exists(conn, "prompts")? {
            return Ok(());
        }
        let prompts: Vec<(String, String, String, String, i64)> = {
            let mut stmt = conn
                .prepare(
                    "SELECT app_type, id, name, content, COALESCE(updated_at, created_at, 0)
                     FROM prompts",
                )
                .map_err(db_err)?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })
                .map_err(db_err)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(db_err)?
        };
        for (app, id, name, content, ts) in prompts {
            // Prompt timestamps are seconds; history uses milliseconds.
            Self::insert_prompt_version_on_conn(
                conn,
                &app,
                &id,
                &name,
                &content,
                "initial",
                ts.saturating_mul(1000),
            )?;
        }
        Ok(())
    }
}
