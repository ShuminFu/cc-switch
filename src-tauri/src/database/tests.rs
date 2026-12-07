//! 数据库模块测试
//!
//! 包含 Schema 迁移和基本功能的测试。

use super::*;
use crate::app_config::MultiAppConfig;
use crate::provider::{Provider, ProviderManager};
use indexmap::IndexMap;
use rusqlite::{params, Connection};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap};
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

    Database::create_tables_on_conn(&conn).expect("create tables");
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

    Database::create_tables_on_conn(&conn).expect("create tables should repair marker");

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
    Database::create_tables_on_conn(&conn).expect("repair is idempotent");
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

    Database::create_tables_on_conn(&conn).expect("create tables should repair proxy_config");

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

fn insert_provider_with_raw_meta(
    db: &Database,
    app_type: &str,
    id: &str,
    category: Option<&str>,
    meta: &str,
) {
    let conn = db.conn.lock().expect("lock conn");
    conn.execute(
        "INSERT INTO providers (id, app_type, name, settings_config, category, meta, is_current)
         VALUES (?1, ?2, ?3, '{}', ?4, ?5, 1)",
        params![id, app_type, format!("Provider {id}"), category, meta],
    )
    .expect("insert provider with raw meta");
}

fn raw_provider_meta(db: &Database, app_type: &str, id: &str) -> String {
    let conn = db.conn.lock().expect("lock conn");
    conn.query_row(
        "SELECT meta FROM providers WHERE id = ?1 AND app_type = ?2",
        params![id, app_type],
        |row| row.get(0),
    )
    .expect("read raw meta")
}

#[test]
fn save_and_load_provider_preserves_unknown_meta() {
    let db = Database::memory().expect("create memory db");
    let raw_meta = json!({
        "commonConfigEnabled": true,
        "costMultiplier": "1.5",
        "futureFlag": { "nested": [1, 2] },
        "claudeDesktopMode": "hybrid"
    });
    insert_provider_with_raw_meta(&db, "claude", "p1", None, &raw_meta.to_string());

    // list path → save → reload
    let providers = db.get_all_providers("claude").expect("list providers");
    let provider = providers.get("p1").expect("provider p1").clone();
    let meta = provider.meta.as_ref().expect("meta");
    assert_eq!(
        meta.common_config_enabled,
        Some(true),
        "known fields survive"
    );
    assert_eq!(meta.cost_multiplier.as_deref(), Some("1.5"));
    db.save_provider("claude", &provider)
        .expect("save provider");

    let stored: serde_json::Value =
        serde_json::from_str(&raw_provider_meta(&db, "claude", "p1")).expect("stored meta json");
    assert_eq!(
        stored, raw_meta,
        "unknown keys and variants must round-trip"
    );

    // single-row path
    let reloaded = db
        .get_provider_by_id("p1", "claude")
        .expect("get provider")
        .expect("provider exists");
    let meta = reloaded.meta.expect("meta");
    assert_eq!(meta.extra["futureFlag"], json!({ "nested": [1, 2] }));
    assert_eq!(meta.extra["claudeDesktopMode"], json!("hybrid"));
    assert_eq!(meta.cost_multiplier.as_deref(), Some("1.5"));
}

