//! 数据库模块测试
//!
//! 包含 Schema 迁移和基本功能的测试。

use super::*;
use crate::app_config::MultiAppConfig;
use crate::provider::{Provider, ProviderManager};
use indexmap::IndexMap;
use rusqlite::{params, Connection};
use serde_json::json;
use std::collections::HashMap;
use tempfile::NamedTempFile;

const LEGACY_SCHEMA_SQL: &str = r#"
    CREATE TABLE providers (
        id TEXT NOT NULL,
        app_type TEXT NOT NULL,
        name TEXT NOT NULL,
        settings_config TEXT NOT NULL,
        PRIMARY KEY (id, app_type)
    );
    CREATE TABLE provider_endpoints (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        provider_id TEXT NOT NULL,
        app_type TEXT NOT NULL,
        url TEXT NOT NULL
    );
    CREATE TABLE mcp_servers (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        server_config TEXT NOT NULL
    );
    CREATE TABLE prompts (
        id TEXT NOT NULL,
        app_type TEXT NOT NULL,
        name TEXT NOT NULL,
        content TEXT NOT NULL,
        PRIMARY KEY (id, app_type)
    );
    CREATE TABLE skills (
        key TEXT PRIMARY KEY,
        installed BOOLEAN NOT NULL DEFAULT 0
    );
    CREATE TABLE skill_repos (
        owner TEXT NOT NULL,
        name TEXT NOT NULL,
        PRIMARY KEY (owner, name)
    );
    CREATE TABLE settings (
        key TEXT PRIMARY KEY,
        value TEXT
    );
"#;

// v3.8.x（schema v1）的真实表结构快照：用于验证从 v3.8.* 升级到当前版本的迁移链路
// 参考：tag v3.8.3 的 src-tauri/src/database/schema.rs
pub(super) const V3_8_SCHEMA_V1_SQL: &str = r#"
    CREATE TABLE providers (
        id TEXT NOT NULL,
        app_type TEXT NOT NULL,
        name TEXT NOT NULL,
        settings_config TEXT NOT NULL,
        website_url TEXT,
        category TEXT,
        created_at INTEGER,
        sort_index INTEGER,
        notes TEXT,
        icon TEXT,
        icon_color TEXT,
        meta TEXT NOT NULL DEFAULT '{}',
        is_current BOOLEAN NOT NULL DEFAULT 0,
        PRIMARY KEY (id, app_type)
    );
    CREATE TABLE provider_endpoints (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        provider_id TEXT NOT NULL,
        app_type TEXT NOT NULL,
        url TEXT NOT NULL,
        added_at INTEGER,
        FOREIGN KEY (provider_id, app_type) REFERENCES providers(id, app_type) ON DELETE CASCADE
    );
    CREATE TABLE mcp_servers (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        server_config TEXT NOT NULL,
        description TEXT,
        homepage TEXT,
        docs TEXT,
        tags TEXT NOT NULL DEFAULT '[]',
        enabled_claude BOOLEAN NOT NULL DEFAULT 0,
        enabled_codex BOOLEAN NOT NULL DEFAULT 0,
        enabled_gemini BOOLEAN NOT NULL DEFAULT 0
    );
    CREATE TABLE prompts (
        id TEXT NOT NULL,
        app_type TEXT NOT NULL,
        name TEXT NOT NULL,
        content TEXT NOT NULL,
        description TEXT,
        enabled BOOLEAN NOT NULL DEFAULT 1,
        created_at INTEGER,
        updated_at INTEGER,
        PRIMARY KEY (id, app_type)
    );
    CREATE TABLE skills (
        key TEXT PRIMARY KEY,
        installed BOOLEAN NOT NULL DEFAULT 0,
        installed_at INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE skill_repos (
        owner TEXT NOT NULL,
        name TEXT NOT NULL,
        branch TEXT NOT NULL DEFAULT 'main',
        enabled BOOLEAN NOT NULL DEFAULT 1,
        PRIMARY KEY (owner, name)
    );
    CREATE TABLE settings (
        key TEXT PRIMARY KEY,
        value TEXT
    );
"#;

#[derive(Debug)]
struct ColumnInfo {
    r#type: String,
    notnull: i64,
    default: Option<String>,
}

fn get_column_info(conn: &Connection, table: &str, column: &str) -> ColumnInfo {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info(\"{table}\");"))
        .expect("prepare pragma");
    let mut rows = stmt.query([]).expect("query pragma");
    while let Some(row) = rows.next().expect("read row") {
        let column_name: String = row.get(1).expect("name");
        if column_name.eq_ignore_ascii_case(column) {
            return ColumnInfo {
                r#type: row.get::<_, String>(2).expect("type"),
                notnull: row.get::<_, i64>(3).expect("notnull"),
                default: row.get::<_, Option<String>>(4).ok().flatten(),
            };
        }
    }
    panic!("column {table}.{column} not found");
}

fn normalize_default(default: &Option<String>) -> Option<String> {
    default
        .as_ref()
        .map(|s| s.trim_matches('\'').trim_matches('"').to_string())
}

#[test]
fn deleted_default_skill_repo_is_not_restored() {
    let db = Database::memory().expect("create memory db");

    assert_eq!(db.init_default_skill_repos().expect("initialize repos"), 4);
    for repo in db.get_skill_repos().expect("get initialized repos") {
        db.delete_skill_repo(&repo.owner, &repo.name)
            .expect("delete repo");
    }
    assert!(db.get_skill_repos().expect("get deleted repos").is_empty());

    assert_eq!(
        db.init_default_skill_repos().expect("reinitialize repos"),
        0
    );
    assert!(db.get_skill_repos().expect("get repos").is_empty());
}

#[test]
fn existing_skill_repo_selection_is_not_supplemented() {
    let db = Database::memory().expect("create memory db");
    let default_store = crate::services::skill::SkillStore::default();
    db.save_skill_repo(&default_store.repos[0])
        .expect("save existing repo");

    assert_eq!(db.init_default_skill_repos().expect("initialize repos"), 0);
    assert_eq!(db.get_skill_repos().expect("get repos").len(), 1);
    assert!(db
        .get_bool_flag("default_skill_repos_initialized")
        .expect("get initialized flag"));
}

#[test]
fn schema_migration_sets_user_version_when_missing() {
    let conn = Connection::open_in_memory().expect("open memory db");

    // A brand-new database is created directly at the current version (it used to be
    // left at user_version=0 until apply_schema_migrations ran the whole chain).
    Database::create_tables_on_conn(&conn).expect("create tables");
    assert_eq!(
        Database::get_user_version(&conn).expect("read version before"),
        SCHEMA_VERSION
    );

    Database::apply_schema_migrations_on_conn(&conn).expect("apply migration");

    assert_eq!(
        Database::get_user_version(&conn).expect("read version after"),
        SCHEMA_VERSION
    );
}

#[test]
fn schema_migration_rejects_future_version() {
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&conn).expect("create tables");
    Database::set_user_version(&conn, SCHEMA_VERSION + 1).expect("set future version");

    let err =
        Database::apply_schema_migrations_on_conn(&conn).expect_err("should reject higher version");
    assert!(
        err.to_string().contains("数据库版本过新"),
        "unexpected error: {err}"
    );
}

/// DB-13: every timestamp-like column is documented with its unit
/// (docs/dev/database.md); new ones must be INTEGER (Unix ms for new columns).
#[test]
fn timestamp_columns_use_known_units() {
    // (table, column, unit) of every existing timestamp column.
    const KNOWN: &[(&str, &str, &str)] = &[
        ("providers", "created_at", "ms"),
        ("providers", "sync_updated_at", "ms"),
        ("provider_endpoints", "added_at", "ms"),
        ("mcp_servers", "sync_updated_at", "ms"),
        ("prompts", "created_at", "s"),
        ("prompts", "updated_at", "s"),
        ("prompts", "sync_updated_at", "ms"),
        ("skills", "installed_at", "s"),
        ("skills", "updated_at", "s"),
        ("skills", "sync_updated_at", "ms"),
        ("profiles", "created_at", "s"),
        ("profiles", "updated_at", "s"),
        ("profiles", "sync_updated_at", "ms"),
        ("proxy_request_logs", "created_at", "s"),
        ("stream_check_logs", "tested_at", "s"),
        ("session_log_sync", "last_modified", "ns"),
        ("session_log_sync", "last_synced_at", "s"),
        ("schema_migrations", "applied_at", "s"),
        ("sync_tombstones", "deleted_at", "ms"),
        // Legacy TEXT timestamps (documented; do not add more).
        ("proxy_config", "created_at", "text:datetime"),
        ("proxy_config", "updated_at", "text:datetime"),
        ("provider_health", "last_success_at", "text:rfc3339"),
        ("provider_health", "last_failure_at", "text:rfc3339"),
        ("provider_health", "updated_at", "text:rfc3339"),
        ("proxy_live_backup", "backed_up_at", "text:rfc3339"),
        ("usage_daily_rollups", "date", "text:local-date"),
    ];
    let looks_like_timestamp = |name: &str| {
        name.ends_with("_at")
            || name.ends_with("_time")
            || name == "date"
            || name == "last_modified"
            || name.contains("timestamp")
    };
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&conn).expect("fresh schema");
    let tables = query_strings(
        &conn,
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
    );
    let mut seen = Vec::new();
    for table in tables.iter().map(|t| t[0].clone()) {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info(\"{table}\")"))
            .expect("table_info");
        let cols: Vec<(String, String)> = stmt
            .query_map([], |row| Ok((row.get(1)?, row.get(2)?)))
            .expect("columns")
            .collect::<Result<_, _>>()
            .expect("columns");
        for (column, ty) in cols {
            if !looks_like_timestamp(&column) {
                continue;
            }
            let known = KNOWN
                .iter()
                .find(|(t, c, _)| *t == table && *c == column)
                .unwrap_or_else(|| {
                    panic!(
                        "timestamp column {table}.{column} ({ty}) is not documented: add it to \
                         KNOWN here and to docs/dev/database.md (new columns: INTEGER Unix ms)"
                    )
                });
            if known.2.starts_with("text:") {
                assert!(ty.eq_ignore_ascii_case("TEXT"), "{table}.{column}: {ty}");
            } else {
                assert!(
                    ty.eq_ignore_ascii_case("INTEGER"),
                    "{table}.{column} must be INTEGER, is {ty}"
                );
            }
            seen.push((table.clone(), column));
        }
    }
    for (t, c, _) in KNOWN {
        assert!(
            seen.iter().any(|(st, sc)| st == t && sc == c),
            "documented column {t}.{c} no longer exists"
        );
    }
}

/// DB-30: opening a database from a newer build leaves the file untouched.
#[test]
fn opening_a_newer_database_does_not_modify_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("cc-switch.db");
    {
        let conn = Connection::open(&path).expect("create");
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
             INSERT INTO settings (key, value) VALUES ('k', 'v');",
        )
        .expect("seed");
        Database::set_user_version(&conn, SCHEMA_VERSION + 1).expect("future version");
    }
    let before = std::fs::read(&path).expect("read before");
    let err = Database::open_file(&path)
        .err()
        .expect("newer database is rejected");
    assert!(err.to_string().contains("数据库版本过新"), "{err}");
    let conn = Connection::open(&path).expect("reopen");
    assert!(Database::create_tables_on_conn(&conn).is_err());
    drop(conn);
    assert_eq!(std::fs::read(&path).expect("read after"), before);
}

#[test]
fn schema_migration_adds_missing_columns_for_providers() {
    let conn = Connection::open_in_memory().expect("open memory db");

    // 创建旧版 providers 表，缺少新增列
    conn.execute_batch(LEGACY_SCHEMA_SQL)
        .expect("seed old schema");

    Database::apply_schema_migrations_on_conn(&conn).expect("apply migrations");

    // 验证关键新增列已补齐
    for (table, column) in [
        ("providers", "meta"),
        ("providers", "is_current"),
        ("provider_endpoints", "added_at"),
        ("mcp_servers", "enabled_gemini"),
        ("prompts", "updated_at"),
        ("skills", "installed_at"),
        ("skill_repos", "enabled"),
    ] {
        assert!(
            Database::has_column(&conn, table, column).expect("check column"),
            "{table}.{column} should exist after migration"
        );
    }

    // 验证 meta 列约束保持一致
    let meta = get_column_info(&conn, "providers", "meta");
    assert_eq!(meta.notnull, 1, "meta should be NOT NULL");
    assert_eq!(
        normalize_default(&meta.default).as_deref(),
        Some("{}"),
        "meta default should be '{{}}'"
    );

    assert_eq!(
        Database::get_user_version(&conn).expect("version after migration"),
        SCHEMA_VERSION
    );
}

