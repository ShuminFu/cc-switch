//! Structured sync bundle (CCS-303).
//!
//! A versioned JSON document of logical entities (providers, MCP servers,
//! prompts, skills, settings, …) that replaces executing `db.sql` from a
//! remote: importing a bundle only ever runs fixed, locally-built statements
//! with bound parameters. Tables and columns are matched against the local
//! schema; unknown tables/columns from newer clients are kept in a side
//! table and written back on export (CCS-521).

use std::collections::BTreeMap;

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use rusqlite::types::{Value as SqlValue, ValueRef};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tempfile::NamedTempFile;

use super::{lock_conn, Database};
use crate::error::AppError;

pub(crate) const BUNDLE_FORMAT: &str = "cc-switch-sync-bundle";
pub(crate) const BUNDLE_VERSION: u32 = 1;

/// Side table holding data this version does not understand (CCS-521):
/// columns of known tables (keyed by the row's primary key) and whole
/// tables, both as received in a bundle from a newer client. They are
/// merged back into exports so an older client never drops them.
pub(crate) const UNKNOWN_DATA_TABLE: &str = "sync_unknown_data";

pub(crate) fn ensure_unknown_data_table(conn: &Connection) -> Result<(), AppError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sync_unknown_data (
            tbl TEXT NOT NULL,
            row_key TEXT NOT NULL,
            data TEXT NOT NULL,
            PRIMARY KEY (tbl, row_key)
        )",
    )
    .map_err(db_err("创建 sync_unknown_data 表失败"))
}

fn primary_key_columns(conn: &Connection, table: &str) -> Result<Vec<String>, AppError> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1) WHERE pk > 0 ORDER BY pk")
        .map_err(db_err("读取表结构失败"))?;
    let cols = stmt
        .query_map([table], |r| r.get::<_, String>(0))
        .map_err(db_err("读取表结构失败"))?
        .filter_map(Result::ok)
        .collect();
    Ok(cols)
}

/// Row identity used to re-attach unknown columns: the primary key values.
fn row_key(columns: &[String], row: &[JsonValue], pk: &[String]) -> Option<String> {
    let mut key = Vec::with_capacity(pk.len());
    for col in pk {
        let idx = columns.iter().position(|c| c == col)?;
        key.push(row.get(idx).cloned().unwrap_or(JsonValue::Null));
    }
    serde_json::to_string(&key).ok()
}

/// Remember the parts of `bundle` this version cannot store (CCS-521).
fn store_unknown_data(conn: &Connection, bundle: &SyncBundle) -> Result<(), AppError> {
    ensure_unknown_data_table(conn)?;
    let local_tables = user_tables(conn)?;
    let mut insert = conn
        .prepare(
            "INSERT OR REPLACE INTO sync_unknown_data (tbl, row_key, data) VALUES (?1, ?2, ?3)",
        )
        .map_err(db_err("保存未知同步数据失败"))?;
    for (entity, tables) in &bundle.entities {
        for (table, data) in tables {
            if super::sync_tables::is_sync_skipped(table) {
                continue;
            }
            if !local_tables.contains(table) {
                let whole = serde_json::json!({
                    "entity": entity,
                    "columns": data.columns,
                    "rows": data.rows,
                });
                insert
                    .execute(rusqlite::params![table, "", whole.to_string()])
                    .map_err(db_err("保存未知同步数据失败"))?;
                continue;
            }
            let local_cols = table_columns(conn, table)?;
            let unknown: Vec<(usize, &String)> = data
                .columns
                .iter()
                .enumerate()
                .filter(|(_, c)| !local_cols.contains(c))
                .collect();
            if unknown.is_empty() {
                continue;
            }
            let pk = primary_key_columns(conn, table)?;
            if pk.is_empty() {
                log::warn!("[sync] 表 {table} 无主键，无法保留未知列");
                continue;
            }
            for row in &data.rows {
                let Some(key) = row_key(&data.columns, row, &pk) else {
                    continue;
                };
                let values: serde_json::Map<String, JsonValue> = unknown
                    .iter()
                    .map(|(idx, col)| {
                        (
                            (*col).clone(),
                            row.get(*idx).cloned().unwrap_or(JsonValue::Null),
                        )
                    })
                    .collect();
                insert
                    .execute(rusqlite::params![
                        table,
                        key,
                        JsonValue::Object(values).to_string()
                    ])
                    .map_err(db_err("保存未知同步数据失败"))?;
            }
        }
    }
    Ok(())
}

