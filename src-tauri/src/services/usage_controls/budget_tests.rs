//! Budget tests (CO-01, OB-01, OB-02, OB-06).

use super::*;
use crate::services::activity::ActivityKind;

fn budget(id: &str, scope: BudgetScope, amount: f64, action: BudgetAction) -> Budget {
    Budget {
        id: id.into(),
        name: format!("budget {id}"),
        scope,
        app: (scope != BudgetScope::Global).then(|| "claude".to_string()),
        provider_id: (scope == BudgetScope::Provider).then(|| "p1".to_string()),
        period: BudgetPeriod::Monthly,
        amount_usd: amount,
        thresholds: default_thresholds(),
        action,
        enabled: true,
        project_id: None,
        week_start: None,
        rolling_hours: None,
        unpriced_usd_per_mtok: None,
    }
}

pub(crate) fn insert_log(db: &Database, id: &str, app: &str, provider: &str, cost: f64, ts: i64) {
    let conn = db.conn.lock().unwrap();
    conn.execute(
        "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
            total_cost_usd, latency_ms, status_code, created_at)
         VALUES (?1, ?2, ?3, 'm', ?4, 10, 200, ?5)",
        rusqlite::params![id, provider, app, cost.to_string(), ts],
    )
    .unwrap();
}

fn threshold_events(db: &Database) -> usize {
    db.list_activity(100)
        .unwrap()
        .iter()
        .filter(|e| e.kind == ActivityKind::BudgetThreshold.as_str())
        .count()
}

#[test]
fn validation_rejects_bad_budgets() {
    let mut b = budget("a", BudgetScope::App, 10.0, BudgetAction::Notify);
    assert!(b.validate().is_ok());
    b.amount_usd = 0.0;
    assert!(b.validate().is_err());
    let mut b = budget("a", BudgetScope::Provider, 10.0, BudgetAction::Notify);
    b.provider_id = None;
    assert!(b.validate().is_err());
    let mut b = budget("a", BudgetScope::Global, 10.0, BudgetAction::Notify);
    b.thresholds = vec![0];
    assert!(b.validate().is_err());
}

#[test]
fn spend_respects_scope_and_period() {
    let db = Database::memory().unwrap();
    let now = Local::now();
    let ts = now.timestamp();
    insert_log(&db, "a", "claude", "p1", 1.0, ts);
    insert_log(&db, "b", "claude", "p2", 2.0, ts);
    insert_log(&db, "c", "codex", "p1", 4.0, ts);
    insert_log(&db, "d", "claude-desktop", "p9", 8.0, ts);
    // Last year: outside every current period.
    insert_log(&db, "old", "claude", "p1", 100.0, ts - 400 * 86400);

    let global = budget("g", BudgetScope::Global, 100.0, BudgetAction::Notify);
    assert!((status_of(&db, &global, &now).unwrap().spent_usd - 15.0).abs() < 1e-9);
    let app = budget("a", BudgetScope::App, 100.0, BudgetAction::Notify);
    // claude-desktop folds into claude, like the dashboard.
    assert!((status_of(&db, &app, &now).unwrap().spent_usd - 11.0).abs() < 1e-9);
    let provider = budget("p", BudgetScope::Provider, 100.0, BudgetAction::Notify);
    assert!((status_of(&db, &provider, &now).unwrap().spent_usd - 1.0).abs() < 1e-9);
}

#[test]
fn crossing_a_threshold_records_one_event_per_period() {
    let db = Database::memory().unwrap();
    save_budgets(
        &db,
        &[budget("g", BudgetScope::Global, 10.0, BudgetAction::Notify)],
    )
    .unwrap();
    let now = Local::now();
    insert_log(&db, "a", "claude", "p1", 6.0, now.timestamp());

    assert_eq!(check_thresholds(&db, now).unwrap(), vec![("g".into(), 50)]);
    // Same period, nothing new crossed: no further event.
    assert!(check_thresholds(&db, now).unwrap().is_empty());
    assert_eq!(threshold_events(&db), 1);

    // Jumping past 80 and 100 at once yields a single (highest) event.
    insert_log(&db, "b", "claude", "p1", 5.0, now.timestamp());
    assert_eq!(check_thresholds(&db, now).unwrap(), vec![("g".into(), 100)]);
    assert!(check_thresholds(&db, now).unwrap().is_empty());
    assert_eq!(threshold_events(&db), 2);
}