#[test]
fn schema_migration_aligns_column_defaults_and_types() {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute_batch(LEGACY_SCHEMA_SQL)
        .expect("seed old schema");

    Database::apply_schema_migrations_on_conn(&conn).expect("apply migrations");

    let is_current = get_column_info(&conn, "providers", "is_current");
    assert_eq!(is_current.r#type, "BOOLEAN");
    assert_eq!(is_current.notnull, 1);
    assert_eq!(normalize_default(&is_current.default).as_deref(), Some("0"));

    let tags = get_column_info(&conn, "mcp_servers", "tags");
    assert_eq!(tags.r#type, "TEXT");
    assert_eq!(tags.notnull, 1);
    assert_eq!(normalize_default(&tags.default).as_deref(), Some("[]"));

    let enabled = get_column_info(&conn, "prompts", "enabled");
    assert_eq!(enabled.r#type, "BOOLEAN");
    assert_eq!(enabled.notnull, 1);
    assert_eq!(normalize_default(&enabled.default).as_deref(), Some("1"));

    let installed_at = get_column_info(&conn, "skills", "installed_at");
    assert_eq!(installed_at.r#type, "INTEGER");
    assert_eq!(installed_at.notnull, 1);
    assert_eq!(
        normalize_default(&installed_at.default).as_deref(),
        Some("0")
    );

    let branch = get_column_info(&conn, "skill_repos", "branch");
    assert_eq!(branch.r#type, "TEXT");
    assert_eq!(normalize_default(&branch.default).as_deref(), Some("main"));

    let skill_repo_enabled = get_column_info(&conn, "skill_repos", "enabled");
    assert_eq!(skill_repo_enabled.r#type, "BOOLEAN");
    assert_eq!(skill_repo_enabled.notnull, 1);
    assert_eq!(
        normalize_default(&skill_repo_enabled.default).as_deref(),
        Some("1")
    );
}

#[test]
fn schema_create_tables_include_pricing_model_columns() {
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&conn).expect("create tables");

    let multiplier = get_column_info(&conn, "proxy_config", "default_cost_multiplier");
    assert_eq!(multiplier.r#type, "TEXT");
    assert_eq!(multiplier.notnull, 1);
    assert_eq!(normalize_default(&multiplier.default).as_deref(), Some("1"));

    let pricing_source = get_column_info(&conn, "proxy_config", "pricing_model_source");
    assert_eq!(pricing_source.r#type, "TEXT");
    assert_eq!(pricing_source.notnull, 1);
    assert_eq!(
        normalize_default(&pricing_source.default).as_deref(),
        Some("response")
    );

    let request_model = get_column_info(&conn, "proxy_request_logs", "request_model");
    assert_eq!(request_model.r#type, "TEXT");
    assert_eq!(request_model.notnull, 0);
}

#[test]
fn schema_migration_v4_adds_pricing_model_columns() {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute_batch(
        r#"
        CREATE TABLE providers (
            id TEXT NOT NULL,
            app_type TEXT NOT NULL,
            name TEXT NOT NULL,
            settings_config TEXT NOT NULL DEFAULT '{}',
            meta TEXT NOT NULL DEFAULT '{}',
            PRIMARY KEY (id, app_type)
        );
        CREATE TABLE proxy_config (app_type TEXT PRIMARY KEY);
        CREATE TABLE proxy_request_logs (request_id TEXT PRIMARY KEY, model TEXT NOT NULL);
        CREATE TABLE mcp_servers (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            server_config TEXT NOT NULL,
            enabled_claude INTEGER NOT NULL DEFAULT 0,
            enabled_codex INTEGER NOT NULL DEFAULT 0,
            enabled_gemini INTEGER NOT NULL DEFAULT 0,
            enabled_opencode INTEGER NOT NULL DEFAULT 0
        );
        "#,
    )
    .expect("seed v4 schema");

    Database::set_user_version(&conn, 4).expect("set user_version=4");
    Database::apply_schema_migrations_on_conn(&conn).expect("apply migrations");

    let multiplier = get_column_info(&conn, "proxy_config", "default_cost_multiplier");
    assert_eq!(multiplier.r#type, "TEXT");
    assert_eq!(multiplier.notnull, 1);
    assert_eq!(normalize_default(&multiplier.default).as_deref(), Some("1"));

    let pricing_source = get_column_info(&conn, "proxy_config", "pricing_model_source");
    assert_eq!(pricing_source.r#type, "TEXT");
    assert_eq!(pricing_source.notnull, 1);
    assert_eq!(
        normalize_default(&pricing_source.default).as_deref(),
        Some("response")
    );

    let request_model = get_column_info(&conn, "proxy_request_logs", "request_model");
    assert_eq!(request_model.r#type, "TEXT");
    assert_eq!(request_model.notnull, 0);

    assert_eq!(
        Database::get_user_version(&conn).expect("version after migration"),
        SCHEMA_VERSION
    );
}

#[test]
fn migration_v10_to_v11_rebuilds_rollups_with_request_model_dimension() {
    let conn = Connection::open_in_memory().expect("open memory db");

    // 模拟 v10 形状的 rollup 表（主键不含 request_model）+ 一行历史聚合数据，
    // 以及 v10 形状的明细表（无 pricing_model 列）
    conn.execute_batch(
        r#"
        CREATE TABLE proxy_request_logs (
            request_id TEXT PRIMARY KEY,
            model TEXT NOT NULL,
            request_model TEXT
        );
        CREATE TABLE usage_daily_rollups (
            date TEXT NOT NULL,
            app_type TEXT NOT NULL,
            provider_id TEXT NOT NULL,
            model TEXT NOT NULL,
            request_count INTEGER NOT NULL DEFAULT 0,
            success_count INTEGER NOT NULL DEFAULT 0,
            input_tokens INTEGER NOT NULL DEFAULT 0,
            output_tokens INTEGER NOT NULL DEFAULT 0,
            cache_read_tokens INTEGER NOT NULL DEFAULT 0,
            cache_creation_tokens INTEGER NOT NULL DEFAULT 0,
            total_cost_usd TEXT NOT NULL DEFAULT '0',
            avg_latency_ms INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (date, app_type, provider_id, model)
        );
        INSERT INTO usage_daily_rollups
            (date, app_type, provider_id, model, request_count, success_count,
             input_tokens, output_tokens, total_cost_usd, avg_latency_ms)
        VALUES ('2026-05-01', 'claude', 'p1', 'kimi-k2', 7, 7, 1000, 500, '0.07', 120);
        "#,
    )
    .expect("seed v10 rollup table");

    Database::set_user_version(&conn, 10).expect("set user_version=10");
    Database::apply_schema_migrations_on_conn(&conn).expect("apply migrations");

    // 新列存在且 NOT NULL DEFAULT ''
    let request_model = get_column_info(&conn, "usage_daily_rollups", "request_model");
    assert_eq!(request_model.r#type, "TEXT");
    assert_eq!(request_model.notnull, 1);
    let rollup_pricing_model = get_column_info(&conn, "usage_daily_rollups", "pricing_model");
    assert_eq!(rollup_pricing_model.r#type, "TEXT");
    assert_eq!(rollup_pricing_model.notnull, 1);

    // 明细表补上 pricing_model 列（可空，历史行 NULL）
    let pricing_model = get_column_info(&conn, "proxy_request_logs", "pricing_model");
    assert_eq!(pricing_model.r#type, "TEXT");
    assert_eq!(pricing_model.notnull, 0);

    // 历史行保留，request_model 填 ''（未知）
    let (rm, count, input, cost): (String, i64, i64, String) = conn
        .query_row(
            "SELECT request_model, request_count, input_tokens, total_cost_usd
             FROM usage_daily_rollups WHERE model = 'kimi-k2'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("migrated row");
    assert_eq!(rm, "");
    assert_eq!(count, 7);
    assert_eq!(input, 1000);
    assert_eq!(cost, "0.07");

    // 主键包含 request_model：同 model 不同别名可共存
    conn.execute(
        "INSERT INTO usage_daily_rollups
            (date, app_type, provider_id, model, request_model, request_count)
         VALUES ('2026-05-01', 'claude', 'p1', 'kimi-k2', 'claude-sonnet-4-6', 1)",
        [],
    )
    .expect("insert row with same model but different request_model");

    assert_eq!(
        Database::get_user_version(&conn).expect("version after migration"),
        SCHEMA_VERSION
    );
}

#[test]
fn schema_migration_repairs_dev_global_profile_marker() {
    let conn = Connection::open_in_memory().expect("open memory db");

    // 模拟跑过未发布开发版的库：user_version 已是 12（迁移不会再跑），
    // 但 current 标记还是全局 key（现按应用分组）
    conn.execute_batch(
        r#"
        CREATE TABLE profiles (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            payload TEXT NOT NULL,
            sort_order INTEGER,
            created_at INTEGER,
            updated_at INTEGER
        );
        INSERT INTO profiles (id, name, payload) VALUES ('p1', 'Project A', '{}');
        CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
        INSERT INTO settings (key, value) VALUES ('current_profile_id', 'p1');
        "#,
    )
    .expect("seed dev v12 shape");
    Database::set_user_version(&conn, 12).expect("set user_version=12");

    // Formerly repaired by create_tables on every start; now by the v19 -> v20 migration.
    Database::create_tables_on_conn(&conn).expect("create tables");
    Database::apply_schema_migrations_on_conn(&conn).expect("migration should repair marker");

    // 全局 current 标记改名为 claude 组标记，旧 key 删除
    let claude_marker: String = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'current_profile_id_claude'",
            [],
            |row| row.get(0),
        )
        .expect("scoped current marker");
    assert_eq!(claude_marker, "p1");
    let old_marker: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM settings WHERE key = 'current_profile_id'",
            [],
            |row| row.get(0),
        )
        .expect("count old marker");
    assert_eq!(old_marker, 0);

    // 修复必须幂等：再跑一遍不应破坏已迁移的标记
    Database::create_tables_on_conn(&conn).expect("create tables again");
    Database::apply_schema_migrations_on_conn(&conn).expect("repair is idempotent");
    let claude_marker: String = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'current_profile_id_claude'",
            [],
            |row| row.get(0),
        )
        .expect("scoped current marker survives");
    assert_eq!(claude_marker, "p1");
}

#[test]
fn schema_migration_repairs_legacy_proxy_config_singleton_to_per_app() {
    let conn = Connection::open_in_memory().expect("open memory db");

    // 模拟测试版 v2：user_version=2，但 proxy_config 仍是单例结构（无 app_type）
    Database::set_user_version(&conn, 2).expect("set user_version");
    conn.execute_batch(
        r#"
        CREATE TABLE proxy_config (
            id INTEGER PRIMARY KEY,
            enabled INTEGER NOT NULL DEFAULT 0,
            listen_address TEXT NOT NULL DEFAULT '127.0.0.1',
            listen_port INTEGER NOT NULL DEFAULT 5000,
            max_retries INTEGER NOT NULL DEFAULT 3,
            request_timeout INTEGER NOT NULL DEFAULT 300,
            enable_logging INTEGER NOT NULL DEFAULT 1,
            target_app TEXT NOT NULL DEFAULT 'claude',
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            updated_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        INSERT INTO proxy_config (id, enabled) VALUES (1, 1);
        "#,
    )
    .expect("seed legacy proxy_config");

    // Formerly repaired by create_tables on every start; now by the one-time pre-v18
    // preflight that runs before the migration chain.
    Database::create_tables_on_conn(&conn).expect("create tables");
    Database::apply_schema_migrations_on_conn(&conn).expect("migration should repair proxy_config");

    assert!(
        Database::has_column(&conn, "proxy_config", "app_type").expect("check app_type"),
        "proxy_config should be migrated to per-app structure"
    );

    let count: i32 = conn
        .query_row("SELECT COUNT(*) FROM proxy_config", [], |r| r.get(0))
        .expect("count rows");
    assert_eq!(count, 4, "per-app proxy_config should have 4 rows");

    // 新结构下应能按 app_type 查询
    let _: i32 = conn
        .query_row(
            "SELECT COUNT(*) FROM proxy_config WHERE app_type = 'claude'",
            [],
            |r| r.get(0),
        )
        .expect("query by app_type");

    // The legacy columns are added before the conversion reads the singleton row, so the
    // old listen port (5000) survives instead of falling back to defaults.
    let port: i64 = conn
        .query_row(
            "SELECT listen_port FROM proxy_config WHERE app_type = 'codex'",
            [],
            |r| r.get(0),
        )
        .expect("listen port");
    assert_eq!(port, 5000);
}

#[test]
fn migration_from_v3_8_schema_v1_to_current_schema_v3() {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute("PRAGMA foreign_keys = ON;", [])
        .expect("enable foreign keys");

    // 模拟 v3.8.* 用户的数据库（schema v1）
    conn.execute_batch(V3_8_SCHEMA_V1_SQL)
        .expect("seed v3.8 schema v1");
    Database::set_user_version(&conn, 1).expect("set user_version=1");

    // 插入一条旧版 Provider + Skill（用于验证迁移不会破坏既有数据）
    conn.execute(
        "INSERT INTO providers (
            id, app_type, name, settings_config, website_url, category,
            created_at, sort_index, notes, icon, icon_color, meta, is_current
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            "p1",
            "claude",
            "Test Provider",
            serde_json::to_string(&json!({ "anthropicApiKey": "sk-test" })).unwrap(),
            Option::<String>::None,
            Option::<String>::None,
            Option::<i64>::None,
            Option::<usize>::None,
            Option::<String>::None,
            Option::<String>::None,
            Option::<String>::None,
            "{}",
            1,
        ],
    )
    .expect("seed provider");

    conn.execute(
        "INSERT INTO skills (key, installed, installed_at) VALUES (?1, ?2, ?3)",
        params!["claude:demo-skill", 1, 1700000000i64],
    )
    .expect("seed legacy skill");

    // 按应用启动流程：先 create_tables（补齐新增表），再 apply_schema_migrations（按 user_version 迁移）
    Database::create_tables_on_conn(&conn).expect("create tables");
    Database::apply_schema_migrations_on_conn(&conn).expect("apply migrations");

    assert_eq!(
        Database::get_user_version(&conn).expect("user_version after migration"),
        SCHEMA_VERSION
    );

    // v1 -> v2：providers 新增字段必须补齐
    for column in [
        "cost_multiplier",
        "limit_daily_usd",
        "limit_monthly_usd",
        "provider_type",
        "in_failover_queue",
    ] {
        assert!(
            Database::has_column(&conn, "providers", column).expect("check column"),
            "providers.{column} should exist after migration"
        );
    }

    // 旧 provider 不应丢失，且新增字段应有默认值
    let provider_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM providers WHERE id = 'p1' AND app_type = 'claude'",
            [],
            |r| r.get(0),
        )
        .expect("count providers");
    assert_eq!(provider_count, 1);

    let cost_multiplier: String = conn
        .query_row(
            "SELECT cost_multiplier FROM providers WHERE id = 'p1' AND app_type = 'claude'",
            [],
            |r| r.get(0),
        )
        .expect("read cost_multiplier");
    assert_eq!(cost_multiplier, "1.0");

    // v2 -> v3：skills 表重建为统一结构，并设置 pending 标记（后续由启动时扫描文件系统重建数据）
    assert!(
        Database::has_column(&conn, "skills", "enabled_claude").expect("check skills v3 column"),
        "skills table should be migrated to v3 structure"
    );
    let skills_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM skills", [], |r| r.get(0))
        .expect("count skills");
    assert_eq!(skills_count, 0, "skills table should be rebuilt empty");

    let pending: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'skills_ssot_migration_pending'",
            [],
            |r| r.get(0),
        )
        .ok();
    assert!(
        matches!(pending.as_deref(), Some("true") | Some("1")),
        "skills_ssot_migration_pending should be set after v2->v3 migration"
    );
    let snapshot: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'skills_ssot_migration_snapshot'",
            [],
            |r| r.get(0),
        )
        .ok();
    let snapshot = snapshot.expect("skills migration snapshot should be recorded");
    let snapshot_rows: serde_json::Value =
        serde_json::from_str(&snapshot).expect("parse skills migration snapshot");
    assert!(
        snapshot_rows
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| {
                row.get("directory").and_then(|v| v.as_str()) == Some("demo-skill")
                    && row.get("app_type").and_then(|v| v.as_str()) == Some("claude")
            })),
        "skills migration snapshot should preserve legacy app mapping"
    );

    // v3.9+ 新增：proxy_config 三行 seed 必须存在（否则 UI 会查不到默认值）
    let proxy_rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM proxy_config", [], |r| r.get(0))
        .expect("count proxy_config rows");
    assert_eq!(proxy_rows, 4);

    // model_pricing 应具备默认数据（迁移时会 seed）
    let pricing_rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM model_pricing", [], |r| r.get(0))
        .expect("count model_pricing rows");
    assert!(pricing_rows > 0, "model_pricing should be seeded");
}

/// DB-23: re-running the JSON migration over an existing provider updates it in
/// place instead of REPLACE-deleting it (which cascaded to provider_health and
/// provider_endpoints).
#[test]
fn json_migration_upserts_providers_without_cascading_children() {
    let db = Database::memory().expect("memory db");
    let mut manager = ProviderManager::default();
    manager.providers.insert(
        "p1".to_string(),
        crate::provider::Provider::with_id(
            "p1".to_string(),
            "Original".to_string(),
            json!({}),
            None,
        ),
    );
    let mut apps = HashMap::new();
    apps.insert("claude".to_string(), manager);
    let config = MultiAppConfig {
        version: 2,
        apps,
        mcp: Default::default(),
        prompts: Default::default(),
        skills: Default::default(),
        common_config_snippets: Default::default(),
        claude_common_config_snippet: None,
    };
    db.migrate_from_json(&config).expect("first migration");
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO provider_health (provider_id, app_type, is_healthy, updated_at)
             VALUES ('p1', 'claude', 0, '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
    }
    db.migrate_from_json(&config).expect("second migration");
    let conn = db.conn.lock().unwrap();
    let health: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM provider_health WHERE provider_id = 'p1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(health, 1, "provider_health survives the re-migration");
}

#[test]
fn schema_dry_run_does_not_write_to_disk() {
    // Create minimal valid config for migration
    let mut apps = HashMap::new();
    apps.insert("claude".to_string(), ProviderManager::default());

    let config = MultiAppConfig {
        version: 2,
        apps,
        mcp: Default::default(),
        prompts: Default::default(),
        skills: Default::default(),
        common_config_snippets: Default::default(),
        claude_common_config_snippet: None,
    };

    // Dry-run should succeed without any file I/O errors
    let result = Database::migrate_from_json_dry_run(&config);
    assert!(
        result.is_ok(),
        "Dry-run should succeed with valid config: {result:?}"
    );
}

#[test]
fn dry_run_validates_schema_compatibility() {
    // Create config with actual provider data
    let mut providers = IndexMap::new();
    providers.insert(
        "test-provider".to_string(),
        Provider {
            id: "test-provider".to_string(),
            name: "Test Provider".to_string(),
            settings_config: json!({
                "anthropicApiKey": "sk-test-123",
            }),
            website_url: None,
            category: None,
            created_at: Some(1234567890),
            sort_index: None,
            notes: None,
            meta: None,
            icon: None,
            icon_color: None,
            in_failover_queue: false,
        },
    );

    let manager = ProviderManager {
        providers,
        current: "test-provider".to_string(),
    };

    let mut apps = HashMap::new();
    apps.insert("claude".to_string(), manager);

    let config = MultiAppConfig {
        version: 2,
        apps,
        mcp: Default::default(),
        prompts: Default::default(),
        skills: Default::default(),
        common_config_snippets: Default::default(),
        claude_common_config_snippet: None,
    };

    // Dry-run should validate the full migration path
    let result = Database::migrate_from_json_dry_run(&config);
    assert!(
        result.is_ok(),
        "Dry-run should succeed with provider data: {result:?}"
    );
}

/// DB-19: a user-edited price survives a seed-version bump; built-in rows are
/// refreshed; an up-to-date database is not written by seeding.
#[test]
fn user_edited_pricing_survives_seed_bumps() {
    let db = Database::memory().expect("create memory db");
    {
        let conn = db.conn.lock().unwrap();
        // What the pricing editor stores (services::model_pricing marks the
        // row `user`, see its own tests).
        conn.execute(
            "UPDATE model_pricing SET display_name = 'My GLM', input_cost_per_million = '7',
                 output_cost_per_million = '7', cache_read_cost_per_million = '0',
                 cache_creation_cost_per_million = '0', source = 'user'
             WHERE model_id = 'glm-5.1'",
            [],
        )
        .expect("user edit");
        // Simulate an older applied seed with a stale built-in row.
        conn.execute_batch(
            "UPDATE settings SET value = '0' WHERE key = 'model_pricing_seed_version';
             UPDATE model_pricing SET seed_version = 0, input_cost_per_million = '1.68'
             WHERE model_id = 'deepseek-v4-pro';",
        )
        .unwrap();
    }
    db.ensure_model_pricing_seeded().expect("seed");
    {
        let conn = db.conn.lock().unwrap();
        let glm: (String, String, String) = conn
            .query_row(
                "SELECT display_name, input_cost_per_million, source FROM model_pricing WHERE model_id = 'glm-5.1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(glm, ("My GLM".into(), "7".into(), "user".into()));
        let deepseek: String = conn
            .query_row(
                "SELECT input_cost_per_million FROM model_pricing WHERE model_id = 'deepseek-v4-pro'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(deepseek, "0.3");
    }

    // Up to date: seeding is a read-only no-op.
    let before: i64 = db
        .conn
        .lock()
        .unwrap()
        .query_row("SELECT total_changes()", [], |r| r.get(0))
        .unwrap();
    db.ensure_model_pricing_seeded().expect("seed again");
    let after: i64 = db
        .conn
        .lock()
        .unwrap()
        .query_row("SELECT total_changes()", [], |r| r.get(0))
        .unwrap();
    assert_eq!(before, after, "no writes when the seed is current");
}

#[test]
fn schema_model_pricing_is_seeded_on_init() {
    let db = Database::memory().expect("create memory db");

    let conn = db.conn.lock().expect("lock conn");

    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM model_pricing", [], |row| row.get(0))
        .expect("count pricing");

    assert!(
        count > 0,
        "模型定价数据应该在初始化时自动填充，实际数量: {}",
        count
    );

    // 验证包含 Claude 模型
    let claude_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM model_pricing WHERE model_id LIKE 'claude-%'",
            [],
            |row| row.get(0),
        )
        .expect("check claude");
    assert!(
        claude_count > 0,
        "应该包含 Claude 模型定价，实际数量: {}",
        claude_count
    );

    // 验证包含 GPT 模型
    let gpt_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM model_pricing WHERE model_id LIKE 'gpt-%'",
            [],
            |row| row.get(0),
        )
        .expect("check gpt");
    assert!(
        gpt_count > 0,
        "应该包含 GPT 模型定价，实际数量: {}",
        gpt_count
    );

    // 验证包含 Gemini 模型
    let gemini_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM model_pricing WHERE model_id LIKE 'gemini-%'",
            [],
            |row| row.get(0),
        )
        .expect("check gemini");
    assert!(
        gemini_count > 0,
        "应该包含 Gemini 模型定价，实际数量: {}",
        gemini_count
    );
}

/// DB-19: upgrading a v19 database (no `source` column) refreshes rows that
/// still hold a previous built-in price and keeps user-edited prices.
#[test]
fn model_pricing_seed_repairs_known_outdated_builtin_prices() {
    let db = Database::memory().expect("create memory db");

    {
        let conn = db.conn.lock().expect("lock conn");
        conn.execute(
            "UPDATE model_pricing
             SET input_cost_per_million = '1.68',
                 output_cost_per_million = '3.36',
                 cache_read_cost_per_million = '0.14',
                 cache_creation_cost_per_million = '0'
             WHERE model_id = 'deepseek-v4-pro'",
            [],
        )
        .expect("restore old DeepSeek price");
        conn.execute(
            "UPDATE model_pricing
             SET input_cost_per_million = '9',
                 output_cost_per_million = '9',
                 cache_read_cost_per_million = '9',
                 cache_creation_cost_per_million = '0'
             WHERE model_id = 'glm-5.1'",
            [],
        )
        .expect("set custom GLM price");
        // <v3.19 老库形态：cache_write 仍是最初 seed 的 0（07-12 条目才补成 6.25）
        conn.execute(
            "UPDATE model_pricing
             SET input_cost_per_million = '5',
                 output_cost_per_million = '30',
                 cache_read_cost_per_million = '0.50',
                 cache_creation_cost_per_million = '0'
             WHERE model_id = 'gpt-5.6-sol'",
            [],
        )
        .expect("restore pre-v3.19 GPT-5.6 Sol price");
        // 最早 seed 的 M2.5 价（bb7c83c2 时代）
        conn.execute(
            "UPDATE model_pricing
             SET input_cost_per_million = '0.12',
                 output_cost_per_million = '0.95',
                 cache_read_cost_per_million = '0.03',
                 cache_creation_cost_per_million = '0'
             WHERE model_id = 'minimax-m2.5'",
            [],
        )
        .expect("restore oldest MiniMax M2.5 price");
        // 2026-07-31 之前的 V4 Flash 形态（cache_read 尚未修正为 0.0028）
        conn.execute(
            "UPDATE model_pricing
             SET input_cost_per_million = '0.14',
                 output_cost_per_million = '0.28',
                 cache_read_cost_per_million = '0.028',
                 cache_creation_cost_per_million = '0'
             WHERE model_id = 'deepseek-v4-flash'",
            [],
        )
        .expect("restore oldest DeepSeek V4 Flash price");
        // Back to the v21 shape (an upstream or pre-v22 fork database): no
        // source/seed_version, no applied seed, v22 not in the ledger.
        conn.execute_batch(
            "ALTER TABLE model_pricing DROP COLUMN source;
             ALTER TABLE model_pricing DROP COLUMN seed_version;
             DELETE FROM settings WHERE key = 'model_pricing_seed_version';
             DELETE FROM schema_migrations WHERE name = 'model_pricing_source_and_seed_version';
             PRAGMA user_version = 21;",
        )
        .expect("downgrade to v21");
    }

    db.apply_schema_migrations().expect("migrate to current");
    db.ensure_model_pricing_seeded()
        .expect("ensure pricing seeded");

    let conn = db.conn.lock().expect("lock conn");
    let deepseek: (String, String, String) = conn
        .query_row(
            "SELECT input_cost_per_million, output_cost_per_million, cache_read_cost_per_million
             FROM model_pricing WHERE model_id = 'deepseek-v4-pro'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("query DeepSeek price");
    // 从远古价 1.68/3.36/0.14 出发要连跳三级才能到位：
    //   1.68/3.36/0.14 →(2026-07 条目)→ 0.435/0.87/0.003625
    //                  →(2026-08-16 峰谷调价条目)→ 1.32/3.96/0.044
    //                  →(2026-09-14 起 V4 Pro 路由到 V4.1 Flash)→ 0.3/1.2/0.006
    // 这同时锁住了 repair 条目的顺序：新条目必须排在旧条目之后，
    // 否则老库会停在中间价位，本断言即会失败。
    assert_eq!(
        deepseek,
        ("0.3".to_string(), "1.2".to_string(), "0.006".to_string())
    );

    let glm: (String, String, String) = conn
        .query_row(
            "SELECT input_cost_per_million, output_cost_per_million, cache_read_cost_per_million
             FROM model_pricing WHERE model_id = 'glm-5.1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("query GLM price");
    assert_eq!(glm, ("9".to_string(), "9".to_string(), "9".to_string()));

    // 2026-09-06 条目同样依赖顺序：
    //   gpt-5.6-sol  5/30/0.50/0 →(07-12 补 cache_write)→ 5/30/0.50/6.25 →(09-06 促销)→ 4/20/0.40/5
    //   minimax-m2.5 0.12/0.95/0.03/0 →(0.12→0.15 条目)→ 0.15/… →(09-06 官方价)→ 0.30/1.20/0.03/0.375
    let sol: (String, String, String, String) = conn
        .query_row(
            "SELECT input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
             FROM model_pricing WHERE model_id = 'gpt-5.6-sol'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("query GPT-5.6 Sol price");
    assert_eq!(
        sol,
        (
            "4".to_string(),
            "20".to_string(),
            "0.40".to_string(),
            "5".to_string()
        )
    );
    let m25: (String, String, String, String) = conn
        .query_row(
            "SELECT input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
             FROM model_pricing WHERE model_id = 'minimax-m2.5'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("query MiniMax M2.5 price");
    assert_eq!(
        m25,
        (
            "0.30".to_string(),
            "1.20".to_string(),
            "0.03".to_string(),
            "0.375".to_string()
        )
    );

    // 2026-09-11 条目是 DeepSeek V4 Flash 链条的第三级，从最老形态出发要连跳三级：
    //   0.14/0.28/0.028 →(2026-07 修 cache_read)→ 0.14/0.28/0.0028
    //                   →(2026-08-16 峰谷调价)→ 0.44/1.32/0.014
    //                   →(2026-09-11 V4.1 Flash 承接)→ 0.3/1.2/0.006
    // 任一条目被挪到前面，老库都会停在中间价位，本断言即失败。
    let flash: (String, String, String, String) = conn
        .query_row(
            "SELECT input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
             FROM model_pricing WHERE model_id = 'deepseek-v4-flash'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("query DeepSeek V4 Flash price");
    assert_eq!(
        flash,
        (
            "0.3".to_string(),
            "1.2".to_string(),
            "0.006".to_string(),
            "0".to_string()
        )
    );
}

#[test]
fn model_pricing_seed_covers_deepseek_v41_flash_aliases() {
    let db = Database::memory().expect("create memory db");
    let conn = db.conn.lock().expect("lock conn");

    // 官方定价页（2026-09-11）：deepseek-flash 是唯一推荐名，两个 legacy 名仍被接受
    // 但均由 V4.1-Flash 承接并按 Flash 价计费 → 四行同价（本表统一录高峰档）。
    // 查价前缀兜底是 LIKE '{id}-%'，只命中更长的行，任一行缺失都会静默按 0 计费。
    for model_id in [
        "deepseek-flash",
        "deepseek-v4-flash",
        "deepseek-v4-flash-0731",
        "deepseek-v4-flash-vision-exp",
    ] {
        let price: (String, String, String, String) = conn
            .query_row(
                "SELECT input_cost_per_million, output_cost_per_million,
                        cache_read_cost_per_million, cache_creation_cost_per_million
                 FROM model_pricing WHERE model_id = ?1",
                [model_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("query DeepSeek V4.1 Flash family price");
        assert_eq!(
            price,
            (
                "0.3".to_string(),
                "1.2".to_string(),
                "0.006".to_string(),
                "0".to_string()
            ),
            "{model_id}"
        );
    }
}

#[test]
fn model_pricing_seed_includes_claude_5_1_and_standard_sonnet_5_prices() {
    let db = Database::memory().expect("create memory db");
    let conn = db.conn.lock().expect("lock conn");

    for model_id in ["claude-fable-5-1", "claude-mythos-5-1"] {
        let price: (String, String, String, String) = conn
            .query_row(
                "SELECT input_cost_per_million, output_cost_per_million,
                        cache_read_cost_per_million, cache_creation_cost_per_million
                 FROM model_pricing WHERE model_id = ?1",
                [model_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("query Fable 5.1 family price");
        // 缓存读 0.025x = $0.25，不是 Fable 5 的 $1
        assert_eq!(
            price,
            (
                "10".to_string(),
                "50".to_string(),
                "0.25".to_string(),
                "12.50".to_string(),
            ),
            "{model_id}"
        );
    }

    let sonnet: (String, String, String, String) = conn
        .query_row(
            "SELECT input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
             FROM model_pricing WHERE model_id = 'claude-sonnet-5'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("query Sonnet 5 price");
    // $2/$10 介绍价已转为正式价（原定 2026-09-01 涨至 $3/$15 取消）
    assert_eq!(
        sonnet,
        (
            "2".to_string(),
            "10".to_string(),
            "0.20".to_string(),
            "2.50".to_string(),
        )
    );
}

#[test]
fn model_pricing_seed_includes_gpt_6_astra() {
    let db = Database::memory().expect("create memory db");
    let conn = db.conn.lock().expect("lock conn");

    let price: (String, String, String, String) = conn
        .query_row(
            "SELECT input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
             FROM model_pricing WHERE model_id = 'gpt-6-astra'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("query GPT-6 Astra price");

    assert_eq!(
        price,
        (
            "10".to_string(),
            "50".to_string(),
            "1".to_string(),
            "12.5".to_string(),
        )
    );
}

#[test]
fn model_pricing_seed_includes_glm_5_3_flash() {
    let db = Database::memory().expect("create memory db");
    let conn = db.conn.lock().expect("lock conn");

    let price: (String, String, String, String) = conn
        .query_row(
            "SELECT input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
             FROM model_pricing WHERE model_id = 'glm-5.3-flash'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("query GLM-5.3-Flash price");

    assert_eq!(
        price,
        (
            "0.15".to_string(),
            "0.50".to_string(),
            "0.03".to_string(),
            "0".to_string(),
        )
    );
}

#[test]
fn model_pricing_seed_includes_gemini_3_8_flash() {
    let db = Database::memory().expect("create memory db");
    let conn = db.conn.lock().expect("lock conn");

    let price: (String, String, String, String) = conn
        .query_row(
            "SELECT input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
             FROM model_pricing WHERE model_id = 'gemini-3.8-flash'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("query Gemini 3.8 Flash price");

    assert_eq!(
        price,
        (
            "0.75".to_string(),
            "3.75".to_string(),
            "0.075".to_string(),
            "0".to_string(),
        )
    );
}

#[test]
fn model_pricing_seed_repairs_sonnet_5_list_price_but_keeps_custom_price() {
    let db = Database::memory().expect("create memory db");

    {
        let conn = db.conn.lock().expect("lock conn");
        // 旧 seed 按 list 价录入的行 → 应被修正
        conn.execute(
            "UPDATE model_pricing
             SET input_cost_per_million = '3',
                 output_cost_per_million = '15',
                 cache_read_cost_per_million = '0.30',
                 cache_creation_cost_per_million = '3.75'
             WHERE model_id = 'claude-sonnet-5'",
            [],
        )
        .expect("restore old Sonnet 5 list price");
        // A database from before pricing-as-data (DB-19): classification
        // happens in the v22 migration.
        conn.execute_batch(
            "ALTER TABLE model_pricing DROP COLUMN source;
             ALTER TABLE model_pricing DROP COLUMN seed_version;
             DELETE FROM settings WHERE key = 'model_pricing_seed_version';
             DELETE FROM schema_migrations WHERE name = 'model_pricing_source_and_seed_version';
             PRAGMA user_version = 21;",
        )
        .expect("downgrade to v21");
    }

    db.apply_schema_migrations().expect("migrate to current");
    db.ensure_model_pricing_seeded()
        .expect("ensure pricing seeded");

    {
        let conn = db.conn.lock().expect("lock conn");
        let sonnet: (String, String, String, String) = conn
            .query_row(
                "SELECT input_cost_per_million, output_cost_per_million,
                        cache_read_cost_per_million, cache_creation_cost_per_million
                 FROM model_pricing WHERE model_id = 'claude-sonnet-5'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("query repaired Sonnet 5 price");
        assert_eq!(
            sonnet,
            (
                "2".to_string(),
                "10".to_string(),
                "0.20".to_string(),
                "2.50".to_string(),
            )
        );

        // 用户手改过的价（定价编辑器写入 source = 'user'）在内置价表升级时不动
        conn.execute(
            "UPDATE model_pricing
             SET input_cost_per_million = '9',
                 output_cost_per_million = '9',
                 cache_read_cost_per_million = '9',
                 cache_creation_cost_per_million = '9',
                 source = 'user'
             WHERE model_id = 'claude-sonnet-5'",
            [],
        )
        .expect("set custom Sonnet 5 price");
        conn.execute_batch(
            "UPDATE settings SET value = '0' WHERE key = 'model_pricing_seed_version';
             UPDATE model_pricing SET seed_version = 0;",
        )
        .expect("simulate a seedVersion bump");
    }

    db.ensure_model_pricing_seeded()
        .expect("ensure pricing seeded again");

    let conn = db.conn.lock().expect("lock conn");
    let custom: (String, String, String, String) = conn
        .query_row(
            "SELECT input_cost_per_million, output_cost_per_million,
                    cache_read_cost_per_million, cache_creation_cost_per_million
             FROM model_pricing WHERE model_id = 'claude-sonnet-5'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("query custom Sonnet 5 price");
    assert_eq!(
        custom,
        (
            "9".to_string(),
            "9".to_string(),
            "9".to_string(),
            "9".to_string(),
        )
    );
}

#[test]
fn ensure_incremental_auto_vacuum_rebuilds_existing_file_db() {
    let temp = NamedTempFile::new().expect("create temp db file");
    let path = temp.path().to_path_buf();

    let conn = Connection::open(&path).expect("open temp db");
    conn.execute("PRAGMA auto_vacuum = NONE;", [])
        .expect("set none auto_vacuum");
    Database::create_tables_on_conn(&conn).expect("create tables");

    assert_eq!(
        Database::get_auto_vacuum_mode(&conn).expect("auto_vacuum before rebuild"),
        0,
        "existing file db should start with NONE auto_vacuum"
    );

    let rebuilt =
        Database::ensure_incremental_auto_vacuum_on_conn(&conn).expect("enable incremental mode");
    assert!(rebuilt, "existing db should require rebuild via VACUUM");
    drop(conn);

    let reopened = Connection::open(&path).expect("reopen temp db");
    assert_eq!(
        Database::get_auto_vacuum_mode(&reopened).expect("auto_vacuum after rebuild"),
        2,
        "file db should persist INCREMENTAL auto_vacuum after VACUUM rebuild"
    );
}

// ─── Backup restore / rotation (TEST-34, TEST-35, DB-10) ──────────────────

mod backup_restore {
    use super::super::backup::BackupKind;
    use super::*;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    /// A private config dir with an in-memory live database. Uses the explicit
    /// `*_in` backup APIs so tests never touch process-global env or settings.
    struct TestHome {
        dir: tempfile::TempDir,
        retain: usize,
        db: Database,
    }

    impl TestHome {
        fn new(retain: usize) -> Self {
            let dir = tempfile::tempdir().expect("temp config dir");
            // backup_database_file_in only runs when the live DB file exists.
            std::fs::write(dir.path().join("cc-switch.db"), b"").expect("touch db");
            Self {
                dir,
                retain,
                db: Database::memory().expect("memory db"),
            }
        }

        fn backups_dir(&self) -> PathBuf {
            self.dir.path().join("backups")
        }

        fn backup(&self, kind: BackupKind) -> PathBuf {
            self.db
                .backup_database_file_in(self.dir.path(), self.retain, kind, None)
                .expect("backup")
                .expect("backup path")
        }

        fn restore(&self, filename: &str) -> Result<String, AppError> {
            self.db
                .restore_from_backup_in(self.dir.path(), self.retain, filename)
        }
    }

    fn insert_provider(db: &Database, id: &str) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
             VALUES (?1, 'claude', ?1, '{}', '{}')",
            [id],
        )
        .expect("insert provider");
    }

    fn provider_ids(db: &Database) -> Vec<String> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT id FROM providers ORDER BY id")
            .expect("prepare");
        let ids = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .expect("query")
            .collect::<Result<Vec<_>, _>>()
            .expect("rows");
        ids
    }

    fn set_mtime(path: &Path, secs_ago: u64) {
        let file = std::fs::File::options()
            .write(true)
            .open(path)
            .expect("open backup");
        file.set_modified(SystemTime::now() - Duration::from_secs(secs_ago))
            .expect("set mtime");
    }

    fn file_name(path: &Path) -> String {
        path.file_name().unwrap().to_string_lossy().into_owned()
    }

    fn backup_names(home: &TestHome) -> Vec<String> {
        let mut names = std::fs::read_dir(home.backups_dir())
            .expect("read backups")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".db"))
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    #[test]
    fn restoring_oldest_backup_at_retention_limit_restores_its_data() {
        let home = TestHome::new(2);
        let db = &home.db;

        insert_provider(db, "p-old");
        let oldest = home.backup(BackupKind::Safety);
        set_mtime(&oldest, 3600);

        insert_provider(db, "p-new");
        let newer = home.backup(BackupKind::Safety);
        set_mtime(&newer, 1800);
        insert_provider(db, "p-live");

        // The safety backup taken by the restore pushes the safety pool over the
        // retention limit; the oldest file is the one being restored.
        home.restore(&file_name(&oldest)).expect("restore oldest");

        assert_eq!(provider_ids(db), vec!["p-old".to_string()]);
        assert!(
            oldest.exists(),
            "the restored backup must not be rotated away"
        );
        assert_eq!(
            backup_names(&home).len(),
            2,
            "rotation still enforces the retention limit"
        );
    }

    #[test]
    fn restoring_a_missing_backup_errors_and_creates_nothing() {
        let home = TestHome::new(10);
        let db = &home.db;
        insert_provider(db, "p-live");
        std::fs::create_dir_all(home.backups_dir()).unwrap();

        let err = home
            .restore("db_backup_20200101_000000.db")
            .expect_err("missing backup must fail");
        assert!(err.to_string().contains("not found"), "{err}");
        assert!(!home
            .backups_dir()
            .join("db_backup_20200101_000000.db")
            .exists());
        assert_eq!(provider_ids(db), vec!["p-live".to_string()]);
    }

    #[test]
    fn restoring_a_future_version_backup_leaves_live_db_unchanged() {
        let home = TestHome::new(10);
        let db = &home.db;
        insert_provider(db, "p-backup");
        let backup = home.backup(BackupKind::Manual);
        {
            let conn = Connection::open(&backup).unwrap();
            Database::set_user_version(&conn, SCHEMA_VERSION + 1).unwrap();
        }
        insert_provider(db, "p-live");
        let before = backup_names(&home);
        let version_before = Database::get_user_version(&db.conn.lock().unwrap()).unwrap();

        let err = home
            .restore(&file_name(&backup))
            .expect_err("future version must be rejected");
        assert!(err.to_string().contains("newer"), "{err}");

        assert_eq!(
            provider_ids(db),
            vec!["p-backup".to_string(), "p-live".to_string()]
        );
        let conn = db.conn.lock().unwrap();
        assert_eq!(Database::get_user_version(&conn).unwrap(), version_before);
        drop(conn);
        assert_eq!(backup_names(&home), before, "no safety backup on rejection");
    }

    #[test]
    fn restoring_a_garbage_file_leaves_live_db_unchanged() {
        let home = TestHome::new(10);
        let db = &home.db;
        insert_provider(db, "p-live");
        std::fs::create_dir_all(home.backups_dir()).unwrap();
        std::fs::write(
            home.backups_dir().join("garbage.db"),
            b"this is definitely not an sqlite database file, just some bytes",
        )
        .unwrap();

        home.restore("garbage.db")
            .expect_err("garbage must be rejected");
        assert_eq!(provider_ids(db), vec!["p-live".to_string()]);
    }

    #[test]
    fn restoring_a_non_cc_switch_database_is_rejected() {
        let home = TestHome::new(10);
        let db = &home.db;
        insert_provider(db, "p-live");
        std::fs::create_dir_all(home.backups_dir()).unwrap();
        {
            let conn = Connection::open(home.backups_dir().join("other.db")).unwrap();
            conn.execute("CREATE TABLE notes (x TEXT)", []).unwrap();
        }

        home.restore("other.db")
            .expect_err("foreign database must be rejected");
        assert_eq!(provider_ids(db), vec!["p-live".to_string()]);
    }

    #[test]
    fn restore_keeps_device_takeover_state_and_live_backups() {
        let home = TestHome::new(10);
        let db = &home.db;
        insert_provider(db, "p-backup");
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "UPDATE proxy_config SET enabled = 1, listen_port = 16000, max_retries = 7
                 WHERE app_type = 'claude'",
                [],
            )
            .unwrap();
        }
        db.set_setting("proxy_access_token", "token-in-backup")
            .unwrap();
        let backup = home.backup(BackupKind::Manual);
        db.set_setting("proxy_access_token", "live-token").unwrap();

        // Live state on this device after the backup was taken.
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "UPDATE proxy_config SET enabled = 0, listen_port = 15721, max_retries = 3
                 WHERE app_type = 'claude'",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
                 VALUES ('codex', 'live-original', '2026-01-01')",
                [],
            )
            .unwrap();
        }

        home.restore(&file_name(&backup)).expect("restore");

        let conn = db.conn.lock().unwrap();
        let (enabled, port, retries): (i64, i64, i64) = conn
            .query_row(
                "SELECT enabled, listen_port, max_retries FROM proxy_config WHERE app_type = 'claude'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(enabled, 0, "takeover flag comes from this device");
        assert_eq!(port, 15721, "listen port comes from this device");
        assert_eq!(retries, 7, "shared proxy preferences come from the backup");
        let live_backup: String = conn
            .query_row(
                "SELECT original_config FROM proxy_live_backup WHERE app_type = 'codex'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(live_backup, "live-original");
        drop(conn);
        assert_eq!(
            db.get_setting("proxy_access_token").unwrap().as_deref(),
            Some("live-token"),
            "the proxy access token is device-local and survives a restore"
        );
    }

    fn insert_usage_rows(db: &Database, request_id: &str) {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
             VALUES (?1, 'p-backup', 'claude', 'm', 1, 1, '0.01', 1, 200, 1000)",
            [request_id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, request_count,
                success_count, input_tokens, output_tokens, cache_read_tokens,
                cache_creation_tokens, total_cost_usd, avg_latency_ms)
             VALUES ('2026-03-01', 'claude', 'p-backup', 'm', 1, 1, 1, 1, 0, 0, '0.01', 1)",
            [],
        )
        .unwrap();
    }

    fn count(db: &Database, sql: &str) -> i64 {
        let conn = db.conn.lock().unwrap();
        conn.query_row(sql, [], |row| row.get(0)).unwrap()
    }

    #[test]
    fn restore_keeps_usage_recorded_after_the_backup_by_default() {
        let home = TestHome::new(10);
        let db = &home.db;
        insert_provider(db, "p-backup");
        let backup = home.backup(BackupKind::Manual);
        insert_usage_rows(db, "req-after-backup");

        home.restore(&file_name(&backup)).expect("restore");
        assert_eq!(
            count(
                db,
                "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id = 'req-after-backup'"
            ),
            1,
            "logs recorded after the backup survive the restore (DB-42)"
        );
        assert_eq!(count(db, "SELECT COUNT(*) FROM usage_daily_rollups"), 1);
    }

    #[test]
    fn restore_without_usage_preservation_takes_the_backups_usage() {
        let home = TestHome::new(10);
        let db = &home.db;
        insert_provider(db, "p-backup");
        let backup = home.backup(BackupKind::Manual);
        insert_usage_rows(db, "req-after-backup");

        db.restore_from_backup_in_with(home.dir.path(), home.retain, &file_name(&backup), false)
            .expect("restore");
        assert_eq!(count(db, "SELECT COUNT(*) FROM proxy_request_logs"), 0);
        assert_eq!(count(db, "SELECT COUNT(*) FROM usage_daily_rollups"), 0);
    }

    #[test]
    fn backup_files_are_written_in_rollback_journal_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let live = Database::open_file(&dir.path().join("cc-switch.db")).expect("open file db");
        insert_provider(&live, "p1");
        let path = live
            .backup_database_file_in(dir.path(), 5, BackupKind::Manual, None)
            .expect("backup")
            .expect("backup path");
        let conn = rusqlite::Connection::open(&path).expect("open backup");
        let mode: String = conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(mode.to_ascii_lowercase(), "delete");
    }

    #[test]
    fn rotation_never_deletes_manual_named_or_other_kinds() {
        let home = TestHome::new(3);
        let db = &home.db;
        insert_provider(db, "p1");

        let manual = home.backup(BackupKind::Manual);
        let pre = home.backup(BackupKind::PreMigration);
        let safety = home.backup(BackupKind::Safety);
        let to_rename = home.backup(BackupKind::Auto);
        let renamed = "before-big-change.db".to_string();
        std::fs::rename(&to_rename, home.backups_dir().join(&renamed)).expect("rename");
        for path in [&manual, &pre, &safety] {
            set_mtime(path, 7200);
        }
        set_mtime(&home.backups_dir().join(&renamed), 7200);

        for _ in 0..20 {
            home.backup(BackupKind::Auto);
        }

        let names = backup_names(&home);
        for kept in [
            file_name(&manual),
            file_name(&pre),
            file_name(&safety),
            renamed.clone(),
        ] {
            assert!(
                names.contains(&kept),
                "{kept} must survive rotation: {names:?}"
            );
        }
        let auto_count = names
            .iter()
            .filter(|n| BackupKind::from_filename(n) == Some(BackupKind::Auto))
            .count();
        assert_eq!(
            auto_count, 3,
            "auto backups are rotated to the retain count"
        );
    }

    #[test]
    fn sql_import_accepts_export_from_v3_8_schema() {
        // SEC-30: the import authorizer must still accept exports made by
        // older app versions (legacy schema, legacy tables).
        let legacy = Connection::open_in_memory().expect("open memory db");
        legacy
            .execute_batch(V3_8_SCHEMA_V1_SQL)
            .expect("seed v3.8 schema v1");
        Database::set_user_version(&legacy, 1).expect("set user_version=1");
        legacy
            .execute(
                "INSERT INTO providers (id, app_type, name, settings_config, meta, is_current)
                 VALUES ('legacy-p', 'claude', 'Legacy', '{}', '{}', 1)",
                [],
            )
            .expect("seed provider");
        let sql = Database::dump_sql(&legacy, &[]).expect("dump legacy");

        let target = Database::memory().expect("memory db");
        target
            .import_sql_string(&sql)
            .expect("import legacy export");
        assert_eq!(provider_ids(&target), vec!["legacy-p".to_string()]);
    }

    #[test]
    fn backup_kind_is_parsed_from_filename() {
        assert_eq!(
            BackupKind::from_filename("db_backup_20260101_120000.db"),
            Some(BackupKind::Auto)
        );
        assert_eq!(
            BackupKind::from_filename("db_backup_20260101_120000_3.db"),
            Some(BackupKind::Auto)
        );
        assert_eq!(
            BackupKind::from_filename("db_manual_20260101_120000.db"),
            Some(BackupKind::Manual)
        );
        assert_eq!(
            BackupKind::from_filename("db_safety_20260101_120000.db"),
            Some(BackupKind::Safety)
        );
        assert_eq!(
            BackupKind::from_filename("db_premigration_20260101_120000_1.db"),
            Some(BackupKind::PreMigration)
        );
        assert_eq!(BackupKind::from_filename("db_backup_mine.db"), None);
        assert_eq!(
            BackupKind::from_filename("db_backup_20260101_120000_.db"),
            None
        );
        assert_eq!(BackupKind::from_filename("before-big-change.db"), None);
    }
}

// ─── Fresh schema vs. migrated historical schemas (DB-07 / DB-08) ───────────

use std::collections::BTreeMap;

fn normalize_sql(sql: &str) -> String {
    let collapsed = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .replace("( ", "(")
        .replace(" )", ")")
        .replace(" ,", ",")
}

fn query_strings(conn: &Connection, sql: &str) -> Vec<Vec<String>> {
    let mut stmt = conn.prepare(sql).expect("prepare schema query");
    let width = stmt.column_count();
    stmt.query_map([], |row| {
        (0..width)
            .map(|i| {
                let value: rusqlite::types::Value = row.get(i)?;
                Ok(match value {
                    rusqlite::types::Value::Null => "NULL".to_string(),
                    rusqlite::types::Value::Integer(v) => v.to_string(),
                    rusqlite::types::Value::Real(v) => v.to_string(),
                    rusqlite::types::Value::Text(v) => v,
                    rusqlite::types::Value::Blob(_) => "<blob>".to_string(),
                })
            })
            .collect::<Result<Vec<_>, _>>()
    })
    .expect("run schema query")
    .collect::<Result<Vec<_>, _>>()
    .expect("read schema rows")
}

/// Structural snapshot of a database schema: every table's columns (name, declared type,
/// NOT NULL, default, primary-key position) and foreign keys, every index (explicit ones
/// by normalized SQL, automatic ones by table/columns/uniqueness) and every trigger.
/// Column order is ignored: `ALTER TABLE ADD COLUMN` always appends, so a migrated table
/// legitimately lists its columns in a different order than a freshly created one.
fn schema_snapshot(conn: &Connection) -> BTreeMap<String, String> {
    let mut snapshot = BTreeMap::new();
    let objects = query_strings(
        conn,
        "SELECT type, name, tbl_name, COALESCE(sql, '') FROM sqlite_master
         WHERE name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY type, name",
    );
    for object in objects {
        let (kind, name, table, sql) = (&object[0], &object[1], &object[2], &object[3]);
        match kind.as_str() {
            "table" => {
                let mut columns = query_strings(
                    conn,
                    &format!(
                        "SELECT name, upper(type), \"notnull\", dflt_value, pk
                         FROM pragma_table_info('{name}')"
                    ),
                )
                .into_iter()
                .map(|c| c.join("|"))
                .collect::<Vec<_>>();
                columns.sort();
                let mut fks = query_strings(
                    conn,
                    &format!(
                        "SELECT \"table\", \"from\", \"to\", on_update, on_delete
                         FROM pragma_foreign_key_list('{name}')"
                    ),
                )
                .into_iter()
                .map(|c| c.join("|"))
                .collect::<Vec<_>>();
                fks.sort();
                snapshot.insert(
                    format!("table {name}"),
                    format!("columns: {columns:?}; foreign keys: {fks:?}"),
                );
                for index in query_strings(
                    conn,
                    &format!(
                        "SELECT name, \"unique\", origin FROM pragma_index_list('{name}')
                         WHERE origin != 'c'"
                    ),
                ) {
                    let cols = query_strings(
                        conn,
                        &format!("SELECT name FROM pragma_index_info('{}')", index[0]),
                    )
                    .into_iter()
                    .map(|c| c.join(""))
                    .collect::<Vec<_>>();
                    snapshot.insert(
                        format!("auto-index {name}({})", cols.join(",")),
                        format!("unique={} origin={}", index[1], index[2]),
                    );
                }
            }
            "index" if !sql.is_empty() => {
                snapshot.insert(format!("index {name} on {table}"), normalize_sql(sql));
            }
            "index" => {}
            other => {
                snapshot.insert(format!("{other} {name} on {table}"), normalize_sql(sql));
            }
        }
    }
    snapshot
}

fn assert_same_schema(
    expected: &BTreeMap<String, String>,
    actual: &BTreeMap<String, String>,
    label: &str,
) {
    let mut diffs = Vec::new();
    for (key, value) in expected {
        match actual.get(key) {
            None => diffs.push(format!("missing {key}: {value}")),
            Some(other) if other != value => diffs.push(format!(
                "differs {key}:\n  fresh:    {value}\n  migrated: {other}"
            )),
            _ => {}
        }
    }
    for (key, value) in actual {
        if !expected.contains_key(key) {
            diffs.push(format!("unexpected {key}: {value}"));
        }
    }
    assert!(
        diffs.is_empty(),
        "{label}: migrated schema differs from fresh schema:\n{}",
        diffs.join("\n")
    );
}

fn fresh_schema() -> BTreeMap<String, String> {
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&conn).expect("create fresh schema");
    schema_snapshot(&conn)
}

/// Startup order: create_tables (a no-op for existing databases apart from the app's
/// triggers), then the migration chain.
fn upgrade_like_startup(conn: &Connection) {
    Database::create_tables_on_conn(conn).expect("create tables");
    Database::apply_schema_migrations_on_conn(conn).expect("apply migrations");
    assert_eq!(
        Database::get_user_version(conn).expect("user_version"),
        SCHEMA_VERSION
    );
}

fn ledger_sources(conn: &Connection) -> Vec<(i64, String)> {
    query_strings(
        conn,
        "SELECT version, source FROM schema_migrations ORDER BY version",
    )
    .into_iter()
    .map(|r| (r[0].parse().expect("version"), r[1].clone()))
    .collect()
}

fn assert_ledger(conn: &Connection, migrated_from: i64) {
    let expected: Vec<(i64, String)> = (1..=SCHEMA_VERSION as i64)
        .map(|v| {
            let source = if v <= migrated_from {
                "backfilled"
            } else {
                "migrated"
            };
            (v, source.to_string())
        })
        .collect();
    assert_eq!(ledger_sources(conn), expected);
    for (version, name, checksum) in Database::read_migration_ledger(conn).expect("ledger") {
        let registered = schema::MIGRATIONS
            .iter()
            .find(|m| m.version == version)
            .expect("registered");
        assert_eq!(
            (name.as_str(), checksum.as_str()),
            (registered.name, registered.checksum)
        );
    }
}

fn drop_columns(conn: &Connection, table: &str, columns: &[&str]) {
    for column in columns {
        conn.execute(&format!("ALTER TABLE {table} DROP COLUMN {column}"), [])
            .unwrap_or_else(|e| panic!("drop {table}.{column}: {e}"));
    }
}

/// Undo the schema effect of migration `version` on a database that is at `version`,
/// reproducing the shape a database had when it was last opened by an app at
/// `version - 1` (tables that were only ever created by the old every-start
/// `create_tables` stay in place, as they did in real installations).
fn undo_migration(conn: &Connection, version: i32) {
    match version {
        31 => {
            // Data only (CCS-079): stripped mcpServers are not restored.
            conn.execute(
                "DELETE FROM schema_migrations WHERE name = 'gemini_provider_mcp_servers_stripped'",
                [],
            )
            .expect("undo v31 ledger row");
        }
        30 => {
            // Data only (CCS-084): nothing to drop, the row stamps stay reset.
            conn.execute(
                "DELETE FROM schema_migrations WHERE name = 'sync_row_upgrade_stamps_reset'",
                [],
            )
            .expect("undo v30 ledger row");
        }
        29 => {
            drop_columns(conn, "skills", &["enabled_openclaw"]);
            conn.execute(
                "DELETE FROM schema_migrations WHERE name = 'openclaw_skills'",
                [],
            )
            .expect("undo v29 ledger row");
        }
        28 => {
            conn.execute_batch(
                "DROP INDEX idx_request_logs_zero_cost_nanos;
                 DROP TRIGGER trg_proxy_request_logs_cost_nanos_insert;
                 DROP TRIGGER trg_proxy_request_logs_cost_nanos_update;
                 DROP TRIGGER trg_usage_daily_rollups_cost_nanos_insert;
                 DROP TRIGGER trg_usage_daily_rollups_cost_nanos_update;
                 ALTER TABLE proxy_request_logs DROP COLUMN total_cost_nanos;
                 ALTER TABLE usage_daily_rollups DROP COLUMN total_cost_nanos;
                 CREATE INDEX idx_request_logs_zero_cost ON proxy_request_logs(created_at)
                     WHERE CAST(total_cost_usd AS REAL) <= 0;
                 DELETE FROM schema_migrations WHERE name = 'integer_cost_nanos';",
            )
            .expect("undo v28");
        }
        27 => {
            drop_columns(conn, "model_pricing", &["currency"]);
            conn.execute(
                "DELETE FROM schema_migrations WHERE name = 'model_pricing_currency'",
                [],
            )
            .expect("undo v27 ledger row");
        }
        26 => {
            drop_columns(conn, "model_pricing", &["input_modalities"]);
            conn.execute(
                "DELETE FROM schema_migrations WHERE name = 'model_pricing_input_modalities'",
                [],
            )
            .expect("undo v26 ledger row");
        }
        25 => conn
            .execute_batch(
                "CREATE INDEX idx_request_logs_status ON proxy_request_logs(status_code);
                 DELETE FROM schema_migrations WHERE name = 'drop_unused_request_log_status_index';",
            )
            .expect("undo v25"),
        24 => {
            for table in ["providers", "mcp_servers", "prompts", "skills", "profiles"] {
                for kind in ["insert", "update", "delete"] {
                    conn.execute(&format!("DROP TRIGGER trg_sync_{table}_{kind}"), [])
                        .expect("undo v24 trigger");
                }
                drop_columns(conn, table, &["sync_rev", "sync_updated_at"]);
            }
            conn.execute_batch(
                "DROP TABLE sync_tombstones;
                 DELETE FROM schema_migrations WHERE name = 'sync_row_versions_and_tombstones';",
            )
            .expect("undo v24");
        }
        23 => {
            let sql: String = conn
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE name = 'proxy_config'",
                    [],
                    |row| row.get(0),
                )
                .expect("proxy_config sql");
            let old = sql.replacen("proxy_config", "proxy_config_v22", 1).replace(
                "app_type TEXT PRIMARY KEY NOT NULL,",
                "app_type TEXT PRIMARY KEY CHECK (app_type IN ('claude','codex','gemini','grokbuild')),",
            );
            assert_ne!(old, sql);
            conn.execute_batch(&format!(
                "{old};
                 INSERT INTO proxy_config_v22 SELECT * FROM proxy_config;
                 DROP TABLE proxy_config;
                 ALTER TABLE proxy_config_v22 RENAME TO proxy_config;
                 DELETE FROM schema_migrations WHERE name = 'proxy_config_drop_app_type_check';"
            ))
            .expect("undo v23");
        }
        22 => {
            drop_columns(conn, "model_pricing", &["source", "seed_version"]);
            conn.execute(
                "DELETE FROM schema_migrations WHERE name = 'model_pricing_source_and_seed_version'",
                [],
            )
            .expect("undo v22 ledger row");
        }
        21 => conn
            .execute_batch(
                "DROP INDEX idx_provider_endpoints_unique;
                 DELETE FROM schema_migrations WHERE name = 'provider_endpoints_unique';",
            )
            .expect("undo v21"),
        20 => conn
            .execute_batch("DROP TABLE schema_migrations;")
            .expect("undo v20"),
        19 => {
            conn.execute_batch(
                "DROP TRIGGER trg_request_logs_dedup_session_insert;
                 DROP TRIGGER trg_request_logs_dedup_proxy_insert;
                 DROP INDEX idx_request_logs_provider_created_at;
                 DROP INDEX idx_request_logs_zero_cost;",
            )
            .expect("undo v19 objects");
            drop_columns(conn, "proxy_request_logs", &["dedup_hidden"]);
            conn.execute_batch(
                "CREATE INDEX idx_request_logs_provider ON proxy_request_logs(provider_id, app_type);
                 CREATE INDEX idx_request_logs_model ON proxy_request_logs(model);",
            )
            .expect("undo v19 indexes");
        }
        18 => drop_columns(
            conn,
            "session_log_sync",
            &["last_byte_offset", "last_tail_fingerprint"],
        ),
        17 => conn
            .execute_batch("DROP TABLE session_usage_dedup;")
            .expect("undo v17"),
        // v16 resets Codex session usage: data only, no schema effect.
        16 => {}
        15 => {
            drop_columns(conn, "mcp_servers", &["enabled_grokbuild"]);
            drop_columns(conn, "skills", &["enabled_grokbuild"]);
        }
        14 => {
            let sql: String = conn
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE name = 'proxy_config'",
                    [],
                    |row| row.get(0),
                )
                .expect("proxy_config sql");
            let old = sql
                .replacen("proxy_config", "proxy_config_v13", 1)
                .replace(",'grokbuild'", "");
            assert_ne!(old, sql);
            conn.execute_batch(&format!(
                "{old};
                 INSERT INTO proxy_config_v13 SELECT * FROM proxy_config WHERE app_type != 'grokbuild';
                 DROP TABLE proxy_config;
                 ALTER TABLE proxy_config_v13 RENAME TO proxy_config;"
            ))
            .expect("undo v14");
        }
        13 => {
            drop_columns(conn, "proxy_request_logs", &["input_token_semantics"]);
            drop_columns(conn, "usage_daily_rollups", &["input_token_semantics"]);
        }
        12 => conn
            .execute_batch("DROP TABLE profiles;")
            .expect("undo v12"),
        11 => {
            drop_columns(conn, "proxy_request_logs", &["pricing_model"]);
            conn.execute_batch(
                "CREATE TABLE usage_daily_rollups_v10 (
                    date TEXT NOT NULL,
                    app_type TEXT NOT NULL,
                    provider_id TEXT NOT NULL,
                    model TEXT NOT NULL,
                    request_count INTEGER NOT NULL DEFAULT 0,
                    success_count INTEGER NOT NULL DEFAULT 0,
                    input_tokens INTEGER NOT NULL DEFAULT 0,
                    output_tokens INTEGER NOT NULL DEFAULT 0,
                    cache_read_tokens INTEGER NOT NULL DEFAULT 0,
                    cache_creation_tokens INTEGER NOT NULL DEFAULT 0,
                    total_cost_usd TEXT NOT NULL DEFAULT '0',
                    avg_latency_ms INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (date, app_type, provider_id, model)
                );
                INSERT INTO usage_daily_rollups_v10
                    SELECT date, app_type, provider_id, model, request_count, success_count,
                           input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                           total_cost_usd, avg_latency_ms
                    FROM usage_daily_rollups;
                DROP TABLE usage_daily_rollups;
                ALTER TABLE usage_daily_rollups_v10 RENAME TO usage_daily_rollups;",
            )
            .expect("undo v11");
        }
        10 => {
            drop_columns(conn, "mcp_servers", &["enabled_hermes"]);
            drop_columns(conn, "skills", &["enabled_hermes"]);
        }
        9 => {}
        8 => {
            conn.execute_batch(
                "DROP INDEX idx_request_logs_dedup_lookup_expr;
                 DROP INDEX idx_request_logs_app_created_at;
                 DROP TABLE session_log_sync;",
            )
            .expect("undo v8");
            drop_columns(conn, "proxy_request_logs", &["data_source"]);
        }
        7 => drop_columns(conn, "skills", &["content_hash", "updated_at"]),
        6 => conn
            .execute_batch("DROP TABLE usage_daily_rollups;")
            .expect("undo v6"),
        5 => {
            drop_columns(
                conn,
                "proxy_config",
                &["default_cost_multiplier", "pricing_model_source"],
            );
            drop_columns(conn, "proxy_request_logs", &["request_model"]);
        }
        4 => {
            drop_columns(conn, "mcp_servers", &["enabled_opencode"]);
            drop_columns(conn, "skills", &["enabled_opencode"]);
        }
        3 => conn
            .execute_batch(
                "DROP TABLE skills;
                 CREATE TABLE skills (
                     directory TEXT NOT NULL,
                     app_type TEXT NOT NULL,
                     installed BOOLEAN NOT NULL DEFAULT 0,
                     installed_at INTEGER NOT NULL DEFAULT 0,
                     PRIMARY KEY (directory, app_type)
                 );
                 INSERT INTO skills (directory, app_type, installed, installed_at)
                 VALUES ('demo-skill', 'claude', 1, 1700000000);",
            )
            .expect("undo v3"),
        other => panic!("no synthetic shape for undoing v{other}"),
    }
}

/// A database shaped like one last opened by an app at schema `version` (2..=19), with
/// a little data in it.
fn database_at_version(version: i32) -> Connection {
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&conn).expect("create fresh schema");
    conn.execute_batch(
        "INSERT INTO providers (id, app_type, name, settings_config, meta, is_current)
             VALUES ('p1', 'claude', 'Provider', '{}', '{}', 1);
         INSERT INTO mcp_servers (id, name, server_config, enabled_claude)
             VALUES ('m1', 'MCP', '{}', 1);
         INSERT INTO proxy_request_logs
             (request_id, provider_id, app_type, model, input_tokens, output_tokens,
              latency_ms, status_code, created_at)
             VALUES ('r1', 'p1', 'claude', 'claude-sonnet-4', 10, 20, 100, 200, 1700000000);
         UPDATE proxy_config SET max_retries = 9 WHERE app_type = 'codex';",
    )
    .expect("seed data");
    for undo in ((version + 1)..=SCHEMA_VERSION).rev() {
        undo_migration(&conn, undo);
    }
    Database::set_user_version(&conn, version).expect("set user_version");
    conn
}

#[test]
fn fresh_database_is_created_at_current_version_with_baseline_ledger() {
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&conn).expect("create fresh schema");
    assert_eq!(
        Database::get_user_version(&conn).expect("user_version"),
        SCHEMA_VERSION
    );
    let ledger = ledger_sources(&conn);
    assert_eq!(ledger.len(), SCHEMA_VERSION as usize);
    // Up to the frozen baseline (upstream v18) the schema is created directly; the fork
    // migrations after it run on the fresh database too.
    for (version, source) in &ledger {
        let expected = if *version <= schema::BASELINE_SCHEMA_VERSION as i64 {
            "baseline"
        } else {
            "migrated"
        };
        assert_eq!(source, expected, "v{version}");
    }
    let proxy_rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM proxy_config", [], |row| row.get(0))
        .expect("count proxy_config");
    assert_eq!(proxy_rows, 4);

    // Re-running both entry points on the now-existing database changes nothing.
    let before = schema_snapshot(&conn);
    upgrade_like_startup(&conn);
    assert_eq!(schema_snapshot(&conn), before);
    assert_eq!(ledger_sources(&conn), ledger);
}

#[test]
fn memory_database_is_fully_migrated() {
    let db = Database::memory().expect("memory db");
    let conn = db.conn.lock().expect("lock");
    assert_eq!(
        Database::get_user_version(&conn).expect("user_version"),
        SCHEMA_VERSION
    );
    assert_same_schema(
        &fresh_schema(),
        &schema_snapshot(&conn),
        "Database::memory()",
    );
}

#[test]
fn empty_database_migrated_through_full_chain_matches_fresh_schema() {
    let conn = Connection::open_in_memory().expect("open memory db");
    // Bypass the fresh path: run the legacy preflight and v1..vN on an empty database.
    Database::apply_schema_migrations_on_conn(&conn).expect("apply migrations");
    assert_same_schema(&fresh_schema(), &schema_snapshot(&conn), "empty v0");
    assert_ledger(&conn, 0);
}

#[test]
fn v3_8_database_upgrade_matches_fresh_schema() {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute_batch(V3_8_SCHEMA_V1_SQL)
        .expect("seed v3.8 schema");
    conn.execute(
        "INSERT INTO skills (key, installed, installed_at) VALUES ('claude:demo', 1, 1)",
        [],
    )
    .expect("seed legacy skill");
    Database::set_user_version(&conn, 1).expect("set user_version");
    upgrade_like_startup(&conn);
    assert_same_schema(&fresh_schema(), &schema_snapshot(&conn), "v3.8 (v1)");
    assert_ledger(&conn, 1);
}

/// The fork migration that introduced the `schema_migrations` ledger.
const LEDGER_SCHEMA_VERSION: i32 = 20;

#[test]
fn every_historical_version_upgrades_to_the_fresh_schema() {
    let fresh = fresh_schema();
    for version in 2..SCHEMA_VERSION {
        let conn = database_at_version(version);
        upgrade_like_startup(&conn);
        assert_same_schema(&fresh, &schema_snapshot(&conn), &format!("v{version}"));
        if version >= LEDGER_SCHEMA_VERSION {
            // Created with a ledger already (fresh install at `version`): its rows
            // keep their sources, later migrations are recorded as migrated.
            let expected: Vec<(i64, String)> = (1..=SCHEMA_VERSION as i64)
                .map(|v| {
                    let source = if v <= schema::BASELINE_SCHEMA_VERSION as i64 {
                        "baseline"
                    } else {
                        "migrated"
                    };
                    (v, source.to_string())
                })
                .collect();
            assert_eq!(ledger_sources(&conn), expected, "v{version}");
        } else {
            assert_ledger(&conn, version as i64);
        }

        // Data survives the upgrade.
        let providers: i64 = conn
            .query_row("SELECT COUNT(*) FROM providers", [], |row| row.get(0))
            .expect("count providers");
        assert_eq!(providers, 1, "v{version}: provider kept");
        let logs: i64 = conn
            .query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
                row.get(0)
            })
            .expect("count logs");
        assert_eq!(logs, 1, "v{version}: request log kept");
        let codex_retries: i64 = conn
            .query_row(
                "SELECT max_retries FROM proxy_config WHERE app_type = 'codex'",
                [],
                |row| row.get(0),
            )
            .expect("codex proxy config");
        assert_eq!(codex_retries, 9, "v{version}: proxy_config values kept");
        let proxy_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM proxy_config", [], |row| row.get(0))
            .expect("count proxy_config");
        assert_eq!(proxy_rows, 4, "v{version}: one proxy_config row per app");

        // A second start is a no-op.
        upgrade_like_startup(&conn);
        assert_same_schema(
            &fresh,
            &schema_snapshot(&conn),
            &format!("v{version} (rerun)"),
        );
    }
}

#[test]
fn beta_v2_singleton_proxy_config_upgrade_matches_fresh_schema() {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute_batch(
        r#"
        CREATE TABLE proxy_config (
            id INTEGER PRIMARY KEY,
            enabled INTEGER NOT NULL DEFAULT 0,
            listen_address TEXT NOT NULL DEFAULT '127.0.0.1',
            listen_port INTEGER NOT NULL DEFAULT 5000,
            max_retries INTEGER NOT NULL DEFAULT 3,
            request_timeout INTEGER NOT NULL DEFAULT 300,
            enable_logging INTEGER NOT NULL DEFAULT 1,
            target_app TEXT NOT NULL DEFAULT 'claude',
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            updated_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        INSERT INTO proxy_config (id, enabled) VALUES (1, 1);
        "#,
    )
    .expect("seed legacy proxy_config");
    Database::set_user_version(&conn, 2).expect("set user_version");
    upgrade_like_startup(&conn);
    assert_same_schema(
        &fresh_schema(),
        &schema_snapshot(&conn),
        "beta v2 singleton",
    );
}

#[test]
fn imported_dump_without_ledger_is_backfilled() {
    // SQL exports never contain the ledger; importing a current dump must rebuild it.
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&conn).expect("create fresh schema");
    conn.execute_batch(
        "DROP TABLE schema_migrations;
         DROP TRIGGER trg_request_logs_dedup_session_insert;
         DROP TRIGGER trg_request_logs_dedup_proxy_insert;",
    )
    .expect("simulate imported dump");
    upgrade_like_startup(&conn);
    assert_same_schema(&fresh_schema(), &schema_snapshot(&conn), "imported dump");
    assert_ledger(&conn, SCHEMA_VERSION as i64);
}

#[test]
fn failed_migration_rolls_back_schema_and_ledger() {
    let conn = database_at_version(15);
    // v19 -> v20 drops the legacy failover_queue *table*; a view with that name makes
    // the DROP fail after the preflight and v15 -> v19 have already run. The error used
    // to be swallowed (its result was discarded); now it aborts the whole upgrade.
    conn.execute_batch("CREATE VIEW failover_queue AS SELECT 1 AS x;")
        .expect("seed blocking view");
    let before = schema_snapshot(&conn);
    let err = Database::apply_schema_migrations_on_conn(&conn).expect_err("migration must fail");
    assert!(
        err.to_string().contains("failover_queue"),
        "unexpected error: {err}"
    );
    assert_eq!(Database::get_user_version(&conn).expect("user_version"), 15);
    assert_eq!(
        schema_snapshot(&conn),
        before,
        "failed migration must roll back"
    );
}

#[test]
fn baseline_schema_checksum_is_pinned() {
    use sha2::{Digest, Sha256};
    // Hash of the frozen baseline DDL as SQLite stores it (tables + indexes). The baseline
    // (upstream v3.20.3, schema v18) is shared by fresh databases and the pre-v18 upgrade
    // path, so it must never change: add a migration instead.
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_baseline_schema(&conn).expect("create baseline schema");
    let objects = query_strings(
        &conn,
        "SELECT type, name, sql FROM sqlite_master
         WHERE type IN ('table', 'index') AND sql IS NOT NULL ORDER BY type, name",
    );
    let text = objects
        .iter()
        .map(|o| format!("{} {} {}", o[0], o[1], normalize_sql(&o[2])))
        .collect::<Vec<_>>()
        .join("\n");
    let checksum = format!("{:x}", Sha256::digest(text.as_bytes()));
    assert_eq!(
        checksum,
        "1a30b32f82a16a1abf62689383d40cfdd8410db14c40fff15f27bac850924341",
        "baseline schema changed; it is frozen at v{}:\n{text}",
        schema::BASELINE_SCHEMA_VERSION
    );
}

// ─── Decision 1 fixtures: upstream v3.20.3 and old-fork databases (CCS-002/003/009) ──

/// Schema of an upstream v3.20.3 database (user_version 18, no migration ledger).
const UPSTREAM_V3_20_3_SCHEMA_SQL: &str = include_str!("fixtures/upstream_v3_20_3_schema.sql");

/// Usage rows shared by both fixtures: a `claude-desktop` proxy row, the matching
/// `claude` session row (a duplicate of it), an unrelated session row and a Codex
/// session row. Plus a provider and a Claude session-log cursor.
const FIXTURE_USAGE_ROWS_SQL: &str = "
    INSERT INTO providers (id, app_type, name, settings_config, meta, is_current)
        VALUES ('p1', 'claude', 'Provider', '{}', '{}', 1);
    INSERT INTO proxy_request_logs
        (request_id, provider_id, app_type, model, input_tokens, output_tokens,
         cache_read_tokens, cache_creation_tokens, total_cost_usd, latency_ms,
         status_code, created_at, data_source)
    VALUES
        ('proxy-1', 'p1', 'claude-desktop', 'claude-sonnet-4', 10, 20, 0, 0, '0.5', 100,
         200, 1700000000, 'proxy'),
        ('session:msg_1', '_session', 'claude', 'claude-sonnet-4', 10, 20, 0, 0, '0.5', 0,
         200, 1700000010, 'session_log'),
        ('session:msg_2', '_session', 'claude', 'claude-sonnet-4', 1, 2, 0, 0, '0.25', 0,
         200, 1700000500, 'session_log'),
        ('codex-1', '_codex_session', 'codex', 'gpt-5.5', 3, 4, 0, 0, '0.1', 0,
         200, 1700000600, 'codex_session');
    INSERT INTO session_log_sync (file_path, last_modified, last_line_offset, last_synced_at)
        VALUES ('/home/u/.claude/projects/a/main.jsonl', 1, 2, 3);
";

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0))
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
}

fn ledger_by_name(conn: &Connection) -> BTreeMap<String, (i64, String)> {
    query_strings(conn, "SELECT name, version, source FROM schema_migrations")
        .into_iter()
        .map(|r| (r[0].clone(), (r[1].parse().expect("version"), r[2].clone())))
        .collect()
}

/// Run the usage queries the dashboard uses on a migrated connection.
fn assert_usage_queries_work(conn: Connection, expected_requests: u64) -> Database {
    let db = Database::from_connection(conn);
    let summary = db
        .get_usage_summary(None, None, None, None, None)
        .expect("usage summary on migrated database");
    assert_eq!(summary.total_requests, expected_requests);
    db.get_daily_trends(None, None, None, None, None)
        .expect("daily trends on migrated database");
    db
}

#[test]
fn baseline_schema_matches_upstream_v3_20_3_tables() {
    // The frozen baseline is upstream's released v18 schema (column order aside).
    let upstream = Connection::open_in_memory().expect("open memory db");
    upstream
        .execute_batch(UPSTREAM_V3_20_3_SCHEMA_SQL)
        .expect("load upstream fixture");
    let baseline = Connection::open_in_memory().expect("open memory db");
    Database::create_baseline_schema(&baseline).expect("baseline schema");
    let tables = |conn: &Connection| -> BTreeMap<String, String> {
        schema_snapshot(conn)
            .into_iter()
            .filter(|(key, _)| key.starts_with("table "))
            .collect()
    };
    assert_same_schema(
        &tables(&upstream),
        &tables(&baseline),
        "baseline vs upstream",
    );
}

#[test]
fn upstream_v3_20_3_database_migrates_to_fork_head() {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute_batch(UPSTREAM_V3_20_3_SCHEMA_SQL)
        .expect("load upstream fixture");
    conn.execute_batch(FIXTURE_USAGE_ROWS_SQL)
        .expect("seed upstream data");
    assert_eq!(Database::get_user_version(&conn).expect("user_version"), 18);
    assert_eq!(
        Database::unsupported_newer_schema_version(&conn).unwrap(),
        None
    );

    upgrade_like_startup(&conn);
    assert_same_schema(&fresh_schema(), &schema_snapshot(&conn), "upstream v3.20.3");
    // v1..v18 were applied by upstream (backfilled by version), the fork's ran here.
    assert_ledger(&conn, 18);

    // Every fork column exists and the dedup flag was backfilled: the `claude` session
    // row duplicates the `claude-desktop` proxy row.
    assert_eq!(
        count(
            &conn,
            "SELECT dedup_hidden FROM proxy_request_logs WHERE request_id = 'session:msg_1'"
        ),
        1
    );
    assert_eq!(
        count(&conn, "SELECT SUM(dedup_hidden) FROM proxy_request_logs"),
        1
    );
    // Upstream's data migrations are not re-run: Codex rows and Claude cursors stay.
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM proxy_request_logs WHERE data_source = 'codex_session'"
        ),
        1
    );
    assert_eq!(count(&conn, "SELECT COUNT(*) FROM session_log_sync"), 1);

    // Usage queries see the proxy row, the unrelated session row and the Codex row.
    let db = assert_usage_queries_work(conn, 3);
    let conn = db.conn.lock().expect("lock");

    // A second start changes nothing.
    let ledger = ledger_by_name(&conn);
    upgrade_like_startup(&conn);
    assert_eq!(ledger_by_name(&conn), ledger);
}

