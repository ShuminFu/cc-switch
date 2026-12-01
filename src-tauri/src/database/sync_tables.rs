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
//! Keys of the synced `settings` table are classified the same way
//! (CCS-909): device-local keys are filtered out of exports and restored on
//! import.
//!
//! The exhaustiveness tests below fail when a table or a settings key is
//! added without being classified here.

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
    // CCS-1306 / CCS-1310 / CCS-1316 and pruned shadow spend: device data.
    ("request_routing_explanations", SyncClass::DeviceLocal),
    ("shadow_samples", SyncClass::DeviceLocal),
    ("learned_model_capabilities", SyncClass::DeviceLocal),
    ("usage_daily_shadow_rollups", SyncClass::DeviceLocal),
    // Unknown tables/columns from newer clients, rebuilt on every bundle
    // import and merged back into exports (CCS-521).
    (super::sync_bundle::UNKNOWN_DATA_TABLE, SyncClass::Derived),
];

/// How the local values of device-local columns come back after an import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RestoreMode {
    /// Copy the local values onto the imported rows; local rows missing from
    /// the import are re-created with only their key and local columns.
    CopyOrInsert,
    /// `providers.is_current` (CCS-905): the imported flags are cleared and
    /// the local ones set again on the rows that still exist. An app whose
    /// local current provider is gone keeps the imported choice.
    CurrentFlag,
}

/// Columns of a synced table that describe this device only.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DeviceLocalColumns {
    pub table: &'static str,
    /// Primary-key columns identifying a row.
    pub key: &'static [&'static str],
    pub columns: &'static [&'static str],
    pub restore: RestoreMode,
}

/// Device-local columns of synced tables. They are left out of the merge row
/// hash and of the change triggers (CCS-905), so changing them never makes a
/// row look edited, and their local values survive an import.
pub(crate) const DEVICE_LOCAL_COLUMNS: &[DeviceLocalColumns] = &[
    DeviceLocalColumns {
        table: "proxy_config",
        key: &["app_type"],
        columns: &[
            "proxy_enabled",
            "listen_address",
            "listen_port",
            "enable_logging",
            "enabled",
            "live_takeover_active",
            // Bumped by every write, including the local columns above.
            "updated_at",
        ],
        restore: RestoreMode::CopyOrInsert,
    },
    // Which provider is active is a per-device choice (CCS-905). The
    // failover queue stays synced, like `proxy_config.auto_failover_enabled`.
    DeviceLocalColumns {
        table: "providers",
        key: &["id", "app_type"],
        columns: &["is_current"],
        restore: RestoreMode::CurrentFlag,
    },
];

/// Device-local columns of `table` (empty for most tables).
pub(crate) fn device_local_columns_of(table: &str) -> &'static [&'static str] {
    DEVICE_LOCAL_COLUMNS
        .iter()
        .find(|d| d.table == table)
        .map(|d| d.columns)
        .unwrap_or(&[])
}

/// Sync class of a `settings` key (CCS-909).
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingClass {
    Synced,
    DeviceLocal,
}

/// Settings keys (a trailing `*` matches any suffix) that describe this
/// device: never exported, never imported, never recorded as a sync change.
pub(crate) const DEVICE_LOCAL_SETTING_KEYS: &[&str] = &[
    // The local proxy's credential for Claude Desktop.
    "claude_desktop_gateway_token",
    // Tray / quick switcher MRU and pins.
    "quick_switch_recent",
    "quick_switch_pinned",
    // Active project profile per app group (and its pre-v12 form).
    "current_profile_id_*",
    "current_profile_id",
    // One-time migrations of this device's files.
    "skills_ssot_migration_pending",
    "skills_ssot_migration_snapshot",
    "mcp_unapproved_live_cleanup_v1",
    // Pre-v3 per-app proxy switches (removed by a migration).
    "proxy_takeover_*",
    "auto_failover_enabled_*",
];