#[test]
fn new_period_resets_fired_thresholds() {
    let mut state = AlertState::default();
    let mut status = BudgetStatus {
        budget: budget("g", BudgetScope::Global, 10.0, BudgetAction::Notify),
        spent_usd: 6.0,
        remaining_usd: 4.0,
        percent: 60.0,
        period_key: "2026-10".into(),
        exceeded: false,
        session_id: None,
    };
    assert_eq!(newly_crossed(&mut state, &status), Some(50));
    assert_eq!(newly_crossed(&mut state, &status), None);
    status.period_key = "2026-11".into();
    assert_eq!(newly_crossed(&mut state, &status), Some(50));
}

#[test]
fn enforcement_blocks_and_throttles_only_exceeded_matching_budgets() {
    let db = Database::memory().unwrap();
    let ts = Local::now().timestamp();
    insert_log(&db, "a", "claude", "p1", 12.0, ts);
    save_budgets(
        &db,
        &[
            budget("block", BudgetScope::Provider, 10.0, BudgetAction::Block),
            budget("thr", BudgetScope::App, 10.0, BudgetAction::Throttle),
            budget("big", BudgetScope::Global, 1000.0, BudgetAction::Block),
            budget("note", BudgetScope::Global, 1.0, BudgetAction::Notify),
        ],
    )
    .unwrap();

    let e = enforcement_for(&db, "claude", "p1").unwrap();
    assert_eq!(e.blocked_by, vec!["budget block".to_string()]);
    assert!(e.throttle);
    let e = enforcement_for(&db, "claude", "p2").unwrap();
    assert!(e.blocked_by.is_empty());
    assert!(e.throttle);
    assert_eq!(
        enforcement_for(&db, "codex", "p1").unwrap(),
        Enforcement::default()
    );
}

#[test]
fn throttle_slots_space_requests() {
    let slots = std::sync::Mutex::new(HashMap::new());
    let t0 = std::time::Instant::now();
    let i = std::time::Duration::from_secs(5);
    assert_eq!(
        reserve_throttle_slot(&slots, "k", i, t0),
        std::time::Duration::ZERO
    );
    assert_eq!(reserve_throttle_slot(&slots, "k", i, t0), i);
    assert_eq!(reserve_throttle_slot(&slots, "k", i, t0), i * 2);
    assert_eq!(
        reserve_throttle_slot(&slots, "other", i, t0),
        std::time::Duration::ZERO
    );
}

#[test]
fn monthly_bounds_cover_the_whole_month() {
    let now = Local.with_ymd_and_hms(2026, 12, 15, 12, 0, 0).unwrap();
    let (_, _, first, next, key) = period_bounds(BudgetPeriod::Monthly, &now);
    assert_eq!(first, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
    assert_eq!(next, NaiveDate::from_ymd_opt(2027, 1, 1).unwrap());
    assert_eq!(key, "2026-12");
}

// ---------------------------------------------------------------------------
// OB-02: weekly and rolling windows, DST
// ---------------------------------------------------------------------------

/// A US-style zone without chrono-tz: UTC−5, with DST (UTC−4) from
/// 2026-03-08 02:00 to 2026-11-01 02:00 local time.
#[derive(Debug, Clone, Copy)]
struct TestDst;

impl TestDst {
    const STD: i32 = -5 * 3600;
    const DST: i32 = -4 * 3600;

    fn start() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 3, 8)
            .unwrap()
            .and_hms_opt(2, 0, 0)
            .unwrap()
    }

    fn end() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 1)
            .unwrap()
            .and_hms_opt(2, 0, 0)
            .unwrap()
    }

    fn fixed(secs: i32) -> chrono::FixedOffset {
        chrono::FixedOffset::east_opt(secs).unwrap()
    }
}

