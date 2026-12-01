//! Protocol v2 methods (EX-05): MCP and prompt toggles, proxy control,
//! budgets, session cost and project pins. Each calls the service the UI
//! uses; UI-visible changes reach the window through the services' own
//! events. Nothing here returns secrets: MCP specs (commands, URLs, env,
//! headers) and prompt texts stay out of the results.

use std::str::FromStr;

use serde_json::{json, Value};

use super::methods::{app_param, bool_param, str_param, ApiContext};
use crate::app_config::AppType;
use crate::error::AppError;
use crate::services::{McpService, PromptService};
use crate::store::AppState;

pub fn events_need_app() -> AppError {
    AppError::localized(
        "local_api.events_need_app",
        "事件订阅需要正在运行的 CC Switch（本地 API）。",
        "Event subscriptions need the running CC Switch app (local API).",
    )
}

fn serialize<T: serde::Serialize>(v: &T) -> Result<Value, AppError> {
    serde_json::to_value(v).map_err(|e| AppError::JsonSerialize { source: e })
}

// ---- proxy -----------------------------------------------------------------

pub async fn proxy_start(ctx: &ApiContext) -> Result<Value, AppError> {
    let info = ctx
        .state
        .proxy_service
        .start()
        .await
        .map_err(AppError::Message)?;
    ctx.events.refresh_tray();
    Ok(json!({
        "address": info.address,
        "port": info.port,
        "startedAt": info.started_at,
    }))
}

pub async fn proxy_stop(ctx: &ApiContext, params: &Value) -> Result<Value, AppError> {
    let restore = bool_param(params, "restore", false)?;
    let proxy = &ctx.state.proxy_service;
    if restore {
        proxy.stop_with_restore().await.map_err(AppError::Message)?;
    } else {
        // Same rule as the `stop_proxy_server` command: a taken-over app
        // would be left pointing at a stopped proxy.
        let takeover = serialize(&proxy.get_takeover_status().await?)?;
        let active: Vec<&str> = takeover
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, on)| on.as_bool() == Some(true))
            .map(|(app, _)| app.as_str())
            .collect();
        if !active.is_empty() {
            return Err(AppError::localized(
                "local_api.proxy_takeover_active",
                format!(
                    "{} 仍处于代理接管状态；请先关闭接管，或使用 restore 停止并恢复配置。",
                    active.join(", ")
                ),
                format!(
                    "{} still taken over by the proxy; turn takeover off first, or stop with restore.",
                    active.join(", ")
                ),
            ));
        }
        proxy.stop().await.map_err(AppError::Message)?;
    }
    ctx.events.refresh_tray();
    Ok(json!({ "stopped": true, "restored": restore }))
}

// ---- MCP -------------------------------------------------------------------

fn transport(spec: &Value) -> &str {
    spec.get("type").and_then(Value::as_str).unwrap_or("stdio")
}

pub fn mcp_list(state: &AppState) -> Result<Value, AppError> {
    let servers = McpService::get_all_servers(state)?;
    let list: Vec<Value> = servers
        .values()
        .map(|s| {
            let apps: serde_json::Map<String, Value> = crate::app_adapter::adapters()
                .filter_map(|a| AppType::from_str(a.id()).ok())
                .map(|app| (app.as_str().to_string(), json!(s.apps.is_enabled_for(&app))))
                .collect();
            json!({
                "id": s.id,
                "name": s.name,
                "description": s.description,
                "transport": transport(&s.server),
                "tags": s.tags,
                "apps": apps,
            })
        })
        .collect();
    Ok(json!({ "servers": list }))
}

pub fn mcp_toggle(state: &AppState, params: &Value) -> Result<Value, AppError> {
    let key = str_param(params, "server")?;
    let app = app_param(params)?;
    let enabled = match params.get("enabled") {
        Some(Value::Bool(b)) => *b,
        _ => return Err(AppError::InvalidInput("missing parameter: enabled".into())),
    };
    let servers = McpService::get_all_servers(state)?;
    let server = servers
        .get(key)
        .or_else(|| servers.values().find(|s| s.name == key))
        .or_else(|| servers.values().find(|s| s.name.eq_ignore_ascii_case(key)))
        .ok_or_else(|| AppError::InvalidInput(format!("no MCP server named '{key}'")))?;
    McpService::toggle_app(state, &server.id, app.clone(), enabled)?;
    Ok(json!({
        "serverId": server.id,
        "serverName": server.name,
        "app": app.as_str(),
        "enabled": enabled,
    }))
}

