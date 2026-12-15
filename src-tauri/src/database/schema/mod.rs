//! Schema 定义和迁移
//!
//! 负责数据库表结构的创建和版本迁移：
//! - [`ddl`]：当前版本的完整表结构；
//! - [`migrations`]：按版本拆分的历史迁移及其注册表；
//! - [`pricing_seed`]：内置模型定价种子与修复数据。

mod ddl;
mod migrations;
mod pricing_seed;

#[cfg(test)]
pub(crate) use pricing_seed::MODEL_PRICING_SEED_REVISION;

use super::{Database, SCHEMA_VERSION};
use crate::error::AppError;
use rusqlite::Connection;

#[cfg(test)]
thread_local! {
    /// 测试专用：让迁移在从指定版本升级时失败，用于验证迁移的原子性。
    pub(crate) static FAIL_MIGRATION_FROM_VERSION: std::cell::Cell<Option<i32>> =
        const { std::cell::Cell::new(None) };
}

impl Database {
    /// 在指定连接上应用 Schema 迁移
    pub(crate) fn apply_schema_migrations_on_conn(conn: &Connection) -> Result<(), AppError> {
        conn.execute("SAVEPOINT schema_migration;", [])
            .map_err(|e| AppError::Database(format!("开启迁移 savepoint 失败: {e}")))?;

        let mut version = Self::get_user_version(conn)?;

        if version > SCHEMA_VERSION {
            conn.execute("ROLLBACK TO schema_migration;", []).ok();
            conn.execute("RELEASE schema_migration;", []).ok();
            return Err(Self::future_schema_version_error(version));
        }

        let result = (|| {
            while version < SCHEMA_VERSION {
                #[cfg(test)]
                if FAIL_MIGRATION_FROM_VERSION.with(|v| v.get()) == Some(version) {
                    return Err(AppError::Database(format!(
                        "injected migration failure at v{version}"
                    )));
                }
                let Some(migration) = migrations::find(version) else {
                    return Err(AppError::Database(format!(
                        "未知的数据库版本 {version}，无法迁移到 {SCHEMA_VERSION}"
                    )));
                };
                log::info!("{}", migration.description);
                (migration.run)(conn)?;
                Self::set_user_version(conn, migration.from_version + 1)?;
                version = Self::get_user_version(conn)?;
            }
            Ok(())
        })();

        match result {
            Ok(_) => {
                conn.execute("RELEASE schema_migration;", [])
                    .map_err(|e| AppError::Database(format!("提交迁移 savepoint 失败: {e}")))?;
                Ok(())
            }
            Err(e) => {
                conn.execute("ROLLBACK TO schema_migration;", []).ok();
                conn.execute("RELEASE schema_migration;", []).ok();
                Err(e)
            }
        }
    }

    pub(crate) fn get_user_version(conn: &Connection) -> Result<i32, AppError> {
        conn.query_row("PRAGMA user_version;", [], |row| row.get(0))
            .map_err(|e| AppError::Database(format!("读取 user_version 失败: {e}")))
    }

    pub(crate) fn set_user_version(conn: &Connection, version: i32) -> Result<(), AppError> {
        if version < 0 {
            return Err(AppError::Database("user_version 不能为负数".to_string()));
        }
        let sql = format!("PRAGMA user_version = {version};");
        conn.execute(&sql, [])
            .map_err(|e| AppError::Database(format!("写入 user_version 失败: {e}")))?;
        Ok(())
    }

    fn create_request_logs_usage_indexes_if_supported(conn: &Connection) -> Result<(), AppError> {
        if !Self::table_exists(conn, "proxy_request_logs")? {
            return Ok(());
        }

        let has_app_type = Self::has_column(conn, "proxy_request_logs", "app_type")?;
        let has_created_at = Self::has_column(conn, "proxy_request_logs", "created_at")?;
        if has_app_type && has_created_at {
            conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_request_logs_app_created_at
                 ON proxy_request_logs(app_type, created_at DESC)",
                [],
            )
            .map_err(|e| AppError::Database(format!("创建使用量应用时间索引失败: {e}")))?;
        }

        let required_columns = [
            "app_type",
            "data_source",
            "input_tokens",
            "output_tokens",
            "cache_read_tokens",
            "created_at",
            "cache_creation_tokens",
        ];
        for column in required_columns {
            if !Self::has_column(conn, "proxy_request_logs", column)? {
                return Ok(());
            }
        }