impl TimeZone for TestDst {
    type Offset = chrono::FixedOffset;

    fn from_offset(_: &chrono::FixedOffset) -> Self {
        TestDst
    }

    fn offset_from_local_date(
        &self,
        local: &NaiveDate,
    ) -> chrono::LocalResult<chrono::FixedOffset> {
        self.offset_from_local_datetime(&local.and_hms_opt(12, 0, 0).unwrap())
    }

    fn offset_from_local_datetime(
        &self,
        local: &chrono::NaiveDateTime,
    ) -> chrono::LocalResult<chrono::FixedOffset> {
        use chrono::LocalResult;
        let hour = chrono::Duration::hours(1);
        if *local >= Self::start() && *local < Self::start() + hour {
            LocalResult::None // spring forward gap
        } else if *local >= Self::end() - hour && *local < Self::end() {
            LocalResult::Ambiguous(Self::fixed(Self::DST), Self::fixed(Self::STD))
        } else if *local >= Self::start() && *local < Self::end() {
            LocalResult::Single(Self::fixed(Self::DST))
        } else {
            LocalResult::Single(Self::fixed(Self::STD))
        }
    }

    fn offset_from_utc_date(&self, utc: &NaiveDate) -> chrono::FixedOffset {
        self.offset_from_utc_datetime(&utc.and_hms_opt(12, 0, 0).unwrap())
    }

    fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> chrono::FixedOffset {
        // DST starts at 07:00 UTC and ends at 06:00 UTC.
        let start = Self::start() + chrono::Duration::hours(5);
        let end = Self::end() + chrono::Duration::hours(4);
        if *utc >= start && *utc < end {
            Self::fixed(Self::DST)
        } else {
            Self::fixed(Self::STD)
        }
    }
}

fn at(y: i32, m: u32, d: u32, h: u32) -> DateTime<TestDst> {
    let naive = NaiveDate::from_ymd_opt(y, m, d)
        .unwrap()
        .and_hms_opt(h, 0, 0)
        .unwrap();
    TestDst.from_local_datetime(&naive).earliest().unwrap()
}

