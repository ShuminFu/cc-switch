//! Declarative apps (PL-06) and plugins (PL-05).

use tauri::State;

use crate::error::AppError;
use crate::services::declarative_apps::catalog_plugins::{self, CatalogPluginInfo};
use crate::services::declarative_apps::plugins::{self, PluginInfo, PluginUsageTemplate};
use crate::services::declarative_apps::{
    self as decl, DeclarativeAppInfo, DeclarativeAppState, DeclarativeProvider,
};
use crate::store::AppState;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Message(e.to_string()))?
}

/// Built-in declarative apps plus apps of enabled plugins.
#[tauri::command]
pub async fn list_declarative_apps(
    state: State<'_, AppState>,
) -> Result<Vec<DeclarativeAppInfo>, AppError> {
    let db = state.db.clone();
    blocking(move || Ok(decl::list(&db))).await
}

#[tauri::command]
pub async fn save_declarative_provider(
    app_id: String,
    provider: DeclarativeProvider,
    state: State<'_, AppState>,
) -> Result<DeclarativeAppState, AppError> {
    let db = state.db.clone();
    blocking(move || decl::save_provider(&db, &app_id, provider)).await
}

#[tauri::command]
pub async fn delete_declarative_provider(
    app_id: String,
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<DeclarativeAppState, AppError> {
    let db = state.db.clone();
    blocking(move || decl::delete_provider(&db, &app_id, &provider_id)).await
}

/// Write a provider into the app's declared files.
#[tauri::command]
pub async fn switch_declarative_provider(
    app_id: String,
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<DeclarativeAppState, AppError> {
    let db = state.db.clone();
    blocking(move || decl::switch_provider(&db, &app_id, &provider_id)).await
}

/// Sync exactly these MCP servers into the app.
#[tauri::command]
pub async fn set_declarative_mcp_servers(
    app_id: String,
    server_ids: Vec<String>,
    state: State<'_, AppState>,
) -> Result<DeclarativeAppState, AppError> {
    let db = state.db.clone();
    blocking(move || decl::set_mcp_servers(&db, &app_id, server_ids)).await
}

/// Add the app's own MCP servers to the MCP list (no app enabled).
#[tauri::command]
pub async fn import_declarative_mcp(
    app_id: String,
    state: State<'_, AppState>,
) -> Result<usize, AppError> {
    let db = state.db.clone();
    blocking(move || decl::import_mcp(&db, &app_id)).await
}

fn plugin_list(db: &crate::database::Database) -> Vec<PluginInfo> {
    let enabled = plugins::enabled_ids(db);
    decl::scan_plugins()
        .iter()
        .map(|p| plugins::info(p, &enabled))
        .collect()
}

/// Plugins in `<data>/plugins` (valid or not).
#[tauri::command]
pub async fn list_plugins(state: State<'_, AppState>) -> Result<Vec<PluginInfo>, AppError> {
    let db = state.db.clone();
    blocking(move || Ok(plugin_list(&db))).await
}

/// Enable or disable a plugin. Invalid plugins cannot be enabled.
#[tauri::command]
pub async fn set_plugin_enabled(
    id: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<Vec<PluginInfo>, AppError> {
    let db = state.db.clone();
    blocking(move || {
        if enabled
            && !plugin_list(&db)
                .iter()
                .any(|p| p.id == id && p.error.is_none())
        {
            return Err(AppError::InvalidInput(format!(
                "plugin '{id}' is not a valid plugin"
            )));
        }
        plugins::set_enabled(&db, &id, enabled)?;
        Ok(plugin_list(&db))
    })
    .await
}

/// The folder plugins are loaded from.
#[tauri::command]
pub async fn get_plugins_dir() -> Result<String, AppError> {
    Ok(plugins::plugins_dir().display().to_string())
}

/// CA-21: sync exactly these installed skills into the app's skills folder.
#[tauri::command]
pub async fn set_declarative_skills(
    app_id: String,
    directories: Vec<String>,
    state: State<'_, AppState>,
) -> Result<DeclarativeAppState, AppError> {
    let db = state.db.clone();
    blocking(move || decl::skills::set_skills(&db, &app_id, directories)).await
}

/// CA-19: plugins offered by the signed catalog.
#[tauri::command]
pub async fn list_catalog_plugins() -> Result<Vec<CatalogPluginInfo>, AppError> {
    blocking(|| {
        let entries = crate::services::catalog::current().plugins;
        Ok(catalog_plugins::list(&entries, &decl::scan_plugins()))
    })
    .await
}

/// CA-19: download, verify and install a catalog plugin (not enabled).
#[tauri::command]
pub async fn install_catalog_plugin(
    id: String,
    state: State<'_, AppState>,
) -> Result<Vec<PluginInfo>, AppError> {
    catalog_plugins::install(&id, decl::reserved_ids()).await?;
    let db = state.db.clone();
    blocking(move || Ok(plugin_list(&db))).await
}

/// CA-19: remove a plugin installed from the catalog.
#[tauri::command]
pub async fn remove_catalog_plugin(
    id: String,
    state: State<'_, AppState>,
) -> Result<Vec<PluginInfo>, AppError> {
    let db = state.db.clone();
    blocking(move || {
        catalog_plugins::remove(&plugins::plugins_dir(), &id)?;
        plugins::set_enabled(&db, &id, false)?;
        Ok(plugin_list(&db))
    })
    .await
}

/// CA-20: usage-script templates of enabled plugins.
#[tauri::command]
pub async fn list_plugin_usage_templates(
    state: State<'_, AppState>,
) -> Result<Vec<PluginUsageTemplate>, AppError> {
    let db = state.db.clone();
    blocking(move || {
        Ok(plugins::usage_templates(
            &decl::scan_plugins(),
            &plugins::enabled_ids(&db),
        ))
    })
    .await
}
