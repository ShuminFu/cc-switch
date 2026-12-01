//! Activity log data access (FEAT-15): a capped table of background events
//! (failover switches, breaker trips, limits, sync results, imports, ...).

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use rusqlite::params;
use serde::Serialize;

/// Maximum number of events kept; older rows are pruned on insert.
pub const ACTIVITY_CAP: i64 = 500;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEvent {
    #[cfg_attr(test, ts(type = "number"))]
    pub id: i64,
    /// Event type, e.g. `failover_switched` (see `services::activity::ActivityKind`).
    pub kind: String,
    pub app: Option<String>,
    /// Structured details used by the UI to render a localized message.
    #[cfg_attr(test, ts(type = "Record<string, unknown> | null"))]
    pub payload: serde_json::Value,
    /// Unix milliseconds.
    #[cfg_attr(test, ts(type = "number"))]
    pub created_at: i64,
    pub read: bool,
}

impl Database {
    /// Insert an event and prune the table to [`ACTIVITY_CAP`] rows.
    pub fn insert_activity(
        &self,
        kind: &str,
        app: Option<&str>,
        payload: &serde_json::Value,
        created_at: i64,
    ) -> Result<i64, AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute(
            "INSERT INTO activity_events (kind, app, payload, created_at, read)
             VALUES (?1, ?2, ?3, ?4, 0)",
            params![kind, app, payload.to_string(), created_at],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        let id = conn.last_insert_rowid();
        conn.execute(
            "DELETE FROM activity_events WHERE id <= (
                 SELECT id FROM activity_events ORDER BY id DESC LIMIT 1 OFFSET ?1
             )",
            params![ACTIVITY_CAP],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(id)
    }

    /// Newest first.
    pub fn list_activity(&self, limit: i64) -> Result<Vec<ActivityEvent>, AppError> {
        let conn = lock_conn!(self.conn);
        let mut stmt = conn
            .prepare(
                "SELECT id, kind, app, payload, created_at, read
                 FROM activity_events ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        let rows = stmt
            .query_map(params![limit.clamp(1, ACTIVITY_CAP)], |row| {
                let payload: String = row.get(3)?;
                Ok(ActivityEvent {
                    id: row.get(0)?,
                    kind: row.get(1)?,
                    app: row.get(2)?,
                    payload: serde_json::from_str(&payload).unwrap_or(serde_json::Value::Null),
                    created_at: row.get(4)?,
                    read: row.get::<_, i64>(5)? != 0,
                })
            })
            .map_err(|e| AppError::Database(e.to_string()))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub fn unread_activity_count(&self) -> Result<i64, AppError> {
        let conn = lock_conn!(self.conn);
        conn.query_row(
            "SELECT COUNT(*) FROM activity_events WHERE read = 0",
            [],
            |r| r.get(0),
        )
        .map_err(|e| AppError::Database(e.to_string()))
    }

    pub fn mark_all_activity_read(&self) -> Result<usize, AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute("UPDATE activity_events SET read = 1 WHERE read = 0", [])
            .map_err(|e| AppError::Database(e.to_string()))
    }

    pub fn clear_activity(&self) -> Result<usize, AppError> {
        let conn = lock_conn!(self.conn);
        conn.execute("DELETE FROM activity_events", [])
            .map_err(|e| AppError::Database(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn insert_list_mark_read_and_clear() {
        let db = Database::memory().unwrap();
        db.insert_activity("failover_switched", Some("claude"), &json!({"to": "B"}), 1)
            .unwrap();
        db.insert_activity("sync_failed", None, &json!({"error": "x"}), 2)
            .unwrap();
        let list = db.list_activity(50).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].kind, "sync_failed");
        assert_eq!(list[1].payload["to"], "B");
        assert_eq!(db.unread_activity_count().unwrap(), 2);
        assert_eq!(db.mark_all_activity_read().unwrap(), 2);
        assert_eq!(db.unread_activity_count().unwrap(), 0);
        assert!(db.list_activity(50).unwrap().iter().all(|e| e.read));
        assert_eq!(db.clear_activity().unwrap(), 2);
        assert!(db.list_activity(50).unwrap().is_empty());
    }

    #[test]
    fn table_is_capped() {
        let db = Database::memory().unwrap();
        for i in 0..(ACTIVITY_CAP + 25) {
            db.insert_activity("import_done", None, &json!({"i": i}), i)
                .unwrap();
        }
        let list = db.list_activity(ACTIVITY_CAP + 100).unwrap();
        assert_eq!(list.len() as i64, ACTIVITY_CAP);
        assert_eq!(list[0].payload["i"], ACTIVITY_CAP + 24);
        assert_eq!(list.last().unwrap().payload["i"], 25);
    }
}