/// PR #1's migration names in its own numbering (v1..v27), as old fork builds wrote
/// them into their version-keyed ledger.
const OLD_FORK_LEDGER_NAMES: &[&str] = &[
    "backfill_missing_columns",
    "usage_stats_and_per_app_proxy_config",
    "unified_skills",
    "opencode_support",
    "pricing_model_source",
    "usage_daily_rollups_and_copilot_template",
    "skill_update_detection",
    "session_log_usage_and_cny_pricing_fix",
    "refresh_model_pricing",
    "hermes_support",
    "rollup_request_model_dimension",
    "profiles",
    "input_token_semantics",
    "grokbuild_proxy_config",
    "grokbuild_skills_and_mcp",
    "request_log_dedup_flag_and_index_trim",
    "migration_ledger_and_startup_repairs",
    "session_log_sync_byte_offsets",
    "provider_endpoints_unique",
    "model_pricing_source_and_seed_version",
    "proxy_config_drop_app_type_check",
    "sync_row_versions_and_tombstones",
    "drop_unused_request_log_status_index",
    "model_pricing_input_modalities",
    "model_pricing_currency",
    "integer_cost_nanos",
    "openclaw_skills",
];

/// A database written by an old fork build (PR #1 numbering, user_version 27): the
/// v3.17 schema plus PR #1's own migrations, but none of upstream's v16..v18.
fn old_fork_database() -> Connection {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute_batch(UPSTREAM_V3_20_3_SCHEMA_SQL)
        .expect("load upstream fixture");
    conn.execute_batch(
        "-- upstream v17/v18 never ran on the old fork
         DROP TABLE session_usage_dedup;
         ALTER TABLE session_log_sync DROP COLUMN last_byte_offset;
         ALTER TABLE session_log_sync DROP COLUMN last_tail_fingerprint;
         -- old fork v16: dedup flag, trimmed indexes, triggers (an older body)
         ALTER TABLE proxy_request_logs ADD COLUMN dedup_hidden INTEGER NOT NULL DEFAULT 0;
         DROP INDEX idx_request_logs_provider;
         DROP INDEX idx_request_logs_model;
         CREATE INDEX idx_request_logs_provider_created_at
             ON proxy_request_logs(provider_id, app_type, created_at);
         CREATE INDEX idx_request_logs_zero_cost ON proxy_request_logs(created_at)
             WHERE CAST(total_cost_usd AS REAL) <= 0;
         CREATE TRIGGER trg_request_logs_dedup_session_insert
             AFTER INSERT ON proxy_request_logs WHEN 0 BEGIN SELECT 1; END;
         CREATE TRIGGER trg_request_logs_dedup_proxy_insert
             AFTER INSERT ON proxy_request_logs WHEN 0 BEGIN SELECT 1; END;
         -- old fork v18: its own byte cursor (dropped in favour of upstream's v18)
         ALTER TABLE session_log_sync ADD COLUMN byte_offset INTEGER NOT NULL DEFAULT 0;
         ALTER TABLE session_log_sync ADD COLUMN prefix_hash TEXT;
         -- old fork v19..v26: additive columns and indexes (v26: integer costs)
         CREATE UNIQUE INDEX idx_provider_endpoints_unique
             ON provider_endpoints(provider_id, app_type, url);
         ALTER TABLE model_pricing ADD COLUMN source TEXT NOT NULL DEFAULT 'user';
         ALTER TABLE model_pricing ADD COLUMN seed_version INTEGER NOT NULL DEFAULT 0;
         DROP INDEX idx_request_logs_status;
         ALTER TABLE model_pricing ADD COLUMN input_modalities TEXT;
         ALTER TABLE model_pricing ADD COLUMN currency TEXT NOT NULL DEFAULT 'USD';
         ALTER TABLE proxy_request_logs ADD COLUMN total_cost_nanos INTEGER;
         ALTER TABLE usage_daily_rollups ADD COLUMN total_cost_nanos INTEGER;
         DROP INDEX idx_request_logs_zero_cost;
         CREATE INDEX idx_request_logs_zero_cost_nanos ON proxy_request_logs(created_at)
             WHERE total_cost_nanos <= 0;
         -- old fork v27: OpenClaw skill enablement
         ALTER TABLE skills ADD COLUMN enabled_openclaw BOOLEAN NOT NULL DEFAULT 0;
         -- old fork v17: version-keyed ledger
         CREATE TABLE schema_migrations (
             version INTEGER PRIMARY KEY,
             name TEXT NOT NULL,
             checksum TEXT NOT NULL,
             app_version TEXT NOT NULL,
             applied_at INTEGER NOT NULL,
             source TEXT NOT NULL
         );",
    )
    .expect("shape old fork database");
    // old fork v21: proxy_config without the app_type CHECK
    let proxy_sql: String = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE name = 'proxy_config'",
            [],
            |row| row.get(0),
        )
        .expect("proxy_config sql");
    let unchecked = proxy_sql
        .replacen("proxy_config", "proxy_config_v21", 1)
        .replace(
        "app_type TEXT PRIMARY KEY CHECK (app_type IN ('claude','codex','gemini','grokbuild')),",
        "app_type TEXT PRIMARY KEY NOT NULL,",
    );
    assert_ne!(unchecked, proxy_sql);
    conn.execute_batch(&format!(
        "{unchecked};
         INSERT INTO proxy_config_v21 SELECT * FROM proxy_config;
         DROP TABLE proxy_config;
         ALTER TABLE proxy_config_v21 RENAME TO proxy_config;"
    ))
    .expect("old fork v21");
    // old fork v22: row versions, tombstones and their triggers
    crate::database::sync_rows::add_row_version_columns(&conn).expect("old fork v22 columns");
    crate::database::sync_rows::ensure_tombstone_table(&conn).expect("old fork v22 table");
    crate::database::sync_rows::create_row_version_triggers(&conn).expect("old fork v22 triggers");
    for (i, name) in OLD_FORK_LEDGER_NAMES.iter().enumerate() {
        conn.execute(
            "INSERT INTO schema_migrations VALUES (?1, ?2, 'old-checksum', '3.17.0-fork', 1, ?3)",
            params![
                i as i64 + 1,
                name,
                if i < 17 { "backfilled" } else { "migrated" }
            ],
        )
        .expect("seed old fork ledger");
    }
    conn.execute_batch(FIXTURE_USAGE_ROWS_SQL)
        .expect("seed old fork data");
    Database::set_user_version(&conn, 27).expect("set user_version");
    conn
}

