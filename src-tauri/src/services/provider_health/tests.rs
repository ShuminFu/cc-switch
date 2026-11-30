use super::*;
use crate::provider::Provider;
use serde_json::json;

const NOW: i64 = 1_800_000_000;

fn sample(age_secs: i64, latency_ms: u64, ttft: Option<u64>, ok: bool) -> RequestSample {
    RequestSample {
        created_at: NOW - age_secs,
        latency_ms,
        first_token_ms: ttft,
        ok,
    }
}

#[test]
fn percentile_uses_nearest_rank() {
    let values: Vec<u64> = (1..=100).collect();
    assert_eq!(percentile(&values, 50.0), Some(50));
    assert_eq!(percentile(&values, 95.0), Some(95));
    assert_eq!(percentile(&[7], 95.0), Some(7));
    assert_eq!(percentile(&[], 50.0), None);
}

#[test]
fn summarize_computes_latency_ttft_error_rate_and_hourly_sparkline() {
    let mut samples = Vec::new();
    // 20 successful requests in the last hour, latencies 100..=2000.
    for i in 1..=20u64 {
        samples.push(sample(60, i * 100, Some(i * 10), true));
    }
    // 5 failures three hours ago (latency ignored for percentiles).
    for _ in 0..5 {
        samples.push(sample(3 * 3600 + 10, 99_999, None, false));
    }
    // Outside the window: ignored.
    samples.push(sample(WINDOW_SECS + 1, 1, Some(1), true));

    let s = summarize(&samples, NOW);
    assert_eq!(s.requests, 25);
    assert_eq!(s.errors, 5);
    assert_eq!(s.error_rate, Some(0.2));
    assert_eq!(s.p50_latency_ms, Some(1000));
    assert_eq!(s.p95_latency_ms, Some(1900));
    assert_eq!(s.ttft_p50_ms, Some(100));
    assert_eq!(s.sparkline.len(), SPARKLINE_BUCKETS);
    // Newest bucket holds the last hour.
    let last = s.sparkline.last().unwrap();
    assert_eq!((last.requests, last.errors), (20, 0));
    assert_eq!(last.p50_latency_ms, Some(1000));
    let failing = &s.sparkline[SPARKLINE_BUCKETS - 4];
    assert_eq!((failing.requests, failing.errors), (5, 5));
    assert_eq!(failing.p50_latency_ms, None);
}

#[test]
fn summarize_without_requests_has_no_rates() {
    let s = summarize(&[], NOW);
    assert_eq!(s.requests, 0);
    assert_eq!(s.error_rate, None);
    assert_eq!(s.p50_latency_ms, None);
    assert!(s.sparkline.iter().all(|b| b.requests == 0));
}

fn provider(id: &str, base: &str, sort: usize) -> Provider {
    let mut p = Provider::with_id(
        id.to_string(),
        format!("Provider {id}"),
        json!({ "env": { "ANTHROPIC_BASE_URL": base } }),
        None,
    );
    p.sort_index = Some(sort);
    p
}

