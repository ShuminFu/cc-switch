//! v26 -> v27 (RT-04).

use crate::database::Database;
use crate::error::AppError;
use rusqlite::Connection;

impl Database {
    /// v26 -> v27 (RT-04): `proxy_request_logs.routing_reason`, why the
    /// serving provider was chosen (context window, overflow fallback, …).
    /// Idempotent.
    pub(crate) fn migrate_v26_to_v27(conn: &Connection) -> Result<(), AppError> {
        if Self::table_exists(conn, "proxy_request_logs")? {
            Self::add_column_if_missing(conn, "proxy_request_logs", "routing_reason", "TEXT")?;
        }
        Ok(())
    }
}
