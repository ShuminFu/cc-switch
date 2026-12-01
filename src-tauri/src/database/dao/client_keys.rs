//! Named client keys for remote (LAN) access to the proxy (MO-05, v34).
//!
//! Only a SHA-256 hash of each key is stored (`key_hash`); the plain key is
//! shown once when it is created. Keys are local to this device (in
//! `SYNC_SKIP_TABLES`): they grant access to *this* machine's proxy.

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

/// One client key as stored (never the key itself).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientKeyRecord {
    pub id: String,
    pub name: String,
    /// First characters of the key, to recognise it (`ccsk_ab12…`).
    pub key_prefix: String,
    /// Granted scopes: `proxy`, `read`, `control`.
    pub scopes: Vec<String>,
    /// Unix seconds.
    #[cfg_attr(test, ts(type = "number"))]
    pub created_at: i64,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub last_used_at: Option<i64>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub revoked_at: Option<i64>,
    /// Pairing keys (MO-06) expire at this time until their first use.
    #[cfg_attr(test, ts(type = "number | null"))]
    pub expires_at: Option<i64>,
    /// Label of the device that used a pairing key (e.g. "iPhone · Safari").
    pub device_label: Option<String>,
    pub pairing: bool,
}

impl ClientKeyRecord {
    /// Whether the key may be used at `now` (not revoked, not expired).
    pub fn is_active(&self, now: i64) -> bool {
        self.revoked_at.is_none() && self.expires_at.is_none_or(|t| t > now)
    }
}

const COLUMNS: &str = "id, name, key_prefix, scopes, created_at, last_used_at, revoked_at, \
                       expires_at, device_label, pairing";

fn from_row(row: &Row<'_>) -> rusqlite::Result<ClientKeyRecord> {
    let scopes: String = row.get(3)?;
    Ok(ClientKeyRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        key_prefix: row.get(2)?,
        scopes: scopes
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
        created_at: row.get(4)?,
        last_used_at: row.get(5)?,
        revoked_at: row.get(6)?,
        expires_at: row.get(7)?,
        device_label: row.get(8)?,
        pairing: row.get::<_, i64>(9)? != 0,
    })
}

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::Database(e.to_string())
}

impl Database {
    /// `proxy_client_keys` and `proxy_request_logs.client_key_name`.
    /// Idempotent (used by `create_tables` and the v34 migration).
    pub(crate) fn create_client_keys_table(conn: &Connection) -> Result<(), AppError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS proxy_client_keys (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                key_hash TEXT NOT NULL UNIQUE,
                key_prefix TEXT NOT NULL DEFAULT '',
                scopes TEXT NOT NULL DEFAULT 'proxy',
                created_at INTEGER NOT NULL,
                last_used_at INTEGER,
                revoked_at INTEGER,
                expires_at INTEGER,
                device_label TEXT,
                pairing INTEGER NOT NULL DEFAULT 0
            );",
        )
        .map_err(|e| AppError::Database(format!("create proxy_client_keys: {e}")))?;
        if Self::table_exists(conn, "proxy_request_logs")? {
            Self::add_column_if_missing(conn, "proxy_request_logs", "client_key_name", "TEXT")?;
            conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_request_logs_client_key
                 ON proxy_request_logs(client_key_name) WHERE client_key_name IS NOT NULL",
                [],
            )
            .map_err(db_err)?;
        }
        Ok(())
    }

    pub fn insert_client_key(
        &self,
        record: &ClientKeyRecord,
        key_hash: &str,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT INTO proxy_client_keys (id, name, key_hash, key_prefix, scopes, created_at,
                 last_used_at, revoked_at, expires_at, device_label, pairing)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                record.id,
                record.name,
                key_hash,
                record.key_prefix,
                record.scopes.join(","),
                record.created_at,
                record.last_used_at,
                record.revoked_at,
                record.expires_at,
                record.device_label,
                record.pairing as i64,
            ],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Every key, newest first (revoked ones included).
    pub fn list_client_keys(&self) -> Result<Vec<ClientKeyRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {COLUMNS} FROM proxy_client_keys ORDER BY created_at DESC, rowid DESC"
            ))
            .map_err(db_err)?;
        let rows = stmt.query_map([], from_row).map_err(db_err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(db_err)
    }

    pub fn find_client_key_by_hash(
        &self,
        key_hash: &str,
    ) -> Result<Option<ClientKeyRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM proxy_client_keys WHERE key_hash = ?1"),
            params![key_hash],
            from_row,
        )
        .optional()
        .map_err(db_err)
    }

    pub fn get_client_key(&self, id: &str) -> Result<Option<ClientKeyRecord>, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            &format!("SELECT {COLUMNS} FROM proxy_client_keys WHERE id = ?1"),
            params![id],
            from_row,
        )
        .optional()
        .map_err(db_err)
    }

    /// Whether an active key (not revoked) already has `name`.
    pub fn client_key_name_taken(&self, name: &str, now: i64) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT COUNT(*) FROM proxy_client_keys
             WHERE name = ?1 COLLATE NOCASE AND revoked_at IS NULL
               AND (expires_at IS NULL OR expires_at > ?2)",
            params![name, now],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .map_err(db_err)
    }

    /// Revoke a key; `false` when it does not exist or was already revoked.
    pub fn revoke_client_key(&self, id: &str, now: i64) -> Result<bool, AppError> {
        let conn = lock_conn!(self.conn);
        let n = conn
            .execute(
                "UPDATE proxy_client_keys SET revoked_at = ?2
                 WHERE id = ?1 AND revoked_at IS NULL",
                params![id, now],
            )
            .map_err(db_err)?;
        Ok(n > 0)
    }

    /// Record a use. A pairing key's first use clears its expiry and stores
    /// the device label (MO-06).
    pub fn touch_client_key(
        &self,
        id: &str,
        now: i64,
        device_label: Option<&str>,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "UPDATE proxy_client_keys
             SET last_used_at = ?2,
                 expires_at = CASE WHEN pairing = 1 THEN NULL ELSE expires_at END,
                 device_label = CASE WHEN pairing = 1 AND device_label IS NULL THEN ?3
                                     ELSE device_label END
             WHERE id = ?1",
            params![id, now, device_label],
        )
        .map_err(db_err)?;
        Ok(())
    }

    /// Delete pairing keys that expired unused. Returns how many were removed.
    pub fn purge_expired_client_keys(&self, now: i64) -> Result<usize, AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "DELETE FROM proxy_client_keys
             WHERE expires_at IS NOT NULL AND expires_at <= ?1 AND last_used_at IS NULL",
            params![now],
        )
        .map_err(db_err)
    }
}
