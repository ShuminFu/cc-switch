//! Active health probing for tripped providers (CCS-307, CCS-501).
//!
//! While the proxy runs and `proxy_active_health_probe` is enabled, open
//! circuit breakers are probed in the background with an **authenticated**
//! token-free call (`GET /v1/models`, Gemini `models.list`) using the
//! provider's own credentials; only a 2xx moves the breaker to HalfOpen so
//! the next real request can confirm recovery. Why the breaker opened
//! matters: an `Auth`-opened breaker (revoked key) is never auto-probed —
//! it needs a config change or a manual reset — and a `RateLimited` one
//! waits for its cooldown (the breaker timeout). Official/OAuth entries have
//! no probe target and are skipped. Each provider is probed at most once per
//! [`MIN_PROBE_INTERVAL`].

use super::circuit_breaker::OpenReason;
use super::server::ProxyState;
use crate::app_config::AppType;
use crate::services::stream_check::StreamCheckService;
use std::collections::HashMap;
use std::str::FromStr;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_secs(15);
const MIN_PROBE_INTERVAL: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Whether a breaker opened for `reason` may be re-admitted by a probe.
pub(crate) fn may_probe(reason: Option<OpenReason>) -> bool {
    !matches!(reason, Some(OpenReason::Auth | OpenReason::RateLimited))
}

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
            if !may_probe(stats.open_reason) {
                log::debug!(
                    "[HealthProbe] {app}/{provider_id} 因 {:?} 熔断，不做自动探测",
                    stats.open_reason
                );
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
            match StreamCheckService::probe_authenticated(&app_type, &provider, PROBE_TIMEOUT).await
            {
                Ok(status) => {
                    let breaker = state.provider_router.breaker_for(&provider_id, app).await;
                    if breaker.probe_succeeded() {
                        log::info!(
                            "[HealthProbe] {app}/{provider_id} 鉴权探测成功 (HTTP {status})，进入 HalfOpen"
                        );
                    }
                }
                Err(e) => log::debug!("[HealthProbe] {app}/{provider_id} 仍不可用: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::circuit_breaker::{CircuitBreaker, CircuitBreakerConfig, CircuitState};

    use super::super::circuit_breaker::OpenReason;
    use super::super::server::ProxyState;
    use crate::database::Database;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    /// Mock upstream answering `GET /v1/models` with `status`; records the
    /// credential headers of every request.
    async fn spawn_models_upstream(status: u16) -> (String, Arc<Mutex<Vec<(String, String)>>>) {
        let seen: Arc<Mutex<Vec<(String, String)>>> = Default::default();
        let recorded = seen.clone();
        let app = axum::Router::new().fallback(
            move |uri: axum::http::Uri, headers: axum::http::HeaderMap| {
                let recorded = recorded.clone();
                async move {
                    let key = headers
                        .get("x-api-key")
                        .or_else(|| headers.get("authorization"))
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .to_string();
                    recorded.lock().unwrap().push((uri.path().to_string(), key));
                    axum::response::Response::builder()
                        .status(status)
                        .header("content-type", "application/json")
                        .body(axum::body::Body::from(r#"{"data":[]}"#))
                        .unwrap()
                }
            },
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("http://{addr}"), seen)
    }

    fn state_with_provider(upstream: &str) -> ProxyState {
        use super::super::{
            failover_switch::FailoverSwitchManager,
            provider_router::ProviderRouter,
            providers::{
                codex_chat_history::CodexChatHistoryStore, gemini_shadow::GeminiShadowStore,
            },
            types::{ProxyConfig, ProxyStatus},
        };
        use tokio::sync::RwLock;
        std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
        std::env::set_var("no_proxy", "127.0.0.1,localhost");
        let db = Arc::new(Database::memory().unwrap());
        let provider = crate::provider::Provider::with_id(
            "p1".to_string(),
            "P1".to_string(),
            serde_json::json!({
                "env": {
                    "ANTHROPIC_BASE_URL": upstream,
                    "ANTHROPIC_API_KEY": "sk-probe-key"
                }
            }),
            None,
        );
        db.save_provider("claude", &provider).unwrap();
        ProxyState {
            db: db.clone(),
            config: Arc::new(RwLock::new(ProxyConfig::default())),
            status: Arc::new(RwLock::new(ProxyStatus::default())),
            start_time: Arc::new(RwLock::new(None)),
            current_providers: Arc::new(RwLock::new(HashMap::new())),
            provider_router: Arc::new(ProviderRouter::new(db.clone())),
            gemini_shadow: Arc::new(GeminiShadowStore::default()),
            codex_chat_history: Arc::new(CodexChatHistoryStore::default()),
            app_handle: None,
            failover_manager: Arc::new(FailoverSwitchManager::new(db)),
            max_request_body_bytes: crate::proxy::ingress::DEFAULT_MAX_REQUEST_BODY_BYTES,
        }
    }

    async fn open_breaker(state: &ProxyState, reason: OpenReason) {
        let breaker = state.provider_router.breaker_for("p1", "claude").await;
        for _ in 0..50 {
            if breaker.get_state().await == CircuitState::Open {
                break;
            }
            breaker.record_failure_with_reason(false, reason).await;
        }
        let stats = breaker.get_stats().await;
        assert_eq!(stats.state, CircuitState::Open);
        assert_eq!(stats.open_reason, Some(reason));
    }

    async fn state_of(state: &ProxyState) -> CircuitState {
        state
            .provider_router
            .breaker_for("p1", "claude")
            .await
            .get_state()
            .await
    }

    /// CCS-501: a 401 from the authenticated probe keeps the breaker open.
    #[tokio::test]
    #[serial_test::serial]
    async fn unauthorized_upstream_keeps_breaker_open_through_probes() {
        let (url, seen) = spawn_models_upstream(401).await;
        let state = state_with_provider(&url);
        open_breaker(&state, OpenReason::Server).await;

        let mut last_probe = HashMap::new();
        super::probe_once(&state, &mut last_probe).await;
        assert_eq!(state_of(&state).await, CircuitState::Open);
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1, "probed once");
        assert_eq!(seen[0].0, "/v1/models");
        assert!(seen[0].1.contains("sk-probe-key"), "probe is authenticated");
    }

    /// CCS-501: a 200 on `/v1/models` moves the breaker to HalfOpen.
    #[tokio::test]
    #[serial_test::serial]
    async fn successful_models_probe_moves_breaker_to_half_open() {
        let (url, seen) = spawn_models_upstream(200).await;
        let state = state_with_provider(&url);
        open_breaker(&state, OpenReason::Server).await;

        let mut last_probe = HashMap::new();
        super::probe_once(&state, &mut last_probe).await;
        assert_eq!(state_of(&state).await, CircuitState::HalfOpen);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    /// CCS-501: breakers opened by auth errors or rate limits are not probed.
    #[tokio::test]
    #[serial_test::serial]
    async fn auth_and_rate_limited_breakers_are_not_probed() {
        for reason in [OpenReason::Auth, OpenReason::RateLimited] {
            let (url, seen) = spawn_models_upstream(200).await;
            let state = state_with_provider(&url);
            open_breaker(&state, reason).await;

            let mut last_probe = HashMap::new();
            super::probe_once(&state, &mut last_probe).await;
            assert_eq!(state_of(&state).await, CircuitState::Open, "{reason:?}");
            assert!(
                seen.lock().unwrap().is_empty(),
                "{reason:?} must not be probed"
            );
        }
    }

    #[test]
    fn open_reason_is_classified_from_errors() {
        use super::super::ProxyError;
        let upstream = |status| ProxyError::UpstreamError { status, body: None };
        assert_eq!(OpenReason::from_error(&upstream(401)), OpenReason::Auth);
        assert_eq!(OpenReason::from_error(&upstream(403)), OpenReason::Auth);
        assert_eq!(
            OpenReason::from_error(&upstream(429)),
            OpenReason::RateLimited
        );
        assert_eq!(OpenReason::from_error(&upstream(503)), OpenReason::Server);
        assert_eq!(
            OpenReason::from_error(&ProxyError::Timeout("x".into())),
            OpenReason::Timeout
        );
        assert_eq!(
            OpenReason::from_error(&ProxyError::ForwardFailed("x".into())),
            OpenReason::Network
        );
        assert_eq!(
            OpenReason::from_message(r#"{"type":"error","error":{"type":"rate_limit_error"}}"#),
            OpenReason::RateLimited
        );
        assert_eq!(
            OpenReason::from_message("authentication_error: invalid x-api-key"),
            OpenReason::Auth
        );
        assert!(!super::may_probe(Some(OpenReason::Auth)));
        assert!(!super::may_probe(Some(OpenReason::RateLimited)));
        assert!(super::may_probe(Some(OpenReason::Server)));
        assert!(super::may_probe(None));
    }

    /// The open reason recorded by real traffic reaches the stats.
    #[tokio::test]
    async fn failure_reason_is_reported_only_while_open() {
        let breaker = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 3600,
            ..Default::default()
        });
        breaker
            .record_failure_with_reason(false, OpenReason::Auth)
            .await;
        assert_eq!(
            breaker.get_stats().await.open_reason,
            Some(OpenReason::Auth)
        );
        breaker.reset().await;
        assert_eq!(breaker.get_stats().await.open_reason, None);
    }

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
