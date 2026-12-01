//! The API's methods. Shared by the socket server and the CLI's direct
//! database mode, so both go through the same services as the UI.
//!
//! Names, parameters and results are described once in [`super::spec`]
//! (generated into `docs/reference/local-api.md`); `dispatch` refuses
//! anything not listed there. Protocol v2 methods live in
//! [`super::methods_v2`].
//!
//! Budgets locked by a team policy (CL-02) cannot be changed or removed
//! through `budgets.save` (`team.policy_locked`), exactly as in the UI.

use std::str::FromStr;
use std::sync::Arc;

use serde_json::{json, Value};

use super::methods_v2 as v2;
use super::EventSink;
use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::profile::{ProfileScope, ProfileService};
use crate::services::ProviderService;
use crate::store::AppState;

#[derive(Clone)]
pub struct ApiContext {
    pub state: AppState,
    pub events: Arc<dyn EventSink>,
}

#[derive(Debug)]
pub enum MethodError {
    NotFound,
    App(AppError),
}

impl From<AppError> for MethodError {
    fn from(e: AppError) -> Self {
        Self::App(e)
    }
}

pub(super) fn str_param<'a>(params: &'a Value, key: &str) -> Result<&'a str, AppError> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::InvalidInput(format!("missing parameter: {key}")))
}

pub(super) fn app_param(params: &Value) -> Result<AppType, AppError> {
    AppType::from_str(str_param(params, "app")?)
}

/// Service calls take blocking locks (and `ProviderService::switch` uses
/// `block_on`), so they run on the blocking pool.
pub(super) async fn blocking<T, F>(ctx: &ApiContext, f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce(ApiContext) -> Result<T, AppError> + Send + 'static,
{
    let ctx = ctx.clone();
    tokio::task::spawn_blocking(move || f(ctx))
        .await
        .map_err(|e| AppError::Message(format!("local API task failed: {e}")))?
}

/// Optional boolean parameter (`default` when absent).
pub(super) fn bool_param(params: &Value, key: &str, default: bool) -> Result<bool, AppError> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(AppError::InvalidInput(format!(
            "parameter {key} must be true or false"
        ))),
    }
}

pub async fn dispatch(ctx: &ApiContext, method: &str, params: Value) -> Result<Value, MethodError> {
    if super::spec::method(method).is_none() {
        return Err(MethodError::NotFound);
    }
    let result = match method {
        "app.info" => Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": super::PROTOCOL_VERSION,
            "minProtocol": super::MIN_PROTOCOL_VERSION,
            "portable": crate::portable::is_portable(),
            "dataDir": crate::config::get_app_config_dir(),
            "methods": super::spec::METHODS.iter().map(|m| json!({
                "name": m.name, "mutation": m.mutation, "since": m.since,
            })).collect::<Vec<_>>(),
            "events": super::spec::EVENTS.iter().map(|e| e.name).collect::<Vec<_>>(),
        })),
        "apps.list" => Ok(Value::Array(
            crate::app_adapter::adapters()
                .map(|a| json!({ "id": a.id(), "additive": a.capabilities().additive }))
                .collect(),
        )),
        "providers.list" => blocking(ctx, move |c| list_providers(&c.state, &params)).await,
        "providers.switch" => blocking(ctx, move |c| switch_provider(&c, &params)).await,
        "profiles.list" => blocking(ctx, |c| list_profiles(&c.state)).await,
        "profiles.activate" => activate_profile(ctx, params).await,
        "proxy.status" => proxy_status(&ctx.state).await,
        "usage.today" => blocking(ctx, move |c| usage_today(&c.state, &params)).await,
        "proxy.start" => v2::proxy_start(ctx).await,
        "proxy.stop" => v2::proxy_stop(ctx, &params).await,
        "mcp.list" => blocking(ctx, |c| v2::mcp_list(&c.state)).await,
        "mcp.toggle" => blocking(ctx, move |c| v2::mcp_toggle(&c.state, &params)).await,
        "prompts.list" => blocking(ctx, move |c| v2::prompts_list(&c.state, &params)).await,
        "prompts.enable" => blocking(ctx, move |c| v2::prompts_enable(&c.state, &params)).await,
        "budgets.list" => blocking(ctx, |c| v2::budgets_list(&c.state)).await,
        "sessions.cost" => blocking(ctx, move |c| v2::session_cost(&c.state, &params)).await,
        "pins.list" => blocking(ctx, move |_| v2::pins_list(&params)).await,
        "pins.set" => blocking(ctx, move |c| v2::pins_set(&c.state, &params)).await,
        "pins.remove" => blocking(ctx, move |c| v2::pins_remove(&c.state, &params)).await,
        // Handled per connection by the server; reaching here means the
        // CLI's database mode, which has no running app to listen to.
        "events.subscribe" | "events.unsubscribe" => Err(v2::events_need_app()),
        "budgets.save" => blocking(ctx, move |c| save_budgets(&c, &params)).await,
        _ => return Err(MethodError::NotFound),
    };
    result.map_err(MethodError::App)
}

