//! Active health probes for providers whose circuit breaker is open (FEAT-03).
//!
//! Without probes an open breaker only recovers when live traffic happens to
//! try it after the timeout. The prober periodically checks whether an open
//! provider's base URL is reachable at all (plain HTTP request, no credentials
//! and therefore no token cost). When it answers, the breaker moves to
//! HalfOpen so the next real request probes it. Probe intervals back off
//! exponentially per provider (30 s → 10 min).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::app_config::AppType;
use crate::database::Database;
use crate::proxy::provider_router::ProviderRouter;
use std::str::FromStr;

const MIN_INTERVAL: Duration = Duration::from_secs(30);
const MAX_INTERVAL: Duration = Duration::from_secs(600);
const TICK: Duration = Duration::from_secs(10);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy)]
struct ProbeSchedule {
    next_at: Instant,
    interval: Duration,
}

/// Next interval after a failed probe.
fn backoff(interval: Duration) -> Duration {
    (interval * 2).min(MAX_INTERVAL)
}

/// Resolve the provider base URL for a breaker key `app:provider_id`.
fn base_url_for(db: &Database, key: &str) -> Option<String> {
    let (app, provider_id) = key.split_once(':')?;
    let app_type = AppType::from_str(app).ok()?;
    let provider = db.get_provider_by_id(provider_id, app).ok()??;
    crate::proxy::providers::get_adapter(&app_type)
        .extract_base_url(&provider)
        .ok()
}

/// Reachability check: any HTTP response (even 401/404) means the endpoint
/// is up; only connection / TLS / timeout failures count as down.
async fn reachable(client: &reqwest::Client, url: &str) -> bool {
    client
        .get(url)
        .timeout(PROBE_TIMEOUT)
        .send()
        .await
        .map(|resp| resp.status().as_u16() < 500)
        .unwrap_or(false)
}

/// Run probes until the returned handle is aborted (on proxy stop).
pub fn spawn(router: Arc<ProviderRouter>, db: Arc<Database>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let client = crate::proxy::http_client::get();
        let mut schedules: HashMap<String, ProbeSchedule> = HashMap::new();
        let mut ticker = tokio::time::interval(TICK);
        loop {
            ticker.tick().await;
            let open = router.open_breaker_keys().await;
            schedules.retain(|k, _| open.contains(k));
            for key in open {
                let now = Instant::now();
                let schedule = schedules.entry(key.clone()).or_insert(ProbeSchedule {
                    next_at: now + MIN_INTERVAL,
                    interval: MIN_INTERVAL,
                });
                if now < schedule.next_at {
                    continue;
                }
                let Some(url) = base_url_for(&db, &key) else {
                    schedule.next_at = now + MAX_INTERVAL;
                    continue;
                };
                let probe_started = Instant::now();
                if reachable(&client, &url).await {
                    // PX-06: probe round trips feed the `fastest` EWMA too.
                    router.record_latency_by_key(&key, probe_started.elapsed());
                    if router.record_probe_success(&key).await {
                        log::info!("[HealthProbe] {key} reachable again; breaker -> HalfOpen");
                    }
                    schedules.remove(&key);
                } else {
                    schedule.interval = backoff(schedule.interval);
                    schedule.next_at = now + schedule.interval;
                    log::debug!(
                        "[HealthProbe] {key} still unreachable; next probe in {}s",
                        schedule.interval.as_secs()
                    );
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_caps() {
        assert_eq!(backoff(MIN_INTERVAL), Duration::from_secs(60));
        assert_eq!(backoff(Duration::from_secs(500)), MAX_INTERVAL);
    }

    #[tokio::test]
    async fn breaker_moves_to_half_open_after_successful_probe() {
        let db = Arc::new(Database::memory().unwrap());
        let router = Arc::new(ProviderRouter::new(db));
        for _ in 0..10 {
            let _ = router
                .record_result("p1", "claude", false, false, Some("down".into()))
                .await;
        }
        assert_eq!(
            router.open_breaker_keys().await,
            vec!["claude:p1".to_string()]
        );
        assert!(router.record_probe_success("claude:p1").await);
        assert!(router.open_breaker_keys().await.is_empty());
        let stats = router
            .get_circuit_breaker_stats("p1", "claude")
            .await
            .unwrap();
        assert_eq!(
            stats.state,
            crate::proxy::circuit_breaker::CircuitState::HalfOpen
        );
    }
}
