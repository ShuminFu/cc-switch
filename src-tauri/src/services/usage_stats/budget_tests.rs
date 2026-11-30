use super::*;

fn seed(db: &Database, meta: &str, cost_today: &str) {
    let conn = db.conn.lock().expect("lock");
    conn.execute(
        "INSERT INTO providers (id, app_type, name, settings_config, meta)
         VALUES ('p1', 'claude', 'Budgeted', '{}', ?1)",
        [meta],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO proxy_request_logs (
            request_id, provider_id, app_type, model, input_tokens, output_tokens,
            total_cost_usd, latency_ms, status_code, created_at
        ) VALUES ('r1', 'p1', 'claude', 'm', 1, 1, ?1, 1, 200, ?2)",
        rusqlite::params![cost_today, chrono::Utc::now().timestamp()],
    )
    .unwrap();
}

#[test]
fn daily_limit_exceeded_with_string_or_number_limits() {
    let db = Database::memory().unwrap();
    seed(
        &db,
        r#"{"limitDailyUsd":"0.01","limitPolicy":"failover"}"#,
        "0.02",
    );
    let status = db.check_provider_limits("p1", "claude").unwrap();
    assert!(status.daily_exceeded);
    assert!(status.monthly_limit.is_none());

    let db = Database::memory().unwrap();
    seed(&db, r#"{"limitMonthlyUsd":5}"#, "0.02");
    let status = db.check_provider_limits("p1", "claude").unwrap();
    assert!(!status.monthly_exceeded);
    assert_eq!(status.monthly_limit.as_deref(), Some("5.00"));
}

#[test]
fn router_budget_decision_follows_policy() {
    let db = std::sync::Arc::new(Database::memory().unwrap());
    seed(
        &db,
        r#"{"limitDailyUsd":"0.01","limitPolicy":"block"}"#,
        "0.02",
    );
    let provider = db.get_provider_by_id("p1", "claude").unwrap().unwrap();
    let router = crate::proxy::provider_router::ProviderRouter::new(db.clone());
    assert!(matches!(
        router.budget_decision(&provider, "claude"),
        crate::proxy::provider_router::BudgetDecision::Block(_)
    ));

    let mut warn_only = provider.clone();
    if let Some(meta) = warn_only.meta.as_mut() {
        meta.limit_policy = Some("warn".into());
    }
    assert_eq!(
        router.budget_decision(&warn_only, "claude"),
        crate::proxy::provider_router::BudgetDecision::Allow
    );
}
