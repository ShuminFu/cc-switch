//! What the CLI can do (CCS-718), executed against an [`AppState`] — either
//! inside the running app (requests arriving over the local socket) or in
//! the CLI process itself when no app is running.

use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::app_config::AppType;
use crate::commands::sync_backend as sync_cmd;
use crate::services::profile::{ProfileScope, ProfileService};
use crate::services::switch_history::{self, RevertTarget, SwitchHistory};
use crate::services::sync_backend::{S3Backend, SyncBackend, WebDavBackend};
use crate::services::ProviderService;
use crate::settings::ProjectBindingMode;
use crate::store::AppState;

/// One CLI request (also the wire format of the local socket).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Request {
    Ping,
    List {
        app: Option<String>,
    },
    Use {
        app: String,
        provider: String,
    },
    Status,
    ProxyStart,
    ProxyStop,
    ProfileList,
    ProfileUse {
        app: String,
        name: String,
    },
    Export {
        path: String,
    },
    /// `use --dry-run` (CCS-1301): the redacted switch preview.
    Preview {
        app: String,
        provider: String,
    },
    History {
        app: Option<String>,
    },
    /// Revert a history entry, or every entry of a group (CCS-1304).
    Revert {
        id: String,
        after: bool,
    },
    Bind {
        path: String,
        app: String,
        provider: String,
        mode: String,
        exclude_from_git: bool,
    },
    SyncPush {
        force: bool,
    },
    SyncPull,
    SyncStatus,
    BackupNow,
    BackupList,
    McpHealth,
    /// The shell hook (CCS-1302): switch the apps bound to `cwd`.
    /// `shell` only selects how the CLI prints the result.
    Env {
        cwd: String,
        shell: Option<String>,
    },
}

/// How the GUI learns about changes made through the CLI. The app's
/// implementation emits the same events as a tray switch.
pub trait Notifier: Send + Sync {
    fn provider_switched(&self, app: &AppType, provider_id: &str, proxy_enabled: bool);
    fn profile_applied(&self, profile_id: &str, scope: ProfileScope);
    /// The database changed under the GUI (a sync pull): every query is
    /// stale.
    fn data_changed(&self) {}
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
            Request::Preview { app, provider } => {
                let app = parse_app(&app)?;
                let (id, name) = resolve_provider(state, &app, &provider)?;
                let preview_state = state.shared_handle();
                let preview_app = app.clone();
                let preview_id = id.clone();
                let preview = self
                    .runner
                    .run(async move {
                        ProviderService::preview_switch_for_display(
                            &preview_state,
                            preview_app,
                            &preview_id,
                            false,
                        )
                        .await
                    })?
                    .map_err(|e| e.to_string())?;
                let mut value = serde_json::to_value(preview).map_err(|e| e.to_string())?;
                value["name"] = json!(name);
                Ok(value)
            }
            Request::History { app } => {
                let app = app.map(|a| parse_app(&a)).transpose()?;
                let entries =
                    SwitchHistory::default_store().list(app.as_ref().map(AppType::as_str));
                serde_json::to_value(entries).map_err(|e| e.to_string())
            }
            Request::Revert { id, after } => {
                let target = if after {
                    RevertTarget::After
                } else {
                    RevertTarget::Before
                };
                let history = SwitchHistory::default_store();
                let is_entry = history.list(None).iter().any(|e| e.id == id);
                let result = if !is_entry && !history.group(&id).is_empty() {
                    switch_history::revert_group(state, &id, target)
                } else {
                    switch_history::revert(state, &id, target)
                }
                .map_err(|e| e.to_string())?;
                for entry in &result.entries {
                    if let (Ok(app), Some(to)) = (parse_app(&entry.app), entry.to_id.as_deref()) {
                        let (proxy_enabled, _) = state.db.get_proxy_flags_sync(app.as_str());
                        self.notifier.provider_switched(&app, to, proxy_enabled);
                    }
                }
                serde_json::to_value(result).map_err(|e| e.to_string())
            }
            Request::Bind {
                path,
                app,
                provider,
                mode,
                exclude_from_git,
            } => {
                let app = parse_app(&app)?;
                let mode = match mode.as_str() {
                    "local" | "project-local" | "projectLocal" => ProjectBindingMode::ProjectLocal,
                    "auto" | "auto-switch" | "autoSwitch" => ProjectBindingMode::AutoSwitch,
                    other => return Err(format!("Unknown binding mode '{other}' (local or auto)")),
                };
                if !std::path::Path::new(&path).is_absolute() {
                    return Err(format!("Project path must be absolute: {path}"));
                }
                let (id, _) = resolve_provider(state, &app, &provider)?;
                let binding = crate::services::project_providers::bind(
                    state,
                    &path,
                    app,
                    &id,
                    mode,
                    exclude_from_git,
                )
                .map_err(|e| e.to_string())?;
                serde_json::to_value(binding).map_err(|e| e.to_string())
            }
            Request::SyncPush { force } => {
                let sync_state = state.shared_handle();
                let value = self.runner.run(async move {
                    match configured_sync_backend()? {
                        SyncKind::WebDav => {
                            sync_cmd::upload::<WebDavBackend>(&sync_state, Some(force), None).await
                        }
                        SyncKind::S3 => {
                            sync_cmd::upload::<S3Backend>(&sync_state, Some(force), None).await
                        }
                    }
                })??;
                if crate::services::sync_auto::upload_merged_remote(&value) {
                    self.notifier.data_changed();
                }
                Ok(value)
            }
            Request::SyncPull => {
                let sync_state = state.shared_handle();
                let value = self.runner.run(async move {
                    match configured_sync_backend()? {
                        SyncKind::WebDav => sync_cmd::download::<WebDavBackend>(&sync_state).await,
                        SyncKind::S3 => sync_cmd::download::<S3Backend>(&sync_state).await,
                    }
                })??;
                self.notifier.data_changed();
                Ok(value)
            }
            Request::SyncStatus => Ok(sync_status()),
            Request::BackupNow => {
                let db = state.db.clone();
                let status = self
                    .runner
                    .run(async move { crate::services::backup_schedule::run_now(db).await })?
                    .map_err(|e| e.to_string())?;
                serde_json::to_value(status).map_err(|e| e.to_string())
            }
            Request::BackupList => {
                let entries =
                    crate::database::Database::list_backups().map_err(|e| e.to_string())?;
                serde_json::to_value(entries).map_err(|e| e.to_string())
            }
            Request::McpHealth => {
                let servers: Vec<_> = state
                    .db
                    .get_all_mcp_servers()
                    .map_err(|e| e.to_string())?
                    .into_values()
                    .collect();
                let names: std::collections::HashMap<String, String> = servers
                    .iter()
                    .map(|s| (s.id.clone(), s.name.clone()))
                    .collect();
                let results = self.runner.run(async move {
                    crate::services::mcp_health::check_all(
                        servers,
                        std::time::Duration::from_secs(10),
                    )
                    .await
                })?;
                let mut out = Vec::new();
                for health in results {
                    let mut value = serde_json::to_value(&health).map_err(|e| e.to_string())?;
                    value["name"] =
                        json!(names.get(&health.server_id).cloned().unwrap_or_default());
                    out.push(value);
                }
                Ok(Value::Array(out))
            }
            Request::Env { cwd, shell: _ } => {
                let value = env_for_directory(state, &cwd)?;
                for switched in value["switched"].as_array().into_iter().flatten() {
                    if let (Some(app), Some(id)) = (
                        switched["app"].as_str().and_then(|a| parse_app(a).ok()),
                        switched["providerId"].as_str(),
                    ) {
                        let (proxy_enabled, _) = state.db.get_proxy_flags_sync(app.as_str());
                        self.notifier.provider_switched(&app, id, proxy_enabled);
                    }
                }
                Ok(value)
            }
        }
    }
}

