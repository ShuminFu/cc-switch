//! What the CLI can do (CCS-718), executed against an [`AppState`] — either
//! inside the running app (requests arriving over the local socket) or in
//! the CLI process itself when no app is running.

use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::app_config::AppType;
use crate::services::profile::{ProfileScope, ProfileService};
use crate::services::ProviderService;
use crate::store::AppState;

/// One CLI request (also the wire format of the local socket).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Ping,
    List { app: Option<String> },
    Use { app: String, provider: String },
    Status,
    ProxyStart,
    ProxyStop,
    ProfileList,
    ProfileUse { app: String, name: String },
    Export { path: String },
}

/// How the GUI learns about changes made through the CLI. The app's
/// implementation emits the same events as a tray switch.
pub trait Notifier: Send + Sync {
    fn provider_switched(&self, app: &AppType, provider_id: &str, proxy_enabled: bool);
    fn profile_applied(&self, profile_id: &str, scope: ProfileScope);
}

/// No GUI to notify (direct mode).
pub struct NoNotifier;

impl Notifier for NoNotifier {
    fn provider_switched(&self, _: &AppType, _: &str, _: bool) {}
    fn profile_applied(&self, _: &str, _: ProfileScope) {}
}

/// Runs the async part of a request (proxy start/stop).
pub enum AsyncRunner {
    /// Inside the app: Tauri's runtime (the caller is a plain thread).
    Tauri,
    /// The CLI process' own runtime.
    Tokio(Arc<tokio::runtime::Runtime>),
}

impl AsyncRunner {
    fn run<T: Send + 'static>(
        &self,
        fut: impl std::future::Future<Output = T> + Send + 'static,
    ) -> Result<T, String> {
        match self {
            AsyncRunner::Tokio(rt) => Ok(rt.block_on(fut)),
            AsyncRunner::Tauri => {
                let (tx, rx) = std::sync::mpsc::channel();
                tauri::async_runtime::spawn(async move {
                    let _ = tx.send(fut.await);
                });
                rx.recv().map_err(|e| e.to_string())
            }
        }
    }
}

/// Executes requests against one app state.
pub struct StateHandler {
    pub state: AppState,
    pub notifier: Arc<dyn Notifier>,
    pub runner: AsyncRunner,
}

pub(crate) fn parse_app(app: &str) -> Result<AppType, String> {
    AppType::from_str(app).map_err(|e| e.to_string())
}

