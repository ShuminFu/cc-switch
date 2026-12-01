use super::*;
use crate::database::pool::UsageLogRow;

pub(crate) fn usage_row(
    request_id: &str,
    provider_id: &str,
    app_type: &str,
    total_micros: i64,
    created_at: i64,
) -> UsageLogRow {
    UsageLogRow {
        request_id: request_id.to_string(),
        provider_id: provider_id.to_string(),
        app_type: app_type.to_string(),
        model: "m".to_string(),
        request_model: "m".to_string(),
        pricing_model: "m".to_string(),
        input_tokens: 1,
        output_tokens: 1,
        cache_read_tokens: 0,
        cache_creation_tokens: 0,
        input_token_semantics: 0,
        input_cost: 0,
        output_cost: 0,
        cache_read_cost: 0,
        cache_creation_cost: 0,
        total_cost: total_micros,
        latency_ms: 1,
        first_token_ms: None,
        status_code: 200,
        error_message: None,
        session_id: None,
        provider_type: None,
        is_streaming: false,
        cost_multiplier: "1".to_string(),
        created_at,
    }
}

pub(crate) fn limited_provider(
    id: &str,
    daily: Option<&str>,
    monthly: Option<&str>,
) -> crate::provider::Provider {
    let mut provider = crate::provider::Provider::with_id(
        id.to_string(),
        id.to_string(),
        serde_json::json!({}),
        None,
    );
    provider.meta = Some(crate::provider::ProviderMeta {
        limit_daily_usd: daily.map(str::to_string),
        limit_monthly_usd: monthly.map(str::to_string),
        ..Default::default()
    });
    provider
}

fn lock_conn_for_test(db: &Database) -> std::sync::MutexGuard<'_, Connection> {
    db.conn.lock().expect("conn")
}