#[test]
fn old_fork_database_is_repaired_by_name() {
    let conn = old_fork_database();
    // PR #1's v24 seeded these as text-only; deepseek-v4-pro/-flash have since
    // left the confirmed list (upstream 7726c8347 and the v4-pro fail-open note).
    conn.execute_batch(
        r#"INSERT INTO model_pricing (model_id, display_name, input_cost_per_million,
               output_cost_per_million, source, seed_version, input_modalities) VALUES
               ('deepseek-v4-pro', 'DeepSeek V4 Pro', '1', '2', 'builtin', 1, '["text"]'),
               ('glm-5.1', 'GLM 5.1', '1', '2', 'builtin', 1, '["text"]'),
               ('deepseek-v4-flash', 'Mine', '1', '2', 'user', 0, '["text"]');"#,
    )
    .expect("seed old fork modalities");
    // The old fork's user_version 27 has a different meaning here (its ledger shows an
    // old fork build): it must be accepted and repaired by name, never trusted by number.
    assert_eq!(
        Database::unsupported_newer_schema_version(&conn).unwrap(),
        None
    );

    upgrade_like_startup(&conn);

    // Upstream's v17/v18 artifacts were added by name.
    assert!(Database::table_exists(&conn, "session_usage_dedup").unwrap());
    for column in ["last_byte_offset", "last_tail_fingerprint"] {
        assert!(Database::has_column(&conn, "session_log_sync", column).unwrap());
    }
    // The old fork's own columns (now registered as v26..v29) are kept.
    assert!(Database::has_column(&conn, "model_pricing", "currency").unwrap());
    assert!(Database::has_column(&conn, "proxy_request_logs", "total_cost_nanos").unwrap());
    assert!(Database::has_column(&conn, "skills", "enabled_openclaw").unwrap());

    // The ledger is keyed by name now: registered names carry the current numbering,
    // the old fork's own names are kept so later slices skip them.
    let ledger = ledger_by_name(&conn);
    for migration in schema::MIGRATIONS {
        let (version, source) = ledger
            .get(migration.name)
            .unwrap_or_else(|| panic!("{} missing from ledger", migration.name));
        assert_eq!(*version, migration.version as i64, "{}", migration.name);
        let expected = match migration.version {
            16..=18 => "repaired",
            // v30 and v31 postdate the old fork: they run normally.
            30 | 31 => "migrated",
            _ => "legacy_fork",
        };
        assert_eq!(source, expected, "{}", migration.name);
    }
    for name in schema::LEGACY_FORK_MIGRATIONS {
        assert_eq!(
            ledger.get(*name).map(|(_, source)| source.as_str()),
            Some("legacy_fork"),
            "{name}"
        );
    }
    assert_eq!(ledger.len(), OLD_FORK_LEDGER_NAMES.len() + 5);

    // Upstream v16 ran by name: Codex session usage is rebuilt by upstream's importer.
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM proxy_request_logs WHERE data_source = 'codex_session'"
        ),
        0
    );
    // The old trigger bodies were replaced and the dedup flag backfilled with the
    // current predicate (a claude-desktop proxy row hides the claude session row).
    let fresh = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&fresh).expect("fresh schema");
    let trigger_sql = |conn: &Connection| {
        query_strings(
            conn,
            "SELECT sql FROM sqlite_master WHERE type = 'trigger' ORDER BY name",
        )
    };
    assert_eq!(trigger_sql(&conn), trigger_sql(&fresh));
    assert_eq!(
        count(
            &conn,
            "SELECT dedup_hidden FROM proxy_request_logs WHERE request_id = 'session:msg_1'"
        ),
        1
    );

    // The startup pricing pass realigns built-in modalities even though the ledger
    // already holds `model_pricing_input_modalities` (so fork v26 never re-runs).
    Database::ensure_model_pricing_seeded_on_conn(&conn).expect("startup pricing pass");
    let modalities = |model: &str| -> Option<String> {
        conn.query_row(
            "SELECT input_modalities FROM model_pricing WHERE model_id = ?1",
            [model],
            |row| row.get(0),
        )
        .expect("modalities")
    };
    assert_eq!(modalities("deepseek-v4-pro"), None);
    assert_eq!(modalities("glm-5.1").as_deref(), Some(r#"["text"]"#));
    // A user's own declaration is never changed.
    assert_eq!(
        modalities("deepseek-v4-flash").as_deref(),
        Some(r#"["text"]"#)
    );
    // What the app database would publish no longer declares deepseek-v4-pro, and
    // the fallback list fails open for it. (Asserted on the loaded map rather than by
    // publishing this database into the process-wide snapshot other tests read.)
    let declared =
        crate::database::model_catalog::load_declared_modalities(&conn).expect("load modalities");
    assert!(!declared.contains_key("deepseek-v4-pro"));
    assert!(!crate::model_capabilities::is_confirmed_text_only_model(
        "deepseek-v4-pro"
    ));

    // Usage queries work: the proxy row and the unrelated session row.
    let db = assert_usage_queries_work(conn, 2);
    let conn = db.conn.lock().expect("lock");

    // A second start is a no-op.
    upgrade_like_startup(&conn);
    assert_eq!(ledger_by_name(&conn), ledger);
}

/// An old fork build that stopped at PR #1's v16 (`request_log_dedup_flag_and_index_trim`)
/// has user_version 16 and no ledger (PR #1 created it in its v17). Upstream's v16
/// (`codex_session_usage_reset`) never ran on it, so it must run by name rather than
/// be backfilled on the strength of user_version alone.
#[test]
fn old_fork_v16_database_without_ledger_resets_codex_usage() {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute_batch(UPSTREAM_V3_20_3_SCHEMA_SQL)
        .expect("load upstream fixture");
    conn.execute_batch(
        "DROP TABLE session_usage_dedup;
         ALTER TABLE session_log_sync DROP COLUMN last_byte_offset;
         ALTER TABLE session_log_sync DROP COLUMN last_tail_fingerprint;
         ALTER TABLE proxy_request_logs ADD COLUMN dedup_hidden INTEGER NOT NULL DEFAULT 0;",
    )
    .expect("shape old fork v16 database");
    conn.execute_batch(FIXTURE_USAGE_ROWS_SQL)
        .expect("seed old fork data");
    Database::set_user_version(&conn, 16).expect("set user_version");
    assert!(!Database::table_exists(&conn, "schema_migrations").unwrap());

    upgrade_like_startup(&conn);

    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM proxy_request_logs WHERE data_source = 'codex_session'"
        ),
        0
    );
    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM proxy_request_logs WHERE data_source = 'session_log'"
        ),
        2
    );
    let ledger = ledger_by_name(&conn);
    let source = |name: &str| ledger.get(name).map(|(_, s)| s.clone()).unwrap();
    assert_eq!(source("codex_session_usage_reset"), "repaired");
    assert_eq!(source("grokbuild_skills_and_mcp"), "backfilled");
    assert_eq!(source("session_usage_dedup_ledger"), "migrated");
    assert_eq!(source("session_log_sync_byte_cursor"), "migrated");
}

