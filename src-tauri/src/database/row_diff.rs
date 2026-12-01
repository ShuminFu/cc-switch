//! Row-level fingerprints of the whole database, for operation previews
//! (CCS-1303): run an operation against a copy, fingerprint before and
//! after, and report which rows it adds, removes or changes.

use std::collections::hash_map::DefaultHasher;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

use rusqlite::types::ValueRef;

use super::{lock_conn, Database};
use crate::error::AppError;

/// Table -> row key -> hash of the row's values.
pub(crate) type RowFingerprints = BTreeMap<String, BTreeMap<String, u64>>;

/// How a row changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum RowChangeKind {
    Added,
    Removed,
    Changed,
}

/// One row an operation would change. Only the table and the row key are
/// reported, never values, so no secret reaches the preview.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RowChange {
    pub table: String,
    pub key: String,
    pub change: RowChangeKind,
}

fn hash_value(value: ValueRef<'_>, hasher: &mut DefaultHasher) {
    match value {
        ValueRef::Null => 0u8.hash(hasher),
        ValueRef::Integer(i) => (1u8, i).hash(hasher),
        ValueRef::Real(f) => (2u8, f.to_bits()).hash(hasher),
        ValueRef::Text(t) => (3u8, t).hash(hasher),
        ValueRef::Blob(b) => (4u8, b).hash(hasher),
    }
}

fn key_text(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => "NULL".to_string(),
        ValueRef::Integer(i) => i.to_string(),
        ValueRef::Real(f) => f.to_string(),
        ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
        ValueRef::Blob(b) => format!("<{} bytes>", b.len()),
    }
}

fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

impl Database {
    /// Fingerprints of every row of every table.
    pub(crate) fn row_fingerprints(&self) -> Result<RowFingerprints, AppError> {
        let conn = lock_conn!(self.conn);
        let db_err = |e: rusqlite::Error| AppError::Database(e.to_string());
        let tables: Vec<String> = {
            let mut stmt = conn
                .prepare(
                    "SELECT name FROM sqlite_master WHERE type = 'table' \
                     AND name NOT LIKE 'sqlite_%' ORDER BY name",
                )
                .map_err(db_err)?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(db_err)?;
            rows.collect::<Result<_, _>>().map_err(db_err)?
        };
        let mut out = RowFingerprints::new();
        for table in tables {
            let quoted = quote(&table);
            let mut pk: Vec<(i64, String)> = {
                let mut stmt = conn
                    .prepare(&format!("PRAGMA table_info({quoted})"))
                    .map_err(db_err)?;
                let rows = stmt
                    .query_map([], |row| {
                        Ok((row.get::<_, i64>(5)?, row.get::<_, String>(1)?))
                    })
                    .map_err(db_err)?;
                rows.collect::<Result<Vec<_>, _>>()
                    .map_err(db_err)?
                    .into_iter()
                    .filter(|(order, _)| *order > 0)
                    .collect()
            };
            pk.sort();
            let key_columns: Vec<String> = if pk.is_empty() {
                vec!["rowid".to_string()]
            } else {
                pk.into_iter().map(|(_, name)| quote(&name)).collect()
            };
            let sql = format!("SELECT {}, * FROM {quoted}", key_columns.join(", "));
            let Ok(mut stmt) = conn.prepare(&sql) else {
                // A table without rowid and primary key cannot be keyed.
                continue;
            };
            let width = stmt.column_count();
            let keys = key_columns.len();
            let mut rows = stmt.query([]).map_err(db_err)?;
            let entry = out.entry(table).or_default();
            while let Some(row) = rows.next().map_err(db_err)? {
                let key = (0..keys)
                    .map(|i| row.get_ref(i).map(key_text))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(db_err)?
                    .join("/");
                let mut hasher = DefaultHasher::new();
                for i in keys..width {
                    hash_value(row.get_ref(i).map_err(db_err)?, &mut hasher);
                }
                entry.insert(key, hasher.finish());
            }
        }
        Ok(out)
    }
}

/// The rows that differ between two fingerprints.
pub(crate) fn diff(before: &RowFingerprints, after: &RowFingerprints) -> Vec<RowChange> {
    let empty = BTreeMap::new();
    let mut tables: Vec<&String> = before.keys().chain(after.keys()).collect();
    tables.sort();
    tables.dedup();
    let mut out = Vec::new();
    for table in tables {
        let b = before.get(table).unwrap_or(&empty);
        let a = after.get(table).unwrap_or(&empty);
        for (key, hash) in a {
            let change = match b.get(key) {
                None => RowChangeKind::Added,
                Some(old) if old != hash => RowChangeKind::Changed,
                Some(_) => continue,
            };
            out.push(RowChange {
                table: table.clone(),
                key: key.clone(),
                change,
            });
        }
        for key in b.keys().filter(|k| !a.contains_key(*k)) {
            out.push(RowChange {
                table: table.clone(),
                key: key.clone(),
                change: RowChangeKind::Removed,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_added_changed_and_removed_rows() {
        let db = Database::memory().unwrap();
        let before = db.row_fingerprints().unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute_batch(
                "CREATE TABLE t (id TEXT PRIMARY KEY, v TEXT);
                 INSERT INTO t VALUES ('a', '1'), ('b', '2');",
            )
            .unwrap();
        }
        let mid = db.row_fingerprints().unwrap();
        let added = diff(&before, &mid);
        assert_eq!(added.len(), 2);
        assert!(added.iter().all(|c| c.change == RowChangeKind::Added));
        {
            let conn = db.conn.lock().unwrap();
            conn.execute_batch(
                "UPDATE t SET v = '9' WHERE id = 'a'; DELETE FROM t WHERE id = 'b';",
            )
            .unwrap();
        }
        let after = db.row_fingerprints().unwrap();
        assert_eq!(
            diff(&mid, &after),
            vec![
                RowChange {
                    table: "t".into(),
                    key: "a".into(),
                    change: RowChangeKind::Changed
                },
                RowChange {
                    table: "t".into(),
                    key: "b".into(),
                    change: RowChangeKind::Removed
                },
            ]
        );
    }
}
