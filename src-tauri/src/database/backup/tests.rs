use super::Database;
use crate::error::AppError;
use crate::settings::{update_settings, AppSettings};
use serial_test::serial;

/// SEC-08: proxy tokens, the LAN switch and the bind address are device-local:
/// not exported for sync, and kept on import even from a snapshot that has them.
#[test]
fn sec08_sync_keeps_device_local_tokens_and_bind_address() -> Result<(), AppError> {
    // The Claude Desktop gateway token and the LAN HTTPS listener switch and
    // port are this device's too (keyed by the same `tag` as the tokens).
    let seed = |db: &Database, token: &str, client: &str, lan: &str, addr: &str| {
        db.set_setting("proxy_access_token", token).unwrap();
        db.set_setting("proxy_client_tokens", client).unwrap();
        db.set_setting("proxy_allow_lan_clients", lan).unwrap();
        let tag = if lan == "true" { "remote" } else { "local" };
        db.set_setting("claude_desktop_gateway_token", &format!("ccs-gw-{tag}"))
            .unwrap();
        db.set_setting("proxy_lan_tls_enabled", lan).unwrap();
        db.set_setting(
            "proxy_lan_tls_port",
            if lan == "true" { "47001" } else { "47002" },
        )
        .unwrap();
        let conn = db.conn.lock().unwrap();
        conn.execute("UPDATE proxy_config SET listen_address = ?1", [addr])
            .unwrap();
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('p', 'claude', 'P', '{}', '{}')",
            [],
        )
        .unwrap();
    };
    let remote = Database::memory()?;
    seed(
        &remote,
        "PROXY_MANAGED-remote-token",
        r#"[{"id":"r","name":"phone","token":"ccs-client-remote","createdAt":1}]"#,
        "true",
        "0.0.0.0",
    );
    let local = Database::memory()?;
    seed(
        &local,
        "PROXY_MANAGED-local-token",
        r#"[{"id":"l","name":"tablet","token":"ccs-client-local","createdAt":2}]"#,
        "false",
        "127.0.0.1",
    );
    {
        let conn = crate::database::lock_conn!(local.conn);
        conn.execute(
            "UPDATE proxy_config SET listen_address = '192.168.1.5' WHERE app_type = 'codex'",
            [],
        )?;
    }

    // Excluded from the sync export.
    let sync_sql = remote.export_sql_string_for_sync()?;
    for leaked in [
        "PROXY_MANAGED-remote-token",
        "ccs-client-remote",
        "proxy_allow_lan_clients",
        "0.0.0.0",
        "ccs-gw-remote",
        "proxy_lan_tls_enabled",
        "proxy_lan_tls_port",
        "47001",
    ] {
        assert!(
            !sync_sql.contains(leaked),
            "{leaked} leaked into sync export"
        );
    }

    // Preserved on import, even from a full export (older peers) carrying them.
    let full_sql = remote.export_sql_string()?;
    assert!(full_sql.contains("PROXY_MANAGED-remote-token"));
    for sql in [&sync_sql, &full_sql] {
        local.import_sql_string_for_sync(sql)?;
        assert_eq!(
            local.get_setting("proxy_access_token")?.as_deref(),
            Some("PROXY_MANAGED-local-token")
        );
        assert!(local
            .get_setting("proxy_client_tokens")?
            .is_some_and(|v| v.contains("ccs-client-local") && !v.contains("remote")));
        assert_eq!(
            local.get_setting("proxy_allow_lan_clients")?.as_deref(),
            Some("false")
        );
        assert_eq!(
            local
                .get_setting("claude_desktop_gateway_token")?
                .as_deref(),
            Some("ccs-gw-local")
        );
        assert_eq!(
            local.get_setting("proxy_lan_tls_enabled")?.as_deref(),
            Some("false")
        );
        assert_eq!(
            local.get_setting("proxy_lan_tls_port")?.as_deref(),
            Some("47002")
        );
        let conn = crate::database::lock_conn!(local.conn);
        let addrs: Vec<(String, String)> = conn
            .prepare("SELECT app_type, listen_address FROM proxy_config ORDER BY app_type")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        for (app, addr) in addrs {
            let expected = if app == "codex" {
                "192.168.1.5"
            } else {
                "127.0.0.1"
            };
            assert_eq!(addr, expected, "{app}");
        }
    }
    Ok(())
}

