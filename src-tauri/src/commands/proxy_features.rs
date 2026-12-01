//! Proxy feature commands: model routing rules (PRX-F1), active health probes
//! (PRX-F2), the request inspector (PRX-F3) and the live breaker dashboard
//! (PRX-F4).

use crate::error::AppError;
use crate::proxy::circuit_breaker::BreakerSnapshot;
use crate::proxy::health_probe::{HealthProbeConfig, ProbeRecord};
use crate::proxy::inspector::{InspectorEntry, ReplayResult};
use crate::proxy::model_routing::{ModelRoutingRule, RuleMatch, RuleValidationError};
use crate::store::AppState;
use serde::Serialize;

// ============================== PRX-F1 ==============================

/// Validates a provider's routing rules without saving them.
#[tauri::command]
#[specta::specta]
pub async fn validate_model_routing_rules(
    state: tauri::State<'_, AppState>,
    app_type: String,
    provider_id: Option<String>,
    rules: Vec<ModelRoutingRule>,
) -> Result<Vec<RuleValidationError>, AppError> {
    let db = state.db.clone();
    Ok(crate::proxy::model_routing::validate_rules(
        &rules,
        provider_id.as_deref(),
        &|id| {
            db.get_provider_by_id(id, &app_type)
                .ok()
                .flatten()
                .is_some()
        },
    ))
}

/// Shows which rule a model would hit (`None` = falls back to env mapping).
#[tauri::command]
#[specta::specta]
pub fn preview_model_routing(rules: Vec<ModelRoutingRule>, model: String) -> Option<RuleMatch> {
    crate::proxy::model_routing::match_rules(&rules, &model)
}

// ============================== PRX-F4 ==============================

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BreakerDashboardEntry {
    pub provider_id: String,
    pub provider_name: String,
    pub in_failover_queue: bool,
    /// `None` until the provider has served traffic since the proxy started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub breaker: Option<BreakerSnapshot>,
    /// Remaining 429 cooldown (PRX-04).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cooldown_secs: Option<u64>,
    /// First-byte latency EWMA from real traffic, in ms (UX-F3).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u32>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BreakerDashboard {
    pub running: bool,
    pub entries: Vec<BreakerDashboardEntry>,
}