// ---- prompts ---------------------------------------------------------------

pub fn prompts_list(state: &AppState, params: &Value) -> Result<Value, AppError> {
    let app = app_param(params)?;
    let compose = PromptService::settings(state, app.clone())?.compose;
    let prompts = PromptService::list_for_app(state, app.clone())?;
    Ok(json!({
        "app": app.as_str(),
        "compose": compose,
        "prompts": prompts.values().map(|p| json!({
            "id": p.id,
            "name": p.name,
            "description": p.description,
            "enabled": p.enabled,
            "ownerApp": p.owner_app,
        })).collect::<Vec<_>>(),
    }))
}

pub fn prompts_enable(state: &AppState, params: &Value) -> Result<Value, AppError> {
    let app = app_param(params)?;
    let key = str_param(params, "prompt")?;
    let enabled = bool_param(params, "enabled", true)?;
    let prompts = PromptService::get_prompts(state, app.clone())?;
    let prompt = prompts
        .get(key)
        .or_else(|| prompts.values().find(|p| p.name == key))
        .or_else(|| prompts.values().find(|p| p.name.eq_ignore_ascii_case(key)))
        .ok_or_else(|| {
            AppError::InvalidInput(format!("no {} prompt named '{key}'", app.as_str()))
        })?;
    let compose = PromptService::settings(state, app.clone())?.compose;
    // Same as the prompt list: one prompt owns the file unless composition
    // is on, where prompts are switched independently (AG-13).
    if enabled && !compose {
        PromptService::enable_prompt(state, app.clone(), &prompt.id)?;
    } else {
        PromptService::set_enabled(state, app.clone(), &prompt.id, enabled)?;
    }
    Ok(json!({
        "app": app.as_str(),
        "promptId": prompt.id,
        "promptName": prompt.name,
        "enabled": enabled,
        "compose": compose,
    }))
}

// ---- budgets and cost ------------------------------------------------------

pub fn budgets_list(state: &AppState) -> Result<Value, AppError> {
    use crate::services::usage_controls::budget;
    let now = chrono::Local::now();
    let statuses = budget::list_budgets(&state.db)
        .iter()
        .map(|b| budget::status_of(&state.db, b, &now))
        .collect::<Result<Vec<_>, _>>()?;
    // CL-02: budgets installed by a team policy are read-only.
    let locked = crate::services::team_bundle::policy::locks(&state.db).budget_ids;
    let mut budgets = serialize(&statuses)?;
    if let Some(items) = budgets.as_array_mut() {
        for (item, status) in items.iter_mut().zip(&statuses) {
            if let Some(obj) = item.as_object_mut() {
                obj.insert(
                    "lockedByTeam".into(),
                    json!(locked.contains(&status.budget.id)),
                );
            }
        }
    }
    Ok(json!({ "budgets": budgets }))
}

pub fn session_cost(state: &AppState, params: &Value) -> Result<Value, AppError> {
    let id = str_param(params, "sessionId")?;
    serialize(&crate::services::session_cost::totals_for_session_id(
        &state.db, id,
    )?)
}

// ---- project pins (AG-01) --------------------------------------------------

pub fn pins_list(params: &Value) -> Result<Value, AppError> {
    let dir = str_param(params, "dir")?;
    let pins = crate::services::project_pin::list(dir)?;
    Ok(json!({ "dir": dir, "pins": serialize(&pins)? }))
}

pub fn pins_set(state: &AppState, params: &Value) -> Result<Value, AppError> {
    let dir = str_param(params, "dir")?;
    let app = app_param(params)?;
    let provider = str_param(params, "provider")?;
    let outcome = crate::services::project_pin::pin(state, dir, &app, provider)?;
    let mut value = serialize(&outcome)?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("dir".into(), json!(dir));
        obj.insert("app".into(), json!(app.as_str()));
        obj.insert("provider".into(), json!(provider));
    }
    Ok(value)
}

pub fn pins_remove(state: &AppState, params: &Value) -> Result<Value, AppError> {
    let dir = str_param(params, "dir")?;
    let app = app_param(params)?;
    crate::services::project_pin::unpin(state, dir, &app)?;
    Ok(json!({ "dir": dir, "app": app.as_str(), "removed": true }))
}
