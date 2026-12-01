//! OB-04 / OB-05 / OB-06 tests on fixture rows.

use super::insights::*;
use super::*;

#[allow(clippy::too_many_arguments)]
fn row(
    db: &Database,
    id: &str,
    provider: &str,
    model: &str,
    latency: i64,
    first_token: Option<i64>,
    status: i64,
    ts: i64,
) {
    db.conn
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                latency_ms, first_token_ms, status_code, created_at)
             VALUES (?1, ?2, 'claude', ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![id, provider, model, latency, first_token, status, ts],
        )
        .unwrap();
}

/// Reference nearest-rank percentile, written independently.
fn reference(values: &[i64], p: f64) -> u64 {
    let mut v = values.to_vec();
    v.sort();
    let rank = (p / 100.0 * v.len() as f64).ceil() as usize;
    v[rank.max(1) - 1] as u64
}

#[test]
fn selection_matches_sorted_percentiles() {
    let mut seed: u64 = 9;
    // Small inputs (selection) and large ones (QA-07 counting path), with
    // values below and above 2^16 (exact buckets vs. a second pass).
    let cases = [
        (1usize, 5000u32),
        (2, 5000),
        (3, 5000),
        (19, 5000),
        (20, 5000),
        (21, 5000),
        (100, 5000),
        (1001, 5000),
        (4096, 5000),
        (5000, 3),
        (100_001, 70_000),
        (50_000, u32::MAX),
    ];
    for (n, modulus) in cases {
        let mut v: Vec<u32> = (0..n)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                ((seed >> 32) as u32) % modulus.max(1)
            })
            .collect();
        let mut sorted = v.clone();
        sorted.sort_unstable();
        assert_eq!(
            select_percentiles(&mut v),
            (percentile(&sorted, 50), percentile(&sorted, 95)),
            "n={n} modulus={modulus}"
        );
    }
    assert_eq!(select_percentiles(&mut []), (None, None));
}

#[test]
fn percentile_nearest_rank() {
    let v: Vec<u32> = (1..=10).map(|i| i * 100).collect();
    assert_eq!(percentile(&v, 50), Some(500));
    assert_eq!(percentile(&v, 95), Some(1000));
    assert_eq!(percentile(&[7], 95), Some(7));
    assert_eq!(percentile(&[], 50), None);
}

#[test]
fn latency_percentiles_match_a_reference_on_fixture_rows() {
    let db = Database::memory().unwrap();
    let t0 = 1_700_000_000;
    // Deterministic pseudo-random latencies for two providers / models.
    let mut seed: u64 = 42;
    let mut next = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as i64
    };
    let mut a_lat = Vec::new();
    let mut a_ttft = Vec::new();
    let mut opus = Vec::new();
    for i in 0..500 {
        let lat = 200 + next() % 5000;
        let ttft = 50 + next() % 900;
        let (provider, model) = if i % 3 == 0 {
            ("b", "sonnet")
        } else {
            ("a", "opus")
        };
        if provider == "a" {
            a_lat.push(lat);
            a_ttft.push(ttft);
        }
        if model == "opus" {
            opus.push(lat);
        }
        row(
            &db,
            &format!("r{i}"),
            provider,
            model,
            lat,
            Some(ttft),
            200,
            t0 + i,
        );
    }
    // Excluded: failures, response-cache hits, session-log rows, other ranges.
    row(&db, "fail", "a", "opus", 99_999, None, 500, t0 + 1);
    row(&db, "old", "a", "opus", 99_999, None, 200, t0 - 10_000);
    {
        let conn = db.conn.lock().unwrap();
        conn.execute_batch(&format!(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                latency_ms, status_code, created_at, request_tag)
             VALUES ('hit', 'a', 'claude', 'opus', 1, 200, {t0}, 'cache_hit');
             INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                latency_ms, status_code, created_at, data_source)
             VALUES ('sess', 'a', 'claude', 'opus', 88888, 200, {t0}, 'session_log');"
        ))
        .unwrap();
    }

    let report = db
        .get_latency_report(Some(t0), Some(t0 + 499), Some("claude"))
        .unwrap();
    let a = report.providers.iter().find(|p| p.key == "a").unwrap();
    assert_eq!(a.request_count, a_lat.len() as u64);
    assert_eq!(a.p50_latency_ms, reference(&a_lat, 50.0));
    assert_eq!(a.p95_latency_ms, reference(&a_lat, 95.0));
    assert_eq!(a.p50_first_token_ms, Some(reference(&a_ttft, 50.0)));
    assert_eq!(a.p95_first_token_ms, Some(reference(&a_ttft, 95.0)));
    assert_eq!(a.app_type.as_deref(), Some("claude"));
    let m = report.models.iter().find(|m| m.key == "opus").unwrap();
    assert_eq!(m.p50_latency_ms, reference(&opus, 50.0));
    assert_eq!(m.p95_latency_ms, reference(&opus, 95.0));
    assert_eq!(m.app_type, None);
    // Every bucket of the range has data; buckets hold the median.
    assert_eq!(a.sparkline.len(), SPARK_BUCKETS);
    assert!(a.sparkline.iter().all(Option::is_some));
    // Most requests first.
    assert_eq!(report.providers[0].key, "a");
}