/// Merge the remembered unknown tables/columns back into an export.
fn merge_unknown_data(
    conn: &Connection,
    entities: &mut BTreeMap<String, BTreeMap<String, TableData>>,
) -> Result<(), AppError> {
    if !user_tables(conn)?.iter().any(|t| t == UNKNOWN_DATA_TABLE) {
        return Ok(());
    }
    let mut stmt = conn
        .prepare("SELECT tbl, row_key, data FROM sync_unknown_data ORDER BY tbl, row_key")
        .map_err(db_err("读取未知同步数据失败"))?;
    let entries: Vec<(String, String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(db_err("读取未知同步数据失败"))?
        .filter_map(Result::ok)
        .collect();
    // table → row key → unknown column values
    let mut columns_by_table: BTreeMap<
        String,
        BTreeMap<String, serde_json::Map<String, JsonValue>>,
    > = BTreeMap::new();
    for (table, key, data) in entries {
        let Ok(value) = serde_json::from_str::<JsonValue>(&data) else {
            continue;
        };
        if key.is_empty() {
            let entity = value
                .get("entity")
                .and_then(JsonValue::as_str)
                .unwrap_or("other")
                .to_string();
            let Ok(table_data) = serde_json::from_value::<TableData>(value) else {
                continue;
            };
            let exists = entities.values().any(|t| t.contains_key(&table));
            if !exists {
                entities
                    .entry(entity)
                    .or_default()
                    .insert(table, table_data);
            }
        } else if let JsonValue::Object(map) = value {
            columns_by_table.entry(table).or_default().insert(key, map);
        }
    }
    for (table, rows_by_key) in columns_by_table {
        let Some(data) = entities.values_mut().find_map(|t| t.get_mut(&table)) else {
            continue;
        };
        let pk = primary_key_columns(conn, &table)?;
        let mut extra_cols: Vec<String> = Vec::new();
        for map in rows_by_key.values() {
            for col in map.keys() {
                if !data.columns.contains(col) && !extra_cols.contains(col) {
                    extra_cols.push(col.clone());
                }
            }
        }
        if extra_cols.is_empty() {
            continue;
        }
        let columns_before = data.columns.clone();
        for row in &mut data.rows {
            let found = row_key(&columns_before, row, &pk).and_then(|k| rows_by_key.get(&k));
            for col in &extra_cols {
                row.push(
                    found
                        .and_then(|m| m.get(col))
                        .cloned()
                        .unwrap_or(JsonValue::Null),
                );
            }
        }
        data.columns.extend(extra_cols);
    }
    Ok(())
}

/// Logical entity a table belongs to (bundle grouping).
fn entity_of(table: &str) -> &'static str {
    match table {
        "providers" | "provider_endpoints" => "providers",
        "mcp_servers" => "mcp",
        "prompts" => "prompts",
        "skills" | "skill_repos" => "skills",
        "settings" => "settings",
        _ => "other",
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub(crate) struct TableData {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<JsonValue>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyncBundle {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub db_compat_version: Option<u32>,
    /// entity → table → rows
    pub entities: BTreeMap<String, BTreeMap<String, TableData>>,
}

fn db_err(context: &str) -> impl Fn(rusqlite::Error) -> AppError + '_ {
    move |e| AppError::Database(format!("{context}: {e}"))
}

fn user_tables(conn: &Connection) -> Result<Vec<String>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table'
             AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .map_err(db_err("列出数据表失败"))?;
    let names = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(db_err("列出数据表失败"))?
        .filter_map(Result::ok)
        .collect();
    Ok(names)
}

fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, AppError> {
    let mut stmt = conn
        .prepare("SELECT name FROM pragma_table_info(?1)")
        .map_err(db_err("读取表结构失败"))?;
    let cols = stmt
        .query_map([table], |r| r.get::<_, String>(0))
        .map_err(db_err("读取表结构失败"))?
        .filter_map(Result::ok)
        .collect();
    Ok(cols)
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn to_json(value: ValueRef<'_>) -> JsonValue {
    match value {
        ValueRef::Null => JsonValue::Null,
        ValueRef::Integer(i) => JsonValue::from(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f)
            .map(JsonValue::Number)
            .unwrap_or(JsonValue::Null),
        ValueRef::Text(t) => JsonValue::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => serde_json::json!({ "$base64": B64.encode(b) }),
    }
}

fn from_json(value: &JsonValue) -> Result<SqlValue, AppError> {
    Ok(match value {
        JsonValue::Null => SqlValue::Null,
        JsonValue::Bool(b) => SqlValue::Integer(i64::from(*b)),
        JsonValue::Number(n) => match n.as_i64() {
            Some(i) => SqlValue::Integer(i),
            None => SqlValue::Real(n.as_f64().unwrap_or(0.0)),
        },
        JsonValue::String(s) => SqlValue::Text(s.clone()),
        JsonValue::Object(map) => match map.get("$base64").and_then(JsonValue::as_str) {
            Some(b64) if map.len() == 1 => SqlValue::Blob(
                B64.decode(b64)
                    .map_err(|e| AppError::Config(format!("同步包中的二进制字段无效: {e}")))?,
            ),
            _ => SqlValue::Text(value.to_string()),
        },
        JsonValue::Array(_) => SqlValue::Text(value.to_string()),
    })
}

impl Database {
    /// Primary keys of the bundles' tables (per-entity merge, CCS-724).
    pub(crate) fn sync_primary_keys(
        &self,
        bundles: &[&SyncBundle],
    ) -> Result<BTreeMap<String, Vec<String>>, AppError> {
        let conn = lock_conn!(self.conn);
        super::sync_merge::primary_keys_for(&conn, bundles)
    }

    /// Merge base of `remote_key` (CCS-724).
    pub(crate) fn sync_merge_base(&self, remote_key: &str) -> Option<super::sync_merge::MergeBase> {
        let conn = self.conn.lock().ok()?;
        super::sync_merge::load_base(&conn, remote_key)
    }

    pub(crate) fn set_sync_merge_base(
        &self,
        remote_key: &str,
        base: &super::sync_merge::MergeBase,
    ) -> Result<(), AppError> {
        let conn = lock_conn!(self.conn);
        super::sync_merge::store_base(&conn, remote_key, base)?;
        // A new base may have passed old tombstones (CCS-724).
        let now = chrono::Utc::now().timestamp_millis();
        match super::sync_merge::prune_tombstones(&conn, now) {
            Ok(0) => {}
            Ok(n) => log::info!("[sync] pruned {n} old tombstone(s)"),
            Err(e) => log::warn!("[sync] tombstone pruning skipped: {e}"),
        }
        Ok(())
    }

    /// Export the syncable data as a structured bundle.
    #[cfg(test)]
    pub(crate) fn export_sync_bundle(&self) -> Result<SyncBundle, AppError> {
        self.export_sync_bundle_opts(false)
    }

    /// Export the bundle; `resolve_provider_keys` (encrypted snapshots only)
    /// replaces keychain references by the keys themselves.
    pub(crate) fn export_sync_bundle_opts(
        &self,
        resolve_provider_keys: bool,
    ) -> Result<SyncBundle, AppError> {
        let snapshot = self.sync_snapshot(resolve_provider_keys)?;
        let mut entities: BTreeMap<String, BTreeMap<String, TableData>> = BTreeMap::new();
        for table in user_tables(&snapshot)? {
            if super::sync_tables::is_sync_skipped(&table) {
                continue;
            }
            let columns = table_columns(&snapshot, &table)?;
            if columns.is_empty() {
                continue;
            }
            let mut stmt = snapshot
                .prepare(&format!("SELECT * FROM {}", quote_ident(&table)))
                .map_err(db_err("读取数据表失败"))?;
            let mut rows_out = Vec::new();
            let mut rows = stmt.query([]).map_err(db_err("读取数据表失败"))?;
            while let Some(row) = rows.next().map_err(db_err("读取数据表失败"))? {
                let mut values = Vec::with_capacity(columns.len());
                for idx in 0..columns.len() {
                    values.push(to_json(row.get_ref(idx).map_err(db_err("读取数据表失败"))?));
                }
                rows_out.push(values);
            }
            entities
                .entry(entity_of(&table).to_string())
                .or_default()
                .insert(
                    table,
                    TableData {
                        columns,
                        rows: rows_out,
                    },
                );
        }
        merge_unknown_data(&snapshot, &mut entities)?;
        Ok(SyncBundle {
            format: BUNDLE_FORMAT.to_string(),
            version: BUNDLE_VERSION,
            db_compat_version: Some(crate::services::sync_protocol::DB_COMPAT_VERSION),
            entities,
        })
    }

    /// Replace the syncable data with `bundle`, keeping device-local tables.
    /// The import happens in a temporary database first; the live database is
    /// only replaced once everything succeeded.
    pub(crate) fn import_sync_bundle(&self, bundle: &SyncBundle) -> Result<(), AppError> {
        if bundle.format != BUNDLE_FORMAT || bundle.version != BUNDLE_VERSION {
            return Err(AppError::localized(
                "sync.bundle_incompatible",
                format!("同步包格式不兼容: {} v{}", bundle.format, bundle.version),
                format!(
                    "Incompatible sync bundle: {} v{}",
                    bundle.format, bundle.version
                ),
            ));
        }

        self.backup_database_file()?;

        let temp_file = NamedTempFile::new().map_err(|e| AppError::IoContext {
            context: "创建临时数据库文件失败".to_string(),
            source: e,
        })?;
        let mut temp_conn =
            Connection::open(temp_file.path()).map_err(|e| AppError::Database(e.to_string()))?;
        Self::create_tables_on_conn(&temp_conn)?;
        Self::apply_schema_migrations_on_conn(&temp_conn)?;
        temp_conn
            .execute_batch("PRAGMA foreign_keys = OFF;")
            .map_err(db_err("初始化临时数据库失败"))?;

        let local_tables = user_tables(&temp_conn)?;
        {
            let tx = temp_conn.transaction().map_err(db_err("开启事务失败"))?;
            // Imported rows keep the sync metadata they arrive with (CCS-724).
            super::sync_merge::set_apply_guard(&tx, true)?;
            // Seeded defaults are replaced by the bundle's rows.
            for table in &local_tables {
                if !super::sync_tables::is_sync_skipped(table) {
                    tx.execute(&format!("DELETE FROM {}", quote_ident(table)), [])
                        .map_err(db_err("清空数据表失败"))?;
                }
            }
            for tables in bundle.entities.values() {
                for (table, data) in tables {
                    if super::sync_tables::is_sync_skipped(table) || !local_tables.contains(table) {
                        if !local_tables.contains(table) {
                            log::info!("[sync] 跳过本地不存在的数据表: {table}");
                        }
                        continue;
                    }
                    let local_cols = table_columns(&tx, table)?;
                    let picked: Vec<(usize, &String)> = data
                        .columns
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| local_cols.contains(c))
                        .collect();
                    if picked.is_empty() {
                        continue;
                    }
                    let cols = picked
                        .iter()
                        .map(|(_, c)| quote_ident(c))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let placeholders = (1..=picked.len())
                        .map(|i| format!("?{i}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let sql = format!(
                        "INSERT OR REPLACE INTO {} ({cols}) VALUES ({placeholders})",
                        quote_ident(table)
                    );
                    let mut stmt = tx.prepare(&sql).map_err(db_err("准备导入语句失败"))?;
                    for row in &data.rows {
                        let values = picked
                            .iter()
                            .map(|(idx, _)| from_json(row.get(*idx).unwrap_or(&JsonValue::Null)))
                            .collect::<Result<Vec<_>, _>>()?;
                        stmt.execute(rusqlite::params_from_iter(values.iter()))
                            .map_err(|e| AppError::Database(format!("导入表 {table} 失败: {e}")))?;
                    }
                }
            }
            super::sync_merge::set_apply_guard(&tx, false)?;
            tx.commit().map_err(db_err("提交导入事务失败"))?;
        }
        store_unknown_data(&temp_conn, bundle)?;

        Self::validate_basic_state(&temp_conn)?;

        {
            // CCS-1017: device-local tables and columns are read from the
            // live database under the connection lock, right before it is
            // replaced, so writes made while the bundle was imported
            // (request logs, a concurrent switch's `is_current`) survive.
            let mut main_conn = lock_conn!(self.conn);
            Self::restore_tables(
                &main_conn,
                &temp_conn,
                &super::sync_tables::preserved_tables(),
            )?;
            super::sync_tables::restore_device_local_columns(&main_conn, &temp_conn)?;
            let backup = rusqlite::backup::Backup::new(&temp_conn, &mut main_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        self.invalidate_after_replace();
        self.externalize_imported_provider_keys();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(db: &Database) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES ('p1', 'claude', 'One', '{\"env\":{}}')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES ('p2', 'codex', 'Two', '{}')",
            [],
        )
        .unwrap();
    }

    fn names(db: &Database) -> Vec<String> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT name FROM providers ORDER BY id")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .filter_map(Result::ok)
            .collect()
    }

    // Import backs up the database in the shared test home, which
    // serial tests reset: run with them, never concurrently.
    #[test]
    #[serial_test::serial]
    fn bundle_round_trip_replaces_entities() {
        let source = Database::memory().unwrap();
        seed(&source);
        let bundle = source.export_sync_bundle().unwrap();
        assert!(bundle.entities["providers"].contains_key("providers"));
        assert!(!bundle
            .entities
            .values()
            .any(|t| t.contains_key("proxy_request_logs")));

        // JSON round trip, as on the wire.
        let json = serde_json::to_vec(&bundle).unwrap();
        let parsed: SyncBundle = serde_json::from_slice(&json).unwrap();
        assert_eq!(parsed, bundle);

        let target = Database::memory().unwrap();
        {
            let conn = target.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO providers (id, app_type, name, settings_config) VALUES ('old', 'claude', 'Old', '{}')",
                [],
            )
            .unwrap();
        }
        target.import_sync_bundle(&parsed).unwrap();
        assert_eq!(names(&target), vec!["One", "Two"]);
    }

    // Import backs up the database in the shared test home, which
    // serial tests reset: run with them, never concurrently.
    #[test]
    #[serial_test::serial]
    fn unknown_tables_and_columns_are_ignored_and_values_are_bound() {
        let source = Database::memory().unwrap();
        seed(&source);
        let mut bundle = source.export_sync_bundle().unwrap();
        let providers = bundle
            .entities
            .get_mut("providers")
            .unwrap()
            .get_mut("providers")
            .unwrap();
        // A newer client's extra column, plus an injection attempt in a value.
        providers.columns.push("future_column".into());
        for row in &mut providers.rows {
            row.push(JsonValue::from(1));
        }
        let name_idx = providers.columns.iter().position(|c| c == "name").unwrap();
        providers.rows[0][name_idx] = JsonValue::from("x'); DROP TABLE providers; --");
        bundle.entities.entry("other".into()).or_default().insert(
            "evil\"; DROP TABLE providers; --".into(),
            TableData {
                columns: vec!["a".into()],
                rows: vec![vec![JsonValue::from(1)]],
            },
        );

        let target = Database::memory().unwrap();
        target.import_sync_bundle(&bundle).unwrap();
        assert_eq!(
            names(&target),
            vec![
                "x'); DROP TABLE providers; --".to_string(),
                "Two".to_string()
            ]
        );
    }

    /// CCS-521: what a newer client sends but this version cannot store
    /// survives import → export unchanged.
    // Import backs up the database in the shared test home, which
    // serial tests reset: run with them, never concurrently.
    #[test]
    #[serial_test::serial]
    fn unknown_columns_and_tables_survive_a_round_trip() {
        let source = Database::memory().unwrap();
        seed(&source);
        let mut bundle = source.export_sync_bundle().unwrap();
        let providers = bundle
            .entities
            .get_mut("providers")
            .unwrap()
            .get_mut("providers")
            .unwrap();
        providers.columns.push("future_column".into());
        let id_idx = providers.columns.iter().position(|c| c == "id").unwrap();
        for row in &mut providers.rows {
            let id = row[id_idx].as_str().unwrap().to_string();
            row.push(serde_json::json!({ "for": id }));
        }
        let future_table = TableData {
            columns: vec!["k".into(), "v".into()],
            rows: vec![vec![JsonValue::from("a"), JsonValue::from(1)]],
        };
        bundle
            .entities
            .entry("future".into())
            .or_default()
            .insert("future_table".into(), future_table.clone());

        let older = Database::memory().unwrap();
        older.import_sync_bundle(&bundle).unwrap();
        // Local edit of a known column on the older device.
        {
            let conn = older.conn.lock().unwrap();
            conn.execute("UPDATE providers SET name = 'Edited' WHERE id = 'p1'", [])
                .unwrap();
        }
        let exported = older.export_sync_bundle().unwrap();

        let providers = &exported.entities["providers"]["providers"];
        let col = providers
            .columns
            .iter()
            .position(|c| c == "future_column")
            .expect("unknown column exported again");
        let id_idx = providers.columns.iter().position(|c| c == "id").unwrap();
        let name_idx = providers.columns.iter().position(|c| c == "name").unwrap();
        for row in &providers.rows {
            let id = row[id_idx].as_str().unwrap();
            assert_eq!(row[col], serde_json::json!({ "for": id }));
            if id == "p1" {
                assert_eq!(row[name_idx], JsonValue::from("Edited"));
            }
        }
        assert_eq!(exported.entities["future"]["future_table"], future_table);
        // The side table itself is never exported as a table.
        assert!(!exported
            .entities
            .values()
            .any(|t| t.contains_key(UNKNOWN_DATA_TABLE)));

        // And a newer client importing that export gets everything back.
        let json = serde_json::to_vec(&exported).unwrap();
        let reparsed: SyncBundle = serde_json::from_slice(&json).unwrap();
        assert_eq!(reparsed.entities["future"]["future_table"], future_table);
    }

    // Import backs up the database in the shared test home, which
    // serial tests reset: run with them, never concurrently.
    #[test]
    #[serial_test::serial]
    fn rejects_incompatible_or_empty_bundles() {
        let target = Database::memory().unwrap();
        let mut bundle = Database::memory().unwrap().export_sync_bundle().unwrap();
        // empty bundle fails the basic state check and leaves the DB untouched
        seed(&target);
        assert!(target.import_sync_bundle(&bundle).is_err());
        assert_eq!(names(&target), vec!["One", "Two"]);
        bundle.version = 99;
        assert!(target.import_sync_bundle(&bundle).is_err());
    }
}