#[test]
fn save_provider_never_emits_duplicate_meta_keys() {
    let db = Database::memory().expect("create memory db");
    insert_provider_with_raw_meta(
        &db,
        "claude",
        "p1",
        None,
        &json!({ "claudeDesktopMode": "hybrid", "costMultiplier": "2" }).to_string(),
    );

    let mut provider = db
        .get_provider_by_id("p1", "claude")
        .expect("get provider")
        .expect("provider exists");
    let meta = provider.meta.as_mut().expect("meta");
    meta.claude_desktop_mode = Some(crate::provider::ClaudeDesktopMode::Direct);
    // Also shadow a key directly, as a caller might.
    meta.extra
        .insert("costMultiplier".to_string(), json!("stale"));
    meta.cost_multiplier = Some("3".to_string());
    db.save_provider("claude", &provider)
        .expect("save provider");

    let stored = raw_provider_meta(&db, "claude", "p1");
    assert_eq!(
        stored.matches("\"claudeDesktopMode\"").count(),
        1,
        "{stored}"
    );
    assert_eq!(stored.matches("\"costMultiplier\"").count(), 1, "{stored}");
    let value: serde_json::Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(value["claudeDesktopMode"], json!("direct"));
    assert_eq!(value["costMultiplier"], json!("3"));

    // Reloads through the typed fast path without falling back to defaults.
    let strict: crate::provider::ProviderMeta =
        serde_json::from_str(&stored).expect("stored meta parses strictly");
    assert_eq!(
        strict.claude_desktop_mode,
        Some(crate::provider::ClaudeDesktopMode::Direct)
    );
    let reloaded = db
        .get_provider_by_id("p1", "claude")
        .unwrap()
        .unwrap()
        .meta
        .unwrap();
    assert_eq!(reloaded.cost_multiplier.as_deref(), Some("3"));
    assert!(reloaded.extra.is_empty());
}

#[test]
fn get_current_omo_provider_tolerates_unknown_meta_variant() {
    let db = Database::memory().expect("create memory db");
    insert_provider_with_raw_meta(
        &db,
        "opencode",
        "omo-1",
        Some("omo"),
        &json!({ "claudeDesktopMode": "hybrid", "liveConfigManaged": true }).to_string(),
    );

    let provider = db
        .get_current_omo_provider("opencode", "omo")
        .expect("unknown variants must not break OMO lookup")
        .expect("current OMO provider");
    let meta = provider.meta.expect("meta");
    assert_eq!(meta.live_config_managed, Some(true));
    assert_eq!(meta.extra["claudeDesktopMode"], json!("hybrid"));
}

#[test]
fn provider_exists_checks_app_scope() {
    let db = Database::memory().expect("create memory db");
    let provider = Provider::with_id(
        "shared-id".to_string(),
        "Shared".to_string(),
        json!({"env": {}}),
        None,
    );
    db.save_provider("claude", &provider)
        .expect("save claude provider");

    assert!(db.provider_exists("shared-id", "claude").expect("exists"));
    assert!(!db.provider_exists("shared-id", "codex").expect("other app"));
    assert!(!db.provider_exists("missing", "claude").expect("missing id"));

    // A row whose JSON cannot be parsed still counts as existing.
    {
        let conn = db.conn.lock().expect("lock conn");
        conn.execute(
            "UPDATE providers SET settings_config = 'not json', meta = 'not json' WHERE id = ?1",
            params!["shared-id"],
        )
        .expect("corrupt row");
    }
    assert!(db
        .provider_exists("shared-id", "claude")
        .expect("exists despite corrupt json"));
}