fn save_budgets(ctx: &ApiContext, params: &Value) -> Result<Value, AppError> {
    use crate::services::usage_controls::budget::{self, Budget};
    let raw = params
        .get("budgets")
        .cloned()
        .ok_or_else(|| AppError::InvalidInput("missing parameter: budgets".into()))?;
    let budgets: Vec<Budget> = serde_json::from_value(raw)
        .map_err(|e| AppError::InvalidInput(format!("invalid budgets: {e}")))?;
    budget::save_budgets(&ctx.state.db, &budgets)?;
    ctx.state.proxy_service.invalidate_limit_cache();
    ctx.events.refresh_tray();
    v2::budgets_list(&ctx.state)
}

fn list_providers(state: &AppState, params: &Value) -> Result<Value, AppError> {
    let app = app_param(params)?;
    let current = ProviderService::current(state, app.clone())?;
    let providers = ProviderService::list(state, app.clone())?;
    Ok(json!({
        "app": app.as_str(),
        "current": current,
        "providers": providers.values().map(|p| json!({
            "id": p.id,
            "name": p.name,
            "category": p.category,
            "current": p.id == current,
        })).collect::<Vec<_>>(),
    }))
}

/// Find a provider by id, then exact name, then case-insensitive name.
fn resolve_provider(
    state: &AppState,
    app: &AppType,
    key: &str,
) -> Result<(String, String), AppError> {
    let providers = ProviderService::list(state, app.clone())?;
    let found = providers
        .get(key)
        .or_else(|| providers.values().find(|p| p.name == key))
        .or_else(|| {
            providers
                .values()
                .find(|p| p.name.eq_ignore_ascii_case(key))
        });
    found
        .map(|p| (p.id.clone(), p.name.clone()))
        .ok_or_else(|| {
            AppError::InvalidInput(format!("no {} provider named '{key}'", app.as_str()))
        })
}

fn switch_provider(ctx: &ApiContext, params: &Value) -> Result<Value, AppError> {
    let app = app_param(params)?;
    let (id, name) = resolve_provider(&ctx.state, &app, str_param(params, "provider")?)?;
    let result = ProviderService::switch(&ctx.state, app.clone(), &id)?;
    // Same UI side effects as a switch from the tray.
    crate::commands::emit_provider_switched(ctx.events.as_ref(), &ctx.state, &app);
    ctx.events.refresh_tray();
    Ok(json!({
        "app": app.as_str(),
        "providerId": id,
        "providerName": name,
        "warnings": result.warnings,
    }))
}

fn list_profiles(state: &AppState) -> Result<Value, AppError> {
    let mut current = serde_json::Map::new();
    for scope in ProfileScope::ALL {
        current.insert(
            scope.as_str().to_string(),
            json!(state.db.get_current_profile_id(scope.as_str())?),
        );
    }
    let profiles = ProfileService::list(state)?;
    Ok(json!({
        "current": current,
        "profiles": profiles.iter().map(|p| json!({"id": p.id, "name": p.name})).collect::<Vec<_>>(),
    }))
}

