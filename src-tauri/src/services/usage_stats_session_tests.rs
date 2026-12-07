//! Tests for the per-session usage summary shown in the Session Manager.

use super::*;

const SONNET: &str = "claude-sonnet-4-5-20250929";
const GPT: &str = "gpt-5.5";

/// One detail row: `(request_id, app_type, session_id, model, data_source, created_at,
/// [input, output, cache_read, cache_creation], status, cost, multiplier)`.
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    i64,
    [i64; 4],
    i64,
    &'static str,
    &'static str,
);

#[rustfmt::skip]
const ROWS: &[Row] = &[
    ("s1-proxy", "claude", "s1", SONNET, "proxy", 10_000, [1_000, 200, 300, 50], 200, "0.01", "1"),
    // Same usage as s1-proxy half a minute later: the proxy row already counts it.
    ("s1-dup", "claude", "s1", SONNET, "session_log", 10_030, [1_000, 200, 300, 50], 200, "0.01", "1"),
    ("s1-log", "claude", "s1", "claude-haiku-4-5", "session_log", 10_500, [500, 100, 0, 0], 200, "0.002", "1"),
    ("s1-failed", "claude", "s1", SONNET, "proxy", 10_600, [0, 0, 0, 0], 500, "0", "1"),
    // Codex proxy rows carry the `codex_` prefix, transcript rows the bare thread id.
    ("t1-proxy", "codex", "codex_t1", GPT, "proxy", 20_000, [2_000, 300, 1_000, 0], 200, "0.02", "1"),
    ("t1-log", "codex", "t1", GPT, "codex_session", 21_000, [800, 50, 0, 0], 200, "0.005", "1"),
    ("g1-log", "gemini", "g1", "gemini-2.5-pro", "gemini_session", 30_000, [400, 40, 100, 0], 200, "0.003", "1"),
    ("other", "claude", "s2", SONNET, "proxy", 10_000, [9_999, 0, 0, 0], 200, "0.5", "1"),
    // Unpriced model in session u1; the zero-multiplier row is free on purpose.
    ("u1-unpriced", "claude", "u1", "mystery-model", "proxy", 40_000, [1_000_000, 0, 0, 0], 200, "0", "1"),
    ("u1-priced", "claude", "u1", SONNET, "proxy", 40_100, [100, 10, 0, 0], 200, "0.001", "1"),
    ("m1-free", "claude", "m1", "mystery-model", "proxy", 50_000, [1_000, 0, 0, 0], 200, "0", "0"),
];

fn seed() -> Result<Database, AppError> {
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        for (
            request_id,
            app_type,
            session_id,
            model,
            data_source,
            created_at,
            [input, output, cache_read, cache_creation],
            status,
            cost,
            multiplier,
        ) in ROWS
        {
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, request_model, session_id,
                    input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                    total_cost_usd, cost_multiplier, latency_ms, status_code, created_at,
                    data_source
                ) VALUES (?1, 'p1', ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 100, ?11, ?12, ?13)",
                params![
                    request_id,
                    app_type,
                    model,
                    session_id,
                    input,
                    output,
                    cache_read,
                    cache_creation,
                    cost,
                    multiplier,
                    status,
                    created_at,
                    data_source,
                ],
            )?;
        }
    }
    Ok(db)
}

fn usage(db: &Database, app_type: &str, session_id: &str) -> SessionUsageSummary {
    db.get_session_usage(app_type, session_id)
        .expect("query session usage")
        .unwrap_or_else(|| panic!("{app_type} session {session_id} has usage"))
}

#[test]
fn sums_a_claude_session_and_skips_duplicated_session_rows() -> Result<(), AppError> {
    let db = seed()?;

    assert_eq!(
        usage(&db, "claude", "s1"),
        SessionUsageSummary {
            request_count: 3,
            input_tokens: 1_500,
            output_tokens: 300,
            cache_read_tokens: 300,
            cache_creation_tokens: 50,
            total_cost_usd: "0.012".to_string(),
            models: vec![SONNET.to_string(), "claude-haiku-4-5".to_string()],
            first_at: Some(10_000),
            last_at: Some(10_600),
            has_unpriced: false,
        }
    );

    Ok(())
}

#[test]
fn combines_prefixed_codex_proxy_rows_with_transcript_rows() -> Result<(), AppError> {
    let db = seed()?;

    let summary = usage(&db, "codex", "t1");
    assert_eq!(summary.request_count, 2);
    // Codex input includes cached tokens: (2000 - 1000) + 800 fresh.
    assert_eq!(summary.input_tokens, 1_800);
    assert_eq!(summary.output_tokens, 350);
    assert_eq!(summary.cache_read_tokens, 1_000);
    assert_eq!(summary.total_cost_usd, "0.025");
    assert_eq!(summary.models, vec![GPT.to_string()]);
    assert_eq!(
        (summary.first_at, summary.last_at),
        (Some(20_000), Some(21_000))
    );

    let gemini = usage(&db, "gemini", "g1");
    assert_eq!(gemini.request_count, 1);
    assert_eq!(gemini.input_tokens, 300);

    Ok(())
}

#[test]
fn sessions_are_isolated_by_app_and_id() -> Result<(), AppError> {
    let db = seed()?;

    assert_eq!(db.get_session_usage("claude", "t1")?, None);
    assert_eq!(db.get_session_usage("claude", "codex_t1")?, None);
    assert_eq!(db.get_session_usage("codex", "s1")?, None);
    assert_eq!(db.get_session_usage("gemini", "s1")?, None);
    assert_eq!(db.get_session_usage("claude", "missing")?, None);
    assert_eq!(usage(&db, "claude", "s2").request_count, 1);

    Ok(())
}