#[test]
fn weekly_window_starts_on_the_configured_day() {
    // Wednesday 2026-12-16.
    let now = Local.with_ymd_and_hms(2026, 12, 16, 9, 0, 0).unwrap();
    let w = window(BudgetPeriod::Weekly, None, None, &now);
    assert_eq!(w.first_day, NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
    assert_eq!(
        w.day_after_last,
        NaiveDate::from_ymd_opt(2026, 12, 21).unwrap()
    );
    assert_eq!(w.key, "week-2026-12-14");
    // Week starting Sunday (6).
    let w = window(BudgetPeriod::Weekly, Some(6), None, &now);
    assert_eq!(w.first_day, NaiveDate::from_ymd_opt(2026, 12, 13).unwrap());
    // Starting today: the week begins today.
    let w = window(BudgetPeriod::Weekly, Some(2), None, &now);
    assert_eq!(w.first_day, NaiveDate::from_ymd_opt(2026, 12, 16).unwrap());
}

#[test]
fn weekly_window_across_dst_changes_spans_local_midnights() {
    // Week of Mon 2026-03-02 .. Mon 2026-03-09 contains spring forward (23 h day).
    let w = window(BudgetPeriod::Weekly, None, None, &at(2026, 3, 8, 12));
    assert_eq!(w.first_day, NaiveDate::from_ymd_opt(2026, 3, 2).unwrap());
    assert_eq!(w.end_ts - w.start_ts, 7 * 86400 - 3600);
    assert_eq!(w.start_ts, at(2026, 3, 2, 0).timestamp());
    assert_eq!(w.end_ts, at(2026, 3, 9, 0).timestamp());
    // Week of Mon 2026-10-26 .. 2026-11-02 contains fall back (25 h day).
    let w = window(BudgetPeriod::Weekly, None, None, &at(2026, 11, 1, 12));
    assert_eq!(w.end_ts - w.start_ts, 7 * 86400 + 3600);
    // Daily on the short and the long day.
    let d = window(BudgetPeriod::Daily, None, None, &at(2026, 3, 8, 12));
    assert_eq!(d.end_ts - d.start_ts, 23 * 3600);
    let d = window(BudgetPeriod::Daily, None, None, &at(2026, 11, 1, 12));
    assert_eq!(d.end_ts - d.start_ts, 25 * 3600);
}

#[test]
fn rolling_window_is_exact_hours_even_across_dst() {
    // 5 hours ending 2026-03-08 04:00 local (EDT) start at 22:00 EST the
    // day before: 6 hours on the wall clock, 5 real hours.
    let now = at(2026, 3, 8, 4);
    let w = window(BudgetPeriod::Rolling, None, Some(5), &now);
    assert_eq!(w.end_ts - w.start_ts, 5 * 3600);
    assert_eq!(w.end_ts, now.timestamp() + 1);
    assert_eq!(w.start_ts, at(2026, 3, 7, 22).timestamp() + 1);
    assert_eq!(w.key, "rolling-5h");
    // Fall back: 3 hours ending 02:30 EST are 3 real hours (01:xx twice).
    let now = at(2026, 11, 1, 2) + chrono::Duration::minutes(30);
    let w = window(BudgetPeriod::Rolling, None, Some(3), &now);
    assert_eq!(w.end_ts - w.start_ts, 3 * 3600);
    assert_eq!(w.start_ts, at(2026, 11, 1, 0).timestamp() + 1800 + 1);
    // A short window covers no whole rollup day.
    assert!(w.first_day >= w.day_after_last);
}

fn rolling(id: &str, hours: u32, amount: f64, action: BudgetAction) -> Budget {
    Budget {
        period: BudgetPeriod::Rolling,
        rolling_hours: Some(hours),
        ..budget(id, BudgetScope::Global, amount, action)
    }
}

#[test]
fn rolling_budget_frees_up_as_old_requests_leave_the_window() {
    let db = Database::memory().unwrap();
    let now = Local::now();
    let ts = now.timestamp();
    insert_log(&db, "old", "claude", "p1", 6.0, ts - 4 * 3600 - 1800); // 4.5 h ago
    insert_log(&db, "new", "claude", "p1", 5.0, ts - 600);
    let b = rolling("r", 5, 10.0, BudgetAction::Block);
    save_budgets(&db, std::slice::from_ref(&b)).unwrap();

    let s = status_of(&db, &b, &now).unwrap();
    assert!((s.spent_usd - 11.0).abs() < 1e-9);
    assert!(s.exceeded);
    assert_eq!(
        enforcement_for(&db, "claude", "p1").unwrap().blocked_by,
        vec!["budget r".to_string()]
    );

    // One hour later the 4.5 h old request has left the 5 h window.
    let later = now + chrono::Duration::hours(1);
    let s = status_of(&db, &b, &later).unwrap();
    assert!((s.spent_usd - 5.0).abs() < 1e-9);
    assert!(!s.exceeded);
}

#[test]
fn rolling_thresholds_rearm_when_spend_falls_back() {
    let mut state = AlertState::default();
    let b = rolling("r", 5, 10.0, BudgetAction::Notify);
    let mut status = BudgetStatus {
        budget: b,
        spent_usd: 6.0,
        remaining_usd: 4.0,
        percent: 60.0,
        period_key: "rolling-5h".into(),
        exceeded: false,
        session_id: None,
    };
    assert_eq!(newly_crossed(&mut state, &status), Some(50));
    assert_eq!(newly_crossed(&mut state, &status), None);
    status.percent = 10.0;
    assert_eq!(newly_crossed(&mut state, &status), None);
    status.percent = 55.0;
    assert_eq!(newly_crossed(&mut state, &status), Some(50));
}

#[test]
fn rolling_and_weekly_validation() {
    let mut b = rolling("r", 5, 10.0, BudgetAction::Notify);
    assert!(b.validate().is_ok());
    b.rolling_hours = None;
    assert!(b.validate().is_err());
    b.rolling_hours = Some(MAX_ROLLING_HOURS + 1);
    assert!(b.validate().is_err());
    let mut b = budget("w", BudgetScope::Global, 1.0, BudgetAction::Notify);
    b.period = BudgetPeriod::Weekly;
    b.week_start = Some(7);
    assert!(b.validate().is_err());
    b.week_start = Some(6);
    assert!(b.validate().is_ok());
}

// ---------------------------------------------------------------------------
// OB-01: session and project scopes
// ---------------------------------------------------------------------------

fn insert_scoped(
    db: &Database,
    id: &str,
    app: &str,
    cost: f64,
    session: Option<&str>,
    project: Option<&str>,
    ts: i64,
) {
    let conn = db.conn.lock().unwrap();
    conn.execute(
        "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
            total_cost_usd, latency_ms, status_code, created_at, session_id, project_id)
         VALUES (?1, 'p1', ?2, 'm', ?3, 10, 200, ?4, ?5, ?6)",
        rusqlite::params![id, app, cost.to_string(), ts, session, project],
    )
    .unwrap();
}

