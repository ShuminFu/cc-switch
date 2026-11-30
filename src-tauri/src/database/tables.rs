//! `CREATE TABLE` helpers shared by `schema.rs` and the migrations.

use rusqlite::Connection;

use crate::database::Database;
use crate::error::AppError;

impl Database {
    /// One row per synced record (`provider:claude/abc`, `mcp:fs`, ...):
    /// the hash of its current local content (`NULL` = deleted), the hash at
    /// the last successful sync (`base_hash`), and when/where it last changed.
    pub(crate) fn create_sync_changelog_table(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS sync_changelog (
                record_key TEXT PRIMARY KEY,
                kind TEXT NOT NULL,
                content_hash TEXT,
                base_hash TEXT,
                updated_at INTEGER NOT NULL,
                device_id TEXT NOT NULL
            );",
        )
        .map_err(|e| AppError::Database(format!("create sync_changelog: {e}")))
    }

    pub(crate) fn create_session_index_table(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS session_index (
                provider TEXT NOT NULL,
                path TEXT NOT NULL,
                size INTEGER NOT NULL,
                mtime_ns TEXT NOT NULL,
                meta TEXT,
                PRIMARY KEY (provider, path)
            );",
        )
        .map_err(|e| AppError::Database(format!("create session_index: {e}")))
    }

    pub(crate) fn create_enablement_table(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS resource_app_enablement (
                resource_type TEXT NOT NULL,
                resource_id TEXT NOT NULL,
                app TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (resource_type, resource_id, app)
            );",
        )
        .map_err(|e| AppError::Database(format!("create resource_app_enablement: {e}")))
    }

    pub(crate) fn create_activity_table(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS activity_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                app TEXT,
                payload TEXT NOT NULL DEFAULT '{}',
                created_at INTEGER NOT NULL,
                read INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_activity_events_read ON activity_events(read);",
        )
        .map_err(|e| AppError::Database(format!("create activity_events: {e}")))
    }
}