/// Settings keys that travel with sync.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SYNCED_SETTING_KEYS: &[&str] = &[
    "common_config_*",
    "global_proxy_url",
    "log_config",
    "optimizer_config",
    "copilot_optimizer_config",
    "rectifier_config",
    "stream_check_config",
    "universal_providers",
    "official_providers_seeded",
    "default_skill_repos_initialized",
    "routing_policy",
];

#[cfg_attr(not(test), allow(dead_code))]
fn key_matches(pattern: &str, key: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => key.starts_with(prefix),
        None => pattern == key,
    }
}

/// Class of a settings key; `None` when it is not classified.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn setting_class(key: &str) -> Option<SettingClass> {
    if DEVICE_LOCAL_SETTING_KEYS
        .iter()
        .any(|p| key_matches(p, key))
    {
        Some(SettingClass::DeviceLocal)
    } else if SYNCED_SETTING_KEYS.iter().any(|p| key_matches(p, key)) {
        Some(SettingClass::Synced)
    } else {
        None
    }
}

/// SQL predicate: `column` holds a device-local settings key.
pub(crate) fn device_local_setting_sql(column: &str) -> String {
    let clauses: Vec<String> = DEVICE_LOCAL_SETTING_KEYS
        .iter()
        .map(|pattern| match pattern.strip_suffix('*') {
            Some(prefix) => format!(
                "substr({column}, 1, {}) = '{}'",
                prefix.chars().count(),
                prefix.replace('\'', "''")
            ),
            None => format!("{column} = '{}'", pattern.replace('\'', "''")),
        })
        .collect();
    format!("({})", clauses.join(" OR "))
}

/// Drops device-local `settings` rows (and their sync metadata) from an
/// export snapshot (CCS-909).
pub(crate) fn strip_device_local_rows(snapshot: &Connection) -> Result<(), AppError> {
    let predicate = device_local_setting_sql("key");
    snapshot
        .execute(&format!("DELETE FROM settings WHERE {predicate}"), [])
        .map_err(|e| AppError::Database(format!("清理本机设置失败: {e}")))?;
    let meta_predicate = device_local_setting_sql("json_extract(row_key, '$[0]')");
    snapshot
        .execute(
            &format!("DELETE FROM sync_row_meta WHERE tbl = 'settings' AND {meta_predicate}"),
            [],
        )
        .map_err(|e| AppError::Database(format!("清理本机设置失败: {e}")))?;
    Ok(())
}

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

fn db_err(context: String) -> impl Fn(rusqlite::Error) -> AppError {
    move |e| AppError::Database(format!("{context}: {e}"))
}

fn quoted_list(cols: &[&str]) -> String {
    cols.iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Rows of `select` as value vectors.
fn query_values(
    conn: &Connection,
    select: &str,
    width: usize,
    context: &str,
) -> Result<Vec<Vec<rusqlite::types::Value>>, AppError> {
    let mut stmt = conn
        .prepare(select)
        .map_err(db_err(format!("读取 {context} 失败")))?;
    let mut rows = stmt
        .query([])
        .map_err(db_err(format!("读取 {context} 失败")))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .map_err(db_err(format!("读取 {context} 失败")))?
    {
        out.push(
            (0..width)
                .map(|i| row.get::<_, rusqlite::types::Value>(i))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| AppError::Database(e.to_string()))?,
        );
    }
    Ok(out)
}

/// Copy the device-local columns of synced tables and the device-local
/// settings keys from `local` (the current device) into `target` (the
/// freshly imported database); see [`RestoreMode`].
pub(crate) fn restore_device_local_columns(
    local: &Connection,
    target: &Connection,
) -> Result<(), AppError> {
    for spec in DEVICE_LOCAL_COLUMNS {
        let table = spec.table;
        let mut key_ok = true;
        for key in spec.key {
            key_ok &= has_column(local, table, key)? && has_column(target, table, key)?;
        }
        if !key_ok {
            continue;
        }
        let mut cols = Vec::new();
        for col in spec.columns.iter() {
            if has_column(local, table, col)? && has_column(target, table, col)? {
                cols.push(*col);
            }
        }
        if cols.is_empty() {
            continue;
        }
        match spec.restore {
            RestoreMode::CopyOrInsert => copy_or_insert(local, target, spec, &cols)?,
            RestoreMode::CurrentFlag => restore_current_flags(local, target, spec, &cols)?,
        }
    }
    restore_device_local_settings(local, target)
}