#[test]
fn rejects_unsupported_apps_and_invalid_ids() -> Result<(), AppError> {
    let db = seed()?;

    for (app_type, session_id) in [
        ("opencode", "s1"),
        ("claude-desktop", "s1"),
        ("", "s1"),
        ("claude", ""),
        ("claude", "   "),
    ] {
        assert!(
            matches!(
                db.get_session_usage(app_type, session_id),
                Err(AppError::InvalidInput(_))
            ),
            "app_type={app_type:?} session_id={session_id:?}"
        );
    }
    let too_long = "x".repeat(SESSION_ID_MAX_LEN + 1);
    assert!(matches!(
        db.get_session_usage("claude", &too_long),
        Err(AppError::InvalidInput(_))
    ));
    assert_eq!(
        db.get_session_usage("claude", &"x".repeat(SESSION_ID_MAX_LEN))?,
        None
    );

    Ok(())
}

#[test]
fn flags_unpriced_requests_until_their_model_gets_a_price() -> Result<(), AppError> {
    let db = seed()?;

    let before = usage(&db, "claude", "u1");
    assert!(before.has_unpriced);
    assert_eq!(before.total_cost_usd, "0.001");
    assert_eq!(
        before.models,
        vec!["mystery-model".to_string(), SONNET.to_string()]
    );

    // A zero multiplier makes the request free on purpose, not unpriced.
    let free = usage(&db, "claude", "m1");
    assert!(!free.has_unpriced);
    assert_eq!(free.total_cost_usd, "0");

    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES ('mystery-model', 'Mystery', '2', '4')",
            [],
        )?;
    }

    let after = usage(&db, "claude", "u1");
    assert!(!after.has_unpriced);
    assert_eq!(after.total_cost_usd, "2.001");

    // The backfilled cost is persisted like the request-log list does.
    let conn = lock_conn!(db.conn);
    let stored: String = conn.query_row(
        "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id = 'u1-unpriced'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(
        rust_decimal::Decimal::from_str(&stored).unwrap(),
        rust_decimal::Decimal::from(2)
    );

    Ok(())
}

#[test]
fn keeps_transcript_rows_duplicated_only_by_another_sessions_proxy_row() -> Result<(), AppError> {
    let db = seed()?;
    {
        let conn = lock_conn!(db.conn);
        // Gemini CLI sends no session id, so its proxy rows get a generated one.
        // The transcript rows of session g2 still belong to g2 alone.
        for (request_id, session_id, data_source, created_at) in [
            ("g2-proxy", "generated-uuid", "proxy", 60_000),
            ("g2-log", "g2", "gemini_session", 60_010),
            ("g2-log-2", "g2", "gemini_session", 60_500),
        ] {
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, session_id, input_tokens,
                    output_tokens, total_cost_usd, latency_ms, status_code, created_at,
                    data_source
                ) VALUES (?1, 'p1', 'gemini', 'gemini-2.5-pro', ?2, 700, 70, '0.004', 100,
                          200, ?3, ?4)",
                params![request_id, session_id, created_at, data_source],
            )?;
        }
    }

    let summary = usage(&db, "gemini", "g2");
    assert_eq!(summary.request_count, 2);
    assert_eq!(summary.output_tokens, 140);
    assert_eq!(summary.total_cost_usd, "0.008");

    // The global view still counts the request once, through the proxy row.
    let conn = lock_conn!(db.conn);
    let counted: i64 = conn.query_row(
        &format!(
            "SELECT COUNT(*) FROM proxy_request_logs l
             WHERE l.request_id IN ('g2-proxy', 'g2-log') AND {}",
            effective_usage_log_filter("l")
        ),
        [],
        |row| row.get(0),
    )?;
    assert_eq!(counted, 1);

    Ok(())
}

#[test]
fn a_free_price_is_not_reported_as_unpriced() -> Result<(), AppError> {
    let db = seed()?;
    {
        let conn = lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million,
                                        output_cost_per_million)
             VALUES ('mystery-model', 'Mystery (free)', '0', '0')",
            [],
        )?;
    }

    let summary = usage(&db, "claude", "u1");
    assert!(!summary.has_unpriced);
    assert_eq!(summary.total_cost_usd, "0.001");

    Ok(())
}

#[test]
fn lists_at_most_five_models_by_tokens() -> Result<(), AppError> {
    let db = Database::memory()?;
    {
        let conn = lock_conn!(db.conn);
        for i in 0..7_i64 {
            conn.execute(
                "INSERT INTO proxy_request_logs (
                    request_id, provider_id, app_type, model, session_id, input_tokens,
                    total_cost_usd, latency_ms, status_code, created_at
                ) VALUES (?1, 'p1', 'claude', ?2, 'many', ?3, '0.1', 100, 200, ?4)",
                params![
                    format!("many-{i}"),
                    format!("model-{i}"),
                    100 + i,
                    1_000 + i
                ],
            )?;
        }
    }

    assert_eq!(
        usage(&db, "claude", "many").models,
        (2..7)
            .rev()
            .map(|i| format!("model-{i}"))
            .collect::<Vec<_>>()
    );

    Ok(())
}
