//! Cost & observability scenarios of phase 3: session / project budgets
//! (OB-01) and the response-cache avoided cost (OB-05).

use super::*;

/// Price `claude-test` so one [`anthropic_message`] (3 input + 2 output
/// tokens) costs $1.20 + $0.00 = $1.20.
fn price_claude_test(db: &Database) {
    db.conn
        .lock()
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name,
                input_cost_per_million, output_cost_per_million)
             VALUES ('claude-test', 'Claude Test', '400000', '0')",
            [],
        )
        .unwrap();
}

fn session_budget(action: crate::services::usage_controls::budget::BudgetAction) -> Value {
    json!({
        "id": "per-session", "name": "Per-session cap", "scope": "session",
        "period": "daily", "amountUsd": 1.0, "action": action
    })
}

fn logged_rows(db: &Database, session: &str) -> i64 {
    let conn = db.conn.lock().unwrap();
    conn.query_row(
        "SELECT COUNT(*) FROM proxy_request_logs WHERE session_id = ?1",
        [session],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

/// OB-01 acceptance: the request that crosses a $1 session budget passes,
/// the next one in that session is blocked with a protocol-shaped error
/// naming the budget, and another session is not affected.
#[tokio::test]
#[serial]
async fn session_budget_blocks_the_next_request_of_that_session_only() {
    use crate::services::usage_controls::budget::{save_budgets, Budget, BudgetAction};
    let upstream = MockUpstream::default();
    for _ in 0..3 {
        upstream.push(MockResponse::Json(200, anthropic_message("ok")));
    }
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;
    price_claude_test(&h.db);
    let budget: Budget = serde_json::from_value(session_budget(BudgetAction::Block)).unwrap();
    save_budgets(&h.db, &[budget]).unwrap();

    let s1 = [("x-claude-code-session-id", "session-one")];
    let s2 = [("x-claude-code-session-id", "session-two")];

    // $0 spent so far: passes and crosses the $1 budget ($1.20).
    let resp = h.post_messages_with_headers(SIMPLE_REQUEST, &s1).await;
    assert_eq!(resp.status(), 200);
    wait_for(|| (logged_rows(&h.db, "session-one") == 1).then_some(())).await;

    // The next request of the same session is blocked before reaching upstream.
    let resp = h.post_messages_with_headers(SIMPLE_REQUEST, &s1).await;
    assert_eq!(resp.status(), 402);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["type"], "billing_error");
    let message = body["error"]["message"].as_str().unwrap();
    assert!(message.contains("Per-session cap"), "{message}");
    assert_eq!(upstream.hits(), 1);

    // Another session is not affected.
    let resp = h.post_messages_with_headers(SIMPLE_REQUEST, &s2).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(upstream.hits(), 2);
    h.shutdown().await;
}

/// OB-01: a project budget blocks requests while its project is active.
#[tokio::test]
#[serial]
async fn project_budget_blocks_while_the_project_is_active() {
    use crate::services::usage_controls::budget::{save_budgets, Budget};
    let upstream = MockUpstream::default();
    for _ in 0..2 {
        upstream.push(MockResponse::Json(200, anthropic_message("ok")));
    }
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;
    {
        let conn = h.db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                total_cost_usd, latency_ms, status_code, created_at, project_id)
             VALUES ('seed', 'p1', 'claude', 'm', '7', 1, 200, ?1, 'client-x')",
            [chrono::Utc::now().timestamp()],
        )
        .unwrap();
    }
    let budget: Budget = serde_json::from_value(json!({
        "id": "px", "name": "Client X", "scope": "project", "projectId": "client-x",
        "period": "monthly", "amountUsd": 5.0, "action": "block"
    }))
    .unwrap();
    save_budgets(&h.db, &[budget]).unwrap();

    // No active project: not covered.
    assert_eq!(h.post_messages(SIMPLE_REQUEST).await.status(), 200);
    // Project active: blocked.
    h.db.set_setting("current_profile_id_claude", "client-x")
        .unwrap();
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 402);
    let body: Value = resp.json().await.unwrap();
    assert!(body["error"]["message"]
        .as_str()
        .unwrap()
        .contains("Client X"));
    assert_eq!(upstream.hits(), 1);
    h.shutdown().await;
}

/// OB-05: a response-cache hit costs 0 and records what it avoided (the
/// cached response's usage at the provider's prices); the savings report
/// adds it up.
#[tokio::test]
#[serial]
async fn response_cache_hit_records_the_avoided_cost() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, anthropic_message("cached")));
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;
    h.service.clear_response_cache();
    price_claude_test(&h.db);
    crate::proxy::response_cache::save_settings(
        &h.db,
        "claude",
        &crate::proxy::response_cache::ResponseCacheSettings {
            enabled: true,
            ..Default::default()
        },
    )
    .unwrap();
    let request = r#"{"model":"claude-test","max_tokens":16,"temperature":0,"messages":[{"role":"user","content":"ob05"}]}"#;
    let _ = h.post_messages(request).await.bytes().await;
    let hit = h.post_messages(request).await;
    assert_eq!(hit.headers().get("x-cc-switch-cache").unwrap(), "hit");
    let _ = hit.bytes().await;
    assert_eq!(upstream.hits(), 1);

    let (tokens, cost, saved): (i64, String, String) = wait_for(|| {
        let conn = h.db.conn.lock().unwrap();
        conn.query_row(
            "SELECT input_tokens, total_cost_usd, saved_cost_usd FROM proxy_request_logs
              WHERE request_tag = 'cache_hit'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok()
    })
    .await;
    assert_eq!(tokens, 0, "a hit consumes no tokens");
    assert_eq!(cost, "0");
    assert!(
        (saved.parse::<f64>().unwrap() - 1.2).abs() < 1e-9,
        "{saved}"
    );
    // The original row and the hit both exist (no id collision).
    wait_for(|| (count_rows(&h.db, "SELECT COUNT(*) FROM proxy_request_logs") == 2).then_some(()))
        .await;

    let report = h.db.get_cache_savings(None, None, None).unwrap();
    assert!((report.response_cache_saved_usd - 1.2).abs() < 1e-9);
    h.service.clear_response_cache();
    h.shutdown().await;
}