#[test]
fn latency_without_first_token_and_open_range() {
    let db = Database::memory().unwrap();
    row(&db, "x", "p", "m", 300, None, 200, 100);
    row(&db, "y", "p", "m", 100, None, 200, 200);
    let report = db.get_latency_report(None, None, None).unwrap();
    let p = &report.providers[0];
    assert_eq!((p.p50_latency_ms, p.p95_latency_ms), (100, 300));
    assert_eq!(p.first_token_count, 0);
    assert_eq!(p.p50_first_token_ms, None);
    assert_eq!(p.sparkline.first().copied().flatten(), Some(300));
    assert_eq!(p.sparkline.last().copied().flatten(), Some(100));
}

fn price(db: &Database, model: &str, input: &str, cache_read: &str) {
    db.conn
        .lock()
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name,
                input_cost_per_million, output_cost_per_million, cache_read_cost_per_million)
             VALUES (?1, ?1, ?2, '15', ?3)",
            rusqlite::params![model, input, cache_read],
        )
        .unwrap();
}

#[test]
fn prompt_cache_saving_formula() {
    let d = |s: &str| rust_decimal::Decimal::from_str(s).unwrap();
    assert_eq!(
        prompt_cache_saving(1_000_000, d("3"), d("0.3"), d("1")),
        d("2.7")
    );
    assert_eq!(
        prompt_cache_saving(500_000, d("3"), d("0.3"), d("2")),
        d("2.7")
    );
    // A cache read never "saves" a negative amount.
    assert_eq!(prompt_cache_saving(1_000, d("1"), d("2"), d("1")), d("0"));
}

#[test]
fn cache_savings_on_pricing_fixtures() {
    let db = Database::memory().unwrap();
    price(&db, "claude-x", "3", "0.3");
    {
        let conn = db.conn.lock().unwrap();
        conn.execute_batch(
            "INSERT INTO providers (id, app_type, name, settings_config)
               VALUES ('p1', 'claude', 'Relay', '{}');
             INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                cache_read_tokens, total_cost_usd, cost_multiplier, latency_ms, status_code, created_at)
             VALUES ('a', 'p1', 'claude', 'claude-x', 1000000, '1', '1', 1, 200, 100),
                    ('b', 'p1', 'claude', 'claude-x', 500000, '1', '2', 1, 200, 100),
                    ('c', 'p1', 'claude', 'mystery', 1000000, '0', '1', 1, 200, 100);
             INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                latency_ms, status_code, created_at, request_tag, saved_cost_usd)
             VALUES ('h1', 'p1', 'claude', 'claude-x', 1, 200, 100, 'cache_hit', '0.25'),
                    ('h2', 'p1', 'claude', 'claude-x', 1, 200, 100, 'cache_hit', '0.5');",
        )
        .unwrap();
    }
    let report = db.get_cache_savings(None, None, None).unwrap();
    let x = report.rows.iter().find(|r| r.model == "claude-x").unwrap();
    assert_eq!(x.provider_name, "Relay");
    assert_eq!(x.cache_read_tokens, 1_500_000);
    // 1M × 2.7/M + 0.5M × 2.7/M × 2 = 5.4
    assert!((x.prompt_cache_saved_usd - 5.4).abs() < 1e-9);
    assert_eq!(x.response_cache_hits, 2);
    assert!((x.response_cache_saved_usd - 0.75).abs() < 1e-9);
    assert!((x.total_saved_usd - 6.15).abs() < 1e-9);
    assert!(x.priced);
    let m = report.rows.iter().find(|r| r.model == "mystery").unwrap();
    assert!(!m.priced);
    assert_eq!(m.prompt_cache_saved_usd, 0.0);
    assert!((report.total_saved_usd - 6.15).abs() < 1e-9);
    // Out of range: nothing.
    let none = db.get_cache_savings(Some(1000), Some(2000), None).unwrap();
    assert!(none.rows.is_empty());
}