fn copy_or_insert(
    local: &Connection,
    target: &Connection,
    spec: &DeviceLocalColumns,
    cols: &[&str],
) -> Result<(), AppError> {
    let table = spec.table;
    let keys = spec.key;
    let all: Vec<&str> = keys.iter().chain(cols.iter()).copied().collect();
    let rows = query_values(
        local,
        &format!("SELECT {} FROM \"{table}\"", quoted_list(&all)),
        all.len(),
        table,
    )?;
    let assignments = cols
        .iter()
        .enumerate()
        .map(|(i, c)| format!("\"{c}\" = ?{}", keys.len() + i + 1))
        .collect::<Vec<_>>()
        .join(", ");
    let key_match = keys
        .iter()
        .enumerate()
        .map(|(i, k)| format!("\"{k}\" = ?{}", i + 1))
        .collect::<Vec<_>>()
        .join(" AND ");
    let update = format!("UPDATE \"{table}\" SET {assignments} WHERE {key_match}");
    let insert = format!(
        "INSERT INTO \"{table}\" ({}) VALUES ({})",
        quoted_list(&all),
        (1..=all.len())
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    for values in rows {
        let changed = target
            .execute(&update, rusqlite::params_from_iter(values.iter()))
            .map_err(db_err(format!("恢复 {table} 本机设置失败")))?;
        if changed == 0 {
            target
                .execute(&insert, rusqlite::params_from_iter(values.iter()))
                .map_err(db_err(format!("恢复 {table} 本机设置失败")))?;
        }
    }
    Ok(())
}

/// `providers.is_current`: local flags win; an app whose local current
/// provider no longer exists (or a device that had none) keeps the
/// imported one, so there is still a current provider.
fn restore_current_flags(
    local: &Connection,
    target: &Connection,
    spec: &DeviceLocalColumns,
    cols: &[&str],
) -> Result<(), AppError> {
    let table = spec.table;
    let context = format!("恢复 {table} 当前项失败");
    for col in cols {
        let imported = query_values(
            target,
            &format!("SELECT id, app_type FROM \"{table}\" WHERE \"{col}\" != 0"),
            2,
            table,
        )?;
        target
            .execute(
                &format!("UPDATE \"{table}\" SET \"{col}\" = 0 WHERE \"{col}\" != 0"),
                [],
            )
            .map_err(db_err(context.clone()))?;
        let local_current = query_values(
            local,
            &format!("SELECT id, app_type FROM \"{table}\" WHERE \"{col}\" != 0"),
            2,
            table,
        )?;
        let set_current =
            format!("UPDATE \"{table}\" SET \"{col}\" = 1 WHERE id = ?1 AND app_type = ?2");
        for key in &local_current {
            target
                .execute(&set_current, rusqlite::params_from_iter(key.iter()))
                .map_err(db_err(context.clone()))?;
        }
        let has_current = format!(
            "SELECT EXISTS(SELECT 1 FROM \"{table}\" WHERE app_type = ?1 AND \"{col}\" != 0)"
        );
        // Apps left without a current provider take the imported one(s).
        let mut fallback = Vec::new();
        for key in &imported {
            let app_has_current: bool = target
                .query_row(&has_current, [&key[1]], |r| r.get(0))
                .map_err(db_err(context.clone()))?;
            if !app_has_current {
                fallback.push(&key[1]);
            }
        }
        for key in imported.iter().filter(|k| fallback.contains(&&k[1])) {
            target
                .execute(&set_current, rusqlite::params_from_iter(key.iter()))
                .map_err(db_err(context.clone()))?;
        }
    }
    Ok(())
}

/// Device-local settings keys (CCS-909): whatever the import brought is
/// dropped and the local rows are put back.
fn restore_device_local_settings(local: &Connection, target: &Connection) -> Result<(), AppError> {
    if !has_column(local, "settings", "key")? || !has_column(target, "settings", "key")? {
        return Ok(());
    }
    let predicate = device_local_setting_sql("key");
    target
        .execute(&format!("DELETE FROM settings WHERE {predicate}"), [])
        .map_err(db_err("恢复本机设置失败".to_string()))?;
    let rows = query_values(
        local,
        &format!("SELECT key, value FROM settings WHERE {predicate}"),
        2,
        "settings",
    )?;
    for values in rows {
        target
            .execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                rusqlite::params_from_iter(values.iter()),
            )
            .map_err(db_err("恢复本机设置失败".to_string()))?;
    }
    if has_column(target, "sync_row_meta", "row_key")? {
        let meta_predicate = device_local_setting_sql("json_extract(row_key, '$[0]')");
        target
            .execute(
                &format!("DELETE FROM sync_row_meta WHERE tbl = 'settings' AND {meta_predicate}"),
                [],
            )
            .map_err(db_err("恢复本机设置失败".to_string()))?;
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
        for spec in DEVICE_LOCAL_COLUMNS {
            let table = spec.table;
            assert_eq!(class_of(table), SyncClass::Synced);
            let conn = db.conn.lock().unwrap();
            for key in spec.key {
                assert!(has_column(&conn, table, key).unwrap(), "{table}.{key}");
            }
            for col in spec.columns.iter() {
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

    const LOCAL_KEYS: [&str; 4] = [
        "claude_desktop_gateway_token",
        "quick_switch_recent",
        "quick_switch_pinned",
        "current_profile_id_claude",
    ];

    fn seed_settings(db: &Database, device: &str) {
        // An import needs at least one provider.
        db.conn
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO providers (id, app_type, name, settings_config) VALUES (?1, 'claude', ?1, '{}')",
                [device],
            )
            .unwrap();
        for key in LOCAL_KEYS {
            db.set_setting(key, &format!("{device}-{key}")).unwrap();
        }
        db.set_setting("log_config", &format!("{device}-log"))
            .unwrap();
    }

    fn settings_of(db: &Database) -> Vec<(String, Option<String>)> {
        LOCAL_KEYS
            .iter()
            .chain(["log_config"].iter())
            .map(|k| (k.to_string(), db.get_setting(k).unwrap()))
            .collect()
    }

    /// CCS-909: the gateway token, quick-switch MRU / pins and current
    /// profile never leave the device, and an import keeps the local ones.
    #[test]
    #[serial_test::serial]
    fn sync_import_keeps_device_local_settings() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let device_a = Database::memory().unwrap();
        seed_settings(&device_a, "a");

        let bundle = device_a.export_sync_bundle().unwrap();
        let text = serde_json::to_string(&bundle).unwrap();
        for key in LOCAL_KEYS {
            assert!(!text.contains(key), "{key} was exported");
        }
        let sql = device_a.export_sql_string_for_sync().unwrap();
        for key in LOCAL_KEYS {
            assert!(!sql.contains(key), "{key} was exported as SQL");
        }

        // Bundle path: B keeps its values; the synced key arrives.
        let device_b = Database::memory().unwrap();
        seed_settings(&device_b, "b");
        device_b.import_sync_bundle(&bundle).unwrap();
        let mut expected: Vec<(String, Option<String>)> = LOCAL_KEYS
            .iter()
            .map(|k| (k.to_string(), Some(format!("b-{k}"))))
            .collect();
        expected.push(("log_config".into(), Some("a-log".into())));
        assert_eq!(settings_of(&device_b), expected);

        // A bundle from an older client still carrying the keys: ignored.
        let older = Database::memory().unwrap();
        seed_settings(&older, "old");
        let mut old_bundle = older.export_sync_bundle().unwrap();
        for tables in old_bundle.entities.values_mut() {
            if let Some(settings) = tables.get_mut("settings") {
                for key in LOCAL_KEYS {
                    settings.rows.push(vec![
                        serde_json::json!(key),
                        serde_json::json!(format!("old-{key}")),
                    ]);
                }
            }
        }
        device_b.import_sync_bundle(&old_bundle).unwrap();
        expected.pop();
        expected.push(("log_config".into(), Some("old-log".into())));
        assert_eq!(settings_of(&device_b), expected);

        // SQL path.
        let device_c = Database::memory().unwrap();
        seed_settings(&device_c, "c");
        device_c.import_sql_string_for_sync(&sql).unwrap();
        let mut expected: Vec<(String, Option<String>)> = LOCAL_KEYS
            .iter()
            .map(|k| (k.to_string(), Some(format!("c-{k}"))))
            .collect();
        expected.push(("log_config".into(), Some("a-log".into())));
        assert_eq!(settings_of(&device_c), expected);
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    fn current_of(db: &Database, app: &str) -> Option<String> {
        db.get_current_provider(app).unwrap()
    }

    fn add_provider(db: &Database, id: &str) {
        db.conn
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO providers (id, app_type, name, settings_config) VALUES (?1, 'claude', ?1, '{}')",
                [id],
            )
            .unwrap();
    }

    /// CCS-905: the current provider is per device; a device without one
    /// (or whose current provider was deleted remotely) takes the import's.
    #[test]
    #[serial_test::serial]
    fn sync_import_keeps_the_local_current_provider() {
        let home = tempfile::tempdir().unwrap();
        std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
        let device_a = Database::memory().unwrap();
        for id in ["p1", "p2", "p3"] {
            add_provider(&device_a, id);
        }
        device_a.set_current_provider("claude", "p1").unwrap();
        let bundle = device_a.export_sync_bundle().unwrap();

        let device_b = Database::memory().unwrap();
        device_b.import_sync_bundle(&bundle).unwrap();
        assert_eq!(current_of(&device_b, "claude").as_deref(), Some("p1"));
        device_b.set_current_provider("claude", "p2").unwrap();
        device_b.import_sync_bundle(&bundle).unwrap();
        assert_eq!(current_of(&device_b, "claude").as_deref(), Some("p2"));

        // B's current provider is deleted on A: B falls back to A's choice.
        device_a.delete_provider("claude", "p2").unwrap();
        device_b
            .import_sync_bundle(&device_a.export_sync_bundle().unwrap())
            .unwrap();
        assert_eq!(current_of(&device_b, "claude").as_deref(), Some("p1"));
        std::env::remove_var("CC_SWITCH_TEST_HOME");
    }

    /// Settings keys used in the source (literals, `*_KEY` constants,
    /// `format!` keys and raw SQL), outside test code. A computed key that
    /// this scan cannot resolve must be listed in `DYNAMIC_KEY_EXPRS`.
    fn settings_keys_in_source() -> Vec<(String, String)> {
        // Expressions passed as a key that are not literals or constants:
        // `(expression, key pattern)`; `None` = a parameter passed through.
        const DYNAMIC_KEY_EXPRS: &[(&str, Option<&str>)] = &[
            ("key", None),
            ("&key", None),
            ("&current_profile_key(scope", Some("current_profile_id_*")),
            (
                "&Self::config_snippet_cleared_key(app_type",
                Some("common_config_*"),
            ),
        ];
        let call = regex::Regex::new(r"\.(?:set_setting|get_setting|get_bool_flag)\(\s*([^,\)]+)")
            .unwrap();
        let constant = regex::Regex::new(
            r#"const\s+([A-Z0-9_]*KEY[A-Z0-9_]*)\s*:\s*&(?:'static\s+)?str\s*=\s*"([^"]*)""#,
        )
        .unwrap();
        let sql_keys: Vec<regex::Regex> = [
            r"settings\s+WHERE\s+key\s*=\s*'([a-z0-9_]+)'",
            r"INTO\s+settings\s*\(key,\s*value\)\s*VALUES\s*\('([a-z0-9_]+)'",
            r"SELECT\s+'([a-z0-9_]+)',\s*value\s+FROM\s+settings",
            r#"INTO\s+settings\s*\(key,\s*value\)\s*VALUES\s*\(\?1,\s*\?2\)",\s*params!\["([a-z0-9_]+)""#,
        ]
        .iter()
        .map(|p| regex::Regex::new(p).unwrap())
        .collect();
        let format_key = regex::Regex::new(r#"^&?format!\("([^"]*)""#).unwrap();
        let placeholder = regex::Regex::new(r"\{[^}]*\}").unwrap();

        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut out = Vec::new();
        for entry in walkdir::WalkDir::new(&root) {
            let entry = entry.unwrap();
            let path = entry.path();
            let name = path.file_name().unwrap().to_string_lossy();
            if path.extension().is_none_or(|e| e != "rs") || name.contains("tests") {
                continue;
            }
            let full = std::fs::read_to_string(path).unwrap();
            let source = full
                .split("#[cfg(test)]\nmod tests")
                .next()
                .unwrap_or_default();
            let file = path.strip_prefix(&root).unwrap().display().to_string();
            let uses_settings = source.contains("_setting(")
                || source.contains("get_bool_flag(")
                || source.contains("settings (key")
                || source.contains("FROM settings");
            if !uses_settings {
                continue;
            }
            let consts: std::collections::HashMap<&str, &str> = constant
                .captures_iter(source)
                .map(|c| (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str()))
                .collect();
            for (name, value) in &consts {
                let key = if name.ends_with("_PREFIX") {
                    format!("{value}*")
                } else {
                    value.to_string()
                };
                out.push((key, file.clone()));
            }
            for c in call.captures_iter(source) {
                let expr = c[1].split_whitespace().collect::<Vec<_>>().join(" ");
                let ident = expr.trim_start_matches('&').trim_start_matches("Self::");
                if let Some(lit) = expr.strip_prefix('"').and_then(|e| e.strip_suffix('"')) {
                    out.push((lit.to_string(), file.clone()));
                } else if consts.contains_key(ident) {
                    // Collected above.
                } else if let Some(f) = format_key.captures(&expr) {
                    let pattern = placeholder.replace_all(&f[1], "*").to_string();
                    let prefix = pattern.split('*').next().unwrap_or_default();
                    out.push((format!("{prefix}*"), file.clone()));
                } else if let Some((_, pattern)) =
                    DYNAMIC_KEY_EXPRS.iter().find(|(e, _)| *e == expr)
                {
                    if let Some(pattern) = pattern {
                        out.push((pattern.to_string(), file.clone()));
                    }
                } else {
                    panic!(
                        "{file}: settings key `{expr}` cannot be resolved; classify it and add the expression to DYNAMIC_KEY_EXPRS"
                    );
                }
            }
            for re in &sql_keys {
                for c in re.captures_iter(source) {
                    out.push((c[1].to_string(), file.clone()));
                }
            }
        }
        out
    }

    /// CCS-909: every settings key is either synced or device-local.
    #[test]
    fn every_settings_key_is_classified() {
        let keys = settings_keys_in_source();
        for expected in [
            "claude_desktop_gateway_token",
            "quick_switch_recent",
            "current_profile_id_*",
            "routing_policy",
            "common_config_*",
            "universal_providers",
        ] {
            assert!(
                keys.iter().any(|(k, _)| k == expected),
                "the scan no longer finds {expected}"
            );
        }
        let unclassified: Vec<&(String, String)> = keys
            .iter()
            .filter(|(key, _)| {
                let probe = key.trim_end_matches('*');
                // A prefix key must fall under one class pattern.
                setting_class(probe).is_none()
                    || (key.ends_with('*')
                        && !DEVICE_LOCAL_SETTING_KEYS
                            .iter()
                            .chain(SYNCED_SETTING_KEYS.iter())
                            .any(|p| {
                                p.ends_with('*') && probe.starts_with(p.trim_end_matches('*'))
                            }))
            })
            .collect();
        assert!(
            unclassified.is_empty(),
            "settings keys without a sync classification (add them to DEVICE_LOCAL_SETTING_KEYS or SYNCED_SETTING_KEYS): {unclassified:?}"
        );
        for key in LOCAL_KEYS {
            assert_eq!(setting_class(key), Some(SettingClass::DeviceLocal));
        }
        assert_eq!(setting_class("routing_policy"), Some(SettingClass::Synced));
        assert_eq!(setting_class("brand_new_key"), None);
    }
}
