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
    // Step-level test: the full chain drops these columns again in v22.
    Database::migrate_v14_to_v15(&conn)?;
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
fn migrate_v15_to_v16_creates_activity_table_idempotently() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    Database::migrate_v15_to_v16(&conn)?;
    Database::migrate_v15_to_v16(&conn)?;
    conn.execute(
        "INSERT INTO activity_events (kind, created_at) VALUES ('sync_done', 1)",
        [],
    )?;
    let (payload, read): (String, i64) =
        conn.query_row("SELECT payload, read FROM activity_events", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    assert_eq!(payload, "{}");
    assert_eq!(read, 0);
    Ok(())
}

#[test]
fn migrate_v18_to_v19_adds_project_dimension_and_keeps_rollups() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
            "CREATE TABLE proxy_request_logs (request_id TEXT PRIMARY KEY, created_at INTEGER);
             CREATE TABLE usage_daily_rollups (
                date TEXT NOT NULL, app_type TEXT NOT NULL, provider_id TEXT NOT NULL,
                model TEXT NOT NULL, request_model TEXT NOT NULL DEFAULT '',
                pricing_model TEXT NOT NULL DEFAULT '',
                request_count INTEGER NOT NULL DEFAULT 0,
                success_count INTEGER NOT NULL DEFAULT 0,
                input_tokens INTEGER NOT NULL DEFAULT 0,
                output_tokens INTEGER NOT NULL DEFAULT 0,
                cache_read_tokens INTEGER NOT NULL DEFAULT 0,
                cache_creation_tokens INTEGER NOT NULL DEFAULT 0,
                input_token_semantics INTEGER NOT NULL DEFAULT 0,
                total_cost_usd TEXT NOT NULL DEFAULT '0',
                avg_latency_ms INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (date, app_type, provider_id, model, request_model, pricing_model)
             );
             INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, request_count, total_cost_usd)
             VALUES ('2026-10-01', 'claude', 'p1', 'm', 4, '1.5');",
        )?;
    Database::set_user_version(&conn, 18)?;

    Database::apply_schema_migrations_on_conn(&conn)?;
    // Running it again is a no-op.
    Database::migrate_v18_to_v19(&conn)?;

    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    assert!(Database::has_column(
        &conn,
        "proxy_request_logs",
        "project_id"
    )?);
    let (project, count, cost): (String, i64, String) = conn.query_row(
        "SELECT project_id, request_count, total_cost_usd FROM usage_daily_rollups",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    assert_eq!((project.as_str(), count, cost.as_str()), ("", 4, "1.5"));
    // project_id is part of the key: the same day/model can hold one row per project.
    conn.execute(
            "INSERT INTO usage_daily_rollups (date, app_type, provider_id, model, project_id, request_count)
             VALUES ('2026-10-01', 'claude', 'p1', 'm', 'profile-a', 2)",
            [],
        )?;
    let rows: i64 = conn.query_row("SELECT COUNT(*) FROM usage_daily_rollups", [], |r| r.get(0))?;
    assert_eq!(rows, 2);
    let pk: i64 = conn.query_row(
        "SELECT pk FROM pragma_table_info('usage_daily_rollups') WHERE name = 'project_id'",
        [],
        |r| r.get(0),
    )?;
    assert!(pk > 0, "project_id must be part of the primary key");
    Ok(())
}

