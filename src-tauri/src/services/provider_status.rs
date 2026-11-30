//! Provider status at a glance (UX-04).
//!
//! Combines the persisted health record (consecutive failures, last error)
//! with the live circuit-breaker state into one status per provider, so the
//! provider list can show a dot on every card. The UI refreshes these on the
//! `proxy-state-changed` event, which the proxy emits when a request starts
//! and when it finishes (breaker transitions happen at the end).

use serde::Serialize;

use crate::database::Database;
use crate::error::AppError;
use crate::proxy::circuit_breaker::{CircuitBreakerStats, CircuitState};
use crate::proxy::types::ProviderHealth;
use crate::services::ProxyService;

/// How long a provider counts as rate limited after an HTTP 429 when the
/// breaker is not open (no explicit Retry-After is recorded yet).
pub const RATE_LIMIT_WINDOW_SECS: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub enum ProviderRuntimeState {
    /// Proxy not running or no requests yet.
    Unknown,
    Healthy,
    /// Recent failures, breaker still closed.
    Degraded,
    /// Breaker open: requests skip this provider until the probe.
    Open,
    /// Breaker half-open: probing recovery.
    HalfOpen,
    /// Upstream answered 429 recently.
    RateLimited,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ProviderRuntimeStatus {
    pub provider_id: String,
    pub state: ProviderRuntimeState,
    pub consecutive_failures: u32,
    pub last_error: Option<String>,
    pub last_failure_at: Option<String>,
    /// RFC 3339 time until which the provider is considered rate limited.
    pub rate_limited_until: Option<String>,
    #[cfg_attr(test, ts(type = "number | null"))]
    pub seconds_until_probe: Option<u64>,
}

fn looks_rate_limited(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    e.contains("429") || e.contains("rate limit") || e.contains("rate_limit")
}

/// Pure classification (unit-tested).
pub fn classify(
    provider_id: &str,
    health: Option<&ProviderHealth>,
    stats: Option<&CircuitBreakerStats>,
    proxy_running: bool,
    now: chrono::DateTime<chrono::Utc>,
) -> ProviderRuntimeStatus {
    let consecutive_failures = health.map(|h| h.consecutive_failures).unwrap_or(0);
    let last_error = health.and_then(|h| h.last_error.clone());
    let last_failure_at = health.and_then(|h| h.last_failure_at.clone());
    let seconds_until_probe = stats.and_then(|s| s.seconds_until_probe);

    let failure_time = last_failure_at
        .as_deref()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.with_timezone(&chrono::Utc));
    // PX-01: the breaker parks a provider until the upstream's Retry-After.
    let parked_until = stats
        .and_then(|s| s.rate_limited_until)
        .and_then(chrono::DateTime::<chrono::Utc>::from_timestamp_millis)
        .filter(|until| *until > now);
    let rate_limited_until = match (last_error.as_deref(), failure_time) {
        _ if parked_until.is_some() => parked_until,
        // Fallback for a 429 recorded as a failure without parking.
        (Some(err), Some(at)) if consecutive_failures > 0 && looks_rate_limited(err) => {
            let until = match seconds_until_probe {
                Some(secs) => now + chrono::Duration::seconds(secs as i64),
                None => at + chrono::Duration::seconds(RATE_LIMIT_WINDOW_SECS),
            };
            (until > now).then_some(until)
        }
        _ => None,
    };

    let state = if !proxy_running && health.is_none() {
        ProviderRuntimeState::Unknown
    } else if rate_limited_until.is_some() {
        ProviderRuntimeState::RateLimited
    } else {
        match stats.map(|s| s.state) {
            Some(CircuitState::Open) => ProviderRuntimeState::Open,
            Some(CircuitState::HalfOpen) => ProviderRuntimeState::HalfOpen,
            _ if health.is_some_and(|h| !h.is_healthy) => ProviderRuntimeState::Open,
            _ if consecutive_failures > 0 => ProviderRuntimeState::Degraded,
            _ if health.is_some() || stats.is_some() => ProviderRuntimeState::Healthy,
            _ => ProviderRuntimeState::Unknown,
        }
    };

    ProviderRuntimeStatus {
        provider_id: provider_id.to_string(),
        state,
        consecutive_failures,
        last_error,
        last_failure_at,
        rate_limited_until: rate_limited_until.map(|t| t.to_rfc3339()),
        seconds_until_probe,
    }
}

