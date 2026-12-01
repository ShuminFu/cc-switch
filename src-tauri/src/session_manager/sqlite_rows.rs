//! Restorable trash for sessions stored as rows in a CLI's SQLite database
//! (CCS-722, `sqlite:` sources of OpenCode / Hermes).
//!
//! Trashing copies every row the delete removes — all columns, with their
//! SQLite types — and deletes them in the same transaction, so the copy is
//! exactly what was deleted. Restoring re-inserts those rows (parents
//! first) in one transaction and is refused when the session exists again
//! or the CLI's schema no longer has a stored column; a failed insert
//! (e.g. a new NOT NULL column) rolls back and changes nothing. The rows
//! are never merged into existing data: a restore is the inverse of our own
//! delete, nothing more.

use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use rusqlite::types::{Value as SqlValue, ValueRef};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Where a virtual session lives: the validated database and its tables,
/// parent first, each with the column that holds the session id.
#[derive(Debug, Clone)]
pub struct SqliteSessionStore {
    pub db_path: PathBuf,
    pub tables: &'static [(&'static str, &'static str)],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "lowercase")]
pub enum Cell {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    /// Base64.
    Blob(String),
}

impl Cell {
    fn from_ref(value: ValueRef<'_>) -> Self {
        match value {
            ValueRef::Null => Cell::Null,
            ValueRef::Integer(i) => Cell::Integer(i),
            ValueRef::Real(f) => Cell::Real(f),
            ValueRef::Text(t) => Cell::Text(String::from_utf8_lossy(t).into_owned()),
            ValueRef::Blob(b) => Cell::Blob(base64::engine::general_purpose::STANDARD.encode(b)),
        }
    }