/// NX-04: v22 drops the legacy `enabled_<app>` columns. Rows that already
/// have enablement rows keep them (the table wins over stale columns);
/// rows without any get them from their columns; other data survives.
#[test]
fn migrate_v21_to_v22_drops_legacy_columns_and_keeps_enablement() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
            "CREATE TABLE mcp_servers (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, server_config TEXT NOT NULL,
                description TEXT, homepage TEXT, docs TEXT, tags TEXT NOT NULL DEFAULT '[]',
                enabled_claude BOOLEAN NOT NULL DEFAULT 0, enabled_codex BOOLEAN NOT NULL DEFAULT 0,
                enabled_gemini BOOLEAN NOT NULL DEFAULT 0, enabled_grokbuild BOOLEAN NOT NULL DEFAULT 0,
                enabled_opencode BOOLEAN NOT NULL DEFAULT 0, enabled_hermes BOOLEAN NOT NULL DEFAULT 0
            );
            CREATE TABLE skills (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, description TEXT, directory TEXT NOT NULL,
                repo_owner TEXT, repo_name TEXT, repo_branch TEXT DEFAULT 'main', readme_url TEXT,
                enabled_claude BOOLEAN NOT NULL DEFAULT 0, enabled_codex BOOLEAN NOT NULL DEFAULT 0,
                enabled_gemini BOOLEAN NOT NULL DEFAULT 0, enabled_grokbuild BOOLEAN NOT NULL DEFAULT 0,
                enabled_opencode BOOLEAN NOT NULL DEFAULT 0, enabled_hermes BOOLEAN NOT NULL DEFAULT 0,
                installed_at INTEGER NOT NULL DEFAULT 0, content_hash TEXT,
                updated_at INTEGER NOT NULL DEFAULT 0
            );
            INSERT INTO mcp_servers (id, name, server_config, tags, enabled_claude, enabled_hermes)
                VALUES ('with-rows', 'A', '{}', '[\"x\"]', 1, 0),
                       ('no-rows', 'B', '{\"command\":\"uvx\"}', '[]', 0, 1);
            INSERT INTO skills (id, name, directory, repo_owner, enabled_gemini, installed_at,
                                content_hash, updated_at)
                VALUES ('s1', 'Skill', 'skill', 'owner', 1, 7, 'abc', 9);",
        )?;
    Database::create_enablement_table(&conn)?;
    // 'with-rows' already has authoritative rows that disagree with its
    // stale legacy columns.
    conn.execute_batch(
        "INSERT INTO resource_app_enablement VALUES ('mcp', 'with-rows', 'claude', 0);
             INSERT INTO resource_app_enablement VALUES ('mcp', 'with-rows', 'codex', 1);",
    )?;

    Database::migrate_v21_to_v22(&conn)?;

    for table in ["mcp_servers", "skills"] {
        let legacy: Vec<String> = Database::table_columns(&conn, table)?
            .into_iter()
            .filter(|c| c.starts_with("enabled_"))
            .collect();
        assert!(legacy.is_empty(), "{table} still has {legacy:?}");
    }
    let enabled = |resource_type: &str, id: &str| -> Vec<String> {
        let mut stmt = conn
            .prepare(
                "SELECT app FROM resource_app_enablement
                     WHERE resource_type = ?1 AND resource_id = ?2 AND enabled = 1 ORDER BY app",
            )
            .unwrap();
        stmt.query_map([resource_type, id], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(enabled("mcp", "with-rows"), vec!["codex".to_string()]);
    assert_eq!(enabled("mcp", "no-rows"), vec!["hermes".to_string()]);
    assert_eq!(enabled("skill", "s1"), vec!["gemini".to_string()]);

    let (config, tags): (String, String) = conn.query_row(
        "SELECT server_config, tags FROM mcp_servers WHERE id = 'no-rows'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_eq!(config, "{\"command\":\"uvx\"}");
    assert_eq!(tags, "[]");
    let skill: (String, String, i64, String, i64) = conn.query_row(
        "SELECT directory, repo_owner, installed_at, content_hash, updated_at
             FROM skills WHERE id = 's1'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    assert_eq!(skill, ("skill".into(), "owner".into(), 7, "abc".into(), 9));

    // Idempotent.
    let rows = |conn: &Connection| -> i64 {
        conn.query_row("SELECT COUNT(*) FROM resource_app_enablement", [], |r| {
            r.get(0)
        })
        .unwrap()
    };
    let before = rows(&conn);
    Database::migrate_v21_to_v22(&conn)?;
    assert_eq!(rows(&conn), before);
    let servers: i64 = conn.query_row("SELECT COUNT(*) FROM mcp_servers", [], |r| r.get(0))?;
    assert_eq!(servers, 2);
    Ok(())
}

#[test]
fn migrate_v19_to_v20_adds_proxy_tool_tables_and_log_columns() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE proxy_request_logs (request_id TEXT PRIMARY KEY, provider_id TEXT,
                created_at INTEGER, project_id TEXT);
             INSERT INTO proxy_request_logs (request_id, provider_id, created_at)
             VALUES ('r1', 'p1', 5);",
    )?;
    Database::set_user_version(&conn, 19)?;

    Database::apply_schema_migrations_on_conn(&conn)?;
    // Idempotent.
    Database::migrate_v19_to_v20(&conn)?;

    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    for (column, _) in PROXY_LOG_V20_COLUMNS {
        assert!(
            Database::has_column(&conn, "proxy_request_logs", column)?,
            "{column}"
        );
    }
    for table in [
        "routing_rules",
        "proxy_request_bodies",
        "proxy_tagged_logs",
        "provider_hooks",
    ] {
        assert!(Database::table_exists(&conn, table)?, "{table}");
    }
    let (id, rule): (String, Option<String>) = conn.query_row(
        "SELECT request_id, routing_rule_name FROM proxy_request_logs",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_eq!((id.as_str(), rule), ("r1", None));
    Ok(())
}

#[test]
fn migrate_v20_to_v21_creates_sync_changelog_idempotently() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    Database::migrate_v20_to_v21(&conn)?;
    conn.execute(
        "INSERT INTO sync_changelog (record_key, kind, content_hash, updated_at, device_id)
             VALUES ('provider:claude/a', 'provider', 'h1', 1, 'dev')",
        [],
    )?;
    Database::migrate_v20_to_v21(&conn)?;
    let (hash, base): (String, Option<String>) = conn.query_row(
        "SELECT content_hash, base_hash FROM sync_changelog",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    assert_eq!(hash, "h1");
    assert_eq!(base, None);
    Ok(())
}

#[test]
fn migration_chain_reaches_current_from_v19() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    Database::create_tables_on_conn(&conn)?;
    conn.execute_batch("DROP TABLE sync_changelog;")?;
    Database::set_user_version(&conn, 19)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    assert!(Database::table_exists(&conn, "sync_changelog")?);
    Ok(())
}

#[test]
fn migrate_v22_to_v23_creates_session_fts_idempotently() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    Database::create_tables_on_conn(&conn)?;
    conn.execute_batch("DROP TABLE session_fts; DROP TABLE session_fts_state;")?;
    Database::set_user_version(&conn, 22)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    conn.execute(
        "INSERT INTO session_fts (content, provider, source_path, msg_index, role)
             VALUES ('fix the flaky test', 'claude', '/a.jsonl', 0, 'user')",
        [],
    )?;
    // Re-running the step is a no-op and keeps the rows.
    Database::create_session_fts_tables(&conn)?;
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM session_fts WHERE session_fts MATCH '\"flaky\"'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(n, 1);
    assert!(Database::table_exists(&conn, "session_fts_state")?);
    Ok(())
}