/// The disambiguation only applies to the old fork's v16 shape: an upstream v16
/// database (no `dedup_hidden`) is trusted by version, so its Codex rows stay.
#[test]
fn upstream_v16_database_without_ledger_is_not_reset_again() {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute_batch(UPSTREAM_V3_20_3_SCHEMA_SQL)
        .expect("load upstream fixture");
    conn.execute_batch(
        "DROP TABLE session_usage_dedup;
         ALTER TABLE session_log_sync DROP COLUMN last_byte_offset;
         ALTER TABLE session_log_sync DROP COLUMN last_tail_fingerprint;",
    )
    .expect("shape upstream v16 database");
    conn.execute_batch(FIXTURE_USAGE_ROWS_SQL)
        .expect("seed upstream data");
    Database::set_user_version(&conn, 16).expect("set user_version");

    upgrade_like_startup(&conn);

    assert_eq!(
        count(
            &conn,
            "SELECT COUNT(*) FROM proxy_request_logs WHERE data_source = 'codex_session'"
        ),
        1
    );
    let ledger = ledger_by_name(&conn);
    assert_eq!(
        ledger
            .get("codex_session_usage_reset")
            .map(|(_, s)| s.as_str()),
        Some("backfilled")
    );
}

#[test]
fn unknown_newer_database_is_still_rejected() {
    // A higher user_version without a recognisable ledger (a newer app's database).
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&conn).expect("fresh schema");
    Database::set_user_version(&conn, SCHEMA_VERSION + 1).expect("set user_version");
    conn.execute(
        "INSERT INTO schema_migrations (name, version, checksum, app_version, applied_at, source)
         VALUES ('some_future_migration', ?1, 'x', '9.9.9', 1, 'migrated')",
        [SCHEMA_VERSION + 1],
    )
    .expect("future ledger row");
    assert_eq!(
        Database::unsupported_newer_schema_version(&conn).unwrap(),
        Some(SCHEMA_VERSION + 1)
    );
    let err = Database::apply_schema_migrations_on_conn(&conn).expect_err("too new");
    assert!(err.to_string().contains("数据库版本过新"), "{err}");

    // A name-keyed ledger is never treated as an old fork's, even with known names only.
    conn.execute(
        "DELETE FROM schema_migrations WHERE name = 'some_future_migration'",
        [],
    )
    .expect("drop future row");
    assert_eq!(
        Database::unsupported_newer_schema_version(&conn).unwrap(),
        Some(SCHEMA_VERSION + 1)
    );

    // Without any ledger the same holds. (The old fork's own user_version 27 is no
    // longer above SCHEMA_VERSION since fork v26..v29 landed, so push it past.)
    let conn = old_fork_database();
    conn.execute_batch("DROP TABLE schema_migrations;")
        .expect("drop ledger");
    Database::set_user_version(&conn, SCHEMA_VERSION + 1).expect("set user_version");
    assert_eq!(
        Database::unsupported_newer_schema_version(&conn).unwrap(),
        Some(SCHEMA_VERSION + 1)
    );
}

