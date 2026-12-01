//! v28 -> v29 (OB-05).

use crate::database::Database;
use crate::error::AppError;
use rusqlite::Connection;

impl Database {
    /// `proxy_request_logs.saved_cost_usd`: the cost a response-cache hit
    /// avoided (the cached response's usage at the provider's prices).
    /// Idempotent.
    pub(crate) fn migrate_v28_to_v29(conn: &Connection) -> Result<(), AppError> {
        if Self::table_exists(conn, "proxy_request_logs")? {
            Self::add_column_if_missing(conn, "proxy_request_logs", "saved_cost_usd", "TEXT")?;
        }
        Ok(())
    }
}