#[test]
fn migrate_v23_to_v24_creates_prompt_history_and_seeds_existing_prompts() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE prompts (
            id TEXT NOT NULL, app_type TEXT NOT NULL, name TEXT NOT NULL,
            content TEXT NOT NULL, description TEXT, enabled BOOLEAN NOT NULL DEFAULT 1,
            created_at INTEGER, updated_at INTEGER, PRIMARY KEY (id, app_type));
         INSERT INTO prompts VALUES ('p1', 'claude', 'Main', 'be nice', NULL, 1, 10, 20);
         INSERT INTO prompts VALUES ('p2', 'codex', 'Other', 'be terse', NULL, 0, 5, NULL);",
    )?;
    Database::set_user_version(&conn, 23)?;

    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    let rows: Vec<(String, String, String, String, i64)> = conn
        .prepare(
            "SELECT app_type, prompt_id, content, source, created_at
             FROM prompt_versions ORDER BY app_type",
        )?
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    assert_eq!(
        rows,
        vec![
            (
                "claude".into(),
                "p1".into(),
                "be nice".into(),
                "initial".into(),
                20_000
            ),
            (
                "codex".into(),
                "p2".into(),
                "be terse".into(),
                "initial".into(),
                5_000
            ),
        ]
    );

    // Idempotent: running the step again neither fails nor duplicates rows.
    Database::migrate_v23_to_v24(&conn)?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM prompt_versions", [], |r| r.get(0))?;
    assert_eq!(count, 2);
    Ok(())
}

#[test]
fn migrate_v25_to_v26_adds_prompt_composition_columns() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE prompts (
            id TEXT NOT NULL, app_type TEXT NOT NULL, name TEXT NOT NULL,
            content TEXT NOT NULL, description TEXT, enabled BOOLEAN NOT NULL DEFAULT 1,
            created_at INTEGER, updated_at INTEGER, PRIMARY KEY (id, app_type));
         INSERT INTO prompts VALUES ('p1', 'claude', 'Main', 'be nice', NULL, 1, 10, 20);",
    )?;
    Database::migrate_v23_to_v24(&conn)?;
    Database::set_user_version(&conn, 24)?;

    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    for col in ["sort_index", "target_apps", "templated"] {
        assert!(Database::has_column(&conn, "prompts", col)?, "{col}");
    }
    let row: (String, Option<i64>, Option<String>, bool) = conn.query_row(
        "SELECT content, sort_index, target_apps, templated FROM prompts WHERE id = 'p1'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    assert_eq!(row, ("be nice".to_string(), None, None, false));

    // Idempotent.
    Database::migrate_v25_to_v26(&conn)?;
    Ok(())
}

