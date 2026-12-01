//! v33 -> v34 (MO-05).

use crate::database::Database;
use crate::error::AppError;
use rusqlite::Connection;

impl Database {
    /// `proxy_client_keys` (named, hashed, revocable LAN keys) and
    /// `proxy_request_logs.client_key_name`. Idempotent.
    pub(crate) fn migrate_v33_to_v34(conn: &Connection) -> Result<(), AppError> {
        Self::create_client_keys_table(conn)
    }
}
