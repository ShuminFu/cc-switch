use super::*;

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
fn migrate_v17_to_v18_adds_usage_missing_flag() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE proxy_request_logs (
                request_id TEXT PRIMARY KEY,
                provider_id TEXT NOT NULL
            );
            INSERT INTO proxy_request_logs (request_id, provider_id) VALUES ('r', 'p');",
    )?;
    Database::set_user_version(&conn, 17)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    let flag: i64 = conn.query_row("SELECT usage_missing FROM proxy_request_logs", [], |r| {
        r.get(0)
    })?;
    assert_eq!(flag, 0);
    Ok(())
}

#[test]
fn migrate_v20_to_v21_adds_inbound_key_limits() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE inbound_api_keys (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                key_hash TEXT NOT NULL UNIQUE,
                key_prefix TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                daily_budget_usd REAL,
                monthly_budget_usd REAL,
                allowed_models TEXT NOT NULL DEFAULT '[]',
                created_at INTEGER NOT NULL
            );
            INSERT INTO inbound_api_keys (id, name, key_hash, key_prefix, created_at)
            VALUES ('k', 'old', 'h', 'ccsk-', 1);",
    )?;
    Database::set_user_version(&conn, 20)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    for column in [
        "rpm",
        "tpm",
        "max_concurrency",
        "expires_at",
        "allowed_apps",
        "last_used_at",
        "previous_key_hash",
        "previous_valid_until",
    ] {
        assert!(
            Database::has_column(&conn, "inbound_api_keys", column)?,
            "{column}"
        );
    }
    let apps: String = conn.query_row("SELECT allowed_apps FROM inbound_api_keys", [], |r| {
        r.get(0)
    })?;
    assert_eq!(apps, "[]", "existing keys may call every app");
    Ok(())
}

#[test]
fn migrate_v19_to_v20_adds_inbound_keys() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE proxy_request_logs (
                request_id TEXT PRIMARY KEY,
                provider_id TEXT NOT NULL
            );
            INSERT INTO proxy_request_logs (request_id, provider_id) VALUES ('r', 'p');",
    )?;
    Database::set_user_version(&conn, 19)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    let key: Option<String> =
        conn.query_row("SELECT inbound_key_id FROM proxy_request_logs", [], |r| {
            r.get(0)
        })?;
    assert_eq!(key, None, "existing rows have no key");
    assert!(Database::table_exists(&conn, "inbound_api_keys")?);
    Ok(())
}

#[test]
fn migrate_v16_to_v17_adds_endpoint_last_used() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE provider_endpoints (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                provider_id TEXT NOT NULL,
                app_type TEXT NOT NULL,
                url TEXT NOT NULL,
                added_at INTEGER
            );
            INSERT INTO provider_endpoints (provider_id, app_type, url, added_at)
                VALUES ('p', 'claude', 'https://e', 1);",
    )?;
    Database::set_user_version(&conn, 16)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    assert!(Database::has_column(
        &conn,
        "provider_endpoints",
        "last_used"
    )?);
    let last_used: Option<i64> =
        conn.query_row("SELECT last_used FROM provider_endpoints", [], |r| r.get(0))?;
    assert_eq!(last_used, None);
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

/// CCS-1012: v21 -> v22 keeps every rollup row and adds the inbound key to
/// the rollup key (existing rows belong to no key).
#[test]
fn migrate_v21_to_v22_adds_the_key_to_rollups() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    Database::create_tables_on_conn(&conn)?;
    conn.execute_batch(
        "DROP TABLE usage_daily_rollups;
         CREATE TABLE usage_daily_rollups (
             date TEXT NOT NULL, app_type TEXT NOT NULL, provider_id TEXT NOT NULL,
             model TEXT NOT NULL, request_model TEXT NOT NULL DEFAULT '',
             pricing_model TEXT NOT NULL DEFAULT '',
             request_count INTEGER NOT NULL DEFAULT 0, success_count INTEGER NOT NULL DEFAULT 0,
             input_tokens INTEGER NOT NULL DEFAULT 0, output_tokens INTEGER NOT NULL DEFAULT 0,
             cache_read_tokens INTEGER NOT NULL DEFAULT 0,
             cache_creation_tokens INTEGER NOT NULL DEFAULT 0,
             input_token_semantics INTEGER NOT NULL DEFAULT 0,
             total_cost_usd TEXT NOT NULL DEFAULT '0', avg_latency_ms INTEGER NOT NULL DEFAULT 0,
             PRIMARY KEY (date, app_type, provider_id, model, request_model, pricing_model));
         INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, request_count,
             total_cost_usd) VALUES ('2026-01-02', 'claude', 'p', 'm', 7, '1.5');",
    )?;
    Database::set_user_version(&conn, 21)?;

    Database::apply_schema_migrations_on_conn(&conn)?;

    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    let (count, cost, key): (i64, String, String) = conn.query_row(
        "SELECT request_count, total_cost_usd, inbound_key_id FROM usage_daily_rollups",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!((count, cost.as_str(), key.as_str()), (7, "1.5", ""));
    // The same day and model may now hold one row per key.
    conn.execute(
        "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, inbound_key_id)
         VALUES ('2026-01-02', 'claude', 'p', 'm', 'k1')",
        [],
    )?;
    Ok(())
}