#[test]
fn update_provider_meta_only_touches_meta_column() {
    type Row = (String, String, String, Option<String>, bool, bool);
    fn read_row(db: &Database, app_type: &str) -> Row {
        let conn = db.conn.lock().expect("lock conn");
        conn.query_row(
            "SELECT name, settings_config, meta, notes, is_current, in_failover_queue
             FROM providers WHERE id = 'p1' AND app_type = ?1",
            params![app_type],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .expect("read provider row")
    }
    fn endpoint_urls(db: &Database, app_type: &str) -> Vec<String> {
        let conn = db.conn.lock().expect("lock conn");
        let mut stmt = conn
            .prepare(
                "SELECT url FROM provider_endpoints WHERE provider_id = 'p1' AND app_type = ?1 ORDER BY url",
            )
            .expect("prepare endpoints query");
        let urls = stmt
            .query_map(params![app_type], |row| row.get::<_, String>(0))
            .expect("query endpoints")
            .collect::<Result<Vec<_>, _>>()
            .expect("collect endpoints");
        urls
    }

    let db = Database::memory().expect("create memory db");
    let mut provider = Provider::with_id(
        "p1".to_string(),
        "Claude P1".to_string(),
        json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "sk-p1" } }),
        None,
    );
    provider.notes = Some("keep me".to_string());
    db.save_provider("claude", &provider)
        .expect("save claude provider");
    db.set_current_provider("claude", "p1")
        .expect("set current");
    db.add_custom_endpoint("claude", "p1", "https://mirror.example")
        .expect("add endpoint");
    let codex = Provider::with_id(
        "p1".to_string(),
        "Codex P1".to_string(),
        json!({ "auth": {} }),
        None,
    );
    db.save_provider("codex", &codex)
        .expect("save codex provider");

    let claude_before = read_row(&db, "claude");
    let codex_before = read_row(&db, "codex");

    let mut meta = db
        .get_provider_by_id("p1", "claude")
        .expect("get provider")
        .expect("provider exists")
        .meta
        .expect("meta");
    meta.cost_multiplier = Some("2".to_string());
    // A shadowed unknown key is pruned, as save_provider does.
    meta.extra
        .insert("costMultiplier".to_string(), json!("stale"));
    // Endpoints carried in meta are ignored: they live in provider_endpoints.
    meta.custom_endpoints.insert(
        "https://ignored.example".to_string(),
        crate::settings::CustomEndpoint {
            url: "https://ignored.example".to_string(),
            added_at: 1,
            last_used: None,
        },
    );

    assert!(db
        .update_provider_meta("claude", "p1", &meta)
        .expect("update meta"));

    let claude_after = read_row(&db, "claude");
    assert_eq!(claude_after.0, claude_before.0, "name unchanged");
    assert_eq!(claude_after.1, claude_before.1, "settings_config unchanged");
    assert_eq!(claude_after.3, claude_before.3, "notes unchanged");
    assert_eq!(claude_after.4, claude_before.4, "is_current unchanged");
    assert_eq!(claude_after.5, claude_before.5, "failover flag unchanged");
    let stored = &claude_after.2;
    assert_eq!(stored.matches("\"costMultiplier\"").count(), 1, "{stored}");
    let stored_json: serde_json::Value = serde_json::from_str(stored).expect("meta json");
    assert_eq!(stored_json["costMultiplier"], json!("2"));
    assert!(
        stored_json.get("custom_endpoints").is_none(),
        "endpoints are never stored in meta: {stored}"
    );
    assert_eq!(
        endpoint_urls(&db, "claude"),
        vec!["https://mirror.example".to_string()]
    );

    assert_eq!(
        read_row(&db, "codex"),
        codex_before,
        "same id in another app untouched"
    );
    assert!(!db
        .update_provider_meta("claude", "missing", &meta)
        .expect("update missing row"));
}

/// Fresh `CC_SWITCH_TEST_HOME` (and optional app-config-dir override) for
/// `Database::init` tests; both are restored on drop. Use with `#[serial]`.
#[cfg(unix)]
struct InitTestHome {
    dir: tempfile::TempDir,
    old_test_home: Option<std::ffi::OsString>,
}

#[cfg(unix)]
impl InitTestHome {
    fn new() -> Self {
        let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
        let dir = tempfile::tempdir().expect("create test home");
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());
        Self { dir, old_test_home }
    }
}

#[cfg(unix)]
impl Drop for InitTestHome {
    fn drop(&mut self) {
        crate::app_store::set_app_config_dir_override_for_test(None);
        match self.old_test_home.take() {
            Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
    }
}

#[cfg(unix)]
fn mode_of(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777
}

#[cfg(unix)]
#[test]
#[serial_test::serial]
fn init_restricts_db_and_default_dir() {
    use std::os::unix::fs::PermissionsExt;
    let home = InitTestHome::new();
    let app_dir = home.dir.path().join(".cc-switch");
    let db_path = app_dir.join("cc-switch.db");

    {
        let _db = Database::init().expect("init fresh db");
    }
    assert_eq!(mode_of(&db_path), 0o600);
    assert_eq!(mode_of(&app_dir), 0o700);

    // An existing 0644 DB in a 0755 default dir (older versions) is tightened.
    std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o644)).expect("loosen db");
    std::fs::set_permissions(&app_dir, std::fs::Permissions::from_mode(0o755)).expect("loosen dir");
    {
        let _db = Database::init().expect("init existing db");
    }
    assert_eq!(mode_of(&db_path), 0o600);
    assert_eq!(mode_of(&app_dir), 0o700);
}

