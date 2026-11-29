//! Structured sync bundle (CCS-303).
//!
//! A versioned JSON document of logical entities (providers, MCP servers,
//! prompts, skills, settings, …) that replaces executing `db.sql` from a
//! remote: importing a bundle only ever runs fixed, locally-built statements
//! with bound parameters. Tables and columns are matched against the local
//! schema; unknown tables/columns from newer clients are ignored.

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

/// Tables never included in a bundle (device-local data).
const BUNDLE_SKIP_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "provider_health",
    "proxy_live_backup",
    "usage_daily_rollups",
    "session_log_sync_cursor",
];

/// Device-local tables preserved from the current database on import.
const BUNDLE_PRESERVE_TABLES: &[&str] = &[
    "proxy_request_logs",
    "stream_check_logs",
    "proxy_live_backup",
    "usage_daily_rollups",
    "session_log_sync_cursor",
];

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
            if BUNDLE_SKIP_TABLES.contains(&table.as_str()) {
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
        let local_snapshot = self.snapshot_to_memory()?;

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
            // Seeded defaults are replaced by the bundle's rows.
            for table in &local_tables {
                if !BUNDLE_SKIP_TABLES.contains(&table.as_str()) {
                    tx.execute(&format!("DELETE FROM {}", quote_ident(table)), [])
                        .map_err(db_err("清空数据表失败"))?;
                }
            }
            for tables in bundle.entities.values() {
                for (table, data) in tables {
                    if BUNDLE_SKIP_TABLES.contains(&table.as_str()) || !local_tables.contains(table)
                    {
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
            tx.commit().map_err(db_err("提交导入事务失败"))?;
        }

        Self::validate_basic_state(&temp_conn)?;
        Self::restore_tables(&local_snapshot, &temp_conn, BUNDLE_PRESERVE_TABLES)?;

        {
            let mut main_conn = lock_conn!(self.conn);
            let backup = rusqlite::backup::Backup::new(&temp_conn, &mut main_conn)
                .map_err(|e| AppError::Database(e.to_string()))?;
            backup
                .step(-1)
                .map_err(|e| AppError::Database(e.to_string()))?;
        }
        super::invalidate_proxy_config_cache();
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

    #[test]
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

    #[test]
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

    #[test]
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