fn plan(conn: &Connection, sql: &str) -> String {
    let mut stmt = conn
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .expect("explain");
    let rows = stmt
        .query_map(
            params!["p", "claude", 0, 1, "2026-01-01", "2026-02-01"],
            |row| row.get::<_, String>(3),
        )
        .expect("plan rows");
    rows.map(|r| r.expect("plan row"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// PERF-10 AC: the spend query searches indexes instead of scanning.
#[test]
fn spend_query_plan_uses_indexes() {
    let db = Database::memory().expect("db");
    let conn = lock_conn_for_test(&db);
    let plan = plan(&conn, SPEND_SQL);
    assert!(
        !plan.contains("SCAN proxy_request_logs") && !plan.contains("SCAN usage_daily_rollups"),
        "{plan}"
    );
    assert!(plan.contains("SEARCH proxy_request_logs USING"), "{plan}");
    assert!(plan.contains("SEARCH usage_daily_rollups USING"), "{plan}");
    assert!(
        plan.contains("created_at>?"),
        "range seek on created_at: {plan}"
    );
}

fn insert_price(conn: &Connection, id: &str, input: &str) {
    conn.execute(
        "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million,
            output_cost_per_million, cache_read_cost_per_million, cache_creation_cost_per_million)
         VALUES (?1, ?1, ?2, '1', '0', '0')",
        params![id, input],
    )
    .expect("insert price");
}

/// PERF-10 AC: `_` and `%` in a model id match literally, in SQL and in the
/// in-memory table alike.
#[test]
fn like_wildcards_in_model_ids_match_exactly() {
    let db = Database::memory().expect("db");
    let conn = lock_conn_for_test(&db);
    // Would match `gpt-a_b-c-%` / `gpt-a%b-c-%` if `_` / `%` were wildcards.
    insert_price(&conn, "gpt-aXb-c-2025", "7");
    insert_price(&conn, "gpt-aYYb-c-2025", "8");
    for id in ["gpt-a_b-c", "gpt-a%b-c"] {
        assert_eq!(
            find_model_pricing_row(&conn, id).expect("sql"),
            None,
            "{id}"
        );
        assert_eq!(
            PriceTable::load(&conn).expect("table").lookup(id),
            None,
            "{id}"
        );
    }
    insert_price(&conn, "gpt-a_b-c-9", "9");
    let sql = find_model_pricing_row(&conn, "gpt-a_b-c").expect("sql");
    assert_eq!(sql.as_ref().map(|r| r.0.as_str()), Some("9"));
    assert_eq!(
        PriceTable::load(&conn).expect("table").lookup("gpt-a_b-c"),
        sql
    );
    assert_eq!(escape_like(r"a\b%c_d"), r"a\\b\%c\_d");
}

/// The in-memory table answers like the SQL lookup for the seeded prices.
#[test]
fn price_table_matches_sql_lookup() {
    let db = Database::memory().expect("db");
    let conn = lock_conn_for_test(&db);
    let table = PriceTable::load(&conn).expect("table");
    for id in [
        "claude-sonnet-4-5-20250929",
        "anthropic/claude-haiku-4.5",
        "gpt-5.2-codex@low",
        "OpenAI/GPT-5.5-2026-05-14",
        "google/gemini-3-pro-preview-20260514",
        "global.anthropic.claude-opus-4-8-v1:0",
        "kimi-for-coding",
        "unknown-model-123",
        "gpt-5-high",
    ] {
        assert_eq!(
            table.lookup(id),
            find_model_pricing_row(&conn, id).expect("sql"),
            "{id}"
        );
    }
}

/// PERF-10: one load serves every lookup until `model_pricing` changes.
#[test]
fn price_table_reloads_only_after_edit() {
    let db = Database::memory().expect("db");
    let loads = || db.hot.price_loads.load(Ordering::Relaxed);
    db.cached_model_pricing_row("gpt-5").expect("lookup");
    db.cached_model_pricing_row("claude-sonnet-4-5")
        .expect("lookup");
    assert_eq!(loads(), 1);
    insert_price(&lock_conn_for_test(&db), "gpt-5", "123");
    let row = db.cached_model_pricing_row("gpt-5").expect("lookup");
    assert_eq!(row.map(|r| r.0), Some("123".to_string()));
    assert_eq!(loads(), 2);
}

/// PERF-10: the day window starts at local midnight (computed in Rust).
#[test]
fn spend_counts_only_today_and_this_month() {
    let db = Database::memory().expect("db");
    let window = SpendWindow::now();
    for (id, micros, at) in [
        ("today", 1_000_000, window.day_start),
        ("yesterday", 2_000_000, window.day_start - 1),
        ("last-month", 4_000_000, window.month_start - 1),
    ] {
        db.record_usage_log(usage_row(id, "p", "claude", micros, at))
            .expect("log");
    }
    let (daily, monthly) = db.provider_spend_micros("p", "claude").expect("spend");
    assert_eq!(daily, 1_000_000);
    let expected_month = if window.day_start > window.month_start {
        3_000_000
    } else {
        1_000_000
    };
    assert_eq!(monthly, expected_month);
}

/// FEAT-11: logged cost is added to a cached entry, and the limit check sees
/// it on the next request without another read.
#[test]
fn logged_cost_updates_cached_spend() {
    let db = Database::memory().expect("db");
    let provider = limited_provider("p", Some("2"), None);
    assert_eq!(
        db.provider_limit_reached(&provider, "claude")
            .expect("check"),
        None
    );
    let now = chrono::Utc::now().timestamp();
    db.record_usage_log(usage_row("r1", "p", "claude", 2_500_000, now))
        .expect("log");
    let reads = db.access_count();
    assert!(matches!(
        db.provider_limit_reached(&provider, "claude").expect("check"),
        Some(LimitReached::Daily { limit, .. }) if limit == 2.0
    ));
    assert_eq!(db.access_count(), reads, "served from the cache");
    let unlimited = limited_provider("q", None, None);
    assert_eq!(
        db.provider_limit_reached(&unlimited, "claude")
            .expect("check"),
        None
    );
}