#[test]
fn sync_import_preserves_local_only_tables() -> Result<(), AppError> {
    let remote_db = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(remote_db.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('remote-provider', 'claude', 'Remote Provider', '{}', '{}')",
            [],
        )?;
    }
    let remote_sql = remote_db.export_sql_string_for_sync()?;

    let local_db = Database::memory()?;
    {
        let conn = crate::database::lock_conn!(local_db.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
                 VALUES ('local-provider', 'claude', 'Local Provider', '{}', '{}')",
            [],
        )?;
        conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_micros,
                    latency_ms, status_code, created_at
                ) VALUES ('req-1', 'local-provider', 'claude', 'claude-3', 100, 50, 10000, 120, 200, 1000)",
                [],
            )?;
        conn.execute(
                "INSERT INTO usage_daily_rollups (
                    date, app_type, provider_id, model, request_count, success_count,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_micros, avg_latency_ms
                ) VALUES ('2026-03-01', 'claude', 'local-provider', 'claude-3', 7, 7, 700, 350, 0, 0, 70000, 120)",
                [],
            )?;
        conn.execute(
                "INSERT INTO stream_check_logs (
                    provider_id, provider_name, app_type, status, success, message,
                    response_time_ms, http_status, model_used, retry_count, tested_at
                ) VALUES ('local-provider', 'Local Provider', 'claude', 'operational', 1, 'ok', 42, 200, 'claude-3', 0, 1000)",
                [],
            )?;
    }

    local_db.import_sql_string_for_sync(&remote_sql)?;

    let remote_provider_exists: i64 = {
        let conn = crate::database::lock_conn!(local_db.conn);
        conn.query_row(
            "SELECT COUNT(*) FROM providers WHERE id = 'remote-provider' AND app_type = 'claude'",
            [],
            |row| row.get(0),
        )?
    };
    assert_eq!(
        remote_provider_exists, 1,
        "remote config should be imported"
    );

    let (request_logs, rollups, stream_logs): (i64, i64, i64) = {
        let conn = crate::database::lock_conn!(local_db.conn);
        let request_logs =
            conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
                row.get(0)
            })?;
        let rollups = conn.query_row("SELECT COUNT(*) FROM usage_daily_rollups", [], |row| {
            row.get(0)
        })?;
        let stream_logs = conn.query_row("SELECT COUNT(*) FROM stream_check_logs", [], |row| {
            row.get(0)
        })?;
        (request_logs, rollups, stream_logs)
    };
    assert_eq!(request_logs, 1, "local request logs should be preserved");
    assert_eq!(rollups, 1, "local rollups should be preserved");
    assert_eq!(
        stream_logs, 1,
        "local stream check logs should be preserved"
    );

    Ok(())
}

#[test]
#[serial]
fn periodic_maintenance_runs_even_when_auto_backup_disabled() -> Result<(), AppError> {
    let old_test_home = std::env::var_os("CC_SWITCH_TEST_HOME");
    let test_home =
        std::env::temp_dir().join("cc-switch-periodic-maintenance-backup-disabled-test");
    let _ = std::fs::remove_dir_all(&test_home);
    std::fs::create_dir_all(&test_home).expect("create test home");
    std::env::set_var("CC_SWITCH_TEST_HOME", &test_home);

    let settings = AppSettings {
        backup_interval_hours: Some(0),
        ..AppSettings::default()
    };
    update_settings(settings).expect("disable auto backup");

    let db = Database::memory()?;
    let now = chrono::Utc::now().timestamp();
    let old_ts = now - 40 * 86400;
    let old_stream_ts = now - 8 * 86400;

    {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model,
                    input_tokens, output_tokens, total_cost_micros,
                    latency_ms, status_code, created_at
                ) VALUES ('old-req', 'p1', 'claude', 'claude-3', 100, 50, 10000, 100, 200, ?1)",
            [old_ts],
        )?;
        conn.execute(
                "INSERT INTO stream_check_logs (
                    provider_id, provider_name, app_type, status, success, message,
                    response_time_ms, http_status, model_used, retry_count, tested_at
                ) VALUES ('p1', 'Provider 1', 'claude', 'operational', 1, 'ok', 42, 200, 'claude-3', 0, ?1)",
                [old_stream_ts],
            )?;
    }

    db.periodic_backup_if_needed()?;

    let (remaining_request_logs, stream_logs, rollups): (i64, i64, i64) = {
        let conn = crate::database::lock_conn!(db.conn);
        let remaining_request_logs =
            conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |row| {
                row.get(0)
            })?;
        let stream_logs = conn.query_row("SELECT COUNT(*) FROM stream_check_logs", [], |row| {
            row.get(0)
        })?;
        let rollups = conn.query_row("SELECT COUNT(*) FROM usage_daily_rollups", [], |row| {
            row.get(0)
        })?;
        (remaining_request_logs, stream_logs, rollups)
    };

    assert_eq!(
        remaining_request_logs, 0,
        "old request logs should still be pruned when auto backup is disabled"
    );
    assert_eq!(
        stream_logs, 0,
        "old stream check logs should still be pruned when auto backup is disabled"
    );
    assert_eq!(rollups, 1, "old request logs should be rolled up");

    match old_test_home {
        Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
        None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
    }

    Ok(())
}