#[test]
fn rows_carry_breaker_state_reason_health_and_base_url() {
    let mut providers = indexmap::IndexMap::new();
    providers.insert("b".to_string(), provider("b", "https://b.example/", 2));
    providers.insert("a".to_string(), provider("a", "https://a.example", 1));

    let mut breakers = HashMap::new();
    breakers.insert(
        "b".to_string(),
        CircuitBreakerStats {
            state: CircuitState::Open,
            consecutive_failures: 4,
            consecutive_successes: 0,
            total_requests: 10,
            failed_requests: 4,
            window_error_rate: 0.4,
            next_retry_in_secs: Some(30),
            open_reason: Some(OpenReason::RateLimited),
        },
    );
    let mut health = HashMap::new();
    health.insert(
        ("claude".to_string(), "b".to_string()),
        ProviderHealth {
            provider_id: "b".to_string(),
            app_type: "claude".to_string(),
            is_healthy: false,
            consecutive_failures: 4,
            last_success_at: None,
            last_failure_at: Some("2026-11-30T00:00:00Z".to_string()),
            last_error: Some("429".to_string()),
            updated_at: "2026-11-30T00:00:00Z".to_string(),
        },
    );
    let mut samples = HashMap::new();
    samples.insert(
        ("claude".to_string(), "a".to_string()),
        vec![sample(10, 300, Some(50), true)],
    );

    let rows = build_app_rows(
        &AppType::Claude,
        &providers,
        Some("a"),
        &breakers,
        &health,
        &samples,
        &AppRoutingState::default(),
        NOW,
    );
    assert_eq!(
        rows.iter()
            .map(|r| r.provider_id.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"],
        "rows follow the provider sort order"
    );
    let a = &rows[0];
    assert!(a.is_current);
    assert_eq!(a.state, DashboardBreakerState::Unknown);
    assert_eq!(a.open_reason, None);
    assert!(a.is_healthy);
    assert_eq!(a.base_url.as_deref(), Some("https://a.example"));
    assert_eq!(a.stats.p50_latency_ms, Some(300));

    let b = &rows[1];
    assert!(!b.is_current);
    assert_eq!(b.state, DashboardBreakerState::Open);
    assert_eq!(b.open_reason, Some(OpenReason::RateLimited));
    assert_eq!(b.next_retry_in_secs, Some(30));
    assert!(!b.is_healthy);
    assert_eq!(b.last_error.as_deref(), Some("429"));
    assert_eq!(b.base_url.as_deref(), Some("https://b.example"));
    assert_eq!(b.stats.requests, 0);
    assert!(a.cooldown.is_none() && a.quota_demotion.is_none() && a.budget.is_none());
}

#[test]
fn dashboard_serializes_in_camel_case_with_snake_case_states() {
    let row = ProviderHealthRow {
        app_type: "codex".to_string(),
        provider_id: "p".to_string(),
        provider_name: "P".to_string(),
        is_current: false,
        base_url: None,
        state: DashboardBreakerState::HalfOpen,
        open_reason: None,
        next_retry_in_secs: None,
        is_healthy: true,
        consecutive_failures: 0,
        last_error: None,
        last_failure_at: None,
        stats: LatencySummary::default(),
        cooldown: None,
        quota_demotion: None,
        budget: None,
    };
    let value = serde_json::to_value(&row).unwrap();
    assert_eq!(value["state"], "half_open");
    assert_eq!(value["providerId"], "p");
    assert!(value["stats"].get("p95LatencyMs").is_some());
    assert!(value["cooldown"].is_null());
    assert!(value["quotaDemotion"].is_null());
    assert!(value["budget"].is_null());
}

#[test]
fn load_samples_reads_only_proxied_requests_in_the_window() {
    let db = Database::memory().unwrap();
    {
        let conn = db.conn.lock().unwrap();
        for (id, created, latency, status, source) in [
            ("r1", NOW - 10, 120, 200, "proxy"),
            ("r2", NOW - 20, 0, 200, "codex_session"),
            ("r3", NOW - WINDOW_SECS - 10, 50, 200, "proxy"),
            ("r4", NOW - 30, 900, 502, "proxy"),
        ] {
            conn.execute(
                "INSERT INTO proxy_request_logs
                    (request_id, provider_id, app_type, model, latency_ms, first_token_ms,
                     status_code, created_at, data_source)
                 VALUES (?1, 'p', 'claude', 'm', ?2, 40, ?3, ?4, ?5)",
                rusqlite::params![id, latency, status, created, source],
            )
            .unwrap();
        }
    }
    let samples = load_samples(&db, NOW - WINDOW_SECS).unwrap();
    let list = &samples[&("claude".to_string(), "p".to_string())];
    assert_eq!(list.len(), 2);
    assert!(list.iter().any(|s| s.ok && s.latency_ms == 120));
    assert!(list.iter().any(|s| !s.ok && s.latency_ms == 900));
}

const NOW_MS: i64 = NOW * 1000;

fn cooldown_view(id: &str, kind: CooldownKind, until_ms: i64, source: &str) -> CooldownView {
    CooldownView {
        provider_id: id.to_string(),
        kind,
        remaining_secs: ((until_ms - NOW_MS) / 1000).max(0) as u64,
        until_epoch_ms: until_ms,
        source: source.to_string(),
    }
}

fn exhaustion(id: &str, until_ms: i64) -> QuotaExhaustion {
    QuotaExhaustion {
        provider_id: id.to_string(),
        until_epoch_ms: until_ms,
        source: "five_hour 100%".to_string(),
    }
}

#[test]
fn split_cooldowns_separates_rate_limits_from_quota_demotions() {
    let (rate_limited, demoted) = split_cooldowns(
        vec![
            cooldown_view(
                "a",
                CooldownKind::RateLimited,
                NOW_MS + 30_000,
                "retry-after: 30",
            ),
            cooldown_view(
                "b",
                CooldownKind::QuotaExhausted,
                NOW_MS + 600_000,
                "x-ratelimit-remaining-tokens: 0",
            ),
            // Already over: dropped.
            cooldown_view("c", CooldownKind::RateLimited, NOW_MS - 1, "old"),
        ],
        vec![
            // Rate-limited and out of quota: both are shown.
            exhaustion("a", NOW_MS + 3_600_500),
            // Listed by the router already: the router's entry wins.
            exhaustion("b", NOW_MS + 7_200_000),
            exhaustion("d", NOW_MS - 1),
        ],
        NOW_MS,
    );
    assert_eq!(rate_limited.len(), 1);
    assert_eq!(rate_limited["a"].remaining_secs, 30);
    assert_eq!(rate_limited["a"].source, "retry-after: 30");
    assert_eq!(demoted.len(), 2);
    assert_eq!(demoted["a"].kind, CooldownKind::QuotaExhausted);
    assert_eq!(demoted["a"].until_epoch_ms, NOW_MS + 3_600_500);
    assert_eq!(demoted["a"].remaining_secs, 3601, "rounded up");
    assert_eq!(demoted["a"].source, "subscription five_hour 100%");
    assert_eq!(demoted["b"].until_epoch_ms, NOW_MS + 600_000);
    assert!(!demoted.contains_key("d"));
}

#[test]
fn provider_budgets_report_spend_vs_limit_only_where_a_limit_applies() {
    let mut providers = indexmap::IndexMap::new();
    providers.insert("a".to_string(), provider("a", "https://a.example", 1));
    providers.insert("b".to_string(), provider("b", "https://b.example", 2));
    let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
    let spend = SpendCounters::default();
    spend.add("claude", "a", 4.0, today);
    spend.add("claude", "b", 9.0, today);

    let budgets = provider_budgets(
        "claude",
        &providers,
        |p| {
            if p.id == "a" {
                (
                    BudgetLimits::new(Some(5.0), Some(100.0)),
                    BudgetAction::Block,
                )
            } else {
                (BudgetLimits::default(), BudgetAction::Failover)
            }
        },
        &spend,
        today,
    );
    assert!(!budgets.contains_key("b"), "no limit, no budget");
    let a = &budgets["a"];
    assert_eq!(a.action, BudgetAction::Block);
    assert_eq!(a.usage.len(), 2);
    let daily = &a.usage[0];
    assert_eq!(daily.period, budget::BudgetPeriod::Daily);
    assert_eq!((daily.spent_usd, daily.limit_usd), (4.0, 5.0));
    assert_eq!(daily.percent, 80.0);
    assert_eq!(a.usage[1].period, budget::BudgetPeriod::Monthly);
    assert_eq!(a.usage[1].limit_usd, 100.0);
}

#[test]
fn rows_carry_cooldown_quota_demotion_and_budget() {
    let mut providers = indexmap::IndexMap::new();
    providers.insert("a".to_string(), provider("a", "https://a.example", 1));
    providers.insert("b".to_string(), provider("b", "https://b.example", 2));
    let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
    let spend = SpendCounters::default();
    spend.add("claude", "b", 12.0, today);
    let (cooldowns, quotas) = split_cooldowns(
        vec![cooldown_view(
            "a",
            CooldownKind::RateLimited,
            NOW_MS + 45_000,
            "retry-after: 45",
        )],
        vec![exhaustion("b", NOW_MS + 3_600_000)],
        NOW_MS,
    );
    let routing = AppRoutingState {
        cooldowns,
        quotas,
        budgets: provider_budgets(
            "claude",
            &providers,
            |p| {
                (
                    BudgetLimits::new(None, (p.id == "b").then_some(10.0)),
                    BudgetAction::Failover,
                )
            },
            &spend,
            today,
        ),
    };
    let rows = build_app_rows(
        &AppType::Claude,
        &providers,
        None,
        &HashMap::new(),
        &HashMap::new(),
        &HashMap::new(),
        &routing,
        NOW,
    );
    let (a, b) = (&rows[0], &rows[1]);
    assert_eq!(a.cooldown.as_ref().unwrap().remaining_secs, 45);
    assert!(a.quota_demotion.is_none() && a.budget.is_none());
    assert!(b.cooldown.is_none());
    assert_eq!(
        b.quota_demotion.as_ref().unwrap().until_epoch_ms,
        NOW_MS + 3_600_000
    );
    let usage = &b.budget.as_ref().unwrap().usage;
    assert_eq!(usage.len(), 1);
    assert!(usage[0].exhausted());

    let value = serde_json::to_value(b).unwrap();
    assert_eq!(value["quotaDemotion"]["kind"], "quota_exhausted");
    assert_eq!(value["budget"]["action"], "failover");
    assert_eq!(value["budget"]["usage"][0]["period"], "monthly");
    assert_eq!(value["budget"]["usage"][0]["spentUsd"], 12.0);
    assert_eq!(value["budget"]["usage"][0]["limitUsd"], 10.0);
    assert_eq!(
        serde_json::to_value(a).unwrap()["cooldown"]["kind"],
        "rate_limited"
    );
}
