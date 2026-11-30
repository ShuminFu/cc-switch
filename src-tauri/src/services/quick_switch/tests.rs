use super::*;
use serde_json::json;

fn provider(id: &str) -> Provider {
    Provider::with_id(id.to_string(), format!("P-{id}"), json!({}), None)
}

fn breaker(state: CircuitState) -> CircuitBreakerStats {
    CircuitBreakerStats {
        state,
        consecutive_failures: 0,
        consecutive_successes: 0,
        total_requests: 0,
        failed_requests: 0,
        window_error_rate: 0.0,
        next_retry_in_secs: None,
        open_reason: None,
    }
}

fn record(healthy: bool, failures: u32) -> ProviderHealth {
    ProviderHealth {
        provider_id: "x".to_string(),
        app_type: "claude".to_string(),
        is_healthy: healthy,
        consecutive_failures: failures,
        last_success_at: None,
        last_failure_at: None,
        last_error: None,
        updated_at: String::new(),
    }
}

#[test]
fn pinned_then_recent_then_rest_without_duplicates() {
    let ids: Vec<String> = ["a", "b", "c", "d", "e"].map(String::from).to_vec();
    let providers: Vec<Provider> = ids.iter().map(|id| provider(id)).collect();
    let sorted: Vec<(&String, &Provider)> = ids.iter().zip(providers.iter()).collect();
    let pinned = vec!["d".to_string(), "gone".to_string()];
    let recent = vec!["b".to_string(), "d".to_string(), "e".to_string()];

    let entries = entries_for_app(
        &AppType::Claude,
        &sorted,
        "b",
        &pinned,
        &recent,
        None,
        &HashMap::new(),
    );
    let order: Vec<(&str, QuickSection)> = entries
        .iter()
        .map(|e| (e.provider_id.as_str(), e.section))
        .collect();
    assert_eq!(
        order,
        [
            ("d", QuickSection::Pinned),
            ("b", QuickSection::Recent),
            ("e", QuickSection::Recent),
            ("a", QuickSection::Other),
            ("c", QuickSection::Other),
        ]
    );
    assert!(entries[0].pinned);
    assert!(entries[1].is_current);
    // Proxy off: no health dots.
    assert!(entries.iter().all(|e| e.health.is_none()));
}

#[test]
fn health_dots_follow_breaker_then_persisted_record() {
    assert_eq!(
        health_dot(Some(&breaker(CircuitState::Open)), None),
        HealthDot::Down
    );
    assert_eq!(
        health_dot(Some(&breaker(CircuitState::HalfOpen)), None),
        HealthDot::Degraded
    );
    assert_eq!(
        health_dot(Some(&breaker(CircuitState::Closed)), None),
        HealthDot::Healthy
    );
    assert_eq!(health_dot(None, Some(&record(false, 5))), HealthDot::Down);
    assert_eq!(
        health_dot(None, Some(&record(true, 2))),
        HealthDot::Degraded
    );
    assert_eq!(health_dot(None, None), HealthDot::Healthy);

    let ids = ["a".to_string()];
    let providers = [provider("a")];
    let sorted: Vec<(&String, &Provider)> = ids.iter().zip(providers.iter()).collect();
    let mut breakers = HashMap::new();
    breakers.insert("a".to_string(), breaker(CircuitState::Open));
    let entries = entries_for_app(
        &AppType::Codex,
        &sorted,
        "",
        &[],
        &[],
        Some(&breakers),
        &HashMap::new(),
    );
    assert_eq!(entries[0].health, Some(HealthDot::Down));
    assert_eq!(entries[0].app_type, "codex");
}

#[test]
fn recent_list_is_most_recent_first_and_bounded() {
    let mut list = Vec::new();
    for id in ["a", "b", "c", "a", "d"] {
        push_recent(&mut list, id);
    }
    assert_eq!(list, ["d", "a", "c"]);
}

#[test]
fn pins_and_recents_persist_per_app() {
    let db = Database::memory().unwrap();
    assert!(pinned(&db, &AppType::Claude).unwrap().is_empty());
    set_pinned(&db, &AppType::Claude, "a", true).unwrap();
    set_pinned(&db, &AppType::Claude, "b", true).unwrap();
    set_pinned(&db, &AppType::Codex, "x", true).unwrap();
    assert_eq!(
        set_pinned(&db, &AppType::Claude, "a", false).unwrap(),
        ["b"]
    );
    assert_eq!(pinned(&db, &AppType::Claude).unwrap(), ["b"]);
    assert_eq!(pinned(&db, &AppType::Codex).unwrap(), ["x"]);

    record_switch(&db, &AppType::Gemini, "g1");
    record_switch(&db, &AppType::Gemini, "g2");
    assert_eq!(recent(&db, &AppType::Gemini).unwrap(), ["g2", "g1"]);
    assert!(recent(&db, &AppType::Claude).unwrap().is_empty());
}
