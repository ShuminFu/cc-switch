//! Routing policy commands: cooldowns and the routing journal (CCS-704),
//! the routing policy and budget status (CCS-701), the routing preview
//! (CCS-702).

use crate::database::Database;
use crate::error::AppError;
use crate::proxy::kinds::ApiFormat;
use crate::proxy::provider_router::{
    provider_budget, seed_rows, ProviderRouter, RouteRequest, SelectError,
};
use crate::proxy::routing::budget::{
    self, BudgetAction, BudgetLimits, BudgetScope, BudgetUsage, SpendCounters,
};
use crate::proxy::routing::cooldown::CooldownView;
use crate::proxy::routing::decision::{journal, JournalEntry, RoutingDecision};
use crate::proxy::routing::policy::{AppPolicy, RoutingPolicy, POLICY_SETTING_KEY};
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

/// Rate-limit headers last seen per provider (CCS-714; empty while the
/// proxy is stopped).
#[tauri::command]
pub async fn get_rate_limit_headers(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<Vec<crate::proxy::provider_router::RateLimitSnapshot>, String> {
    Ok(match state.proxy_service.provider_router().await {
        Some(router) => router.rate_limit_headers(&app_type),
        None => Vec::new(),
    })
}

/// Live concurrency / RPM / TPM usage of an app's limited providers
/// (CCS-705; empty while the proxy is stopped).
#[tauri::command]
pub async fn get_provider_limit_usage(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<Vec<crate::proxy::routing::limits::LimitUsage>, String> {
    Ok(match state.proxy_service.provider_router().await {
        Some(router) => router.limits().usage(&app_type),
        None => Vec::new(),
    })
}

/// Shadow-routing comparison report per candidate of an app (CCS-712),
/// aggregated from the stored samples (CCS-1310).
#[tauri::command]
pub async fn get_shadow_report(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<Vec<crate::proxy::routing::shadow::CandidateReport>, String> {
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || db.shadow_report(&app_type))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Forgets an app's shadow-routing results.
#[tauri::command]
pub async fn clear_shadow_report(
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<(), String> {
    crate::proxy::routing::shadow::store().clear(&app_type);
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || db.clear_shadow_samples(&app_type, None))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Saves an app's shadow samples as CSV where the user chooses (CCS-1310);
/// `None` when the dialog was cancelled.
#[tauri::command]
pub async fn export_shadow_samples(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    app_type: String,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let file_name = format!(
        "cc-switch-shadow-{app_type}-{}.csv",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("CSV", &["csv"])
        .set_file_name(&file_name)
        .save_file(move |path| {
            let _ = tx.send(path);
        });
    let Some(path) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|e| e.to_string())?;
    let db = state.db.clone();
    let target = path.clone();
    tokio::task::spawn_blocking(move || -> Result<u64, AppError> {
        let file = std::fs::File::create(&target)
            .map_err(|e| AppError::Message(format!("create {}: {e}", target.display())))?;
        let mut out = std::io::BufWriter::new(file);
        let rows = db.export_shadow_samples_csv(&app_type, &mut out)?;
        std::io::Write::flush(&mut out).map_err(|e| AppError::Message(e.to_string()))?;
        Ok(rows)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    Ok(Some(path.display().to_string()))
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
    let _guard = POLICY_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    policy.save(&state.db).map_err(|e| e.to_string())
}

/// Serializes routing-policy writes so a per-app save reads and writes the
/// stored document without another save landing in between (CCS-1026).
static POLICY_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Replaces one app's routing policy, keeping every other app's entry and
/// the global budget as stored (CCS-1026). Panels that save different apps
/// or the global budget no longer overwrite each other.
#[tauri::command]
pub fn set_app_routing_policy(
    state: tauri::State<'_, AppState>,
    app_type: String,
    policy: AppPolicy,
) -> Result<(), String> {
    store_app_policy(&state.db, &app_type, policy).map_err(|e| e.to_string())
}

pub(crate) fn store_app_policy(
    db: &Database,
    app_type: &str,
    policy: AppPolicy,
) -> Result<(), AppError> {
    let _guard = POLICY_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    // A stored document that does not parse is reported, not replaced by
    // defaults plus this app. The key is classified for sync where it is
    // defined (proxy/routing/policy.rs).
    let key = POLICY_SETTING_KEY;
    let mut stored = match db.get_setting(key)? {
        Some(raw) => serde_json::from_str::<RoutingPolicy>(&raw)
            .map_err(|e| AppError::Message(format!("stored routing policy: {e}")))?,
        None => RoutingPolicy::default(),
    };
    stored.apps.insert(app_type.to_string(), policy);
    stored.save(db)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::routing::strategy::Strategy;

    #[test]
    fn per_app_saves_keep_other_apps_and_the_global_budget() {
        let db = Database::memory().unwrap();
        let mut initial = RoutingPolicy {
            global_budget: BudgetLimits::new(Some(5.0), None),
            ..Default::default()
        };
        initial.apps.insert("codex".into(), AppPolicy::default());
        initial.save(&db).unwrap();

        let claude = AppPolicy {
            strategy: Strategy::LeastLatency,
            ..Default::default()
        };
        store_app_policy(&db, "claude", claude.clone()).unwrap();
        let gemini = AppPolicy::default();
        store_app_policy(&db, "gemini", gemini.clone()).unwrap();

        let stored = RoutingPolicy::load(&db);
        assert_eq!(stored.global_budget, initial.global_budget);
        assert_eq!(stored.apps.get("claude"), Some(&claude));
        assert_eq!(stored.apps.get("gemini"), Some(&gemini));
        assert!(stored.apps.contains_key("codex"));
    }

    #[test]
    fn an_unparseable_stored_policy_is_not_overwritten() {
        let db = Database::memory().unwrap();
        db.set_setting(POLICY_SETTING_KEY, "{not json").unwrap();
        assert!(store_app_policy(&db, "claude", AppPolicy::default()).is_err());
        assert_eq!(
            db.get_setting(POLICY_SETTING_KEY).unwrap().as_deref(),
            Some("{not json")
        );
    }
}

/// One provider's budget state.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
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
#[cfg_attr(test, derive(ts_rs::TS))]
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
            let (rows, batch) = tokio::task::spawn_blocking(move || seed_rows(&db, today))
                .await
                .map_err(|e| e.to_string())?;
            let spend = SpendCounters::default();
            spend.seed(&rows, today, batch);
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

/// A sample request for the "test a request" preview (CCS-702).
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(optional_fields = nullable))]
#[serde(rename_all = "camelCase")]
pub struct RoutingPreviewRequest {
    pub model: String,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub has_images: bool,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub has_tools: bool,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub context_tokens: u64,
    #[serde(default)]
    #[cfg_attr(test, ts(optional = nullable))]
    pub session_id: String,
    /// Local time `YYYY-MM-DDTHH:MM` for time-window rules (default: now).
    #[serde(default)]
    pub at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct PreviewCandidate {
    pub provider_id: String,
    pub provider_name: String,
    /// Model this provider would receive.
    pub outbound_model: String,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RoutingPreview {
    pub candidates: Vec<PreviewCandidate>,
    pub explanation: String,
    pub decision: Option<RoutingDecision>,
    pub api_format: Option<ApiFormat>,
    /// Set when the request would be rejected (all cooling down, budget …).
    pub error: Option<String>,
}

/// Runs the router on a sample request without sending anything (CCS-702
/// "test a request"); uses the running proxy's live state when available.
#[tauri::command]
pub async fn preview_routing(
    state: tauri::State<'_, AppState>,
    app_type: String,
    request: RoutingPreviewRequest,
) -> Result<RoutingPreview, String> {
    let router = match state.proxy_service.provider_router().await {
        Some(router) => router,
        None => std::sync::Arc::new(ProviderRouter::new(state.db.clone())),
    };
    preview(&router, &app_type, request).await
}

pub(crate) async fn preview(
    router: &ProviderRouter,
    app_type: &str,
    request: RoutingPreviewRequest,
) -> Result<RoutingPreview, String> {
    let now = match request.at.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(at) => Some(
            chrono::NaiveDateTime::parse_from_str(at.trim(), "%Y-%m-%dT%H:%M")
                .map_err(|e| format!("invalid time {at:?}: {e}"))?,
        ),
        None => None,
    };
    let route = RouteRequest {
        model: request.model.clone(),
        session_id: request.session_id.clone(),
        has_images: request.has_images,
        has_tools: request.has_tools,
        context_tokens: request.context_tokens,
        now,
        dry_run: true,
        ..Default::default()
    };
    match router.select(app_type, &route).await {
        Ok(selection) => {
            let client_model = selection
                .alias_model
                .clone()
                .unwrap_or_else(|| request.model.clone());
            let candidates = selection
                .providers
                .iter()
                .map(|p| PreviewCandidate {
                    provider_id: p.id.clone(),
                    provider_name: p.name.clone(),
                    outbound_model: selection.model_override.clone().unwrap_or_else(|| {
                        crate::proxy::model_mapper::ModelMapping::from_provider(p)
                            .map_model(&client_model)
                    }),
                })
                .collect::<Vec<_>>();
            let first = selection.providers.first().map(|p| p.name.as_str());
            Ok(RoutingPreview {
                explanation: selection.decision.explain(first),
                decision: Some(selection.decision),
                api_format: selection.api_format,
                candidates,
                error: None,
            })
        }
        Err(SelectError::Unavailable {
            message, decision, ..
        }) => Ok(RoutingPreview {
            candidates: Vec::new(),
            explanation: decision.explain(None),
            decision: Some(*decision),
            api_format: None,
            error: Some(message),
        }),
        Err(e) => Ok(RoutingPreview {
            candidates: Vec::new(),
            explanation: String::new(),
            decision: None,
            api_format: None,
            error: Some(crate::error::AppError::from(e).to_string()),
        }),
    }
}

/// Test entry point of the routing preview.
#[cfg(test)]
pub(crate) async fn preview_routing_for_test(
    router: &ProviderRouter,
    app_type: &str,
    request: RoutingPreviewRequest,
) -> Result<RoutingPreview, String> {
    preview(router, app_type, request).await
}