/// Find a provider by id, else by (case-insensitive) unique name.
pub(crate) fn resolve_provider(
    state: &AppState,
    app: &AppType,
    query: &str,
) -> Result<(String, String), String> {
    let providers = ProviderService::list(state, app.clone()).map_err(|e| e.to_string())?;
    if let Some(p) = providers.get(query) {
        return Ok((p.id.clone(), p.name.clone()));
    }
    let matches: Vec<_> = providers
        .values()
        .filter(|p| p.name.eq_ignore_ascii_case(query))
        .collect();
    match matches.as_slice() {
        [one] => Ok((one.id.clone(), one.name.clone())),
        [] => Err(format!(
            "No {} provider named '{query}'. Available: {}",
            app.as_str(),
            providers
                .values()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
        _ => Err(format!(
            "Several {} providers are named '{query}'; use the id instead",
            app.as_str()
        )),
    }
}

impl StateHandler {
    pub fn handle(&self, request: Request) -> Result<Value, String> {
        let state = &self.state;
        match request {
            Request::Ping => Ok(json!({ "pong": true })),
            Request::List { app } => {
                let apps: Vec<AppType> = match app {
                    Some(app) => vec![parse_app(&app)?],
                    None => AppType::all().collect(),
                };
                let mut out = Vec::new();
                for app in apps {
                    let current = ProviderService::current(state, app.clone()).unwrap_or_default();
                    let providers =
                        ProviderService::list(state, app.clone()).map_err(|e| e.to_string())?;
                    for p in providers.values() {
                        out.push(json!({
                            "app": app.as_str(),
                            "id": p.id,
                            "name": p.name,
                            "current": !current.is_empty() && current == p.id,
                        }));
                    }
                }
                Ok(Value::Array(out))
            }
            Request::Use { app, provider } => {
                let app = parse_app(&app)?;
                if app.is_additive_mode() {
                    return Err(format!(
                        "{} keeps every provider active; there is nothing to switch",
                        app.as_str()
                    ));
                }
                let (id, name) = resolve_provider(state, &app, &provider)?;
                let outcome = crate::tray::switch_provider_from_tray(
                    state,
                    &app,
                    &id,
                    crate::services::switch_history::SwitchSource::Cli,
                )
                .map_err(|e| e.to_string())?;
                self.notifier
                    .provider_switched(&app, &id, outcome.proxy_enabled);
                Ok(json!({
                    "app": app.as_str(),
                    "id": id,
                    "name": name,
                    "warnings": outcome.warnings,
                }))
            }
            Request::Status => {
                let mut apps = Vec::new();
                for app in AppType::all().filter(|a| !a.is_additive_mode()) {
                    let current = ProviderService::current(state, app.clone()).unwrap_or_default();
                    let name = ProviderService::list(state, app.clone())
                        .ok()
                        .and_then(|ps| ps.get(&current).map(|p| p.name.clone()));
                    apps.push(json!({
                        "app": app.as_str(),
                        "currentId": (!current.is_empty()).then_some(current),
                        "currentName": name,
                    }));
                }
                let proxy = state.proxy_service.clone();
                let status = self
                    .runner
                    .run(async move { proxy.get_status().await })?
                    .map_err(String::from)?;
                Ok(json!({
                    "apps": apps,
                    "proxy": {
                        "running": status.running,
                        "address": status.address,
                        "port": status.port,
                    },
                }))
            }
            Request::ProxyStart => {
                let proxy = state.proxy_service.clone();
                let info = self
                    .runner
                    .run(async move { proxy.start().await })?
                    .map_err(String::from)?;
                Ok(serde_json::to_value(info).unwrap_or(Value::Null))
            }
            Request::ProxyStop => {
                let proxy = state.proxy_service.clone();
                self.runner.run(async move {
                    let takeover = proxy.get_takeover_status().await.map_err(String::from)?;
                    if takeover.claude
                        || takeover.codex
                        || takeover.gemini
                        || takeover.grokbuild
                        || takeover.opencode
                        || takeover.openclaw
                    {
                        return Err(
                            "Some apps are still routed through the proxy; turn routing off in the app first"
                                .to_string(),
                        );
                    }
                    proxy.stop().await.map_err(String::from)
                })??;
                Ok(json!({ "stopped": true }))
            }
            Request::ProfileList => {
                let profiles = ProfileService::list(state).map_err(|e| e.to_string())?;
                Ok(Value::Array(
                    profiles
                        .into_iter()
                        .map(|p| json!({ "id": p.id, "name": p.name }))
                        .collect(),
                ))
            }
            Request::ProfileUse { app, name } => {
                let scope = ProfileScope::parse(&app).map_err(|e| e.to_string())?;
                let profiles = ProfileService::list(state).map_err(|e| e.to_string())?;
                let profile = profiles
                    .iter()
                    .find(|p| p.id == name)
                    .or_else(|| profiles.iter().find(|p| p.name.eq_ignore_ascii_case(&name)))
                    .ok_or_else(|| format!("No profile named '{name}'"))?;
                let (warnings, should_stop_proxy) =
                    ProfileService::apply(state, &profile.id, scope).map_err(|e| e.to_string())?;
                if should_stop_proxy {
                    let proxy = state.proxy_service.clone();
                    if let Err(e) = self.runner.run(async move { proxy.stop().await })? {
                        log::warn!("Stopping the proxy after applying a profile failed: {e}");
                    }
                }
                self.notifier.profile_applied(&profile.id, scope);
                Ok(json!({ "id": profile.id, "name": profile.name, "warnings": warnings }))
            }
            Request::Export { path } => {
                let path = PathBuf::from(path);
                // The CLI sends an absolute path (CCS-1023); a relative one
                // would land in the app's own working directory.
                if !path.is_absolute() {
                    return Err(format!("Export path must be absolute: {}", path.display()));
                }
                state.db.export_sql(&path).map_err(|e| e.to_string())?;
                Ok(json!({ "path": path.display().to_string() }))
            }
        }
    }
}