/// Status of every provider of `app_type`.
pub async fn statuses_for_app(
    db: &Database,
    proxy: &ProxyService,
    app_type: &str,
) -> Result<Vec<ProviderRuntimeStatus>, AppError> {
    let providers = db.get_all_providers(app_type)?;
    let running = proxy.is_running().await;
    let now = chrono::Utc::now();
    let mut out = Vec::with_capacity(providers.len());
    for id in providers.keys() {
        let health = db.get_provider_health_record(id, app_type)?;
        let stats = if running {
            proxy.circuit_breaker_stats(id, app_type).await
        } else {
            None
        };
        out.push(classify(id, health.as_ref(), stats.as_ref(), running, now));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn health(failures: u32, healthy: bool, error: Option<&str>, at: &str) -> ProviderHealth {
        ProviderHealth {
            provider_id: "p".into(),
            app_type: "claude".into(),
            is_healthy: healthy,
            consecutive_failures: failures,
            last_success_at: None,
            last_failure_at: Some(at.into()),
            last_error: error.map(str::to_string),
            updated_at: at.into(),
        }
    }

    fn stats(state: CircuitState, probe: Option<u64>) -> CircuitBreakerStats {
        CircuitBreakerStats {
            state,
            consecutive_failures: 0,
            consecutive_successes: 0,
            total_requests: 0,
            failed_requests: 0,
            error_rate: 0.0,
            opened_seconds_ago: None,
            seconds_until_probe: probe,
            rate_limited_until: None,
        }
    }

    #[test]
    fn classifies_each_state() {
        let now = chrono::Utc::now();
        let recent = (now - chrono::Duration::seconds(5)).to_rfc3339();
        let old = (now - chrono::Duration::seconds(600)).to_rfc3339();

        assert_eq!(
            classify("p", None, None, false, now).state,
            ProviderRuntimeState::Unknown
        );
        let ok = health(0, true, None, &old);
        assert_eq!(
            classify(
                "p",
                Some(&ok),
                Some(&stats(CircuitState::Closed, None)),
                true,
                now
            )
            .state,
            ProviderRuntimeState::Healthy
        );
        let flaky = health(2, true, Some("HTTP 500"), &recent);
        assert_eq!(
            classify("p", Some(&flaky), None, true, now).state,
            ProviderRuntimeState::Degraded
        );
        assert_eq!(
            classify(
                "p",
                Some(&flaky),
                Some(&stats(CircuitState::Open, Some(30))),
                true,
                now
            )
            .state,
            ProviderRuntimeState::Open
        );
        assert_eq!(
            classify(
                "p",
                Some(&flaky),
                Some(&stats(CircuitState::HalfOpen, None)),
                true,
                now
            )
            .state,
            ProviderRuntimeState::HalfOpen
        );

        let limited = health(1, true, Some("上游 HTTP 429: too many requests"), &recent);
        let s = classify("p", Some(&limited), None, true, now);
        assert_eq!(s.state, ProviderRuntimeState::RateLimited);
        assert!(s.rate_limited_until.is_some());

        // PX-01 parking: the breaker's Retry-After deadline wins, even with
        // no failure recorded.
        let mut parked = stats(CircuitState::Closed, None);
        let until = now + chrono::Duration::seconds(42);
        parked.rate_limited_until = Some(until.timestamp_millis());
        let s = classify("p", Some(&ok), Some(&parked), true, now);
        assert_eq!(s.state, ProviderRuntimeState::RateLimited);
        assert_eq!(
            s.rate_limited_until.as_deref(),
            Some(
                chrono::DateTime::<chrono::Utc>::from_timestamp_millis(until.timestamp_millis())
                    .unwrap()
                    .to_rfc3339()
                    .as_str()
            )
        );

        // An old 429 no longer counts.
        let stale = health(1, true, Some("HTTP 429"), &old);
        assert_eq!(
            classify("p", Some(&stale), None, true, now).state,
            ProviderRuntimeState::Degraded
        );
    }
}