#[test]
fn migrate_to_v27_adds_routing_reason_idempotently() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE proxy_request_logs (request_id TEXT PRIMARY KEY, provider_id TEXT);
         INSERT INTO proxy_request_logs (request_id, provider_id) VALUES ('r1', 'p1');",
    )?;
    Database::migrate_v26_to_v27(&conn)?;
    Database::migrate_v26_to_v27(&conn)?;
    assert!(Database::has_column(
        &conn,
        "proxy_request_logs",
        "routing_reason"
    )?);
    let reason: Option<String> = conn.query_row(
        "SELECT routing_reason FROM proxy_request_logs WHERE request_id = 'r1'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(reason, None);

    // From v26 the loop reaches the current version.
    let conn = Connection::open_in_memory()?;
    conn.execute_batch("CREATE TABLE proxy_request_logs (request_id TEXT PRIMARY KEY);")?;
    Database::set_user_version(&conn, 26)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    assert!(Database::has_column(
        &conn,
        "proxy_request_logs",
        "routing_reason"
    )?);
    Ok(())
}

#[test]
fn migrate_to_v29_adds_saved_cost_idempotently() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE proxy_request_logs (request_id TEXT PRIMARY KEY, provider_id TEXT);
         INSERT INTO proxy_request_logs (request_id, provider_id) VALUES ('r1', 'p1');",
    )?;
    Database::migrate_v28_to_v29(&conn)?;
    Database::migrate_v28_to_v29(&conn)?;
    let saved: Option<String> = conn.query_row(
        "SELECT saved_cost_usd FROM proxy_request_logs WHERE request_id = 'r1'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(saved, None);

    // From v27 the loop passes v28 and reaches the current version.
    let conn = Connection::open_in_memory()?;
    conn.execute_batch("CREATE TABLE proxy_request_logs (request_id TEXT PRIMARY KEY);")?;
    Database::set_user_version(&conn, 27)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    assert!(Database::has_column(
        &conn,
        "proxy_request_logs",
        "saved_cost_usd"
    )?);
    Ok(())
}

#[test]
fn migrate_to_v28_creates_annotation_and_library_tables_idempotently() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    Database::migrate_v27_to_v28(&conn)?;
    conn.execute(
        "INSERT INTO session_annotations (provider_id, session_id, pinned, note, tags, updated_at)
         VALUES ('claude', 's1', 1, 'n', '[\"a\"]', 1)",
        [],
    )?;
    // Running it again keeps the rows.
    Database::migrate_v27_to_v28(&conn)?;
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM session_annotations", [], |r| r.get(0))?;
    assert_eq!(n, 1);
    for table in ["subagents", "slash_commands", "library_versions"] {
        assert!(Database::table_exists(&conn, table)?, "{table}");
    }

    // From v27 the loop reaches the current version.
    let conn = Connection::open_in_memory()?;
    Database::set_user_version(&conn, 27)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    assert!(Database::table_exists(&conn, "session_annotations")?);
    Ok(())
}

#[test]
fn migrate_v27_to_v30_creates_provider_uptime_idempotently() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    Database::create_tables_on_conn(&conn)?;
    conn.execute_batch("DROP TABLE provider_uptime_hourly;")?;
    conn.execute_batch(
        "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
            latency_ms, status_code, created_at)
         VALUES ('r1', 'p1', 'claude', 'm', 5, 200, 1800000000);",
    )?;
    Database::set_user_version(&conn, 27)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    assert!(Database::table_exists(&conn, "provider_uptime_hourly")?);
    // Idempotent, and the rollup is rebuilt from the existing logs.
    Database::create_provider_uptime_table(&conn)?;
    assert_eq!(Database::rebuild_uptime_on_conn(&conn, None)?, 1);
    assert_eq!(Database::rebuild_uptime_on_conn(&conn, None)?, 1);
    let rows: i64 = conn.query_row("SELECT COUNT(*) FROM provider_uptime_hourly", [], |r| {
        r.get(0)
    })?;
    assert_eq!(rows, 1);
    Ok(())
}

