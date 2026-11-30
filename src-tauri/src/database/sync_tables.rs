//! Sync classification of every database table (CCS-405).
//!
//! Each table is exactly one of:
//! * **synced** – exported to the remote and replaced on import;
//! * **device-local** – never exported; the local rows survive an import;
//! * **derived** – never exported and rebuilt at runtime (dropped on import).
//!
//! Some synced tables also carry *device-local columns* (e.g. the proxy
//! listen port or takeover switches in `proxy_config`): those values are
//! restored from the local database after an import so one device's runtime
//! settings never land on another device.
//!
//! The exhaustiveness test below fails when a table is added to the schema
//! without being classified here.

use rusqlite::Connection;

use crate::error::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SyncClass {
    Synced,
    DeviceLocal,
    Derived,
}

/// Classification of every table the app creates (including lazily created
/// auxiliary tables).
pub(crate) const TABLE_SYNC_CLASSES: &[(&str, SyncClass)] = &[
    ("providers", SyncClass::Synced),
    ("provider_endpoints", SyncClass::Synced),
    ("mcp_servers", SyncClass::Synced),
    ("prompts", SyncClass::Synced),
    ("skills", SyncClass::Synced),
    ("skill_repos", SyncClass::Synced),
    ("settings", SyncClass::Synced),
    // Tuning columns are synced; see DEVICE_LOCAL_COLUMNS for the rest.
    ("proxy_config", SyncClass::Synced),
    ("model_pricing", SyncClass::Synced),
    ("profiles", SyncClass::Synced),
    // Per-row updated_at / device / tombstones (CCS-724): travels with the
    // data so deletions reach devices without a merge base.
    ("sync_row_meta", SyncClass::Synced),
    ("sync_device", SyncClass::DeviceLocal),
    ("sync_merge_base", SyncClass::DeviceLocal),
    ("sync_apply_guard", SyncClass::Derived),
    ("proxy_request_logs", SyncClass::DeviceLocal),
    ("stream_check_logs", SyncClass::DeviceLocal),
    ("proxy_live_backup", SyncClass::DeviceLocal),
    ("usage_daily_rollups", SyncClass::DeviceLocal),
    ("usage_backfill_state", SyncClass::DeviceLocal),
    ("session_log_sync", SyncClass::DeviceLocal),
    ("session_log_sync_cursor", SyncClass::DeviceLocal),
    // Who may call this device's proxy (CCS-711): never leaves the device.
    ("inbound_api_keys", SyncClass::DeviceLocal),
    ("provider_health", SyncClass::Derived),
    // Unknown tables/columns from newer clients, rebuilt on every bundle
    // import and merged back into exports (CCS-521).
    (super::sync_bundle::UNKNOWN_DATA_TABLE, SyncClass::Derived),
];

/// Device-local columns of synced tables: `(table, key column, columns)`.
pub(crate) const DEVICE_LOCAL_COLUMNS: &[(&str, &str, &[&str])] = &[(
    "proxy_config",
    "app_type",
    &[
        "proxy_enabled",
        "listen_address",
        "listen_port",
        "enable_logging",
        "enabled",
        "live_takeover_active",
    ],
)];

/// Classification of `table`; unknown tables (e.g. from a newer client) are
/// treated as synced, matching the historical behaviour.
pub(crate) fn class_of(table: &str) -> SyncClass {
    TABLE_SYNC_CLASSES
        .iter()
        .find(|(name, _)| *name == table)
        .map(|(_, class)| *class)
        .unwrap_or(SyncClass::Synced)
}

/// Tables whose rows are never exported for sync.
pub(crate) fn is_sync_skipped(table: &str) -> bool {
    class_of(table) != SyncClass::Synced
}

/// Tables whose local rows are kept across a sync import.
pub(crate) fn preserved_tables() -> Vec<&'static str> {
    TABLE_SYNC_CLASSES
        .iter()
        .filter(|(_, class)| *class == SyncClass::DeviceLocal)
        .map(|(name, _)| *name)
        .collect()
}