#[test]
fn session_budget_applies_to_each_session_on_its_own() {
    let db = Database::memory().unwrap();
    let ts = Local::now().timestamp();
    insert_scoped(&db, "a", "claude", 0.7, Some("s1"), None, ts - 20);
    insert_scoped(&db, "b", "claude", 0.4, Some("s1"), None, ts - 10);
    insert_scoped(&db, "c", "claude", 0.5, Some("s2"), None, ts - 5);
    let mut b = budget("s", BudgetScope::Session, 1.0, BudgetAction::Block);
    b.app = None;
    save_budgets(&db, std::slice::from_ref(&b)).unwrap();

    let e = request_enforcement(&db, "claude", Some("s1"), None).unwrap();
    assert_eq!(e.blocked_by, vec!["budget s".to_string()]);
    let blocked = |s: &str| {
        !request_enforcement(&db, "claude", Some(s), None)
            .unwrap()
            .blocked_by
            .is_empty()
    };
    assert!(!blocked("s2"));
    assert!(!blocked("s3"));
    // Provider-level enforcement ignores request scopes.
    assert_eq!(
        enforcement_for(&db, "claude", "p1").unwrap(),
        Enforcement::default()
    );
    // The panel shows the latest session.
    let s = status_of(&db, &b, &Local::now()).unwrap();
    assert_eq!(s.session_id.as_deref(), Some("s2"));
    assert!((s.spent_usd - 0.5).abs() < 1e-9);
}

#[test]
fn session_budget_with_app_filter_ignores_other_apps() {
    let db = Database::memory().unwrap();
    let ts = Local::now().timestamp();
    insert_scoped(&db, "a", "codex", 5.0, Some("s1"), None, ts);
    let b = budget("s", BudgetScope::Session, 1.0, BudgetAction::Block);
    save_budgets(&db, &[b]).unwrap();
    let blocked = |app: &str| {
        !request_enforcement(&db, app, Some("s1"), None)
            .unwrap()
            .blocked_by
            .is_empty()
    };
    assert!(!blocked("codex"));
    // claude-desktop folds into claude; the session's claude spend is $5.
    insert_scoped(&db, "b", "claude-desktop", 5.0, Some("s1"), None, ts);
    assert!(blocked("claude"));
}

#[test]
fn project_budget_caps_one_project() {
    let db = Database::memory().unwrap();
    let ts = Local::now().timestamp();
    insert_scoped(&db, "a", "claude", 3.0, None, Some("proj-1"), ts);
    insert_scoped(&db, "b", "codex", 3.0, None, Some("proj-1"), ts);
    insert_scoped(&db, "c", "claude", 9.0, None, Some("proj-2"), ts);
    let mut b = budget("p", BudgetScope::Project, 5.0, BudgetAction::Throttle);
    b.app = None;
    b.project_id = Some("proj-1".into());
    assert!(b.validate().is_ok());
    save_budgets(&db, std::slice::from_ref(&b)).unwrap();
    let spent = status_of(&db, &b, &Local::now()).unwrap().spent_usd;
    assert!((spent - 6.0).abs() < 1e-9);
    let throttled = |p: Option<&str>| {
        request_enforcement(&db, "claude", None, p)
            .unwrap()
            .throttle
    };
    assert!(throttled(Some("proj-1")));
    assert!(!throttled(Some("proj-2")));
    assert!(!throttled(None));
    b.project_id = None;
    assert!(b.validate().is_err());
}

