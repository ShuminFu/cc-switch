//! Declarative apps (PL-06) and plugins (PL-05).
//!
//! Apps without a hand-written integration are described by an [`AppSpec`]:
//! the built-in ones are declared in `app_adapter.rs`
//! ([`crate::app_adapter::declarative_app_specs`]), more come from enabled
//! plugins. Their providers and MCP selection are stored as JSON in the
//! `settings` table (`declarative_app.<id>`); switching writes the declared
//! files through the engine.

pub mod catalog_plugins;
pub mod engine;
pub mod formats;
pub mod plugins;
pub mod skills;
pub mod spec;

#[cfg(test)]
mod extras_tests;
#[cfg(test)]
mod plugin_tests;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app_config::{McpApps, McpServer};
use crate::database::Database;
use crate::error::AppError;
pub use spec::AppSpec;

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclarativeProvider {
    pub id: String,
    pub name: String,
    /// Field values (`apiKey`, `baseUrl`, `model`).
    #[cfg_attr(test, ts(type = "Record<string, string>"))]
    pub values: BTreeMap<String, String>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclarativeAppState {
    #[serde(default)]
    pub providers: Vec<DeclarativeProvider>,
    #[serde(default)]
    pub current: Option<String>,
    /// MCP server ids (from the MCP list) synced into the app.
    #[serde(default)]
    pub mcp_servers: Vec<String>,
    /// CA-21: skill directories synced into the app's `skillsDir`.
    #[serde(default)]
    pub skills: Vec<String>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclaredPath {
    pub id: String,
    pub path: String,
    pub exists: bool,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclarativeAppInfo {
    pub spec: AppSpec,
    /// `builtin` or `plugin`.
    pub source: String,
    pub plugin_id: Option<String>,
    pub paths: Vec<DeclaredPath>,
    pub state: DeclarativeAppState,
}

fn state_key(app_id: &str) -> String {
    format!("declarative_app.{app_id}")
}

/// Load an app's state. API keys are kept in the system keychain (SR-01);
/// references are resolved here. State written before that is migrated on
/// first read.
pub fn load_state(db: &Database, app_id: &str) -> DeclarativeAppState {
    let Some(text) = db.get_setting(&state_key(app_id)).ok().flatten() else {
        return DeclarativeAppState::default();
    };
    match crate::secrets::revealed_document::<DeclarativeAppState>(&text) {
        Ok((state, plaintext)) => {
            if plaintext {
                if let Err(e) = save_state(db, app_id, &state) {
                    log::warn!("declarative app {app_id}: moving keys to the keychain failed: {e}");
                }
            }
            state
        }
        Err(_) => DeclarativeAppState::default(),
    }
}

fn save_state(db: &Database, app_id: &str, state: &DeclarativeAppState) -> Result<(), AppError> {
    let key = state_key(app_id);
    let old_refs: Vec<String> = db
        .get_setting(&key)
        .ok()
        .flatten()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .map(|v| crate::secrets::collect_refs(&v))
        .unwrap_or_default();
    let value = crate::secrets::protected_value(state, &key).map_err(AppError::Message)?;
    let text =
        serde_json::to_string(&value).map_err(|source| AppError::JsonSerialize { source })?;
    db.set_setting(&key, &text)?;
    // Keychain entries of removed providers.
    let new_refs = crate::secrets::collect_refs(&value);
    for r in old_refs.iter().filter(|r| !new_refs.contains(r)) {
        crate::secrets::forget(r);
    }
    Ok(())
}

/// Ids a plugin app must not take.
pub(crate) fn reserved_ids() -> HashSet<String> {
    crate::app_adapter::adapters()
        .flat_map(|a| std::iter::once(a.id()).chain(a.aliases().iter().copied()))
        .map(str::to_string)
        .chain(
            crate::app_adapter::declarative_app_specs()
                .into_iter()
                .map(|s| s.id),
        )
        .collect()
}

/// Plugins in the plugins directory.
pub fn scan_plugins() -> Vec<plugins::LoadedPlugin> {
    plugins::scan(&plugins::plugins_dir(), &reserved_ids())
}

/// Every available app spec: built-in, then apps of enabled plugins.
pub fn specs(db: &Database) -> Vec<(AppSpec, Option<String>)> {
    let mut out: Vec<(AppSpec, Option<String>)> = crate::app_adapter::declarative_app_specs()
        .into_iter()
        .map(|s| (s, None))
        .collect();
    let loaded = scan_plugins();
    let enabled = plugins::enabled_ids(db);
    for m in plugins::active(&loaded, &enabled) {
        if let Some(app) = &m.app {
            out.push((app.clone(), Some(m.id.clone())));
        }
    }
    out
}

pub(crate) fn find_spec(db: &Database, app_id: &str) -> Result<AppSpec, AppError> {
    specs(db)
        .into_iter()
        .find(|(s, _)| s.id == app_id)
        .map(|(s, _)| s)
        .ok_or_else(|| AppError::InvalidInput(format!("unknown app '{app_id}'")))
}

pub fn list(db: &Database) -> Vec<DeclarativeAppInfo> {
    specs(db)
        .into_iter()
        .map(|(spec, plugin_id)| {
            let paths = spec
                .files
                .iter()
                .map(|f| {
                    let resolved = engine::resolve_file(&spec, &f.id).ok();
                    DeclaredPath {
                        id: f.id.clone(),
                        path: f.path_for_os().to_string(),
                        exists: resolved.is_some_and(|p| p.exists()),
                    }
                })
                .collect();
            DeclarativeAppInfo {
                state: load_state(db, &spec.id),
                source: if plugin_id.is_some() {
                    "plugin"
                } else {
                    "builtin"
                }
                .into(),
                plugin_id,
                paths,
                spec,
            }
        })
        .collect()
}

fn check_values(spec: &AppSpec, p: &DeclarativeProvider) -> Result<(), AppError> {
    if p.name.trim().is_empty() || p.id.trim().is_empty() || p.id.len() > 64 {
        return Err(AppError::InvalidInput(
            "provider id and name are required".into(),
        ));
    }
    for key in p.values.keys() {
        if !spec.provider.fields.iter().any(|f| &f.key == key) {
            return Err(AppError::InvalidInput(format!("unknown field '{key}'")));
        }
    }
    for f in spec.provider.fields.iter().filter(|f| f.required) {
        if p.values.get(&f.key).is_none_or(|v| v.trim().is_empty()) {
            return Err(AppError::InvalidInput(format!("{} is required", f.key)));
        }
    }
    Ok(())
}

/// Add or replace a provider. Editing the current one rewrites the files.
pub fn save_provider(
    db: &Database,
    app_id: &str,
    provider: DeclarativeProvider,
) -> Result<DeclarativeAppState, AppError> {
    let spec = find_spec(db, app_id)?;
    check_values(&spec, &provider)?;
    let mut state = load_state(db, app_id);
    if state.current.as_deref() == Some(provider.id.as_str()) {
        engine::apply_provider(&spec, &live_values(&spec, &provider))?;
    }
    match state.providers.iter_mut().find(|p| p.id == provider.id) {
        Some(existing) => *existing = provider,
        None => state.providers.push(provider),
    }
    save_state(db, app_id, &state)?;
    Ok(state)
}

pub fn delete_provider(
    db: &Database,
    app_id: &str,
    provider_id: &str,
) -> Result<DeclarativeAppState, AppError> {
    find_spec(db, app_id)?;
    let mut state = load_state(db, app_id);
    if state.current.as_deref() == Some(provider_id) {
        return Err(AppError::InvalidInput(
            "the current provider cannot be deleted".into(),
        ));
    }
    state.providers.retain(|p| p.id != provider_id);
    save_state(db, app_id, &state)?;
    Ok(state)
}

/// Write a provider into the app's files and make it current.
pub fn switch_provider(
    db: &Database,
    app_id: &str,
    provider_id: &str,
) -> Result<DeclarativeAppState, AppError> {
    let spec = find_spec(db, app_id)?;
    let mut state = load_state(db, app_id);
    let provider = state
        .providers
        .iter()
        .find(|p| p.id == provider_id)
        .ok_or_else(|| AppError::InvalidInput(format!("unknown provider '{provider_id}'")))?;
    engine::apply_provider(&spec, &live_values(&spec, provider))?;
    state.current = Some(provider_id.to_string());
    save_state(db, app_id, &state)?;
    Ok(state)
}

/// The values written for `provider`: while the app is taken over by the
/// proxy (CA-18), the base URL field points at its passthrough route.
pub fn live_values(spec: &AppSpec, provider: &DeclarativeProvider) -> BTreeMap<String, String> {
    let mut values = provider.values.clone();
    if let Some(proxy) = &spec.proxy {
        if let Some(url) = crate::proxy::passthrough::active_url_for_app(&spec.id, &provider.id) {
            values.insert(proxy.base_url_field.clone(), url);
        }
    }
    values
}

/// CA-18: an app with a `proxy` section and one of its providers.
pub fn passthrough_provider(
    db: &Database,
    app_id: &str,
    provider_id: &str,
) -> Result<(AppSpec, DeclarativeProvider), AppError> {
    let spec = find_spec(db, app_id)?;
    if spec.proxy.is_none() {
        return Err(AppError::InvalidInput(format!(
            "app '{app_id}' cannot be routed through the proxy"
        )));
    }
    let provider = load_state(db, app_id)
        .providers
        .into_iter()
        .find(|p| p.id == provider_id)
        .ok_or_else(|| AppError::InvalidInput(format!("unknown provider '{provider_id}'")))?;
    Ok((spec, provider))
}

/// CA-18: declarative apps with a `proxy` section, with their current provider.
pub fn proxy_capable(db: &Database) -> Vec<(AppSpec, Option<DeclarativeProvider>)> {
    specs(db)
        .into_iter()
        .filter(|(spec, _)| spec.proxy.is_some())
        .map(|(spec, _)| {
            let state = load_state(db, &spec.id);
            let current = state
                .current
                .as_deref()
                .and_then(|id| state.providers.iter().find(|p| p.id == id).cloned());
            (spec, current)
        })
        .collect()
}

/// Sync exactly `server_ids` (from the MCP list) into the app's file:
/// newly selected servers are written, deselected ones removed.
pub fn set_mcp_servers(
    db: &Database,
    app_id: &str,
    server_ids: Vec<String>,
) -> Result<DeclarativeAppState, AppError> {
    let spec = find_spec(db, app_id)?;
    let all = db.get_all_mcp_servers()?;
    let mut state = load_state(db, app_id);
    let wanted: Vec<String> = server_ids
        .into_iter()
        .filter(|id| all.contains_key(id))
        .collect();
    let mut changes: BTreeMap<String, Option<Value>> = BTreeMap::new();
    for id in &state.mcp_servers {
        if !wanted.contains(id) {
            changes.insert(id.clone(), None);
        }
    }
    for id in &wanted {
        changes.insert(id.clone(), Some(all[id].server.clone()));
    }
    engine::update_mcp_servers(&spec, &changes)?;
    state.mcp_servers = wanted;
    save_state(db, app_id, &state)?;
    Ok(state)
}

/// Add the app's MCP servers that CC Switch does not know yet to the MCP
/// list (no app enabled). Returns how many were added.
pub fn import_mcp(db: &Database, app_id: &str) -> Result<usize, AppError> {
    let spec = find_spec(db, app_id)?;
    let existing = db.get_all_mcp_servers()?;
    let mut added = 0;
    for (id, server) in engine::read_mcp_servers(&spec)? {
        if existing.contains_key(&id) {
            continue;
        }
        db.save_mcp_server(&McpServer {
            id: id.clone(),
            name: id,
            server,
            apps: McpApps::default(),
            description: None,
            homepage: None,
            docs: None,
            tags: vec![spec.id.clone()],
        })?;
        added += 1;
    }
    Ok(added)
}