/// Which sync remote the CLI talks to.
enum SyncKind {
    WebDav,
    S3,
}

/// The enabled sync remote: WebDAV first, then S3.
fn configured_sync_backend() -> Result<SyncKind, String> {
    if WebDavBackend::load_settings().is_some_and(|s| WebDavBackend::enabled(&s)) {
        return Ok(SyncKind::WebDav);
    }
    if S3Backend::load_settings().is_some_and(|s| S3Backend::enabled(&s)) {
        return Ok(SyncKind::S3);
    }
    Err("No sync remote is enabled; set one up in the app's sync settings".to_string())
}

/// Configuration and last result of each sync remote.
fn sync_status() -> Value {
    fn row<B: SyncBackend>(settings: Option<B::Settings>) -> Value {
        match settings {
            None => json!({ "backend": B::ID, "configured": false, "enabled": false }),
            Some(settings) => {
                let status = B::status(&settings);
                json!({
                    "backend": B::ID,
                    "configured": true,
                    "enabled": B::enabled(&settings),
                    "autoSync": B::auto_sync(&settings),
                    "lastSyncAt": status.last_sync_at,
                    "lastError": status.last_error,
                })
            }
        }
    }
    json!([
        row::<WebDavBackend>(WebDavBackend::load_settings()),
        row::<S3Backend>(S3Backend::load_settings()),
    ])
}

/// The shell hook's work for directory `cwd` (CCS-1302): every app with an
/// auto-switch binding containing `cwd` (the deepest wins) is switched to
/// the bound provider through the switch pipeline, so the first session
/// started there already uses it.
pub(crate) fn env_for_directory(state: &AppState, cwd: &str) -> Result<Value, String> {
    if !std::path::Path::new(cwd).is_absolute() {
        return Err(format!("--cwd must be an absolute path: {cwd}"));
    }
    let bindings = crate::services::project_providers::list();
    let mut bound = Vec::new();
    let mut switched = Vec::new();
    let mut warnings = Vec::new();
    for app in AppType::all().filter(|a| !a.is_additive_mode()) {
        let Some(binding) =
            crate::services::project_providers::auto_switch_target(&bindings, app.as_str(), cwd)
        else {
            continue;
        };
        bound.push(json!({
            "app": app.as_str(),
            "providerId": binding.provider_id,
            "path": binding.path,
        }));
        let current = crate::settings::get_effective_current_provider(&state.db, &app)
            .ok()
            .flatten();
        if current.as_deref() == Some(binding.provider_id.as_str()) {
            continue;
        }
        match ProviderService::switch_with(
            state,
            app.clone(),
            &binding.provider_id,
            &crate::services::provider::SwitchContext::new(
                crate::services::switch_history::SwitchSource::AutoSwitch,
            ),
        ) {
            Ok(outcome) => {
                warnings.extend(outcome.warnings);
                switched.push(json!({ "app": app.as_str(), "providerId": binding.provider_id }));
            }
            Err(e) => warnings.push(format!("{}: {e}", app.as_str())),
        }
    }
    Ok(json!({ "bound": bound, "switched": switched, "warnings": warnings }))
}