#[test]
fn cache_hit_logs_the_avoided_cost_without_tokens() {
    use crate::proxy::request_meta::{RequestLogExtras, TAG_CACHE_HIT};
    use crate::proxy::usage::logger::UsageLogger;
    use crate::proxy::usage::parser::TokenUsage;
    let db = Database::memory().unwrap();
    price(&db, "claude-x", "3", "0.3");
    let usage = TokenUsage {
        input_tokens: 1_000_000,
        output_tokens: 0,
        ..Default::default()
    };
    let extras = RequestLogExtras {
        request_tag: Some(TAG_CACHE_HIT.into()),
        ..Default::default()
    };
    UsageLogger::new(&db)
        .log_with_calculation(
            "hit-1".into(),
            "p1".into(),
            "claude".into(),
            "claude-x".into(),
            "claude-x".into(),
            "claude-x".into(),
            usage,
            rust_decimal::Decimal::ONE,
            1,
            None,
            200,
            None,
            None,
            false,
            &extras,
        )
        .unwrap();
    let (tokens, cost, saved): (i64, String, Option<String>) = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT input_tokens, total_cost_usd, saved_cost_usd FROM proxy_request_logs
              WHERE request_id = 'hit-1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(tokens, 0);
    assert_eq!(cost.parse::<f64>().unwrap(), 0.0);
    assert!((saved.unwrap().parse::<f64>().unwrap() - 3.0).abs() < 1e-9);
}

#[test]
fn cached_body_usage_is_read_per_protocol() {
    use crate::proxy::response_cache::cached_usage;
    let claude = br#"{"id":"msg_1","type":"message","usage":{"input_tokens":7,"output_tokens":3}}"#;
    let u = cached_usage("claude", claude);
    assert_eq!((u.input_tokens, u.output_tokens), (7, 3));
    assert!(u.message_id.is_none(), "must not reuse the original row id");
    assert_eq!(cached_usage("claude", b"not json").input_tokens, 0);
}

#[test]
fn unpriced_model_shows_until_a_price_is_added() {
    let db = Database::memory().unwrap();
    {
        let conn = db.conn.lock().unwrap();
        conn.execute_batch(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                pricing_model, input_tokens, output_tokens, total_cost_usd, latency_ms,
                status_code, created_at)
             VALUES ('u1', 'p1', 'claude', 'mystery-model', 'mystery-model', 1000, 500, '0', 1, 200, 100),
                    ('u2', 'p1', 'claude-desktop', 'mystery-model', 'mystery-model', 2000, 0, '0', 1, 200, 100),
                    ('p', 'p1', 'claude', 'claude-x', 'claude-x', 10, 10, '0.1', 1, 200, 100);
             INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                input_tokens, total_cost_usd, cost_multiplier, latency_ms, status_code, created_at)
             VALUES ('free', 'local', 'claude', 'llama3', 900, '0', '0', 1, 200, 100);",
        )
        .unwrap();
    }
    let u = db.get_unpriced_usage(None, None, None).unwrap();
    assert_eq!(u.request_count, 2);
    assert_eq!(u.total_tokens, 3500);
    assert_eq!(u.models.len(), 1);
    assert_eq!(u.models[0].model, "mystery-model");
    assert_eq!(u.models[0].app_type, "claude");

    // Adding the price backfills the rows and the warning disappears.
    price(&db, "mystery-model", "2", "0.2");
    db.backfill_missing_usage_costs_for_model("mystery-model")
        .unwrap();
    let u = db.get_unpriced_usage(None, None, None).unwrap();
    assert_eq!(u, UnpricedUsage::default());
    let cost: String = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id = 'u1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(cost.parse::<f64>().unwrap() > 0.0);
}

// ---------------------------------------------------------------------------
// QA-07: latency day cache
// ---------------------------------------------------------------------------

/// The report straight from the log (cache table dropped inside a savepoint).
fn report_without_cache(
    db: &Database,
    start: Option<i64>,
    end: Option<i64>,
    app: Option<&str>,
) -> LatencyReport {
    let conn = db.conn.lock().unwrap();
    conn.execute_batch("SAVEPOINT nocache; DROP TABLE latency_day_cache;")
        .unwrap();
    let report = latency_report_on_conn(&conn, start, end, app).unwrap();
    conn.execute_batch("ROLLBACK TO nocache; RELEASE nocache;")
        .unwrap();
    report
}