#[cfg(unix)]
#[test]
#[serial_test::serial]
fn init_leaves_override_dir_mode_unchanged() {
    use std::os::unix::fs::PermissionsExt;
    let home = InitTestHome::new();
    let override_dir = home.dir.path().join("custom-config");
    std::fs::create_dir_all(&override_dir).expect("create override dir");
    std::fs::set_permissions(&override_dir, std::fs::Permissions::from_mode(0o755))
        .expect("set override dir mode");
    crate::app_store::set_app_config_dir_override_for_test(Some(override_dir.clone()));

    {
        let _db = Database::init().expect("init db in override dir");
    }

    assert_eq!(mode_of(&override_dir), 0o755);
    assert_eq!(mode_of(&override_dir.join("cc-switch.db")), 0o600);
}

// ---------------------------------------------------------------------------
// Schema 一致性：全新安装 vs 升级安装 vs `Database::memory()`（DATA-17）
//
// 基线 = 生产环境的全新安装：空库上 `create_tables_on_conn` +
// `apply_schema_migrations_on_conn`（`create_tables` 不写 user_version，所以全新安装
// 也会在新建的表上跑完整条 v0→最新 迁移链）。升级安装则是在旧表上跑 `create_tables`
// 再从其存储的版本开始迁移。两者的列与显式索引必须一致；已知差异只能写进下面带注释
// 的白名单，且白名单条目过期（差异已消失）时测试同样失败。
// ---------------------------------------------------------------------------

/// 升级路径上已知、暂不修复的差异（`fixture`, `schema_diff` 条目）。
/// 每条都要说明原因，并在路线图里有对应的后续工作；不要为此新增迁移。
const KNOWN_DRIFT: &[(&str, &str)] = &[
    // migrate_v0_to_v1 只补它列出的列，不含 providers.website_url：v0 表若没有该列，
    // 升级后也不会有（create_tables 的 CREATE TABLE IF NOT EXISTS 不改已有表）。
    ("v0", "column providers.website_url: missing"),
    // 同上：migrate_v0_to_v1 补了 enabled_codex / enabled_gemini，却漏了 enabled_claude。
    ("v0", "column mcp_servers.enabled_claude: missing"),
];