#[test]
fn migrate_v30_to_v31_gives_prompt_versions_stable_ids() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    // A v30 history table: no uid column.
    conn.execute_batch(
        "CREATE TABLE prompt_versions (
            id INTEGER PRIMARY KEY AUTOINCREMENT, app_type TEXT NOT NULL,
            prompt_id TEXT NOT NULL, name TEXT NOT NULL, content TEXT NOT NULL,
            source TEXT NOT NULL DEFAULT 'edit', created_at INTEGER NOT NULL);
         INSERT INTO prompt_versions (app_type, prompt_id, name, content, source, created_at)
         VALUES ('claude', 'p1', 'Main', 'v1', 'edit', 10),
                ('claude', 'p1', 'Main', 'v2', 'edit', 20),
                ('claude', 'p1', 'Main', 'v2', 'edit', 20);",
    )?;
    Database::set_user_version(&conn, 30)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    let uids: Vec<String> = conn
        .prepare("SELECT uid FROM prompt_versions ORDER BY id")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    assert_eq!(uids.len(), 3);
    // Content-derived: the same on every device.
    assert_eq!(
        uids[0],
        crate::database::dao::prompt_versions::prompt_version_uid(
            "claude", "p1", "Main", "v1", "edit", 10
        )
    );
    // Identical rows still get distinct ids (unique index).
    assert_ne!(uids[1], uids[2]);
    // Idempotent.
    Database::migrate_v30_to_v31(&conn)?;
    let again: Vec<String> = conn
        .prepare("SELECT uid FROM prompt_versions ORDER BY id")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    assert_eq!(again, uids);
    Ok(())
}

#[test]
fn migrate_v30_to_v35_creates_latency_day_cache_idempotently() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    Database::create_tables_on_conn(&conn)?;
    conn.execute_batch(
        "DROP TRIGGER trg_latency_day_cache_insert;
         DROP TRIGGER trg_latency_day_cache_delete;
         DROP TRIGGER trg_latency_day_cache_update;
         DROP TABLE latency_day_cache;",
    )?;
    Database::set_user_version(&conn, 30)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    assert!(Database::table_exists(&conn, "latency_day_cache")?);
    Database::create_latency_day_cache(&conn)?;

    // The triggers drop a day's entries when one of its rows changes.
    let cached = |conn: &Connection| -> Result<i64, AppError> {
        Ok(conn.query_row("SELECT COUNT(*) FROM latency_day_cache", [], |r| r.get(0))?)
    };
    conn.execute_batch(
        "INSERT INTO latency_day_cache VALUES (20000, '', '', '', 0, x'');
         INSERT INTO latency_day_cache VALUES (20001, '', '', '', 0, x'');",
    )?;
    conn.execute_batch(
        "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
            latency_ms, status_code, created_at)
         VALUES ('r1', 'p1', 'claude', 'm', 5, 200, 20000 * 86400 + 60);",
    )?;
    assert_eq!(cached(&conn)?, 1, "insert drops day 20000 only");
    conn.execute_batch("INSERT INTO latency_day_cache VALUES (20000, '', '', '', 0, x'');")?;
    conn.execute_batch("UPDATE proxy_request_logs SET total_cost_usd = '1'")?;
    assert_eq!(cached(&conn)?, 2, "columns the report ignores do not");
    conn.execute_batch("UPDATE proxy_request_logs SET created_at = 20001 * 86400")?;
    assert_eq!(cached(&conn)?, 0, "a moved row drops both days");
    conn.execute_batch(
        "INSERT INTO latency_day_cache VALUES (20001, '', '', '', 0, x'');
         DELETE FROM proxy_request_logs;",
    )?;
    assert_eq!(cached(&conn)?, 0);
    Ok(())
}

#[test]
fn migrate_v30_to_v34_adds_client_keys_idempotently() -> Result<(), AppError> {
    let conn = Connection::open_in_memory()?;
    Database::create_tables_on_conn(&conn)?;
    // A v30 database: no key table, no attribution column.
    conn.execute_batch(
        "DROP TABLE proxy_client_keys;
         DROP INDEX IF EXISTS idx_request_logs_client_key;
         ALTER TABLE proxy_request_logs DROP COLUMN client_key_name;
         INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
            latency_ms, status_code, created_at)
         VALUES ('r1', 'p1', 'claude', 'm', 5, 200, 1800000000);",
    )?;
    assert!(!Database::has_column(
        &conn,
        "proxy_request_logs",
        "client_key_name"
    )?);
    Database::set_user_version(&conn, 30)?;
    Database::apply_schema_migrations_on_conn(&conn)?;
    assert_eq!(Database::get_user_version(&conn)?, SCHEMA_VERSION);
    assert!(Database::table_exists(&conn, "proxy_client_keys")?);
    assert!(Database::has_column(
        &conn,
        "proxy_request_logs",
        "client_key_name"
    )?);
    // Existing rows keep their data and have no key name.
    let name: Option<String> = conn.query_row(
        "SELECT client_key_name FROM proxy_request_logs WHERE request_id = 'r1'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(name, None);
    // Running the step again changes nothing.
    Database::migrate_v33_to_v34(&conn)?;
    Database::migrate_v33_to_v34(&conn)?;
    Ok(())
}