#[test]
fn ledger_name_missing_with_artifacts_missing_is_reapplied() {
    // A current-numbered database whose ledger lost a fork migration's entry and whose
    // artifacts are gone (e.g. a hand-edited file): the ledger is authoritative by name.
    let conn = Connection::open_in_memory().expect("open memory db");
    Database::create_tables_on_conn(&conn).expect("fresh schema");
    conn.execute_batch(
        "DELETE FROM schema_migrations WHERE name = 'session_log_sync_byte_cursor';
         ALTER TABLE session_log_sync DROP COLUMN last_byte_offset;
         ALTER TABLE session_log_sync DROP COLUMN last_tail_fingerprint;",
    )
    .expect("damage database");
    upgrade_like_startup(&conn);
    assert_same_schema(&fresh_schema(), &schema_snapshot(&conn), "repaired");
    assert_eq!(
        ledger_by_name(&conn).get("session_log_sync_byte_cursor"),
        Some(&(18, "repaired".to_string()))
    );
}

/// CCS-079: v31 strips `config.mcpServers` from stored Gemini providers and
/// leaves every other key and other apps' rows alone; re-running is a no-op.
#[test]
fn v31_strips_mcp_servers_from_stored_gemini_configs() {
    let conn = database_at_version(30);
    conn.execute_batch(
        r#"INSERT INTO providers (id, app_type, name, settings_config, meta, is_current) VALUES
             ('g1', 'gemini', 'G1',
              '{"env":{"GEMINI_API_KEY":"k"},"config":{"mcpServers":{"github":{"command":"gh"}},"model":{"name":"gemini-2.5-pro"}}}',
              '{}', 1),
             ('g2', 'gemini', 'G2', '{"env":{},"config":{}}', '{}', 0),
             ('c1', 'claude', 'C1', '{"config":{"mcpServers":{"x":{}}}}', '{}', 0);"#,
    )
    .expect("seed providers");
    upgrade_like_startup(&conn);

    let stored = |id: &str| -> serde_json::Value {
        let raw: String = conn
            .query_row(
                "SELECT settings_config FROM providers WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .expect("read provider");
        serde_json::from_str(&raw).expect("parse provider")
    };
    let g1 = stored("g1");
    assert!(g1["config"].get("mcpServers").is_none(), "{g1}");
    assert_eq!(g1["config"]["model"]["name"], "gemini-2.5-pro");
    assert_eq!(g1["env"]["GEMINI_API_KEY"], "k");
    assert_eq!(stored("g2"), json!({"env": {}, "config": {}}));
    assert!(
        stored("c1")["config"].get("mcpServers").is_some(),
        "other apps are not touched"
    );
    assert!(Database::gemini_provider_mcp_servers_stripped(&conn).expect("probe"));

    let before = stored("g1");
    Database::migrate_v30_to_v31(&conn).expect("re-run v31");
    assert_eq!(stored("g1"), before, "idempotent");
}
