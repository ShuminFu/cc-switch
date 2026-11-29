//! Active health probing for tripped providers (CCS-307).
//!
//! While the proxy runs and `proxy_active_health_probe` is enabled, open
//! circuit breakers are probed in the background with the cheap
//! reachability check (no model request, no tokens). A reachable provider
//! moves to HalfOpen so the next real request can confirm recovery,
//! instead of waiting for the breaker timeout. Official/OAuth entries have
//! no probe target and are skipped. Each provider is probed at most once per
//! [`MIN_PROBE_INTERVAL`].

use super::server::ProxyState;
use crate::app_config::AppType;
use crate::services::stream_check::{StreamCheckConfig, StreamCheckService};
use std::collections::HashMap;
use std::str::FromStr;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_secs(15);
const MIN_PROBE_INTERVAL: Duration = Duration::from_secs(60);

/// Apps whose proxied traffic goes through circuit breakers.
const PROBED_APPS: &[&str] = &["claude", "claude-desktop", "codex", "gemini", "grokbuild"];

pub fn spawn(state: ProxyState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut last_probe: HashMap<String, Instant> = HashMap::new();
        let mut ticker = tokio::time::interval(TICK);
        loop {
            ticker.tick().await;
            if !crate::settings::get_settings().proxy_active_health_probe {
                continue;
            }
            probe_once(&state, &mut last_probe).await;
        }
    })
}

async fn probe_once(state: &ProxyState, last_probe: &mut HashMap<String, Instant>) {
    for app in PROBED_APPS {
        let Ok(app_type) = AppType::from_str(app) else {
            continue;
        };
        for (provider_id, stats) in state.provider_router.list_circuit_breaker_stats(app).await {
            if stats.state != super::circuit_breaker::CircuitState::Open {
                continue;
            }
            let key = format!("{app}:{provider_id}");
            if last_probe
                .get(&key)
                .is_some_and(|at| at.elapsed() < MIN_PROBE_INTERVAL)
            {
                continue;
            }
            last_probe.insert(key, Instant::now());

            let provider = match state.db.get_provider_by_id(&provider_id, app) {
                Ok(Some(p)) => p,
                _ => continue,
            };
            if provider.category.as_deref() == Some("official") {
                continue;
            }
            let config = StreamCheckConfig {
                timeout_secs: 5,
                max_retries: 0,
                ..StreamCheckConfig::default()
            };
            match StreamCheckService::check_with_retry(&app_type, &provider, &config, None).await {
                Ok(result) if result.success => {
                    let breaker = state.provider_router.breaker_for(&provider_id, app).await;
                    if breaker.probe_succeeded() {
                        log::info!("[HealthProbe] {app}/{provider_id} 可达，进入 HalfOpen");
                    }
                }
                Ok(result) => {
                    log::debug!(
                        "[HealthProbe] {app}/{provider_id} 仍不可达: {}",
                        result.message
                    );
                }
                Err(e) => log::debug!("[HealthProbe] {app}/{provider_id} 探测失败: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::circuit_breaker::{CircuitBreaker, CircuitBreakerConfig, CircuitState};

    #[tokio::test]
    async fn probe_success_moves_open_breaker_to_half_open() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 3600,
            ..Default::default()
        });
        breaker.record_failure(false).await;
        assert_eq!(breaker.get_state().await, CircuitState::Open);
        assert!(breaker.probe_succeeded());
        assert_eq!(breaker.get_state().await, CircuitState::HalfOpen);
        assert!(!breaker.probe_succeeded(), "only acts on Open breakers");
    }
}