fn cached_day_count(db: &Database) -> i64 {
    db.conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM latency_day_cache WHERE row_count = 0",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn day_cache_gives_the_same_report_as_the_log() {
    let db = Database::memory().unwrap();
    let day = super::latency_cache::DAY_SECS;
    let now = chrono::Utc::now().timestamp();
    let today_start = now - now.rem_euclid(day);
    let mut seed: u64 = 3;
    // Ten days back to now, two providers, three models, some failures,
    // cache hits and rows without a first token.
    for i in 0..3000i64 {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let r = (seed >> 33) as i64;
        let ts = (today_start - 10 * day + (i * 11 * day) / 3000).min(now);
        let status = if r % 17 == 0 { 500 } else { 200 };
        let first_token = (r % 3 != 0).then_some(50 + r % 900);
        row(
            &db,
            &format!("r{i}"),
            &format!("p{}", r % 2),
            &format!("m{}", (r >> 4) % 3),
            100 + r % 5000,
            first_token,
            status,
            ts,
        );
    }
    db.conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE proxy_request_logs SET request_tag = 'cache_hit'
              WHERE request_id IN ('r5', 'r6')",
            [],
        )
        .unwrap();

    let ranges = [
        (Some(today_start - 7 * day), Some(now)),
        (
            Some(today_start - 7 * day + 3600),
            Some(today_start - 2 * day - 7200),
        ),
        (None, None),
        (Some(today_start - 9 * day), None),
    ];
    for (start, end) in ranges {
        for app in [None, Some("claude"), Some("codex")] {
            let expected = report_without_cache(&db, start, end, app);
            let actual = db.get_latency_report(start, end, app).unwrap();
            assert_eq!(actual, expected, "range {start:?}..{end:?} app {app:?}");
        }
    }
    assert!(cached_day_count(&db) >= 9, "closed days are cached");

    // A new row in a cached day, a deleted row and a changed latency drop
    // the affected days; the next report reads them from the log again.
    let range = (Some(today_start - 7 * day), Some(now));
    row(
        &db,
        "late",
        "p0",
        "m0",
        99_999,
        Some(10),
        200,
        today_start - 3 * day + 5,
    );
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM proxy_request_logs WHERE request_id = 'r1500'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE proxy_request_logs SET latency_ms = 77777 WHERE request_id = 'r1000'",
            [],
        )
        .unwrap();
    }
    let expected = report_without_cache(&db, range.0, range.1, None);
    assert_eq!(
        db.get_latency_report(range.0, range.1, None).unwrap(),
        expected
    );
    assert!(expected.providers.iter().any(|p| p.p95_latency_ms > 0));
}

#[test]
fn todays_rows_are_never_cached() {
    let db = Database::memory().unwrap();
    let now = chrono::Utc::now().timestamp();
    row(&db, "a", "p0", "m0", 100, None, 200, now);
    db.get_latency_report(None, None, None).unwrap();
    db.get_latency_report(Some(now - 40 * 86_400), Some(now), None)
        .unwrap();
    let today = super::latency_cache::day_of(now);
    let cached_today: i64 = db
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM latency_day_cache WHERE day >= ?1",
            [today],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(cached_today, 0);
}

#[test]
fn warm_up_fills_every_closed_day_before_the_first_report() {
    let db = Database::memory().unwrap();
    let day = super::latency_cache::DAY_SECS;
    let now = chrono::Utc::now().timestamp();
    let today_start = now - now.rem_euclid(day);
    // Rows on 20 closed days (more than two warm-up chunks) and today.
    for i in 0..20i64 {
        let ts = today_start - (20 - i) * day + 3600;
        row(
            &db,
            &format!("d{i}"),
            "p0",
            "m0",
            100 + i,
            Some(40),
            200,
            ts,
        );
    }
    row(&db, "today", "p0", "m0", 900, None, 200, now);

    assert_eq!(cached_day_count(&db), 0);
    assert_eq!(db.warm_latency_day_cache().unwrap(), 20);
    assert_eq!(cached_day_count(&db), 20);
    // Running it again changes nothing.
    db.warm_latency_day_cache().unwrap();
    assert_eq!(cached_day_count(&db), 20);

    // The report now only reads cached days plus today's rows from the log,
    // and matches the report straight from the log.
    let range = (Some(today_start - 20 * day), Some(now));
    let cached = db.get_latency_report(range.0, range.1, None).unwrap();
    assert_eq!(cached, report_without_cache(&db, range.0, range.1, None));
    assert_eq!(cached_day_count(&db), 20);
}

#[test]
fn warm_up_with_an_empty_log_does_nothing() {
    let db = Database::memory().unwrap();
    assert_eq!(db.warm_latency_day_cache().unwrap(), 0);
    assert_eq!(cached_day_count(&db), 0);
}