/// `Database::memory()` 只跑 `create_tables` 不跑迁移，因此缺少只由迁移添加的列。
/// 必须与实际缺失的列完全一致：新增缺失列或条目过期都会让测试失败。
const MEMORY_MISSING_COLUMNS: &[&str] = &[
    // migrate_v1_to_v2 添加（供应商成本倍率），create_tables 的 providers 定义里没有。
    "providers.cost_multiplier",
    // migrate_v1_to_v2 添加（每日消费上限），create_tables 的 providers 定义里没有。
    "providers.limit_daily_usd",
    // migrate_v1_to_v2 添加（每月消费上限），create_tables 的 providers 定义里没有。
    "providers.limit_monthly_usd",
    // migrate_v1_to_v2 添加（供应商类型），create_tables 的 providers 定义里没有。
    "providers.provider_type",
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct ColumnShape {
    /// 大写后的声明类型
    col_type: String,
    notnull: bool,
    /// 去掉一层 `'…'` / `"…"` 引号后的默认值表达式
    default: Option<String>,
    pk: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IndexShape {
    unique: bool,
    /// 键列（按索引顺序）；表达式列记为 `<expr>`，降序列带 ` DESC`
    columns: Vec<String>,
    /// 部分索引的 WHERE 子句（空白已归一化）
    partial_where: Option<String>,
}

/// 一张表的形状：列按名排序（忽略列顺序：ADD COLUMN 迁移总是追加在末尾），
/// 外加显式创建的索引（忽略主键/UNIQUE 约束的自动索引）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct TableShape {
    columns: BTreeMap<String, ColumnShape>,
    indexes: BTreeMap<String, IndexShape>,
}

type SchemaSnapshot = BTreeMap<String, TableShape>;

fn strip_one_quote_level(value: &str) -> String {
    for quote in ['\'', '"'] {
        if value.len() >= 2 && value.starts_with(quote) && value.ends_with(quote) {
            return value[1..value.len() - 1].to_string();
        }
    }
    value.to_string()
}

fn normalize_whitespace(sql: &str) -> String {
    sql.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn partial_index_where(sql: &str) -> String {
    let normalized = normalize_whitespace(sql);
    match normalized.to_ascii_uppercase().rfind(" WHERE ") {
        Some(pos) => normalized[pos + " WHERE ".len()..].to_string(),
        None => normalized,
    }
}

fn query_strings(conn: &Connection, sql: &str) -> Vec<String> {
    conn.prepare(sql)
        .expect("prepare")
        .query_map([], |row| row.get(0))
        .expect("query")
        .collect::<Result<_, _>>()
        .expect("read rows")
}

fn table_columns(conn: &Connection, table: &str) -> BTreeMap<String, ColumnShape> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info(\"{table}\")"))
        .expect("prepare table_info");
    let columns = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(1)?,
                ColumnShape {
                    col_type: row.get::<_, String>(2)?.to_ascii_uppercase(),
                    notnull: row.get::<_, i64>(3)? != 0,
                    default: row
                        .get::<_, Option<String>>(4)?
                        .map(|value| strip_one_quote_level(&value)),
                    pk: row.get(5)?,
                },
            ))
        })
        .expect("query table_info")
        .collect::<Result<_, _>>()
        .expect("read table_info");
    columns
}

fn index_key_columns(conn: &Connection, index: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA index_xinfo(\"{index}\")"))
        .expect("prepare index_xinfo");
    let rows: Vec<(i64, Option<String>, bool, bool)> = stmt
        .query_map([], |row| {
            Ok((
                row.get(1)?,
                row.get(2)?,
                row.get::<_, i64>(3)? != 0,
                row.get::<_, i64>(5)? != 0,
            ))
        })
        .expect("query index_xinfo")
        .collect::<Result<_, _>>()
        .expect("read index_xinfo");
    rows.into_iter()
        .filter(|(_, _, _, is_key)| *is_key)
        .map(|(cid, name, desc, _)| {
            let column = match (cid, name) {
                (-2, _) => "<expr>".to_string(),
                (_, Some(name)) => name,
                (_, None) => "<rowid>".to_string(),
            };
            if desc {
                format!("{column} DESC")
            } else {
                column
            }
        })
        .collect()
}

fn table_indexes(conn: &Connection, table: &str) -> BTreeMap<String, IndexShape> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA index_list(\"{table}\")"))
        .expect("prepare index_list");
    let listed: Vec<(String, bool, String, bool)> = stmt
        .query_map([], |row| {
            Ok((
                row.get(1)?,
                row.get::<_, i64>(2)? != 0,
                row.get(3)?,
                row.get::<_, i64>(4)? != 0,
            ))
        })
        .expect("query index_list")
        .collect::<Result<_, _>>()
        .expect("read index_list");

    let mut indexes = BTreeMap::new();
    for (name, unique, origin, partial) in listed {
        // origin: c = CREATE INDEX；pk / u = 主键与 UNIQUE 约束的自动索引
        if origin != "c" || name.starts_with("sqlite_autoindex_") {
            continue;
        }
        let partial_where = partial.then(|| {
            let sql: String = conn
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type = 'index' AND name = ?1",
                    [&name],
                    |row| row.get(0),
                )
                .expect("read partial index sql");
            partial_index_where(&sql)
        });
        let columns = index_key_columns(conn, &name);
        indexes.insert(
            name,
            IndexShape {
                unique,
                columns,
                partial_where,
            },
        );
    }
    indexes
}

