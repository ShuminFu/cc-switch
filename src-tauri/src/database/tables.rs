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

    /// UX-11 (v23): full-text index of session messages. `session_fts` is an
    /// FTS5 table with the trigram tokenizer (substring search, works for CJK);
    /// `session_fts_state` remembers which version (`stamp`) of each session
    /// is indexed so updates are incremental. Both are derived, local-only
    /// data: SQL exports skip every `session_fts*` object.
    pub(crate) fn create_session_fts_tables(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS session_fts_state (
                provider TEXT NOT NULL,
                source_path TEXT NOT NULL,
                session_id TEXT NOT NULL,
                stamp TEXT NOT NULL,
                indexed_at INTEGER NOT NULL,
                PRIMARY KEY (provider, source_path)
            );
            CREATE VIRTUAL TABLE IF NOT EXISTS session_fts USING fts5(
                content,
                provider UNINDEXED,
                source_path UNINDEXED,
                msg_index UNINDEXED,
                role UNINDEXED,
                tokenize = 'trigram'
            );",
        )
        .map_err(|e| AppError::Database(format!("create session_fts: {e}")))
    }

    /// UX-13 (v23): session attribution hints on usage rows. `client_session`
    /// is 1 when the client sent its own session id, 0 when the proxy
    /// generated one, NULL for older rows; `client_cwd` is the working
    /// directory named in the request's prompt.
    pub(crate) fn add_session_attribution_columns(conn: &Connection) -> Result<(), AppError> {
        if !Self::table_exists(conn, "proxy_request_logs")? {
            return Ok(());
        }
        Self::add_column_if_missing(conn, "proxy_request_logs", "client_session", "INTEGER")?;
        Self::add_column_if_missing(conn, "proxy_request_logs", "client_cwd", "TEXT")?;
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_request_logs_client_cwd
             ON proxy_request_logs(client_cwd) WHERE client_cwd IS NOT NULL;",
        )
        .map_err(|e| AppError::Database(format!("create idx_request_logs_client_cwd: {e}")))
    }

    /// PL-14 (v24): prompt edit history (`dao/prompt_versions.rs`).
    pub(crate) fn create_prompt_versions_table(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS prompt_versions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                app_type TEXT NOT NULL,
                prompt_id TEXT NOT NULL,
                name TEXT NOT NULL,
                content TEXT NOT NULL,
                source TEXT NOT NULL DEFAULT 'edit',
                created_at INTEGER NOT NULL,
                uid TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_prompt_versions_prompt
            ON prompt_versions(app_type, prompt_id, id);",
        )
        .map_err(|e| AppError::Database(format!("create prompt_versions: {e}")))
    }

    /// AG-11 (v28): pins, notes and tags of sessions, keyed by
    /// `(provider_id, session_id)` so they survive re-indexing and moved
    /// session files. Local to this device (sessions are local files).
    pub(crate) fn create_session_annotations_table(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS session_annotations (
                provider_id TEXT NOT NULL,
                session_id TEXT NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 0,
                note TEXT,
                tags TEXT NOT NULL DEFAULT '[]',
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (provider_id, session_id)
            );",
        )
        .map_err(|e| AppError::Database(format!("create session_annotations: {e}")))
    }

    /// AG-06 / AG-07 (v28): subagent and slash-command libraries. `content`
    /// is the Markdown file exactly as imported or edited; per-app
    /// enablement lives in `resource_app_enablement` (`agent` / `command`).
    /// `library_versions` keeps their edit history (like `prompt_versions`).
    pub(crate) fn create_library_tables(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS subagents (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                content TEXT NOT NULL,
                created_at INTEGER,
                updated_at INTEGER
            );
            CREATE TABLE IF NOT EXISTS slash_commands (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                content TEXT NOT NULL,
                created_at INTEGER,
                updated_at INTEGER
            );
            CREATE TABLE IF NOT EXISTS library_versions (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                item_id TEXT NOT NULL,
                content TEXT NOT NULL,
                source TEXT NOT NULL DEFAULT 'edit',
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_library_versions_item
            ON library_versions(kind, item_id, id);",
        )
        .map_err(|e| AppError::Database(format!("create library tables: {e}")))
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
