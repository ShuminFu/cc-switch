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
const V3_8_SCHEMA_V1_SQL: &str = r#"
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

    // An unversioned database with v1-era tables (FIX-10: existing databases
    // only ever run the numbered migrations).
    conn.execute_batch(V3_8_SCHEMA_V1_SQL).expect("seed tables");
    assert_eq!(
        Database::get_user_version(&conn).expect("read version before"),
        0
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
    // REF-07: after the full chain the cost is integer micro-USD.
    let (rm, count, input, cost): (String, i64, i64, i64) = conn
        .query_row(
            "SELECT request_model, request_count, input_tokens, total_cost_micros
             FROM usage_daily_rollups WHERE model = 'kimi-k2'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .expect("migrated row");
    assert_eq!(rm, "");
    assert_eq!(count, 7);
    assert_eq!(input, 1000);
    assert_eq!(cost, 70_000);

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
fn schema_create_tables_repairs_dev_global_profile_marker() {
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

    // FIX-10: the repair now runs as part of the v12→v13 migration step.
    Database::repair_v12_dev_profile_marker(&conn).expect("repair marker");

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
    Database::repair_v12_dev_profile_marker(&conn).expect("repair is idempotent");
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
fn schema_create_tables_repairs_legacy_proxy_config_singleton_to_per_app() {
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

    // FIX-10: the repair now runs as part of the v2→v3 migration step, where
    // the rest of the v2 tables already exist.
    Database::create_tables_on_conn(&conn).expect("other v2 tables");
    Database::repair_v39_prerelease_proxy_schema(&conn).expect("repair proxy_config");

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
            Option::<i64>::None,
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

    // FIX-10: an existing database only runs the numbered migrations.
    Database::apply_schema_migrations_on_conn(&conn).expect("apply migrations");

    assert_eq!(
        Database::get_user_version(&conn).expect("user_version after migration"),
        SCHEMA_VERSION
    );

    // v1 -> v2：providers 新增字段必须补齐
    for column in [
        "cost_multiplier",
        "limit_monthly_usd",
        "provider_type",
        "in_failover_queue",
    ] {
        assert!(
            Database::has_column(&conn, "providers", column).expect("check column"),
            "providers.{column} should exist after migration"
        );
    }

    // REF-24: the unused daily-limit column is dropped by v18 -> v19.
    assert!(
        !Database::has_column(&conn, "providers", "limit_daily_usd").expect("check column"),
        "providers.limit_daily_usd should be dropped"
    );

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
    }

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
    assert_eq!(
        deepseek,
        (
            "0.435".to_string(),
            "0.87".to_string(),
            "0.003625".to_string()
        )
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

/// FIX-01：旧 proxy_config 缺少超时列时，迁移必须保留用户的地址/端口，
/// 而不是静默回退到错误的 5000 端口。
#[test]
fn legacy_proxy_config_missing_timeout_columns_keeps_listen_port() {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute_batch(
        r#"
        CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
        CREATE TABLE proxy_config (
            id INTEGER PRIMARY KEY,
            listen_address TEXT NOT NULL,
            listen_port INTEGER NOT NULL,
            max_retries INTEGER NOT NULL DEFAULT 3,
            enable_logging INTEGER NOT NULL DEFAULT 1
        );
        INSERT INTO proxy_config (id, listen_address, listen_port) VALUES (1, '127.0.0.1', 18888);
        "#,
    )
    .expect("seed legacy proxy_config");

    Database::migrate_proxy_config_to_per_app(&conn).expect("migrate proxy_config");

    let ports: Vec<i64> = {
        let mut stmt = conn
            .prepare("SELECT listen_port FROM proxy_config ORDER BY app_type")
            .expect("prepare");
        stmt.query_map([], |r| r.get(0))
            .expect("query")
            .map(|r| r.expect("row"))
            .collect()
    };
    assert!(!ports.is_empty());
    assert!(ports.iter().all(|p| *p == 18888), "ports: {ports:?}");
}

/// FIX-01：旧表存在但没有行时，回退到应用默认端口 15721。
#[test]
fn legacy_proxy_config_without_row_uses_default_port() {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute_batch(
        r#"
        CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT);
        CREATE TABLE proxy_config (
            id INTEGER PRIMARY KEY,
            listen_address TEXT NOT NULL,
            listen_port INTEGER NOT NULL
        );
        "#,
    )
    .expect("seed legacy proxy_config");

    Database::migrate_proxy_config_to_per_app(&conn).expect("migrate proxy_config");
    let port: i64 = conn
        .query_row("SELECT listen_port FROM proxy_config LIMIT 1", [], |r| {
            r.get(0)
        })
        .expect("read port");
    assert_eq!(port, 15721);
}

/// QA-05：迁移出来的 schema 必须与全新安装的 schema 一致（表、列、类型、非空约束）
fn schema_signature(conn: &Connection) -> Vec<String> {
    let mut tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    tables.sort();
    let mut sig = Vec::new();
    for t in tables {
        let mut cols: Vec<String> = conn
            .prepare(&format!("PRAGMA table_info(\"{t}\")"))
            .unwrap()
            .query_map([], |r| {
                Ok(format!(
                    "{t}.{}:{}:{}",
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?.to_uppercase(),
                    r.get::<_, i64>(3)?
                ))
            })
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        cols.sort();
        sig.extend(cols);
    }
    sig
}

#[test]
fn migrated_legacy_schema_matches_fresh_install() {
    let fresh = Connection::open_in_memory().expect("fresh");
    Database::initialize_schema_on_conn(&fresh).expect("fresh snapshot");
    assert_eq!(Database::get_user_version(&fresh).unwrap(), SCHEMA_VERSION);

    let legacy = Connection::open_in_memory().expect("legacy");
    legacy
        .execute_batch(LEGACY_SCHEMA_SQL)
        .expect("seed legacy");
    // LEGACY_SCHEMA_SQL 是 v0 形态（v0→v1 迁移才补齐 sort_index 等列）
    Database::set_user_version(&legacy, 0).expect("set v0");
    Database::initialize_schema_on_conn(&legacy).expect("legacy migrations");

    assert_schema_eq(&fresh, &legacy);

    // 真实的 v3.8.x（schema v1）快照
    let v1 = Connection::open_in_memory().expect("v1");
    v1.execute_batch(V3_8_SCHEMA_V1_SQL).expect("seed v1");
    Database::set_user_version(&v1, 1).expect("set v1");
    // FIX-10: an existing database only runs the numbered migrations —
    // snapshot == v1 baseline + all migrations.
    Database::initialize_schema_on_conn(&v1).expect("v1 migrations");
    assert_schema_eq(&fresh, &v1);
}

fn assert_schema_eq(fresh: &Connection, migrated: &Connection) {
    let a = schema_signature(fresh);
    let b = schema_signature(migrated);
    let only_fresh: Vec<_> = a.iter().filter(|x| !b.contains(x)).collect();
    let only_migrated: Vec<_> = b.iter().filter(|x| !a.contains(x)).collect();
    assert!(
        only_fresh.is_empty() && only_migrated.is_empty(),
        "schema drift\n only in fresh: {only_fresh:#?}\n only in migrated: {only_migrated:#?}"
    );
}

/// FIX-10: user-created index names and their columns.
fn index_signature(conn: &Connection) -> Vec<String> {
    let mut out: Vec<String> = conn
        .prepare(
            "SELECT name, tbl_name FROM sqlite_master
             WHERE type = 'index' AND sql IS NOT NULL ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .map(|(index, table)| {
            let cols: Vec<String> = conn
                .prepare(&format!("PRAGMA index_info(\"{index}\")"))
                .unwrap()
                .query_map([], |r| r.get::<_, Option<String>>(2))
                .unwrap()
                .map(|r| r.unwrap().unwrap_or_else(|| "<expr>".to_string()))
                .collect();
            format!("{index} ON {table}({})", cols.join(","))
        })
        .collect();
    out.sort();
    out
}

/// CHECK constraints per table, whitespace-normalised.
fn check_constraints(conn: &Connection) -> Vec<String> {
    let tables: Vec<(String, String)> = conn
        .prepare("SELECT name, sql FROM sqlite_master WHERE type = 'table' AND sql IS NOT NULL")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let mut out = Vec::new();
    for (table, sql) in tables {
        let flat: String = sql.split_whitespace().collect::<Vec<_>>().join(" ");
        let upper = flat.to_ascii_uppercase();
        let mut from = 0;
        while let Some(pos) = upper[from..].find("CHECK") {
            let start = from + pos;
            let Some(open) = flat[start..].find('(').map(|o| start + o) else {
                break;
            };
            let mut depth = 0;
            let mut end = open;
            for (i, ch) in flat[open..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = open + i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            out.push(format!("{table}: {}", &flat[open..=end]));
            from = end + 1;
        }
    }
    out.sort();
    out
}

fn proxy_config_apps(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT app_type FROM proxy_config ORDER BY app_type")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

/// FIX-10 AC: the schema a fresh install gets must equal what every released
/// schema version migrates to. The fixtures are real fresh-install databases
/// (schema + seed rows) produced by building and running the historical app
/// versions (v5: 3.10.2, v10: 3.13.0, v12: dev build 06039540, v13: 3.16.5,
/// v14: 3.16.5 pre-revert); v1 is the existing 3.8 snapshot.
#[test]
fn every_released_schema_version_migrates_to_the_fresh_snapshot() {
    let fresh = Connection::open_in_memory().expect("fresh");
    Database::initialize_schema_on_conn(&fresh).expect("fresh snapshot");

    let fixtures: [(&str, &str); 6] = [
        ("v1", V3_8_SCHEMA_V1_SQL),
        ("v5", include_str!("../../tests/fixtures/schema/v5.sql")),
        ("v10", include_str!("../../tests/fixtures/schema/v10.sql")),
        ("v12", include_str!("../../tests/fixtures/schema/v12.sql")),
        ("v13", include_str!("../../tests/fixtures/schema/v13.sql")),
        ("v14", include_str!("../../tests/fixtures/schema/v14.sql")),
    ];
    for (name, sql) in fixtures {
        let conn = Connection::open_in_memory().expect(name);
        conn.execute_batch(sql).expect(name);
        if name == "v1" {
            Database::set_user_version(&conn, 1).unwrap();
        }
        Database::initialize_schema_on_conn(&conn)
            .unwrap_or_else(|e| panic!("{name} migration failed: {e}"));
        assert_eq!(
            Database::get_user_version(&conn).unwrap(),
            SCHEMA_VERSION,
            "{name}"
        );
        assert_schema_eq(&fresh, &conn);
        assert_eq!(
            index_signature(&fresh),
            index_signature(&conn),
            "{name} indexes"
        );
        assert_eq!(
            check_constraints(&fresh),
            check_constraints(&conn),
            "{name} CHECK constraints"
        );
        assert_eq!(
            proxy_config_apps(&fresh),
            proxy_config_apps(&conn),
            "{name} proxy_config rows"
        );
    }
}

/// FIX-10 AC: the pre-migration backup is taken before any DDL, and a failed
/// backup aborts the upgrade without touching the database.
#[test]
fn failed_premigration_backup_aborts_upgrade_untouched() {
    let dir = tempfile::tempdir().unwrap();
    super::backup::TEST_BACKUP_BASE_DIR.with(|d| *d.borrow_mut() = Some(dir.path().into()));

    let db_path = dir.path().join("cc-switch.db");
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(include_str!("../../tests/fixtures/schema/v13.sql"))
            .unwrap();
    }
    // Make the backup directory impossible to create.
    let backups = dir.path().join("backups");
    std::fs::write(&backups, b"not a directory").unwrap();

    let err = Database::init_at(&db_path).err().expect("init must fail");
    assert!(
        err.to_string().contains("back up") || err.to_string().contains("备份"),
        "{err}"
    );
    let conn = Connection::open(&db_path).unwrap();
    assert_eq!(Database::get_user_version(&conn).unwrap(), 13, "untouched");
    assert!(
        !Database::has_column(&conn, "skills", "enabled_grokbuild").unwrap(),
        "no migration DDL ran"
    );
    drop(conn);

    // With a working backup location the same database upgrades.
    std::fs::remove_file(&backups).unwrap();
    let db = Database::init_at(&db_path).expect("upgrade");
    drop(db);
    let conn = Connection::open(&db_path).unwrap();
    assert_eq!(Database::get_user_version(&conn).unwrap(), SCHEMA_VERSION);
    assert!(std::fs::read_dir(&backups).unwrap().count() >= 1);

    super::backup::TEST_BACKUP_BASE_DIR.with(|d| *d.borrow_mut() = None);
}

/// REF-07: v16 -> v17 converts TEXT dollar costs to INTEGER micro-USD.
#[test]
fn migration_v17_converts_text_costs_to_micro_usd() {
    let conn = Connection::open_in_memory().expect("open");
    conn.execute_batch(include_str!("../../tests/fixtures/schema/v13.sql"))
        .expect("v13 fixture");
    conn.execute_batch(
        "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
            input_tokens, output_tokens, input_cost_usd, output_cost_usd, cache_read_cost_usd,
            cache_creation_cost_usd, total_cost_usd, latency_ms, status_code, created_at)
         VALUES
           ('exact', 'p', 'claude', 'm', 1, 1, '0.001', '0.002', '0', '0', '0.003', 1, 200, 1),
           ('half',  'p', 'claude', 'm', 1, 1, '0.0000005', '0', '0', '0', '0.0000075', 1, 200, 2),
           ('big',   'p', 'claude', 'm', 1, 1, '1234.5', '0', '0', '0', '1234.567891', 1, 200, 3),
           ('junk',  'p', 'claude', 'm', 1, 1, '', '0', '0', '0', 'n/a', 1, 200, 4);
         INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, request_model,
            pricing_model, request_count, success_count, total_cost_usd)
         VALUES ('2026-01-01', 'claude', 'p', 'm', '', '', 3, 3, '12.25');",
    )
    .expect("seed v13 rows");

    Database::initialize_schema_on_conn(&conn).expect("migrate");

    let cost = |id: &str| -> (i64, i64) {
        conn.query_row(
            "SELECT input_cost_micros, total_cost_micros FROM proxy_request_logs WHERE request_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };
    assert_eq!(cost("exact"), (1_000, 3_000));
    assert_eq!(cost("half"), (1, 8));
    assert_eq!(cost("big"), (1_234_500_000, 1_234_567_891));
    assert_eq!(cost("junk"), (0, 0));
    let rollup: i64 = conn
        .query_row(
            "SELECT total_cost_micros FROM usage_daily_rollups",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(rollup, 12_250_000);
    assert!(!Database::has_column(&conn, "proxy_request_logs", "total_cost_usd").unwrap());
    assert!(!Database::has_column(&conn, "usage_daily_rollups", "total_cost_usd").unwrap());
}

/// FEAT-01 AC: after migration no credential is left in the database file
/// (`sqlite3 cc-switch.db .dump | grep -c sk-` == 0), the app still reads the
/// real values, exports stay portable, imports are re-sealed, and turning the
/// vault off writes everything back inline.
#[test]
#[serial_test::serial]
fn provider_secrets_leave_the_database() {
    let home = tempfile::tempdir().unwrap();
    let prev = std::env::var("CC_SWITCH_TEST_HOME").ok();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    crate::secret_vault::set_thread_test_key(None);

    // Data written by a version without the vault (inline keys).
    let db = Database::memory().unwrap();
    let mut claude = Provider::with_id(
        "p1".into(),
        "Relay".into(),
        json!({"env": {"ANTHROPIC_AUTH_TOKEN": "sk-ant-111", "ANTHROPIC_BASE_URL": "https://relay.example"}}),
        None,
    );
    claude.meta = Some(crate::provider::ProviderMeta {
        usage_script: Some(
            serde_json::from_value(json!({
                "enabled": true, "language": "javascript", "code": "",
                "apiKey": "sk-usage-222"
            }))
            .unwrap(),
        ),
        ..Default::default()
    });
    db.save_provider("claude", &claude).unwrap();
    let codex = Provider::with_id(
        "p2".into(),
        "Codex".into(),
        json!({"auth": {"OPENAI_API_KEY": "sk-openai-333"}, "config": CODEX_TOML_WITH_BEARER}),
        None,
    );
    db.save_provider("codex", &codex).unwrap();
    // Credentials inside TOML strings (Grok Build `api_key`, Codex
    // `experimental_bearer_token`) are sealed as well.
    let grok = Provider::with_id(
        "p3".into(),
        "Grok".into(),
        json!({"config": GROK_TOML_WITH_KEY}),
        None,
    );
    db.save_provider("grokbuild", &grok).unwrap();
    db.save_mcp_server(&crate::app_config::McpServer {
        id: "m1".into(),
        name: "m1".into(),
        server: json!({"command": "npx", "env": {"OPENAI_API_KEY": "sk-mcp-444"}}),
        apps: Default::default(),
        description: None,
        homepage: None,
        docs: None,
        tags: vec![],
    })
    .unwrap();
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_live_backup (app_type, original_config, backed_up_at)
             VALUES ('claude', '{\"env\":{\"ANTHROPIC_API_KEY\":\"sk-backup-555\"}}', 'now')",
            [],
        )
        .unwrap();
    }

    let raw_dump = |db: &Database| -> String {
        let conn = db.conn.lock().unwrap();
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let mut out = String::new();
        for t in tables {
            let mut stmt = conn.prepare(&format!("SELECT * FROM \"{t}\"")).unwrap();
            let n = stmt.column_count();
            let mut rows = stmt.query([]).unwrap();
            while let Some(row) = rows.next().unwrap() {
                for i in 0..n {
                    if let Ok(rusqlite::types::ValueRef::Text(b)) = row.get_ref(i) {
                        out.push_str(&String::from_utf8_lossy(b));
                        out.push('\n');
                    }
                }
            }
        }
        out
    };
    assert_eq!(raw_dump(&db).matches("sk-").count(), 7, "inline before");

    // Upgrade: the vault becomes available (keychain on this machine).
    crate::secret_vault::set_thread_test_key(Some([42u8; 32]));
    assert_eq!(db.seal_all_secrets().unwrap(), 6);
    let dump = raw_dump(&db);
    assert_eq!(dump.matches("sk-").count(), 0, "no keys in the DB: {dump}");
    assert!(!dump.contains("sk-grok-777") && !dump.contains("sk-bearer-888"));
    assert!(dump.contains("https://relay.example"));
    // The rest of the TOML text is untouched (comments, layout, other keys).
    assert!(dump.contains("# keep this comment"));
    assert!(dump.contains("https://api.x.example/v1"));

    // The app still sees the real values.
    let p1 = db.get_provider_by_id("p1", "claude").unwrap().unwrap();
    assert_eq!(
        p1.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
        "sk-ant-111"
    );
    assert_eq!(
        p1.meta.unwrap().usage_script.unwrap().api_key.as_deref(),
        Some("sk-usage-222")
    );
    let all = db.get_all_providers("codex").unwrap();
    assert_eq!(
        all["p2"].settings_config["auth"]["OPENAI_API_KEY"],
        "sk-openai-333"
    );
    assert_eq!(
        db.get_all_mcp_servers().unwrap()["m1"].server["env"]["OPENAI_API_KEY"],
        "sk-mcp-444"
    );
    // TOML documents come back byte for byte.
    assert_eq!(
        all["p2"].settings_config["config"].as_str().unwrap(),
        CODEX_TOML_WITH_BEARER
    );
    let p3 = db.get_provider_by_id("p3", "grokbuild").unwrap().unwrap();
    assert_eq!(
        p3.settings_config["config"].as_str().unwrap(),
        GROK_TOML_WITH_KEY
    );

    // New writes are sealed too.
    let mut edited = p1_clone(&db);
    edited.settings_config["env"]["ANTHROPIC_AUTH_TOKEN"] = json!("sk-ant-new-666");
    db.save_provider("claude", &edited).unwrap();
    assert_eq!(raw_dump(&db).matches("sk-").count(), 0);

    // Exports carry resolved values (portable; sync encrypts them).
    let export = db.export_sql_string().unwrap();
    assert!(export.contains("sk-ant-new-666") && export.contains("sk-mcp-444"));

    // Importing that export into another database re-seals it.
    let other = Database::memory().unwrap();
    other.import_sql_string(&export).unwrap();
    assert_eq!(raw_dump(&other).matches("sk-").count(), 0);
    assert_eq!(
        other
            .get_provider_by_id("p1", "claude")
            .unwrap()
            .unwrap()
            .settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
        "sk-ant-new-666"
    );

    // Turning the vault off writes everything back inline.
    db.unseal_all_secrets().unwrap();
    crate::secret_vault::set_thread_test_key(None);
    assert_eq!(raw_dump(&db).matches("sk-").count(), 7);
    assert_eq!(
        db.get_provider_by_id("p1", "claude")
            .unwrap()
            .unwrap()
            .settings_config["env"]["ANTHROPIC_AUTH_TOKEN"],
        "sk-ant-new-666"
    );

    match prev {
        Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    }
}

const CODEX_TOML_WITH_BEARER: &str = "model_provider = \"relay\"\nmodel = \"gpt\"\n\n# keep this comment\n[model_providers.relay]\nname = \"relay\"\nbase_url  =  \"https://relay.example/v1\"\nexperimental_bearer_token = \"sk-bearer-888\" # inline\n";

const GROK_TOML_WITH_KEY: &str = "[models]\ndefault = \"grok-4.5\"\n\n[model.\"grok-4.5\"]\nmodel = \"grok-4.5\"\nbase_url = \"https://api.x.example/v1\"\nname = \"X\"\napi_key = \"sk-grok-777\"\napi_backend = \"responses\"\ncontext_window = 500000\n";

fn p1_clone(db: &Database) -> Provider {
    db.get_provider_by_id("p1", "claude").unwrap().unwrap()
}

// ===== QA-05: data preservation across the migration matrix =====

/// Every user table and its columns (in order).
fn user_tables(conn: &Connection) -> Vec<(String, Vec<String>)> {
    let names: Vec<String> = conn
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' \
             AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    names
        .into_iter()
        .map(|t| {
            let cols = conn
                .prepare(&format!("PRAGMA table_info(\"{t}\")"))
                .unwrap()
                .query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .map(|r| r.unwrap())
                .collect();
            (t, cols)
        })
        .collect()
}

/// All rows of `table` projected onto `cols`, each rendered with SQL quote().
fn table_rows(conn: &Connection, table: &str, cols: &[String]) -> Vec<String> {
    if cols.is_empty() {
        return Vec::new();
    }
    let select = cols
        .iter()
        .map(|c| format!("quote(\"{c}\")"))
        .collect::<Vec<_>>()
        .join(" || '|' || ");
    let mut rows: Vec<String> = conn
        .prepare(&format!("SELECT {select} FROM \"{table}\""))
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    rows.sort();
    rows
}

/// Insert one synthetic row into every table that accepts one, so the
/// preservation check also covers tables that are empty on a fresh install.
/// Returns the tables that got a row.
fn seed_one_row_per_table(conn: &Connection, tag: &str) -> Vec<String> {
    let mut seeded = Vec::new();
    for (table, _) in user_tables(conn) {
        let info: Vec<(String, String)> = conn
            .prepare(&format!("PRAGMA table_info(\"{table}\")"))
            .unwrap()
            .query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        let mut cols = Vec::new();
        let mut vals = Vec::new();
        for (name, ty) in &info {
            let ty = ty.to_ascii_uppercase();
            let lname = name.to_ascii_lowercase();
            let v = if lname == "app_type" {
                "'claude'".to_string()
            } else if lname.ends_with("config")
                || lname == "meta"
                || lname.ends_with("_json")
                || lname == "snapshot"
                || lname == "payload"
            {
                "'{}'".to_string()
            } else if lname == "tags" || lname.ends_with("_ids") {
                "'[]'".to_string()
            } else if lname.ends_with("cost_usd") || lname.ends_with("_per_million") {
                "'0.5'".to_string()
            } else if ty.contains("INT") || ty.contains("BOOL") {
                if lname.starts_with("enabled") || lname.starts_with("is_") {
                    "1".to_string()
                } else {
                    "7".to_string()
                }
            } else if ty.contains("REAL") || ty.contains("FLOA") || ty.contains("DOUB") {
                "0.5".to_string()
            } else {
                format!("'{tag}-{table}-{name}'")
            };
            cols.push(format!("\"{name}\""));
            vals.push(v);
        }
        let sql = format!(
            "INSERT INTO \"{table}\" ({}) VALUES ({})",
            cols.join(", "),
            vals.join(", ")
        );
        if conn.execute(&sql, []).is_ok() {
            seeded.push(table);
        }
    }
    seeded
}

/// Columns a migration step is documented to rewrite; excluded from the
/// row comparison. Keep this list short and justified.
fn transformed_by_migration(_table: &str, _col: &str) -> bool {
    false
}

/// Every row that existed before must still exist afterwards, for every
/// column both schemas have (new rows, e.g. newly seeded defaults, are
/// allowed). Returns how many rows were compared.
fn assert_rows_preserved(label: &str, before: &Connection, after: &Connection) -> usize {
    let after_tables: HashMap<String, Vec<String>> = user_tables(after).into_iter().collect();
    let mut checked = 0;
    for (table, old_cols) in user_tables(before) {
        if table == "skills" && !old_cols.iter().any(|c| c == "id") {
            // v2->v3 moves pre-v3 skill rows into the
            // `skills_ssot_migration_snapshot` setting (the files are
            // rescanned from disk); checked by assert_pre_v3_skills_snapshotted.
            continue;
        }
        let Some(new_cols) = after_tables.get(&table) else {
            panic!("{label}: table {table} disappeared");
        };
        let common: Vec<String> = old_cols
            .iter()
            .filter(|c| new_cols.contains(c) && !transformed_by_migration(&table, c))
            .cloned()
            .collect();
        let old_rows = table_rows(before, &table, &common);
        let mut new_rows = table_rows(after, &table, &common);
        let builtin_prices = builtin_model_pricing_ids();
        for row in &old_rows {
            // Built-in pricing rows are re-seeded / corrected by migrations
            // (model_pricing_seed_repairs_known_outdated_builtin_prices);
            // user-added rows must survive untouched.
            if table == "model_pricing"
                && builtin_prices
                    .iter()
                    .any(|id| row.starts_with(&format!("'{id}'|")))
            {
                continue;
            }
            let Some(pos) = new_rows.iter().position(|r| r == row) else {
                panic!("{label}: row lost or changed in {table} ({common:?}): {row}");
            };
            new_rows.swap_remove(pos);
            checked += 1;
        }
    }
    checked
}

/// Model ids the current version seeds into `model_pricing` (plus ids that
/// earlier versions seeded and later repairs rewrote or removed).
fn builtin_model_pricing_ids() -> Vec<String> {
    let fresh = Connection::open_in_memory().unwrap();
    Database::initialize_schema_on_conn(&fresh).unwrap();
    let mut ids: Vec<String> = fresh
        .prepare("SELECT model_id FROM model_pricing")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    for sql in [
        include_str!("../../tests/fixtures/schema/v5.sql"),
        include_str!("../../tests/fixtures/schema/v10.sql"),
        include_str!("../../tests/fixtures/schema/v12.sql"),
        include_str!("../../tests/fixtures/schema/v13.sql"),
        include_str!("../../tests/fixtures/schema/v14.sql"),
    ] {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(sql).unwrap();
        let more: Vec<String> = conn
            .prepare("SELECT model_id FROM model_pricing")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        ids.extend(more);
    }
    ids.sort();
    ids.dedup();
    ids
}

/// Pre-v3 `skills` rows are not copied but recorded in the migration
/// snapshot setting; every directory must be in it.
fn assert_pre_v3_skills_snapshotted(label: &str, before: &Connection, after: &Connection) {
    let old_cols = user_tables(before)
        .into_iter()
        .find(|(t, _)| t == "skills")
        .map(|(_, c)| c);
    let Some(old_cols) = old_cols else { return };
    if old_cols.iter().any(|c| c == "id") {
        return;
    }
    let key_col = if old_cols.iter().any(|c| c == "directory") {
        "directory"
    } else {
        "key"
    };
    let dirs: Vec<String> = before
        .prepare(&format!("SELECT \"{key_col}\" FROM skills"))
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let snapshot: String = after
        .query_row(
            "SELECT value FROM settings WHERE key = 'skills_ssot_migration_snapshot'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_default();
    for dir in dirs {
        let dir = dir.rsplit(':').next().unwrap_or(&dir).to_string();
        assert!(
            snapshot.contains(&dir),
            "{label}: pre-v3 skill {dir} missing from the migration snapshot: {snapshot}"
        );
    }
}

/// QA-05: every schema fixture, plus one synthetic row in each of its tables,
/// migrates to the current schema without losing or altering any row.
#[test]
fn every_schema_fixture_preserves_all_rows_through_migration() {
    let fixtures: [(&str, &str); 6] = [
        ("v1", V3_8_SCHEMA_V1_SQL),
        ("v5", include_str!("../../tests/fixtures/schema/v5.sql")),
        ("v10", include_str!("../../tests/fixtures/schema/v10.sql")),
        ("v12", include_str!("../../tests/fixtures/schema/v12.sql")),
        ("v13", include_str!("../../tests/fixtures/schema/v13.sql")),
        ("v14", include_str!("../../tests/fixtures/schema/v14.sql")),
    ];
    for (name, sql) in fixtures {
        let before = Connection::open_in_memory().unwrap();
        before.execute_batch(sql).expect(name);
        let seeded = seed_one_row_per_table(&before, name);
        let table_count = user_tables(&before).len();
        assert!(
            seeded.len() * 2 >= table_count,
            "{name}: synthetic rows went into only {seeded:?} of {table_count} tables"
        );

        let after = Connection::open_in_memory().unwrap();
        after.execute_batch(sql).expect(name);
        let reseeded = seed_one_row_per_table(&after, name);
        assert_eq!(seeded, reseeded, "{name}: seeding must be deterministic");
        if name == "v1" {
            Database::set_user_version(&after, 1).unwrap();
        }
        Database::initialize_schema_on_conn(&after)
            .unwrap_or_else(|e| panic!("{name} migration failed: {e}"));
        assert_eq!(Database::get_user_version(&after).unwrap(), SCHEMA_VERSION);

        let checked = assert_rows_preserved(name, &before, &after);
        assert!(checked > 0, "{name}: no rows compared");
        assert_pre_v3_skills_snapshotted(name, &before, &after);
    }
}

/// QA-05: sync dumps written by the 3.13, 3.15, 3.16 and 3.17 exporters
/// import into the current version with every row intact.
#[test]
fn sync_dumps_from_earlier_releases_preserve_all_rows() {
    let dumps: [(&str, &str); 5] = [
        (
            "3.13.0",
            include_str!("../../tests/fixtures/sync/export-3.13.0.sql"),
        ),
        (
            "3.15.0",
            include_str!("../../tests/fixtures/sync/export-3.15.0.sql"),
        ),
        (
            "3.16.5",
            include_str!("../../tests/fixtures/sync/export-3.16.5.sql"),
        ),
        (
            "3.16.5-v14",
            include_str!("../../tests/fixtures/sync/export-3.16.5-v14.sql"),
        ),
        (
            "3.17.0",
            include_str!("../../tests/fixtures/sync/export-3.17.0.sql"),
        ),
    ];
    for (version, dump) in dumps {
        // The dump exactly as the old version wrote it.
        let before = Connection::open_in_memory().unwrap();
        before.execute_batch(dump).expect(version);
        assert!(
            table_rows(
                &before,
                "providers",
                &["id".to_string(), "app_type".to_string()]
            )
            .contains(&"'legacy'|'claude'".to_string()),
            "{version}: fixture must carry the legacy provider"
        );

        let db = Database::memory().unwrap();
        db.import_sql_string(dump)
            .unwrap_or_else(|e| panic!("{version} import failed: {e}"));
        let conn = db.conn.lock().unwrap();
        assert_eq!(Database::get_user_version(&conn).unwrap(), SCHEMA_VERSION);
        let checked = assert_rows_preserved(version, &before, &conn);
        assert!(checked >= 4, "{version}: only {checked} rows compared");
    }
}

/// FIX-11: opening the database and kicking off startup maintenance must not
/// prune, roll up, vacuum or back up synchronously; that work only happens on
/// the delayed background thread, and at most once per 24 h.
#[test]
#[serial_test::serial]
fn init_and_startup_do_no_maintenance_synchronously() {
    let home = tempfile::tempdir().unwrap();
    let prev = std::env::var("CC_SWITCH_TEST_HOME").ok();
    std::env::set_var("CC_SWITCH_TEST_HOME", home.path());
    crate::settings::update_settings(crate::settings::AppSettings {
        backup_interval_hours: Some(0),
        ..Default::default()
    })
    .unwrap();

    let db_path = home.path().join("startup.db");
    let old_ts = chrono::Utc::now().timestamp() - 40 * 86400;
    let insert_old = |db: &Database, id: &str| {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_request_logs (
                request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_micros,
                latency_ms, status_code, created_at
            ) VALUES (?1, 'p1', 'claude', 'claude-3', 100, 50, 10000, 100, 200, ?2)",
            params![id, old_ts],
        )
        .unwrap();
    };
    let count = |db: &Database| -> i64 {
        let conn = db.conn.lock().unwrap();
        conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
            .unwrap()
    };
    {
        let db = Database::init_at(&db_path).unwrap();
        insert_old(&db, "old-req");
    }

    // Re-open: init must leave the 40-day-old row alone.
    let db = std::sync::Arc::new(Database::init_at(&db_path).unwrap());
    assert_eq!(count(&db), 1, "Database::init must not prune");

    // Startup only schedules the work; nothing has run when it returns.
    let handle = Database::spawn_startup_maintenance_after(
        db.clone(),
        std::time::Duration::from_millis(300),
    )
    .unwrap();
    assert_eq!(count(&db), 1, "startup must not prune synchronously");
    assert_eq!(db.get_setting(STARTUP_MAINTENANCE_KEY).unwrap(), None);

    // The delayed path does the work and records when it ran.
    handle.join().unwrap();
    assert_eq!(count(&db), 0, "delayed maintenance prunes old rows");
    assert!(db.get_setting(STARTUP_MAINTENANCE_KEY).unwrap().is_some());

    // Within 24 h a second startup skips maintenance entirely.
    insert_old(&db, "old-req-2");
    Database::spawn_startup_maintenance_after(db.clone(), std::time::Duration::ZERO)
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(count(&db), 1, "maintenance runs at most once per 24 h");

    match prev {
        Some(v) => std::env::set_var("CC_SWITCH_TEST_HOME", v),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    }
}