/// 用户表（不含 `sqlite_*`，如 `sqlite_sequence`）的列与显式索引快照。
fn schema_snapshot(conn: &Connection) -> SchemaSnapshot {
    query_strings(
        conn,
        "SELECT name FROM sqlite_master
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )
    .into_iter()
    .map(|table| {
        let shape = TableShape {
            columns: table_columns(conn, &table),
            indexes: table_indexes(conn, &table),
        };
        (table, shape)
    })
    .collect()
}

/// `expected` → `actual` 的差异，每条一行：`table t: missing|unexpected`、
/// `column t.c: missing|unexpected|<expected> != <actual>`、`index t.i: …`。
fn schema_diff(expected: &SchemaSnapshot, actual: &SchemaSnapshot) -> BTreeSet<String> {
    fn diff_maps<V: PartialEq + std::fmt::Debug>(
        kind: &str,
        table: &str,
        expected: &BTreeMap<String, V>,
        actual: &BTreeMap<String, V>,
        out: &mut BTreeSet<String>,
    ) {
        for name in expected.keys().chain(actual.keys()) {
            match (expected.get(name), actual.get(name)) {
                (Some(e), Some(a)) if e != a => {
                    out.insert(format!("{kind} {table}.{name}: {e:?} != {a:?}"));
                }
                (Some(_), None) => {
                    out.insert(format!("{kind} {table}.{name}: missing"));
                }
                (None, Some(_)) => {
                    out.insert(format!("{kind} {table}.{name}: unexpected"));
                }
                _ => {}
            }
        }
    }

    let empty = TableShape::default();
    let mut out = BTreeSet::new();
    for table in expected.keys().chain(actual.keys()) {
        let exp = expected.get(table);
        let act = actual.get(table);
        match (exp, act) {
            (Some(_), None) => {
                out.insert(format!("table {table}: missing"));
            }
            (None, Some(_)) => {
                out.insert(format!("table {table}: unexpected"));
            }
            _ => {}
        }
        let (exp, act) = (exp.unwrap_or(&empty), act.unwrap_or(&empty));
        diff_maps("column", table, &exp.columns, &act.columns, &mut out);
        diff_maps("index", table, &exp.indexes, &act.indexes, &mut out);
    }
    out
}

/// 断言差异与白名单完全一致：多出的差异与过期的白名单条目都会失败。
fn assert_diff_matches_allowlist(
    context: &str,
    diff: &BTreeSet<String>,
    allowed: &BTreeSet<String>,
) {
    let unexpected: Vec<&String> = diff.difference(allowed).collect();
    let stale: Vec<&String> = allowed.difference(diff).collect();
    assert!(
        unexpected.is_empty() && stale.is_empty(),
        "{context}: schema drift does not match the allowlist\n\
         new drift (fix the schema, or document it in the allowlist): {unexpected:#?}\n\
         stale allowlist entries (drift is gone, delete them): {stale:#?}"
    );
}

fn known_drift(fixture: &str) -> BTreeSet<String> {
    KNOWN_DRIFT
        .iter()
        .filter(|(f, _)| *f == fixture)
        .map(|(_, entry)| entry.to_string())
        .collect()
}

/// 与 `Database::init` 相同的连接设置。
fn production_like_conn() -> Connection {
    let conn = Connection::open_in_memory().expect("open memory db");
    conn.execute("PRAGMA foreign_keys = ON;", [])
        .expect("enable foreign keys");
    conn
}

/// 每次启动时 `Database::init` 对表结构做的事：建表、迁移、补齐内置定价。
fn run_startup_schema_steps(conn: &Connection) {
    Database::create_tables_on_conn(conn).expect("create tables");
    Database::apply_schema_migrations_on_conn(conn).expect("apply migrations");
    Database::ensure_model_pricing_seeded_on_conn(conn).expect("seed model pricing");
}

fn fresh_install_conn() -> Connection {
    let conn = production_like_conn();
    run_startup_schema_steps(&conn);
    conn
}