/// Live breaker state, windowed error rate, HalfOpen permits and 429
/// cooldowns for every failover-queue provider (and any other provider with a
/// breaker) of an app.
#[tauri::command]
#[specta::specta]
pub async fn get_breaker_dashboard(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<BreakerDashboard, AppError> {
    let queue = state.db.get_failover_queue(&app_type)?;
    let Some(proxy) = state.proxy_service.running_state().await else {
        return Ok(BreakerDashboard {
            running: false,
            entries: queue
                .into_iter()
                .map(|item| BreakerDashboardEntry {
                    provider_id: item.provider_id,
                    provider_name: item.provider_name,
                    in_failover_queue: true,
                    breaker: None,
                    cooldown_secs: None,
                    latency_ms: None,
                })
                .collect(),
        });
    };
    let mut snapshots: std::collections::HashMap<String, BreakerSnapshot> = proxy
        .provider_router
        .breaker_snapshots(&app_type)
        .await
        .into_iter()
        .collect();
    let cooldowns: std::collections::HashMap<String, u64> = proxy
        .provider_router
        .active_cooldowns(&app_type)
        .into_iter()
        .collect();
    let latency = proxy.provider_router.latency_ewma_ms(&app_type);
    let latency_of = |id: &str| latency.get(id).map(|v| v.round().clamp(0.0, 1e9) as u32);
    let mut entries: Vec<BreakerDashboardEntry> = queue
        .into_iter()
        .map(|item| BreakerDashboardEntry {
            breaker: snapshots.remove(&item.provider_id),
            cooldown_secs: cooldowns.get(&item.provider_id).copied(),
            latency_ms: latency_of(&item.provider_id),
            provider_id: item.provider_id,
            provider_name: item.provider_name,
            in_failover_queue: true,
        })
        .collect();
    // Providers that served traffic but have no breaker entry (single-provider
    // mode bypasses the breaker) still report their latency.
    let mut seen: std::collections::HashSet<String> =
        entries.iter().map(|e| e.provider_id.clone()).collect();
    seen.extend(snapshots.keys().cloned());
    let mut latency_only: Vec<&String> = latency.keys().filter(|id| !seen.contains(*id)).collect();
    latency_only.sort();
    let latency_only: Vec<String> = latency_only.into_iter().cloned().collect();
    let mut extra: Vec<_> = snapshots.into_iter().collect();
    extra.sort_by(|a, b| a.0.cmp(&b.0));
    for (id, snapshot) in extra {
        let name = state
            .db
            .get_provider_by_id(&id, &app_type)
            .ok()
            .flatten()
            .map(|p| p.name)
            .unwrap_or_else(|| id.clone());
        entries.push(BreakerDashboardEntry {
            cooldown_secs: cooldowns.get(&id).copied(),
            latency_ms: latency_of(&id),
            provider_id: id,
            provider_name: name,
            in_failover_queue: false,
            breaker: Some(snapshot),
        });
    }
    for id in latency_only {
        let name = state
            .db
            .get_provider_by_id(&id, &app_type)
            .ok()
            .flatten()
            .map(|p| p.name)
            .unwrap_or_else(|| id.clone());
        entries.push(BreakerDashboardEntry {
            cooldown_secs: cooldowns.get(&id).copied(),
            latency_ms: latency_of(&id),
            provider_id: id,
            provider_name: name,
            in_failover_queue: false,
            breaker: None,
        });
    }
    Ok(BreakerDashboard {
        running: true,
        entries,
    })
}

/// Clears a provider's 429 cooldown (the breaker reset stays on
/// `reset_circuit_breaker`, which also handles the switch-back logic).
#[tauri::command]
#[specta::specta]
pub async fn clear_rate_limit_cooldown(
    state: tauri::State<'_, AppState>,
    app_type: String,
    provider_id: String,
) -> Result<(), AppError> {
    if let Some(proxy) = state.proxy_service.running_state().await {
        proxy
            .provider_router
            .clear_cooldown(&provider_id, &app_type);
    }
    Ok(())
}

// ============================== PRX-F2 ==============================

#[tauri::command]
#[specta::specta]
pub fn get_health_probe_config(
    state: tauri::State<'_, AppState>,
) -> Result<HealthProbeConfig, AppError> {
    Ok(HealthProbeConfig::load(&state.db))
}

/// Saves the probe settings; the interval is clamped to 60 s – 1 h.
#[tauri::command]
#[specta::specta]
pub fn set_health_probe_config(
    state: tauri::State<'_, AppState>,
    config: HealthProbeConfig,
) -> Result<HealthProbeConfig, AppError> {
    config.save(&state.db)
}

/// Probe history of the running proxy (newest first).
#[tauri::command]
#[specta::specta]
pub async fn get_health_probe_history(
    state: tauri::State<'_, AppState>,
    app_type: Option<String>,
) -> Result<Vec<ProbeRecord>, AppError> {
    Ok(match state.proxy_service.running_state().await {
        Some(proxy) => proxy.probes.list(app_type.as_deref()),
        None => Vec::new(),
    })
}

/// Probes one provider now (models listing only; throttled per provider).
#[tauri::command]
#[specta::specta]
pub async fn probe_provider_now(
    state: tauri::State<'_, AppState>,
    app_type: String,
    provider_id: String,
) -> Result<ProbeRecord, AppError> {
    let proxy = state
        .proxy_service
        .running_state()
        .await
        .ok_or_else(|| AppError::Message("proxy is not running".into()))?;
    crate::proxy::health_probe::probe_now(&proxy, &app_type, &provider_id)
        .await
        .map_err(AppError::Message)
}

// ============================== PRX-F3 ==============================

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct InspectorSnapshot {
    pub running: bool,
    /// Mirrors the "log proxy request content" setting: bodies and replay are
    /// only available when it is on.
    pub content_logging_enabled: bool,
    pub entries: Vec<InspectorEntry>,
}

#[tauri::command]
#[specta::specta]
pub async fn get_inspector_entries(
    state: tauri::State<'_, AppState>,
) -> Result<InspectorSnapshot, AppError> {
    let content_logging_enabled = crate::settings::log_proxy_bodies_enabled();
    Ok(match state.proxy_service.running_state().await {
        Some(proxy) => InspectorSnapshot {
            running: true,
            content_logging_enabled,
            entries: proxy.inspector.list(),
        },
        None => InspectorSnapshot {
            running: false,
            content_logging_enabled,
            entries: Vec::new(),
        },
    })
}

#[tauri::command]
#[specta::specta]
pub async fn clear_inspector_entries(state: tauri::State<'_, AppState>) -> Result<(), AppError> {
    if let Some(proxy) = state.proxy_service.running_state().await {
        proxy.inspector.clear();
    }
    Ok(())
}

/// Replays a captured request against `provider_id` through the normal
/// handler → forwarder path. Sends a real (billable) request, so the caller
/// must pass `confirmed = true` after asking the user.
#[tauri::command]
#[specta::specta]
pub async fn replay_inspector_entry(
    state: tauri::State<'_, AppState>,
    entry_id: u64,
    provider_id: String,
    confirmed: bool,
) -> Result<ReplayResult, AppError> {
    if !confirmed {
        return Err(AppError::Message(
            "replay sends a real request and must be confirmed".into(),
        ));
    }
    let proxy = state
        .proxy_service
        .running_state()
        .await
        .ok_or_else(|| AppError::Message("proxy is not running".into()))?;
    let config = proxy.config.read().await.clone();
    let status = state
        .proxy_service
        .get_status()
        .await
        .map_err(AppError::Message)?;
    let port = if status.port != 0 {
        status.port
    } else {
        config.listen_port
    };
    crate::proxy::inspector::replay(
        &proxy.inspector,
        entry_id,
        &provider_id,
        &config.listen_address,
        port,
    )
    .await
    .map_err(AppError::Message)
}

// ============================== PRX-F4 (existing command) ==============================

/// Fills the formerly dead `get_circuit_breaker_stats` path.
pub(crate) async fn circuit_breaker_stats(
    state: &AppState,
    provider_id: &str,
    app_type: &str,
) -> Option<crate::proxy::CircuitBreakerStats> {
    let proxy = state.proxy_service.running_state().await?;
    proxy
        .provider_router
        .get_circuit_breaker_stats(provider_id, app_type)
        .await
}
