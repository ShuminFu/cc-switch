//! Proxy traffic tools: routing rules (PX-02), request inspector (PX-03),
//! replay (PX-04), shadow testing (PX-05), response cache (PX-09), hooks
//! (PX-10), the metrics endpoint (PX-12) and trace export (OB-08).

use crate::error::AppError;
use crate::proxy::hooks::{self, HookTestResult, ProviderHook};
use crate::proxy::inspector::{self, CaptureSettings, CapturedBodies, LiveRequestLog};
use crate::proxy::metrics::{self, MetricsSettings};
use crate::proxy::otel::{self, OtelSettings, OtelUpdate};
use crate::proxy::response_cache::{self, ResponseCacheSettings};
use crate::proxy::route_plan::{RoutingSimulationInput, RoutingSimulationResult};
use crate::proxy::routing::{self, RoutingRule};
use crate::proxy::secret_scan::{self, SecretScanSettings};
use crate::proxy::side_request::{self, ReplayResult, ShadowComparisonRow, ShadowSettings};
use crate::store::AppState;
use tauri::State;

async fn blocking<T, F>(state: &AppState, f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce(&AppState) -> Result<T, AppError> + Send + 'static,
{
    let state = state.clone();
    tauri::async_runtime::spawn_blocking(move || f(&state))
        .await
        .map_err(|e| AppError::Message(format!("background task failed: {e}")))?
}

fn check_app(app_type: &str) -> Result<(), AppError> {
    if matches!(
        app_type,
        "claude" | "claude-desktop" | "codex" | "gemini" | "grokbuild"
    ) {
        Ok(())
    } else {
        Err(AppError::InvalidInput(format!(
            "unsupported app for proxy tools: {app_type}"
        )))
    }
}

/// PX-02: routing rules of one app, in evaluation order.
#[tauri::command]
pub async fn get_routing_rules(
    state: State<'_, AppState>,
    app_type: String,
) -> Result<Vec<RoutingRule>, AppError> {
    check_app(&app_type)?;
    blocking(&state, move |s| routing::list_rules(&s.db, &app_type)).await
}

/// PX-02: replace the routing rules of one app (list order = priority).
#[tauri::command]
pub async fn save_routing_rules(
    state: State<'_, AppState>,
    app_type: String,
    rules: Vec<RoutingRule>,
) -> Result<Vec<RoutingRule>, AppError> {
    check_app(&app_type)?;
    blocking(&state, move |s| {
        routing::save_rules(&s.db, &app_type, &rules)
    })
    .await
}

/// RT-06: dry-run the provider selection for a described request.
#[tauri::command]
pub async fn simulate_routing(
    state: State<'_, AppState>,
    app_type: String,
    input: RoutingSimulationInput,
) -> Result<RoutingSimulationResult, AppError> {
    check_app(&app_type)?;
    Ok(state
        .proxy_service
        .simulate_routing(&app_type, &input)
        .await)
}

/// PX-03: newest proxied requests for the live inspector.
#[tauri::command]
pub async fn get_live_request_logs(
    state: State<'_, AppState>,
    app_type: Option<String>,
    limit: Option<u32>,
) -> Result<Vec<LiveRequestLog>, AppError> {
    blocking(&state, move |s| {
        inspector::list_live_logs(
            &s.db,
            app_type.as_deref(),
            limit.unwrap_or(100),
            chrono::Utc::now().timestamp(),
        )
    })
    .await
}

/// PX-03: redacted bodies of one captured request (None once expired).
#[tauri::command]
pub async fn get_captured_bodies(
    state: State<'_, AppState>,
    capture_id: String,
) -> Result<Option<CapturedBodies>, AppError> {
    blocking(&state, move |s| {
        inspector::get_capture(&s.db, &capture_id, chrono::Utc::now().timestamp())
    })
    .await
}

#[tauri::command]
pub async fn get_capture_settings(state: State<'_, AppState>) -> Result<CaptureSettings, AppError> {
    blocking(&state, |s| Ok(inspector::load_capture_settings(&s.db))).await
}

/// PX-03: turning capture off also deletes captured bodies.
#[tauri::command]
pub async fn save_capture_settings(
    state: State<'_, AppState>,
    settings: CaptureSettings,
) -> Result<CaptureSettings, AppError> {
    blocking(&state, move |s| {
        inspector::save_capture_settings(&s.db, &settings)
    })
    .await
}

/// PX-04: re-send a captured request to another provider (non-streaming).
#[tauri::command]
pub async fn replay_request(
    state: State<'_, AppState>,
    capture_id: String,
    provider_id: String,
) -> Result<ReplayResult, AppError> {
    state
        .proxy_service
        .replay_request(&capture_id, &provider_id)
        .await
}

#[tauri::command]
pub async fn get_shadow_settings(
    state: State<'_, AppState>,
    app_type: String,
) -> Result<ShadowSettings, AppError> {
    check_app(&app_type)?;
    blocking(&state, move |s| {
        Ok(side_request::load_shadow_settings(&s.db, &app_type))
    })
    .await
}

#[tauri::command]
pub async fn save_shadow_settings(
    state: State<'_, AppState>,
    app_type: String,
    settings: ShadowSettings,
) -> Result<ShadowSettings, AppError> {
    check_app(&app_type)?;
    blocking(&state, move |s| {
        side_request::save_shadow_settings(&s.db, &app_type, &settings)
    })
    .await
}

/// RT-08: secret scanning of outbound prompts for one app.
#[tauri::command]
pub async fn get_secret_scan_settings(
    state: State<'_, AppState>,
    app_type: String,
) -> Result<SecretScanSettings, AppError> {
    check_app(&app_type)?;
    blocking(&state, move |s| {
        Ok(secret_scan::load_settings(&s.db, &app_type))
    })
    .await
}

#[tauri::command]
pub async fn save_secret_scan_settings(
    state: State<'_, AppState>,
    app_type: String,
    settings: SecretScanSettings,
) -> Result<SecretScanSettings, AppError> {
    check_app(&app_type)?;
    blocking(&state, move |s| {
        secret_scan::save_settings(&s.db, &app_type, &settings)?;
        Ok(secret_scan::load_settings(&s.db, &app_type))
    })
    .await
}

/// PX-05: primary vs shadow traffic since `since` (default: last 24 h).
#[tauri::command]
pub async fn get_shadow_comparison(
    state: State<'_, AppState>,
    app_type: String,
    since: Option<i64>,
) -> Result<Vec<ShadowComparisonRow>, AppError> {
    check_app(&app_type)?;
    let since = since.unwrap_or_else(|| chrono::Utc::now().timestamp() - 86_400);
    blocking(&state, move |s| {
        side_request::shadow_comparison(&s.db, &app_type, since)
    })
    .await
}

#[tauri::command]
pub async fn get_response_cache_settings(
    state: State<'_, AppState>,
    app_type: String,
) -> Result<ResponseCacheSettings, AppError> {
    check_app(&app_type)?;
    blocking(&state, move |s| {
        Ok(response_cache::load_settings(&s.db, &app_type))
    })
    .await
}

/// PX-09: saving the settings also empties the cache.
#[tauri::command]
pub async fn save_response_cache_settings(
    state: State<'_, AppState>,
    app_type: String,
    settings: ResponseCacheSettings,
) -> Result<ResponseCacheSettings, AppError> {
    check_app(&app_type)?;
    let saved = blocking(&state, move |s| {
        response_cache::save_settings(&s.db, &app_type, &settings)
    })
    .await?;
    state.proxy_service.clear_response_cache();
    Ok(saved)
}

#[tauri::command]
pub async fn get_provider_hooks(
    state: State<'_, AppState>,
    app_type: String,
) -> Result<Vec<ProviderHook>, AppError> {
    check_app(&app_type)?;
    blocking(&state, move |s| hooks::list_hooks(&s.db, &app_type)).await
}

/// PX-10: save a provider hook (an empty script deletes it).
#[tauri::command]
pub async fn save_provider_hook(
    state: State<'_, AppState>,
    hook: ProviderHook,
) -> Result<Vec<ProviderHook>, AppError> {
    check_app(&hook.app_type)?;
    blocking(&state, move |s| {
        hooks::save_hook(&s.db, &hook)?;
        hooks::list_hooks(&s.db, &hook.app_type)
    })
    .await
}

/// PX-10: run a hook against sample data in the same sandbox as the proxy.
#[tauri::command]
pub async fn test_provider_hook(
    script: String,
    request: serde_json::Value,
    response: Option<serde_json::Value>,
) -> Result<HookTestResult, AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        hooks::test_hook(&script, &request, response.as_ref())
    })
    .await
    .map_err(|e| AppError::Message(format!("background task failed: {e}")))
}

#[tauri::command]
pub async fn get_metrics_settings(state: State<'_, AppState>) -> Result<MetricsSettings, AppError> {
    blocking(&state, |s| Ok(metrics::load_settings(&s.db))).await
}

#[tauri::command]
pub async fn save_metrics_settings(
    state: State<'_, AppState>,
    settings: MetricsSettings,
) -> Result<MetricsSettings, AppError> {
    blocking(&state, move |s| metrics::save_settings(&s.db, &settings)).await
}

/// OB-08: OpenTelemetry trace export settings (the token is never returned).
#[tauri::command]
pub async fn get_otel_settings(state: State<'_, AppState>) -> Result<OtelSettings, AppError> {
    blocking(&state, |s| Ok(otel::load_settings(&s.db))).await
}

/// OB-08: save and apply (starts or stops the exporter task).
#[tauri::command]
pub async fn save_otel_settings(
    state: State<'_, AppState>,
    update: OtelUpdate,
) -> Result<OtelSettings, AppError> {
    let db = state.db.clone();
    // Runs on the async runtime so the exporter task can be spawned.
    otel::save_settings(&db, &update)
}