    fn to_sql(&self) -> Result<SqlValue, String> {
        Ok(match self {
            Cell::Null => SqlValue::Null,
            Cell::Integer(i) => SqlValue::Integer(*i),
            Cell::Real(f) => SqlValue::Real(*f),
            Cell::Text(t) => SqlValue::Text(t.clone()),
            Cell::Blob(b) => SqlValue::Blob(
                base64::engine::general_purpose::STANDARD
                    .decode(b)
                    .map_err(|e| format!("Corrupted trash entry: {e}"))?,
            ),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableRows {
    pub table: String,
    pub key_column: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

/// The rows of one session, parent table first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRows {
    pub session_id: String,
    pub tables: Vec<TableRows>,
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn open(db_path: &Path) -> Result<Connection, String> {
    let conn = Connection::open(db_path).map_err(|e| format!("Failed to open database: {e}"))?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(|e| e.to_string())?;
    Ok(conn)
}

fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1)")
        .map_err(|e| e.to_string())?;
    let cols = stmt
        .query_map([table], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .collect();
    Ok(cols)
}

fn select_rows(
    conn: &Connection,
    table: &str,
    key_column: &str,
    session_id: &str,
) -> Result<TableRows, String> {
    let columns = table_columns(conn, table)?;
    let list = columns
        .iter()
        .map(|c| quote(c))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT {list} FROM {} WHERE {} = ?1",
        quote(table),
        quote(key_column)
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let n = columns.len();
    let rows = stmt
        .query_map([session_id], |row| {
            (0..n)
                .map(|i| row.get_ref(i).map(Cell::from_ref))
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(TableRows {
        table: table.to_string(),
        key_column: key_column.to_string(),
        columns,
        rows,
    })
}

/// Copies and deletes the session's rows in one transaction. `keep` runs
/// before the commit with the copied rows; when it fails, nothing is
/// deleted. Returns `None` when the session row does not exist.
pub fn take_session(
    store: &SqliteSessionStore,
    session_id: &str,
    keep: impl FnOnce(&SessionRows) -> Result<(), String>,
) -> Result<Option<SessionRows>, String> {
    let conn = open(&store.db_path)?;
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| format!("Failed to begin transaction: {e}"))?;
    let mut tables = Vec::new();
    for (table, key_column) in store.tables {
        if table_columns(&tx, table)?.is_empty() {
            // Optional table (older CLI versions): nothing to keep.
            continue;
        }
        tables.push(select_rows(&tx, table, key_column, session_id)?);
    }
    if tables.first().is_none_or(|parent| parent.rows.is_empty()) {
        return Ok(None);
    }
    let rows = SessionRows {
        session_id: session_id.to_string(),
        tables,
    };
    // Children first.
    for table in rows.tables.iter().rev() {
        tx.execute(
            &format!(
                "DELETE FROM {} WHERE {} = ?1",
                quote(&table.table),
                quote(&table.key_column)
            ),
            [session_id],
        )
        .map_err(|e| format!("Failed to delete from {}: {e}", table.table))?;
    }
    keep(&rows)?;
    tx.commit()
        .map_err(|e| format!("Failed to commit session deletion: {e}"))?;
    Ok(Some(rows))
}

/// Re-inserts trashed rows. Refuses when the session exists again or a
/// stored column is gone from the schema; any insert error rolls back.
pub fn restore_session(store: &SqliteSessionStore, rows: &SessionRows) -> Result<(), String> {
    let parent = rows
        .tables
        .first()
        .ok_or_else(|| "Corrupted trash entry".to_string())?;
    let allowed = |t: &TableRows| {
        store
            .tables
            .iter()
            .any(|(name, key)| *name == t.table && *key == t.key_column)
    };
    if store.tables.first().map(|(name, _)| *name) != Some(parent.table.as_str())
        || !rows.tables.iter().all(allowed)
    {
        return Err("Corrupted trash entry".to_string());
    }
    let conn = open(&store.db_path)?;
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| format!("Failed to begin transaction: {e}"))?;
    let exists = tx
        .query_row(
            &format!(
                "SELECT 1 FROM {} WHERE {} = ?1 LIMIT 1",
                quote(&parent.table),
                quote(&parent.key_column)
            ),
            [&rows.session_id],
            |_| Ok(()),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .is_some();
    if exists {
        return Err("Cannot restore: the session exists again".to_string());
    }
    for table in &rows.tables {
        let current = table_columns(&tx, &table.table)?;
        if let Some(missing) = table.columns.iter().find(|c| !current.contains(c)) {
            return Err(format!(
                "Cannot restore: {}.{missing} no longer exists (the CLI's database changed)",
                table.table
            ));
        }
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            quote(&table.table),
            table
                .columns
                .iter()
                .map(|c| quote(c))
                .collect::<Vec<_>>()
                .join(", "),
            vec!["?"; table.columns.len()].join(", ")
        );
        let mut stmt = tx.prepare(&sql).map_err(|e| e.to_string())?;
        for row in &table.rows {
            if row.len() != table.columns.len() {
                return Err("Corrupted trash entry".to_string());
            }
            let values = row
                .iter()
                .map(Cell::to_sql)
                .collect::<Result<Vec<_>, _>>()?;
            stmt.execute(rusqlite::params_from_iter(values))
                .map_err(|e| format!("Cannot restore into {}: {e}", table.table))?;
        }
    }
    tx.commit()
        .map_err(|e| format!("Failed to commit the restore: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    const TABLES: &[(&str, &str)] = &[("session", "id"), ("message", "session_id")];

    fn setup() -> (tempfile::TempDir, SqliteSessionStore) {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("cli.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE session (id TEXT PRIMARY KEY, title TEXT NOT NULL, score REAL, raw BLOB);
             CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT NOT NULL, n INTEGER, data TEXT);
             INSERT INTO session VALUES ('s1', 'One', 1.5, x'00ff10'), ('s2', 'Two', NULL, NULL);
             INSERT INTO message VALUES ('m1', 's1', 1, 'hello'), ('m2', 's1', 2, NULL), ('m3', 's2', 1, 'other');",
        )
        .unwrap();
        (
            dir,
            SqliteSessionStore {
                db_path,
                tables: TABLES,
            },
        )
    }

    fn dump(store: &SqliteSessionStore) -> Vec<String> {
        let conn = Connection::open(&store.db_path).unwrap();
        let mut out = Vec::new();
        for sql in [
            "SELECT id || '|' || title || '|' || quote(score) || '|' || quote(raw) FROM session ORDER BY id",
            "SELECT id || '|' || session_id || '|' || quote(n) || '|' || quote(data) FROM message ORDER BY id",
        ] {
            let mut stmt = conn.prepare(sql).unwrap();
            out.extend(
                stmt.query_map([], |r| r.get::<_, String>(0))
                    .unwrap()
                    .map(Result::unwrap),
            );
        }
        out
    }

    #[test]
    fn take_and_restore_round_trips_rows_exactly() {
        let (_dir, store) = setup();
        let before = dump(&store);
        let rows = take_session(&store, "s1", |_| Ok(())).unwrap().unwrap();
        assert_eq!(rows.tables[0].rows.len(), 1);
        assert_eq!(rows.tables[1].rows.len(), 2);
        let after_delete = dump(&store);
        assert!(after_delete
            .iter()
            .all(|r| !r.starts_with("s1|") && !r.contains("|s1|")));
        assert!(
            after_delete.iter().any(|r| r.starts_with("m3|")),
            "other sessions stay"
        );

        // Survives the trip through the trash file.
        let json = serde_json::to_string(&rows).unwrap();
        let rows: SessionRows = serde_json::from_str(&json).unwrap();
        restore_session(&store, &rows).unwrap();
        assert_eq!(dump(&store), before);
    }

    #[test]
    fn a_failing_keep_deletes_nothing() {
        let (_dir, store) = setup();
        let before = dump(&store);
        assert!(take_session(&store, "s1", |_| Err("disk full".into())).is_err());
        assert_eq!(dump(&store), before);
        assert!(take_session(&store, "missing", |_| Ok(()))
            .unwrap()
            .is_none());
    }

    #[test]
    fn restore_refuses_existing_sessions_and_changed_schemas() {
        let (_dir, store) = setup();
        let rows = take_session(&store, "s1", |_| Ok(())).unwrap().unwrap();
        let conn = Connection::open(&store.db_path).unwrap();

        // The session came back (re-created by the CLI): nothing is merged.
        conn.execute("INSERT INTO session (id, title) VALUES ('s1', 'New')", [])
            .unwrap();
        assert!(restore_session(&store, &rows)
            .unwrap_err()
            .contains("exists again"));
        conn.execute("DELETE FROM session WHERE id = 's1'", [])
            .unwrap();

        // A new NOT NULL column without default: the insert fails and the
        // whole restore rolls back (no orphan messages).
        conn.execute_batch(
            "ALTER TABLE message ADD COLUMN extra TEXT NOT NULL DEFAULT 'x';
             CREATE TABLE session2 AS SELECT * FROM session;
             DROP TABLE session;
             CREATE TABLE session (id TEXT PRIMARY KEY, title TEXT NOT NULL, score REAL, raw BLOB, owner TEXT NOT NULL);",
        )
        .unwrap();
        assert!(restore_session(&store, &rows).is_err());
        let messages: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM message WHERE session_id = 's1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(messages, 0);

        // A stored column that no longer exists.
        conn.execute_batch(
            "DROP TABLE session;
             CREATE TABLE session (id TEXT PRIMARY KEY, title TEXT NOT NULL);",
        )
        .unwrap();
        assert!(restore_session(&store, &rows)
            .unwrap_err()
            .contains("no longer exists"));

        // Tables outside the provider's own list are never written.
        let mut forged = rows.clone();
        forged.tables[1].table = "sqlite_master".into();
        assert_eq!(
            restore_session(&store, &forged).unwrap_err(),
            "Corrupted trash entry"
        );
    }
}
