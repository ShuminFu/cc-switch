//! Schema 迁移 v16 -> v17（保留当时的历史 DDL，请勿改写）。

use crate::database::Database;
use crate::error::AppError;
use rusqlite::Connection;

impl Database {
    /// v16 -> v17: session-usage sync cursors track the byte offset of the last
    /// complete line (`last_byte_offset`, NULL for rows written by older
    /// versions, which are converted once from `last_line_offset` on the next
    /// sync) and, for Codex, the parser state needed to resume mid-file
    /// (`parser_state`, JSON), plus a fingerprint of the file's first line
    /// (`first_line_fingerprint`) so a file replaced by a longer one is
    /// re-read from the start.
    pub(in crate::database::schema) fn migrate_v16_to_v17(
        conn: &Connection,
    ) -> Result<(), AppError> {
        if !Self::table_exists(conn, "session_log_sync")? {
            return Ok(());
        }
        Self::add_column_if_missing(conn, "session_log_sync", "last_byte_offset", "INTEGER")?;
        Self::add_column_if_missing(conn, "session_log_sync", "parser_state", "TEXT")?;
        Self::add_column_if_missing(conn, "session_log_sync", "first_line_fingerprint", "TEXT")?;
        Ok(())
    }
}