        conn.execute("DROP INDEX IF EXISTS idx_request_logs_dedup_lookup", [])
            .map_err(|e| AppError::Database(format!("删除旧使用量去重索引失败: {e}")))?;

        // 查询层为了兼容历史 NULL data_source 行，会使用
        // COALESCE(data_source, 'proxy')。普通 data_source 索引无法匹配该表达式，
        // 会让跨源去重子查询退化成大量扫描；表达式索引让 SQLite 能按同一表达式查找。
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_request_logs_dedup_lookup_expr
             ON proxy_request_logs(app_type, COALESCE(data_source, 'proxy'), input_tokens,
                                   output_tokens, cache_read_tokens, created_at,
                                   cache_creation_tokens)",
            [],
        )
        .map_err(|e| AppError::Database(format!("创建使用量去重表达式索引失败: {e}")))?;
        Ok(())
    }

    fn validate_identifier(s: &str, kind: &str) -> Result<(), AppError> {
        if s.is_empty() {
            return Err(AppError::Database(format!("{kind} 不能为空")));
        }
        if !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(AppError::Database(format!(
                "非法{kind}: {s}，仅允许字母、数字和下划线"
            )));
        }
        Ok(())
    }

    pub(crate) fn table_exists(conn: &Connection, table: &str) -> Result<bool, AppError> {
        Self::validate_identifier(table, "表名")?;

        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table'")
            .map_err(|e| AppError::Database(format!("读取表名失败: {e}")))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(format!("查询表名失败: {e}")))?;
        while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
            let name: String = row
                .get(0)
                .map_err(|e| AppError::Database(format!("解析表名失败: {e}")))?;
            if name.eq_ignore_ascii_case(table) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn has_column(
        conn: &Connection,
        table: &str,
        column: &str,
    ) -> Result<bool, AppError> {
        Self::validate_identifier(table, "表名")?;
        Self::validate_identifier(column, "列名")?;

        let sql = format!("PRAGMA table_info(\"{table}\");");
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| AppError::Database(format!("读取表结构失败: {e}")))?;
        let mut rows = stmt
            .query([])
            .map_err(|e| AppError::Database(format!("查询表结构失败: {e}")))?;
        while let Some(row) = rows.next().map_err(|e| AppError::Database(e.to_string()))? {
            let name: String = row
                .get(1)
                .map_err(|e| AppError::Database(format!("读取列名失败: {e}")))?;
            if name.eq_ignore_ascii_case(column) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn add_column_if_missing(
        conn: &Connection,
        table: &str,
        column: &str,
        definition: &str,
    ) -> Result<bool, AppError> {
        Self::validate_identifier(table, "表名")?;
        Self::validate_identifier(column, "列名")?;

        if !Self::table_exists(conn, table)? {
            return Err(AppError::Database(format!(
                "表 {table} 不存在，无法添加列 {column}"
            )));
        }
        if Self::has_column(conn, table, column)? {
            return Ok(false);
        }

        let sql = format!("ALTER TABLE \"{table}\" ADD COLUMN \"{column}\" {definition};");
        conn.execute(&sql, [])
            .map_err(|e| AppError::Database(format!("为表 {table} 添加列 {column} 失败: {e}")))?;
        log::info!("已为表 {table} 添加缺失列 {column}");
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CCS-221: Grok Build usage that the cost backfill billed with the old
    /// rule (all of input_tokens at the input price) is re-priced; usage priced
    /// live, other apps, rows priced at another price, rollups that match
    /// neither rule and rollups that fit at several multipliers are left alone,
    /// and a second run changes nothing.
    #[test]
    fn migrate_v17_to_v18_reprices_grokbuild_usage_overbilled_by_backfill() -> Result<(), AppError>
    {
        use rusqlite::params;

        let conn = Connection::open_in_memory()?;
        Database::create_tables_on_conn(&conn)?;
        // Per million tokens: input 3, output 15, cache read 0.75, cache write 3.75.
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million,
                 output_cost_per_million, cache_read_cost_per_million,
                 cache_creation_cost_per_million)
             VALUES ('ccs221-grok', 'Grok', '3', '15', '0.75', '3.75')",
            [],
        )?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
             VALUES ('p2', 'grokbuild', 'P2', '{}', '{\"costMultiplier\":\"1.5\"}')",
            [],
        )?;
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
             VALUES ('p3', 'grokbuild', 'P3', '{}', '{\"costMultiplier\":\"1.0001\"}')",
            [],
        )?;
        // 1000 input tokens including 600 cache reads and 100 cache writes,
        // 200 output tokens, multiplier 2.
        let insert_log = |id: &str, app: &str, costs: [&str; 5]| {
            conn.execute(
                "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                     input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                     input_token_semantics, input_cost_usd, output_cost_usd,
                     cache_read_cost_usd, cache_creation_cost_usd, total_cost_usd,
                     latency_ms, status_code, cost_multiplier, created_at)
                 VALUES (?1, 'p1', ?2, 'ccs221-grok', 1000, 200, 600, 100, 1,
                         ?3, ?4, ?5, ?6, ?7, 10, 200, '2', 1)",
                params![id, app, costs[0], costs[1], costs[2], costs[3], costs[4]],
            )
        };
        let old_rule = ["0.003000", "0.003000", "0.000450", "0.000375", "0.013650"];
        let corrected = ["0.000900", "0.003000", "0.000450", "0.000375", "0.009450"];
        insert_log("backfilled", "grokbuild", old_rule)?;
        insert_log("live", "grokbuild", corrected)?;
        insert_log("codex", "codex", old_rule)?;
        // Old rule, but at an input price of 4: not provably this backfill's result.
        insert_log(
            "other-price",
            "grokbuild",
            ["0.004000", "0.003000", "0.000450", "0.000375", "0.015650"],
        )?;
        // Two requests: 600 fresh input, 1200 cache reads, 200 cache writes, 400
        // output. Old rule: 0.01365 per unit of multiplier; corrected: 0.00945.
        let insert_rollup = |date: &str, provider: &str, total: &str| {
            conn.execute(
                "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model,
                     request_count, success_count, input_tokens, output_tokens,
                     cache_read_tokens, cache_creation_tokens, input_token_semantics,
                     total_cost_usd)
                 VALUES (?1, 'grokbuild', ?2, 'ccs221-grok', 2, 2, 600, 400, 1200, 200, 2, ?3)",
                params![date, provider, total],
            )
        };
        insert_rollup("2026-01-01", "p1", "0.01365")?;
        insert_rollup("2026-01-02", "p1", "0.00945")?;
        insert_rollup("2026-01-03", "p1", "0.0123")?;
        // p2's multiplier 1.5 comes from its provider settings.
        insert_rollup("2026-01-01", "p2", "0.020475")?;
        // p3's old-rule total fits at both 1 and 1.0001 within the tolerance:
        // which multiplier was billed is unknown, so it is not re-priced.
        insert_rollup("2026-01-01", "p3", "0.01365")?;

        let logs = |conn: &Connection| -> Result<Vec<(String, [String; 5])>, AppError> {
            let mut stmt = conn.prepare(
                "SELECT request_id, input_cost_usd, output_cost_usd, cache_read_cost_usd,
                        cache_creation_cost_usd, total_cost_usd
                 FROM proxy_request_logs ORDER BY request_id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?],
                ))
            })?;
            Ok(rows.collect::<Result<_, _>>()?)
        };
        let rollups = |conn: &Connection| -> Result<Vec<(String, String, String)>, AppError> {
            let mut stmt = conn.prepare(
                "SELECT date, provider_id, total_cost_usd FROM usage_daily_rollups
                 ORDER BY date, provider_id",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            Ok(rows.collect::<Result<_, _>>()?)
        };
        let costs = |values: [&str; 5]| values.map(str::to_string);
        let rollup = |date: &str, provider: &str, total: &str| {
            (date.to_string(), provider.to_string(), total.to_string())
        };

        Database::set_user_version(&conn, 17)?;
        Database::apply_schema_migrations_on_conn(&conn)?;

        assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
        assert_eq!(
            logs(&conn)?,
            vec![
                ("backfilled".to_string(), costs(corrected)),
                ("codex".to_string(), costs(old_rule)),
                ("live".to_string(), costs(corrected)),
                (
                    "other-price".to_string(),
                    costs(["0.004000", "0.003000", "0.000450", "0.000375", "0.015650"])
                ),
            ]
        );
        assert_eq!(
            rollups(&conn)?,
            vec![
                rollup("2026-01-01", "p1", "0.009450"),
                rollup("2026-01-01", "p2", "0.014175"),
                rollup("2026-01-01", "p3", "0.01365"),
                rollup("2026-01-02", "p1", "0.00945"),
                rollup("2026-01-03", "p1", "0.0123"),
            ]
        );

        // Running the migration again (e.g. on a restored copy) changes nothing.
        let (logs_before, rollups_before) = (logs(&conn)?, rollups(&conn)?);
        Database::set_user_version(&conn, 17)?;
        Database::apply_schema_migrations_on_conn(&conn)?;
        assert_eq!(logs(&conn)?, logs_before);
        assert_eq!(rollups(&conn)?, rollups_before);
        Ok(())
    }

    #[test]
    fn migrate_v16_to_v17_adds_session_sync_byte_cursor_columns() -> Result<(), AppError> {
        let conn = Connection::open_in_memory()?;
        conn.execute(
            "CREATE TABLE session_log_sync (
                file_path TEXT PRIMARY KEY,
                last_modified INTEGER NOT NULL,
                last_line_offset INTEGER NOT NULL DEFAULT 0,
                last_synced_at INTEGER NOT NULL
            )",
            [],
        )?;
        conn.execute(
            "INSERT INTO session_log_sync VALUES ('/a.jsonl', 5, 12, 7)",
            [],
        )?;
        Database::set_user_version(&conn, 16)?;

        Database::apply_schema_migrations_on_conn(&conn)?;

        assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
        let (lines, bytes, state, fp): (i64, Option<i64>, Option<String>, Option<String>) = conn
            .query_row(
                "SELECT last_line_offset, last_byte_offset, parser_state, first_line_fingerprint
                 FROM session_log_sync",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
        assert_eq!((lines, bytes, state, fp), (12, None, None, None));
        Ok(())
    }

    #[test]
    fn migrate_v12_to_v13_adds_input_token_semantics_columns() -> Result<(), AppError> {
        let conn = Connection::open_in_memory()?;
        conn.execute(
            "CREATE TABLE proxy_request_logs (request_id TEXT PRIMARY KEY)",
            [],
        )?;
        conn.execute(
            "CREATE TABLE usage_daily_rollups (date TEXT PRIMARY KEY)",
            [],
        )?;
        Database::set_user_version(&conn, 12)?;

        Database::apply_schema_migrations_on_conn(&conn)?;

        assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
        assert!(Database::has_column(
            &conn,
            "proxy_request_logs",
            "input_token_semantics"
        )?);
        assert!(Database::has_column(
            &conn,
            "usage_daily_rollups",
            "input_token_semantics"
        )?);
        let log_default: i64 = conn.query_row(
            "SELECT dflt_value = '0' FROM pragma_table_info('proxy_request_logs')
             WHERE name = 'input_token_semantics'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(log_default, 1);

        Ok(())
    }

    #[test]
    fn migrate_v13_to_v14_adds_grokbuild_proxy_row_and_preserves_values() -> Result<(), AppError> {
        let conn = Connection::open_in_memory()?;
        Database::create_tables_on_conn(&conn)?;
        conn.execute("DELETE FROM proxy_config WHERE app_type = 'grokbuild'", [])?;
        conn.execute(
            "UPDATE proxy_config SET enabled = 1, max_retries = 9 WHERE app_type = 'codex'",
            [],
        )?;
        Database::set_user_version(&conn, 13)?;

        Database::apply_schema_migrations_on_conn(&conn)?;

        assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
        let grok_rows: i64 = conn.query_row(
            "SELECT COUNT(*) FROM proxy_config WHERE app_type = 'grokbuild'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(grok_rows, 1);
        let codex_values: (i64, i64) = conn.query_row(
            "SELECT enabled, max_retries FROM proxy_config WHERE app_type = 'codex'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(codex_values, (1, 9));

        Ok(())
    }

    #[test]
    fn migrate_v15_to_v16_normalizes_pricing_ids_and_keeps_user_row() -> Result<(), AppError> {
        let conn = Connection::open_in_memory()?;
        Database::create_tables_on_conn(&conn)?;
        conn.execute_batch(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('glm-4.5-air', 'seed', '1', '2');
             INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('GLM-4.5-Air', 'mine', '7', '8');
             INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('Kimi-K2-Instruct', 'Kimi', '3', '4');",
        )?;
        Database::set_user_version(&conn, 15)?;

        Database::apply_schema_migrations_on_conn(&conn)?;

        assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
        let not_lower: i64 = conn.query_row(
            "SELECT COUNT(*) FROM model_pricing WHERE model_id <> lower(model_id)",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(not_lower, 0);
        let glm: Vec<(String, String, String)> = conn
            .prepare(
                "SELECT model_id, display_name, input_cost_per_million FROM model_pricing
                 WHERE lower(model_id) = 'glm-4.5-air'",
            )?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<Result<_, _>>()?;
        assert_eq!(
            glm,
            vec![(
                "glm-4.5-air".to_string(),
                "mine".to_string(),
                "7".to_string()
            )]
        );
        let kimi: i64 = conn.query_row(
            "SELECT COUNT(*) FROM model_pricing WHERE model_id = 'kimi-k2-instruct'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(kimi, 1);
        Ok(())
    }

    #[test]
    fn migrate_v14_to_v15_adds_grokbuild_skill_and_mcp_flags() -> Result<(), AppError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "CREATE TABLE mcp_servers (
                id TEXT PRIMARY KEY,
                enabled_codex BOOLEAN NOT NULL DEFAULT 0
            );
            CREATE TABLE skills (
                id TEXT PRIMARY KEY,
                enabled_codex BOOLEAN NOT NULL DEFAULT 0
            );",
        )?;
        conn.execute(
            "INSERT INTO mcp_servers (id, enabled_codex) VALUES ('mcp-1', 1)",
            [],
        )?;
        conn.execute(
            "INSERT INTO skills (id, enabled_codex) VALUES ('skill-1', 1)",
            [],
        )?;
        Database::set_user_version(&conn, 14)?;

        Database::apply_schema_migrations_on_conn(&conn)?;

        assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
        assert!(Database::has_column(
            &conn,
            "mcp_servers",
            "enabled_grokbuild"
        )?);
        assert!(Database::has_column(&conn, "skills", "enabled_grokbuild")?);
        let mcp_values: (i64, i64) = conn.query_row(
            "SELECT enabled_codex, enabled_grokbuild FROM mcp_servers WHERE id = 'mcp-1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let skill_values: (i64, i64) = conn.query_row(
            "SELECT enabled_codex, enabled_grokbuild FROM skills WHERE id = 'skill-1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        assert_eq!(mcp_values, (1, 0));
        assert_eq!(skill_values, (1, 0));

        Ok(())
    }

    #[test]
    fn migration_registry_is_contiguous_up_to_schema_version() {
        assert_eq!(migrations::MIGRATIONS.len(), SCHEMA_VERSION as usize);
        for (index, migration) in migrations::MIGRATIONS.iter().enumerate() {
            assert_eq!(migration.from_version, index as i32);
            assert!(std::ptr::eq(
                migrations::find(migration.from_version).unwrap(),
                migration
            ));
        }
        assert!(migrations::find(-1).is_none());
        assert!(migrations::find(SCHEMA_VERSION).is_none());
    }

    fn assert_decimal(model_id: &str, value: &str) {
        let parsed = value
            .parse::<rust_decimal::Decimal>()
            .unwrap_or_else(|e| panic!("{model_id}: price {value:?} is not a decimal: {e}"));
        assert!(
            parsed >= rust_decimal::Decimal::ZERO,
            "{model_id}: negative price {value}"
        );
    }

    #[test]
    fn model_pricing_seed_data_is_valid() {
        let mut ids = std::collections::HashSet::new();
        for &(model_id, display_name, input, output, cache_read, cache_creation) in
            pricing_seed::MODEL_PRICING_SEED
        {
            assert!(!model_id.is_empty() && !display_name.is_empty());
            assert_eq!(
                model_id,
                model_id.trim().to_lowercase(),
                "seed id must be lowercase"
            );
            assert!(ids.insert(model_id), "duplicate seed id {model_id}");
            for price in [input, output, cache_read, cache_creation] {
                assert_decimal(model_id, price);
            }
        }

        let mut repair_ids = std::collections::HashSet::new();
        for &(
            model_id,
            display_name,
            input,
            output,
            cache_read,
            cache_creation,
            oi,
            oo,
            ocr,
            occ,
        ) in pricing_seed::MODEL_PRICING_REPAIRS
        {
            assert!(!display_name.is_empty());
            assert_eq!(model_id, model_id.trim().to_lowercase());
            assert!(
                repair_ids.insert(model_id),
                "duplicate repair id {model_id}"
            );
            for price in [input, output, cache_read, cache_creation, oi, oo, ocr, occ] {
                assert_decimal(model_id, price);
            }
        }
    }
}
