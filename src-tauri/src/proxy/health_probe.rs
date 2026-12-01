//! Active health probes (PRX-F2).
//!
//! When enabled (opt-in, off by default), a background task periodically
//! probes providers whose circuit breaker is Open or HalfOpen with the cheapest
//! safe request available: an authenticated `GET …/models` listing. No prompt
//! is ever sent and no tokens are consumed. A successful probe moves an Open
//! breaker to HalfOpen early and counts towards closing a HalfOpen breaker, so
//! recovery no longer has to spend a real user request as the probe.
//!
//! Rate limits: each provider is probed at most once per configured interval
//! (60 s – 1 h), at most [`MAX_PROBES_PER_TICK`] probes run per tick, and manual
//! "probe now" requests are throttled to one per [`MANUAL_MIN_GAP`].

use super::circuit_breaker::CircuitState;
use super::server::ProxyState;
use crate::app_config::AppType;
use crate::provider::Provider;
use crate::proxy::providers::{get_adapter, AuthStrategy};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const SETTINGS_KEY: &str = "health_probe_config";
pub const MIN_INTERVAL_SECS: u32 = 60;
pub const MAX_INTERVAL_SECS: u32 = 3600;
const DEFAULT_INTERVAL_SECS: u32 = 120;
const TICK: Duration = Duration::from_secs(15);
const MAX_PROBES_PER_TICK: usize = 2;
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HISTORY: usize = 200;
pub const MANUAL_MIN_GAP: Duration = Duration::from_secs(30);

/// Apps whose providers sit behind the breaker (additive apps pin providers by
/// path and have no failover chain).
const PROBED_APPS: &[&str] = &["claude", "claude-desktop", "codex", "gemini", "grokbuild"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HealthProbeConfig {
    pub enabled: bool,
    pub interval_secs: u32,
}

impl Default for HealthProbeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_secs: DEFAULT_INTERVAL_SECS,
        }
    }
}

impl HealthProbeConfig {
    pub fn normalized(mut self) -> Self {
        self.interval_secs = self
            .interval_secs
            .clamp(MIN_INTERVAL_SECS, MAX_INTERVAL_SECS);
        self
    }

