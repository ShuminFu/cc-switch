//! Routing policy commands: cooldowns and the routing journal (CCS-704),
//! the routing policy and budget status (CCS-701).

use crate::proxy::provider_router::{provider_budget, seed_rows};
use crate::proxy::routing::budget::{
    self, BudgetAction, BudgetLimits, BudgetScope, BudgetUsage, SpendCounters,
};
use crate::proxy::routing::cooldown::CooldownView;
use crate::proxy::routing::decision::{journal, JournalEntry};
use crate::proxy::routing::policy::RoutingPolicy;
use crate::proxy::routing::{RoutingSnapshot, SnapshotStore};
use crate::store::AppState;
use serde::Serialize;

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

/// The stored routing policy (budgets, strategies, rules, retry).
#[tauri::command]
pub fn get_routing_policy(state: tauri::State<'_, AppState>) -> Result<RoutingPolicy, String> {
    Ok(RoutingPolicy::load(&state.db))
}

/// Replaces the routing policy; the proxy picks it up with its next request
/// (the settings write invalidates the routing snapshot).
#[tauri::command]
pub fn set_routing_policy(
    state: tauri::State<'_, AppState>,
    policy: RoutingPolicy,
) -> Result<(), String> {
    policy.save(&state.db).map_err(|e| e.to_string())
}

/// One provider's budget state.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderBudgetStatus {
    pub provider_id: String,
    pub provider_name: String,
    pub limits: BudgetLimits,
    pub action: BudgetAction,
    /// From the routing policy (`true`) or the provider's own limits.
    pub from_policy: bool,
    pub usage: Vec<BudgetUsage>,
}

/// Spend against every configured budget of an app (CCS-701).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetStatus {
    pub global: Vec<BudgetUsage>,
    pub app: Vec<BudgetUsage>,
    pub providers: Vec<ProviderBudgetStatus>,
}

/// Budget usage of an app: from the running proxy's live counters, or —
/// while it is stopped — computed from the request log.
#[tauri::command]
pub async fn get_budget_status(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<BudgetStatus, String> {
    let (snapshot, spend) = match state.proxy_service.provider_router().await {
        Some(router) => (
            router.snapshot().await.map_err(|e| e.to_string())?,
            router.spend_counters().await,
        ),
        None => {
            let db = state.db.clone();
            let snapshot = SnapshotStore::new(db.clone())
                .load()
                .await
                .map_err(|e| e.to_string())?;
            let today = budget::today();
            let rows = tokio::task::spawn_blocking(move || seed_rows(&db, today))
                .await
                .map_err(|e| e.to_string())?;
            let spend = SpendCounters::default();
            spend.seed(&rows, today);
            (snapshot, std::sync::Arc::new(spend))
        }
    };
    Ok(budget_status(&snapshot, &spend, &app_type))
}

pub(crate) fn budget_status(
    snapshot: &RoutingSnapshot,
    spend: &SpendCounters,
    app_type: &str,
) -> BudgetStatus {
    let today = budget::today();
    let policy = snapshot.policy.app(app_type);
    let routing = snapshot.app(app_type);
    let providers = routing
        .providers
        .values()
        .map(|provider| {
            let (limits, action) = provider_budget(snapshot, app_type, provider);
            let usage = spend.usage(
                &BudgetScope::Provider {
                    app: app_type.to_string(),
                    provider_id: provider.id.clone(),
                },
                &limits,
                today,
            );
            ProviderBudgetStatus {
                provider_id: provider.id.clone(),
                provider_name: provider.name.clone(),
                from_policy: policy
                    .provider_budgets
                    .get(&provider.id)
                    .is_some_and(|b| !b.limits.is_empty()),
                limits,
                action,
                usage,
            }
        })
        .collect();
    BudgetStatus {
        global: spend.usage(&BudgetScope::Global, &snapshot.policy.global_budget, today),
        app: spend.usage(
            &BudgetScope::App {
                app: app_type.to_string(),
            },
            &policy.budget,
            today,
        ),
        providers,
    }
}
