//! Counts of the user-visible content in a database (DB-F1 / SYNC-F1).
//!
//! Shown next to backups and remote sync snapshots so the user can compare
//! "what I have" with "what I would get" before restoring or overwriting.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::error::AppError;

/// Row counts of the main content tables. Missing tables count as 0, so the
/// summary of an old backup or snapshot is still readable.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ContentSummary {
    #[serde(default)]
    pub providers: u32,
    #[serde(default)]
    pub mcp_servers: u32,
    #[serde(default)]
    pub prompts: u32,
    #[serde(default)]
    pub skills: u32,
    #[serde(default)]
    pub profiles: u32,
}

impl ContentSummary {
    pub(crate) fn from_conn(conn: &Connection) -> Self {
        let count = |table: &str| -> u32 {
            let exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
                    [table],
                    |r| r.get(0),
                )
                .unwrap_or(false);
            if !exists {
                return 0;
            }
            conn.query_row(&format!("SELECT COUNT(*) FROM \"{table}\""), [], |r| {
                r.get::<_, i64>(0)
            })
            .map(|n| n.clamp(0, i64::from(u32::MAX)) as u32)
            .unwrap_or(0)
        };
        Self {
            providers: count("providers"),
            mcp_servers: count("mcp_servers"),
            prompts: count("prompts"),
            skills: count("skills"),
            profiles: count("profiles"),
        }
    }
}

impl super::Database {
    /// Content counts of the open database (DB-F1)
    pub fn content_summary(&self) -> Result<ContentSummary, AppError> {
        let conn = super::lock_conn!(self.conn);
        Ok(ContentSummary::from_conn(&conn))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_tables_count_as_zero() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE providers (id TEXT); INSERT INTO providers VALUES ('a'), ('b');
             CREATE TABLE mcp_servers (id TEXT); INSERT INTO mcp_servers VALUES ('m');",
        )
        .unwrap();
        let s = ContentSummary::from_conn(&conn);
        assert_eq!(
            s,
            ContentSummary {
                providers: 2,
                mcp_servers: 1,
                ..ContentSummary::default()
            }
        );
    }
}