    pub fn load(db: &crate::database::Database) -> Self {
        db.get_setting(SETTINGS_KEY)
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<Self>(&raw).ok())
            .unwrap_or_default()
            .normalized()
    }

    pub fn save(&self, db: &crate::database::Database) -> Result<Self, crate::error::AppError> {
        let normalized = self.clone().normalized();
        let raw = serde_json::to_string(&normalized)
            .map_err(|e| crate::error::AppError::Message(e.to_string()))?;
        db.set_setting(SETTINGS_KEY, &raw)?;
        Ok(normalized)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ProbeOutcome {
    /// The models listing answered 2xx.
    Healthy,
    /// Network error, auth failure, 429 or 5xx.
    Unhealthy,
    /// The endpoint has no models listing (404/405); breaker untouched.
    Inconclusive,
    /// The provider cannot be probed safely (managed OAuth account, no key).
    Skipped,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProbeRecord {
    /// Unix milliseconds.
    pub at: i64,
    pub app_type: String,
    pub provider_id: String,
    pub provider_name: String,
    pub outcome: ProbeOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_status: Option<u16>,
    pub latency_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub breaker_before: CircuitState,
    pub breaker_after: CircuitState,
    /// True for a user-triggered probe.
    pub manual: bool,
}

#[derive(Default)]
pub struct ProbeHistory {
    records: Mutex<VecDeque<ProbeRecord>>,
    last_probe: Mutex<HashMap<String, Instant>>,
}

impl ProbeHistory {
    fn push(&self, record: ProbeRecord) {
        if let Ok(mut r) = self.records.lock() {
            if r.len() >= MAX_HISTORY {
                r.pop_front();
            }
            r.push_back(record);
        }
    }

    /// Newest first, optionally filtered by app.
    pub fn list(&self, app_type: Option<&str>) -> Vec<ProbeRecord> {
        self.records
            .lock()
            .map(|r| {
                r.iter()
                    .rev()
                    .filter(|x| app_type.is_none_or(|a| x.app_type == a))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Claims a probe slot for `key` if the last probe is older than `gap`.
    fn try_claim(&self, key: &str, gap: Duration) -> bool {
        let Ok(mut map) = self.last_probe.lock() else {
            return false;
        };
        let now = Instant::now();
        if map
            .get(key)
            .is_some_and(|last| now.duration_since(*last) < gap)
        {
            return false;
        }
        map.insert(key.to_string(), now);
        true
    }
}

/// Builds the probe URL and headers, or explains why the provider is skipped.
fn build_probe(
    app_type: &AppType,
    provider: &Provider,
) -> Result<(String, Vec<(http::HeaderName, http::HeaderValue)>), String> {
    let adapter = get_adapter(app_type);
    let auth = adapter
        .extract_auth(provider)
        .ok_or_else(|| "no API key configured".to_string())?;
    if matches!(
        auth.strategy,
        AuthStrategy::GitHubCopilot | AuthStrategy::CodexOAuth | AuthStrategy::GoogleOAuth
    ) {
        return Err("managed account; not probed".to_string());
    }
    let mut headers = adapter.get_auth_headers(&auth).map_err(|e| e.to_string())?;
    for (name, value) in headers.iter_mut() {
        if matches!(
            name.as_str(),
            "authorization" | "x-api-key" | "x-goog-api-key" | "api-key"
        ) {
            value.set_sensitive(true);
        }
    }
    let base = adapter
        .extract_base_url(provider)
        .map_err(|e| e.to_string())?;
    let is_full_url = provider
        .meta
        .as_ref()
        .and_then(|m| m.is_full_url)
        .unwrap_or(false);
    let url = if matches!(app_type, AppType::Gemini) {
        let trimmed = base.trim_end_matches('/');
        if trimmed.ends_with("/v1beta") || trimmed.ends_with("/v1") {
            format!("{trimmed}/models")
        } else {
            format!("{trimmed}/v1beta/models")
        }
    } else {
        crate::services::model_fetch::build_models_url_candidates(&base, is_full_url, None)?
            .into_iter()
            .next()
            .ok_or_else(|| "no models endpoint".to_string())?
    };
    if matches!(app_type, AppType::Claude | AppType::ClaudeDesktop) {
        headers.push((
            http::HeaderName::from_static("anthropic-version"),
            http::HeaderValue::from_static("2023-06-01"),
        ));
    }
    if let Some(ua) = provider
        .meta
        .as_ref()
        .and_then(|m| m.custom_user_agent_header().ok().flatten())
    {
        headers.push((http::header::USER_AGENT, ua));
    }
    Ok((url, headers))
}

/// Classifies an HTTP status from the models listing.
pub fn classify_status(status: u16) -> ProbeOutcome {
    match status {
        200..=299 => ProbeOutcome::Healthy,
        404 | 405 => ProbeOutcome::Inconclusive,
        _ => ProbeOutcome::Unhealthy,
    }
}

/// Sends one probe. Never sends a prompt.
async fn send_probe(
    app_type: &AppType,
    provider: &Provider,
) -> (ProbeOutcome, Option<u16>, u64, Option<String>) {
    let started = Instant::now();
    let (url, headers) = match build_probe(app_type, provider) {
        Ok(v) => v,
        Err(reason) => return (ProbeOutcome::Skipped, None, 0, Some(reason)),
    };
    let mut request = crate::proxy::http_client::get()
        .get(&url)
        .timeout(PROBE_TIMEOUT);
    for (name, value) in headers {
        request = request.header(name, value);
    }
    match request.send().await {
        Ok(response) => {
            let status = response.status().as_u16();
            let outcome = classify_status(status);
            let message = (outcome != ProbeOutcome::Healthy).then(|| format!("HTTP {status}"));
            (
                outcome,
                Some(status),
                started.elapsed().as_millis() as u64,
                message,
            )
        }
        Err(e) => (
            ProbeOutcome::Unhealthy,
            None,
            started.elapsed().as_millis() as u64,
            Some(if e.is_timeout() {
                "timeout".to_string()
            } else if e.is_connect() {
                "connection failed".to_string()
            } else {
                "request failed".to_string()
            }),
        ),
    }
}

/// Probes one provider and applies the result to its breaker.
async fn probe_one(
    state: &ProxyState,
    app_type_str: &str,
    provider: &Provider,
    manual: bool,
) -> ProbeRecord {
    let app_type = AppType::from_str(app_type_str).unwrap_or(AppType::Claude);
    let breaker = state
        .provider_router
        .circuit_breaker_for(&provider.id, app_type_str)
        .await;
    let before = breaker.get_state().await;
    let (outcome, http_status, latency_ms, message) = send_probe(&app_type, provider).await;
    match outcome {
        ProbeOutcome::Healthy => {
            if breaker.record_probe_success().await && before != CircuitState::Closed {
                let _ = state
                    .db
                    .update_provider_health(&provider.id, app_type_str, true, None);
            }
        }
        ProbeOutcome::Unhealthy => breaker.record_probe_failure().await,
        ProbeOutcome::Inconclusive | ProbeOutcome::Skipped => {}
    }
    let record = ProbeRecord {
        at: chrono::Utc::now().timestamp_millis(),
        app_type: app_type_str.to_string(),
        provider_id: provider.id.clone(),
        provider_name: provider.name.clone(),
        outcome,
        http_status,
        latency_ms,
        message,
        breaker_before: before,
        breaker_after: breaker.get_state().await,
        manual,
    };
    log::info!(
        "[HealthProbe] {app_type_str}/{} → {:?} ({:?} → {:?})",
        provider.id,
        record.outcome,
        record.breaker_before,
        record.breaker_after
    );
    state.probes.push(record.clone());
    record
}

/// User-triggered probe; throttled per provider.
pub async fn probe_now(
    state: &ProxyState,
    app_type: &str,
    provider_id: &str,
) -> Result<ProbeRecord, String> {
    let provider = state
        .db
        .get_provider_by_id(provider_id, app_type)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("provider {provider_id} not found"))?;
    let key = format!("manual:{app_type}:{provider_id}");
    if !state.probes.try_claim(&key, MANUAL_MIN_GAP) {
        return Err(format!(
            "rate limited: wait {}s between manual probes",
            MANUAL_MIN_GAP.as_secs()
        ));
    }
    Ok(probe_one(state, app_type, &provider, true).await)
}

/// One scheduler pass: probes up to [`MAX_PROBES_PER_TICK`] tripped providers.
pub async fn run_tick(state: &ProxyState, config: &HealthProbeConfig) -> usize {
    let gap = Duration::from_secs(u64::from(config.interval_secs));
    let mut probed = 0;
    for app in PROBED_APPS {
        let taken_over = state
            .db
            .get_proxy_config_for_app(app)
            .map(|c| c.enabled)
            .unwrap_or(false);
        if !taken_over {
            continue;
        }
        for (provider_id, snapshot) in state.provider_router.breaker_snapshots(app).await {
            if probed >= MAX_PROBES_PER_TICK {
                return probed;
            }
            if snapshot.state == CircuitState::Closed {
                continue;
            }
            if !state
                .probes
                .try_claim(&format!("auto:{app}:{provider_id}"), gap)
            {
                continue;
            }
            let Ok(Some(provider)) = state.db.get_provider_by_id(&provider_id, app) else {
                continue;
            };
            probe_one(state, app, &provider, false).await;
            probed += 1;
        }
    }
    probed
}

/// Starts the scheduler; it idles while probes are disabled.
pub fn spawn(state: ProxyState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            let config = HealthProbeConfig::load(&state.db);
            if config.enabled {
                run_tick(&state, &config).await;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn config_is_opt_in_and_interval_is_clamped() {
        assert!(!HealthProbeConfig::default().enabled);
        let c = HealthProbeConfig {
            enabled: true,
            interval_secs: 5,
        }
        .normalized();
        assert_eq!(c.interval_secs, MIN_INTERVAL_SECS);
        let c = HealthProbeConfig {
            enabled: true,
            interval_secs: 999_999,
        }
        .normalized();
        assert_eq!(c.interval_secs, MAX_INTERVAL_SECS);
    }

    #[test]
    fn config_round_trips_through_settings() {
        let db = crate::database::Database::memory().unwrap();
        assert_eq!(HealthProbeConfig::load(&db), HealthProbeConfig::default());
        let saved = HealthProbeConfig {
            enabled: true,
            interval_secs: 10,
        }
        .save(&db)
        .unwrap();
        assert_eq!(saved.interval_secs, MIN_INTERVAL_SECS);
        assert_eq!(HealthProbeConfig::load(&db), saved);
    }

    #[test]
    fn status_classification() {
        assert_eq!(classify_status(200), ProbeOutcome::Healthy);
        assert_eq!(classify_status(404), ProbeOutcome::Inconclusive);
        assert_eq!(classify_status(401), ProbeOutcome::Unhealthy);
        assert_eq!(classify_status(429), ProbeOutcome::Unhealthy);
        assert_eq!(classify_status(503), ProbeOutcome::Unhealthy);
    }

    #[test]
    fn probe_is_a_models_listing_with_auth() {
        let p = Provider::with_id(
            "p".into(),
            "P".into(),
            json!({ "env": { "ANTHROPIC_BASE_URL": "https://api.example.com", "ANTHROPIC_AUTH_TOKEN": "sk-x" } }),
            None,
        );
        let (url, headers) = build_probe(&AppType::Claude, &p).unwrap();
        assert_eq!(url, "https://api.example.com/v1/models");
        assert!(headers
            .iter()
            .any(|(n, v)| matches!(n.as_str(), "authorization" | "x-api-key") && v.is_sensitive()));
    }

    #[test]
    fn throttle_claims_once_per_gap() {
        let h = ProbeHistory::default();
        assert!(h.try_claim("k", Duration::from_secs(60)));
        assert!(!h.try_claim("k", Duration::from_secs(60)));
        assert!(h.try_claim("other", Duration::from_secs(60)));
        assert!(h.try_claim("k", Duration::from_secs(0)));
    }

    #[tokio::test]
    async fn probe_success_moves_open_breaker_towards_closed() {
        use crate::proxy::circuit_breaker::{CircuitBreaker, CircuitBreakerConfig};
        let b = CircuitBreaker::new(CircuitBreakerConfig {
            failure_threshold: 1,
            success_threshold: 2,
            timeout_seconds: 3600,
            ..Default::default()
        });
        b.record_failure(false).await;
        assert_eq!(b.get_state().await, CircuitState::Open);
        assert!(!b.record_probe_success().await);
        assert_eq!(b.get_state().await, CircuitState::HalfOpen);
        // A probe failure re-opens it.
        b.record_probe_failure().await;
        assert_eq!(b.get_state().await, CircuitState::Open);
        assert!(!b.record_probe_success().await);
        assert!(!b.record_probe_success().await);
        assert!(b.record_probe_success().await);
        assert_eq!(b.get_state().await, CircuitState::Closed);
    }
}