/// Tables whose rows are never exported for sync.
pub(crate) fn skipped_tables() -> Vec<&'static str> {
    TABLE_SYNC_CLASSES
        .iter()
        .filter(|(_, class)| *class != SyncClass::Synced)
        .map(|(name, _)| *name)
        .collect()
}

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool, AppError> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
            [table, column],
            |r| r.get(0),
        )
        .map_err(|e| AppError::Database(format!("读取表结构失败: {e}")))?;
    Ok(count > 0)
}

/// Copy the device-local columns of synced tables from `local` (the current
/// device) into `target` (the freshly imported database). Rows that exist
/// locally but not in the import keep only their key and local columns.
pub(crate) fn restore_device_local_columns(
    local: &Connection,
    target: &Connection,
) -> Result<(), AppError> {
    for (table, key, columns) in DEVICE_LOCAL_COLUMNS {
        if !has_column(local, table, key)? || !has_column(target, table, key)? {
            continue;
        }
        let mut cols = Vec::new();
        for col in columns.iter() {
            if has_column(local, table, col)? && has_column(target, table, col)? {
                cols.push(*col);
            }
        }
        if cols.is_empty() {
            continue;
        }
        let select = format!(
            "SELECT \"{key}\", {} FROM \"{table}\"",
            cols.iter()
                .map(|c| format!("\"{c}\""))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let mut stmt = local
            .prepare(&select)
            .map_err(|e| AppError::Database(format!("读取 {table} 失败: {e}")))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(format!("读取 {table} 失败: {e}")))?;
        let assignments = cols
            .iter()
            .enumerate()
            .map(|(i, c)| format!("\"{c}\" = ?{}", i + 2))
            .collect::<Vec<_>>()
            .join(", ");
        let update = format!("UPDATE \"{table}\" SET {assignments} WHERE \"{key}\" = ?1");
        let insert = format!(
            "INSERT INTO \"{table}\" (\"{key}\", {}) VALUES ({})",
            cols.iter()
                .map(|c| format!("\"{c}\""))
                .collect::<Vec<_>>()
                .join(", "),
            (1..=cols.len() + 1)
                .map(|i| format!("?{i}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        while let Some(row) = rows
            .next()
            .map_err(|e| AppError::Database(format!("读取 {table} 失败: {e}")))?
        {
            let values = (0..=cols.len())
                .map(|i| row.get::<_, rusqlite::types::Value>(i))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| AppError::Database(e.to_string()))?;
            let changed = target
                .execute(&update, rusqlite::params_from_iter(values.iter()))
                .map_err(|e| AppError::Database(format!("恢复 {table} 本机设置失败: {e}")))?;
            if changed == 0 {
                target
                    .execute(&insert, rusqlite::params_from_iter(values.iter()))
                    .map_err(|e| AppError::Database(format!("恢复 {table} 本机设置失败: {e}")))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;

    fn all_tables(db: &Database) -> Vec<String> {
        let conn = db.conn.lock().unwrap();
        // Lazily created auxiliary tables must be classified too.
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS session_log_sync_cursor (file_path TEXT PRIMARY KEY)",
        )
        .unwrap();
        super::super::sync_bundle::ensure_unknown_data_table(&conn).unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table'
                 AND name NOT LIKE 'sqlite_%' ORDER BY name",
            )
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .filter_map(Result::ok)
            .collect()
    }

    #[test]
    fn every_table_is_classified() {
        let db = Database::memory().unwrap();
        // Also run the full migration path used for on-disk databases.
        {
            let conn = db.conn.lock().unwrap();
            Database::apply_schema_migrations_on_conn(&conn).unwrap();
        }
        let tables = all_tables(&db);
        let unclassified: Vec<&String> = tables
            .iter()
            .filter(|t| !TABLE_SYNC_CLASSES.iter().any(|(name, _)| name == t))
            .collect();
        assert!(
            unclassified.is_empty(),
            "tables without a sync classification (add them to TABLE_SYNC_CLASSES): {unclassified:?}"
        );
        // And no stale names (e.g. a typo) in the classification.
        let stale: Vec<&str> = TABLE_SYNC_CLASSES
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| !tables.iter().any(|t| t == name))
            .collect();
        assert!(
            stale.is_empty(),
            "classified tables that do not exist: {stale:?}"
        );
        for (table, key, columns) in DEVICE_LOCAL_COLUMNS {
            assert_eq!(class_of(table), SyncClass::Synced);
            let conn = db.conn.lock().unwrap();
            assert!(has_column(&conn, table, key).unwrap());
            for col in columns.iter() {
                assert!(has_column(&conn, table, col).unwrap(), "{table}.{col}");
            }
        }
    }

    #[test]
    fn skipped_and_preserved_sets_are_consistent() {
        assert!(skipped_tables().contains(&"session_log_sync"));
        assert!(preserved_tables().contains(&"session_log_sync"));
        assert!(skipped_tables().contains(&"provider_health"));
        assert!(!preserved_tables().contains(&"provider_health"));
        assert!(!is_sync_skipped("providers"));
        assert!(!is_sync_skipped("some_future_table"));
    }

    fn seed_device(db: &Database, provider: &str, port: i64, retries: i64, log_file: &str) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config) VALUES (?1, 'claude', ?1, '{}')",
            [provider],
        )
        .unwrap();
        conn.execute(
            "UPDATE proxy_config SET listen_port = ?1, proxy_enabled = 1, enabled = 1, max_retries = ?2 WHERE app_type = 'claude'",
            [port, retries],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at) VALUES (?1, 1, 42, 1)",
            [log_file],
        )
        .unwrap();
    }

    fn device_state(db: &Database) -> (i64, i64, i64, Vec<String>) {
        let conn = db.conn.lock().unwrap();
        let (port, enabled, retries) = conn
            .query_row(
                "SELECT listen_port, proxy_enabled, max_retries FROM proxy_config WHERE app_type = 'claude'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        let mut stmt = conn
            .prepare("SELECT file_path FROM session_log_sync ORDER BY file_path")
            .unwrap();
        let files = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        (port, enabled, retries, files)
    }

    #[test]
    #[serial_test::serial]
    fn two_db_sync_keeps_cursors_and_listen_port_per_device() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let device_a = Database::memory().unwrap();
        seed_device(&device_a, "pa", 20000, 9, "/a.jsonl");

        // Bundle path.
        let device_b = Database::memory().unwrap();
        seed_device(&device_b, "pb", 30000, 2, "/b.jsonl");
        {
            let conn = device_b.conn.lock().unwrap();
            conn.execute(
                "UPDATE proxy_config SET proxy_enabled = 0 WHERE app_type = 'claude'",
                [],
            )
            .unwrap();
        }
        let bundle = device_a.export_sync_bundle().unwrap();
        assert!(!bundle
            .entities
            .values()
            .any(|t| t.contains_key("session_log_sync")));
        device_b.import_sync_bundle(&bundle).unwrap();
        // Port and takeover switch stay local; tuning (max_retries) is synced.
        assert_eq!(
            device_state(&device_b),
            (30000, 0, 9, vec!["/b.jsonl".to_string()])
        );

        // SQL path (older remotes).
        let device_c = Database::memory().unwrap();
        seed_device(&device_c, "pc", 40000, 1, "/c.jsonl");
        let sql = device_a.export_sql_string_for_sync().unwrap();
        assert!(!sql.contains("/a.jsonl"));
        device_c.import_sql_string_for_sync(&sql).unwrap();
        assert_eq!(
            device_state(&device_c),
            (40000, 1, 9, vec!["/c.jsonl".to_string()])
        );
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }
}