#[test]
fn statuses_for_request_lists_covering_budgets_by_percent() {
    let db = Database::memory().unwrap();
    let ts = Local::now().timestamp();
    insert_scoped(&db, "a", "claude", 0.9, Some("s1"), Some("proj"), ts);
    let mut session = budget("s", BudgetScope::Session, 1.0, BudgetAction::Notify);
    session.app = None;
    let global = budget("g", BudgetScope::Global, 10.0, BudgetAction::Notify);
    let other_provider = Budget {
        provider_id: Some("p9".into()),
        ..budget("o", BudgetScope::Provider, 1.0, BudgetAction::Notify)
    };
    let budgets = vec![global, session, other_provider];
    let conn = db.conn.lock().unwrap();
    let req = RequestScope {
        app: "claude",
        provider_id: Some("p1"),
        session_id: Some("s1"),
        project_id: Some("proj"),
    };
    let list = statuses_for_request(&conn, &budgets, &req, &Local::now()).unwrap();
    let ids: Vec<&str> = list.iter().map(|s| s.budget.id.as_str()).collect();
    assert_eq!(ids, vec!["s", "g"]);
    assert!((list[0].percent - 90.0).abs() < 1e-6);
}

// ---------------------------------------------------------------------------
// OB-06: fallback price for unpriced usage
// ---------------------------------------------------------------------------

#[test]
fn unpriced_usage_counts_at_the_fallback_rate_when_opted_in() {
    let db = Database::memory().unwrap();
    let ts = Local::now().timestamp();
    {
        let conn = db.conn.lock().unwrap();
        // 1M unpriced tokens; a free (multiplier 0) row and a cache hit are ignored.
        conn.execute_batch(&format!(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                input_tokens, output_tokens, total_cost_usd, latency_ms, status_code, created_at)
             VALUES ('u', 'p1', 'claude', 'mystery', 600000, 400000, '0', 1, 200, {ts});
             INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                input_tokens, total_cost_usd, cost_multiplier, latency_ms, status_code, created_at)
             VALUES ('free', 'p1', 'claude', 'llama', 1000000, '0', '0', 1, 200, {ts});
             INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                input_tokens, total_cost_usd, latency_ms, status_code, created_at, request_tag)
             VALUES ('hit', 'p1', 'claude', 'x', 1000000, '0', 1, 200, {ts}, 'cache_hit');"
        ))
        .unwrap();
    }
    insert_log(&db, "priced", "claude", "p1", 1.0, ts);
    let mut b = budget("g", BudgetScope::Global, 10.0, BudgetAction::Block);
    let spent = |b: &Budget| status_of(&db, b, &Local::now()).unwrap().spent_usd;
    assert!((spent(&b) - 1.0).abs() < 1e-9);
    b.unpriced_usd_per_mtok = Some(3.0);
    assert!(b.validate().is_ok());
    assert!((spent(&b) - 4.0).abs() < 1e-9);
    b.unpriced_usd_per_mtok = Some(-1.0);
    assert!(b.validate().is_err());
}

#[test]
fn old_budget_json_still_parses() {
    let raw = r#"[{"id":"a","name":"A","scope":"global","app":null,"providerId":null,
        "period":"monthly","amountUsd":5,"thresholds":[50],"action":"notify","enabled":true}]"#;
    let budgets: Vec<Budget> = serde_json::from_str(raw).unwrap();
    assert_eq!(budgets[0].rolling_hours, None);
    assert_eq!(budgets[0].unpriced_usd_per_mtok, None);
    let out = serde_json::to_string(&budgets[0]).unwrap();
    assert!(!out.contains("rollingHours"));
}