fn upgraded_install_conn(legacy_sql: &str, user_version: i32) -> Connection {
    let conn = production_like_conn();
    conn.execute_batch(legacy_sql).expect("seed legacy schema");
    Database::set_user_version(&conn, user_version).expect("set legacy user_version");
    run_startup_schema_steps(&conn);
    conn
}

fn row_count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM \"{table}\""), [], |row| {
        row.get(0)
    })
    .expect("count rows")
}

#[test]
fn fresh_and_migrated_v0_schemas_match() {
    let baseline = schema_snapshot(&fresh_install_conn());
    let migrated = upgraded_install_conn(LEGACY_SCHEMA_SQL, 0);
    assert_eq!(
        Database::get_user_version(&migrated).expect("user_version"),
        SCHEMA_VERSION
    );

    assert_diff_matches_allowlist(
        "v0 (LEGACY_SCHEMA_SQL) upgrade",
        &schema_diff(&baseline, &schema_snapshot(&migrated)),
        &known_drift("v0"),
    );
}

#[test]
fn fresh_and_migrated_v1_schemas_match() {
    let baseline = schema_snapshot(&fresh_install_conn());
    let migrated = upgraded_install_conn(V3_8_SCHEMA_V1_SQL, 1);
    assert_eq!(
        Database::get_user_version(&migrated).expect("user_version"),
        SCHEMA_VERSION
    );

    assert_diff_matches_allowlist(
        "v1 (V3_8_SCHEMA_V1_SQL) upgrade",
        &schema_diff(&baseline, &schema_snapshot(&migrated)),
        &known_drift("v1"),
    );
}

#[test]
fn migrations_are_idempotent() {
    // 每次启动都会在已是最新版本的库上再跑一遍 create_tables + 迁移
    for (label, conn) in [
        ("fresh install", fresh_install_conn()),
        ("v1 upgrade", upgraded_install_conn(V3_8_SCHEMA_V1_SQL, 1)),
    ] {
        let snapshot = schema_snapshot(&conn);
        let version = Database::get_user_version(&conn).expect("user_version");
        let pricing_rows = row_count(&conn, "model_pricing");
        let proxy_rows = row_count(&conn, "proxy_config");
        assert_eq!(version, SCHEMA_VERSION, "{label}");
        assert!(pricing_rows > 0, "{label}: model_pricing must be seeded");
        assert_eq!(proxy_rows, 4, "{label}: one proxy_config row per app");

        run_startup_schema_steps(&conn);

        let diff = schema_diff(&snapshot, &schema_snapshot(&conn));
        assert!(
            diff.is_empty(),
            "{label}: second run changed the schema: {diff:#?}"
        );
        assert_eq!(
            Database::get_user_version(&conn).expect("user_version"),
            version,
            "{label}"
        );
        assert_eq!(row_count(&conn, "model_pricing"), pricing_rows, "{label}");
        assert_eq!(row_count(&conn, "proxy_config"), proxy_rows, "{label}");
    }
}

#[test]
fn memory_schema_matches_production_except_allowlist() {
    let baseline = schema_snapshot(&fresh_install_conn());
    let db = Database::memory().expect("create memory db");
    let memory = {
        let conn = db.conn.lock().expect("lock conn");
        schema_snapshot(&conn)
    };

    // memory() 的每张表、每一列都必须存在于生产 schema 中
    for (table, shape) in &memory {
        let production = baseline
            .get(table)
            .unwrap_or_else(|| panic!("memory() table {table} does not exist in production"));
        for column in shape.columns.keys() {
            assert!(
                production.columns.contains_key(column),
                "memory() column {table}.{column} does not exist in production"
            );
        }
    }

    // 其余差异只允许是白名单里的缺失列（同名列的类型/默认值、索引都必须一致）
    let allowed: BTreeSet<String> = MEMORY_MISSING_COLUMNS
        .iter()
        .map(|column| format!("column {column}: missing"))
        .collect();
    assert_diff_matches_allowlist(
        "Database::memory()",
        &schema_diff(&baseline, &memory),
        &allowed,
    );
}
