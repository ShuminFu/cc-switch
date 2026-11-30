//! Routing policy commands: cooldowns, the routing journal (CCS-704).

use crate::proxy::routing::cooldown::CooldownView;
use crate::proxy::routing::decision::{journal, JournalEntry};
use crate::store::AppState;

/// Active rate-limit cooldowns / exhausted quotas of an app's providers
/// (empty while the proxy is stopped).
#[tauri::command]
pub async fn get_provider_cooldowns(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<Vec<CooldownView>, String> {
    Ok(match state.proxy_service.provider_router().await {
        Some(router) => router.list_cooldowns(&app_type),
        None => Vec::new(),
    })
}

/// Ends a provider's cooldown early.
#[tauri::command]
pub async fn clear_provider_cooldown(
    state: tauri::State<'_, AppState>,
    app_type: String,
    provider_id: String,
) -> Result<(), String> {
    if let Some(router) = state.proxy_service.provider_router().await {
        router.clear_cooldown(&provider_id, &app_type);
        crate::ui_events::emit_provider_health_changed();
    }
    Ok(())
}

/// Recent routing decisions, newest first, or the one of `trace_id`.
#[tauri::command]
pub fn get_routing_journal(
    app_type: Option<String>,
    trace_id: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<JournalEntry>, String> {
    if let Some(trace_id) = trace_id {
        return Ok(journal().by_trace(&trace_id).into_iter().collect());
    }
    Ok(journal().recent(app_type.as_deref(), limit.unwrap_or(100).min(500)))
}