async fn activate_profile(ctx: &ApiContext, params: Value) -> Result<Value, AppError> {
    let (profile_id, name, scope, warnings, stop_proxy) = blocking(ctx, move |c| {
        let key = str_param(&params, "profile")?.to_string();
        let scope = match params.get("scope").and_then(Value::as_str) {
            Some(s) if !s.trim().is_empty() => ProfileScope::parse(s.trim())?,
            _ => ProfileScope::Claude,
        };
        let profile = match c
            .state
            .db
            .get_all_profiles()?
            .into_iter()
            .find(|p| p.id == key)
        {
            Some(p) => p,
            None => crate::services::profile_link::find_by_name(&c.state, &key)?
                .ok_or_else(|| AppError::InvalidInput(format!("no project named '{key}'")))?,
        };
        // CA-13: activation from a project folder brings its variables.
        if let Some(cwd) = params.get("cwd").and_then(Value::as_str) {
            if let Some(ctx) = crate::services::profile_link::project_context_for(
                std::path::Path::new(cwd),
                &profile.name,
            ) {
                crate::services::PromptService::set_project_context(&c.state, &ctx)?;
            }
        }
        let (warnings, stop) = ProfileService::apply(&c.state, &profile.id, scope)?;
        Ok((profile.id, profile.name, scope, warnings, stop))
    })
    .await?;
    if stop_proxy {
        // Same as the `apply_profile` command: stop the proxy, then notify.
        if let Err(e) = ctx.state.proxy_service.stop().await {
            log::warn!("[local-api] stopping the proxy after project switch failed: {e}");
        }
    }
    crate::commands::emit_profile_apply_events(ctx.events.as_ref(), &ctx.state, &profile_id, scope);
    Ok(json!({
        "profileId": profile_id,
        "profileName": name,
        "scope": scope.as_str(),
        "warnings": warnings,
    }))
}

async fn proxy_status(state: &AppState) -> Result<Value, AppError> {
    let status = state
        .proxy_service
        .get_status()
        .await
        .map_err(AppError::Message)?;
    let mut takeover = serde_json::Map::new();
    for adapter in crate::app_adapter::adapters().filter(|a| a.capabilities().proxy_takeover) {
        let (enabled, auto_failover) = state.db.get_proxy_flags_sync(adapter.id());
        takeover.insert(
            adapter.id().to_string(),
            json!({ "enabled": enabled, "autoFailover": auto_failover }),
        );
    }
    let mut value = serde_json::to_value(status)
        .map_err(|e| AppError::Message(format!("serialize proxy status: {e}")))?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("takeover".into(), Value::Object(takeover));
    }
    Ok(value)
}

/// Start of today in local time, as a Unix timestamp (seconds).
pub fn local_midnight_ts() -> i64 {
    use chrono::{Local, TimeZone};
    let naive = Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap_or_default();
    match Local.from_local_datetime(&naive) {
        chrono::LocalResult::Single(dt) | chrono::LocalResult::Ambiguous(dt, _) => dt.timestamp(),
        chrono::LocalResult::None => Local::now().timestamp() - 86_400,
    }
}

fn usage_today(state: &AppState, params: &Value) -> Result<Value, AppError> {
    let app = match params.get("app").and_then(Value::as_str) {
        Some(a) if !a.trim().is_empty() => Some(AppType::from_str(a.trim())?),
        _ => None,
    };
    let since = local_midnight_ts();
    let summary = state.db.get_usage_summary(
        Some(since),
        None,
        app.as_ref().map(|a| a.as_str()),
        None,
        None,
    )?;
    let mut value = serde_json::to_value(summary)
        .map_err(|e| AppError::Message(format!("serialize usage: {e}")))?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("since".into(), json!(since));
        obj.insert("app".into(), json!(app.as_ref().map(|a| a.as_str())));
    }
    Ok(value)
}
