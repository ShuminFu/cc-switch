//! Diagnostics bundle export (CCS-1047).

use serde::Serialize;
use tauri::State;
use tauri_plugin_dialog::DialogExt;

use crate::database::Database;
use crate::services::diagnostics::{write_bundle, DiagnosticsInput};
use crate::services::switch_history::SwitchHistory;
use crate::store::AppState;

/// Recent switch-history entries included in the bundle.
const SWITCH_HISTORY_ENTRIES: usize = 50;

/// Where the bundle was written and which files it holds.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsExport {
    pub path: String,
    pub files: Vec<String>,
}

/// Asks for a destination and writes the redacted diagnostics zip there;
/// `None` when the dialog is cancelled.
#[tauri::command]
pub async fn export_diagnostics(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<DiagnosticsExport>, String> {
    let default_name = format!(
        "cc-switch-diagnostics-{}.zip",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    let Some(target) = app
        .dialog()
        .file()
        .add_filter("ZIP", &["zip"])
        .set_file_name(&default_name)
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let out = target.into_path().map_err(|e| e.to_string())?;

    let proxy_status = state
        .proxy_service
        .get_status()
        .await
        .ok()
        .and_then(|s| serde_json::to_value(s).ok());
    let db = state.db.clone();
    let app_version = app.package_info().version.to_string();
    let webview_version = tauri::webview_version().ok();

    tauri::async_runtime::spawn_blocking(move || {
        let schema_version = db
            .conn
            .lock()
            .ok()
            .and_then(|conn| Database::get_user_version(&conn).ok());
        let history: Vec<_> = SwitchHistory::default_store()
            .list(None)
            .into_iter()
            .take(SWITCH_HISTORY_ENTRIES)
            .collect();
        let input = DiagnosticsInput {
            app_version,
            webview_version,
            schema_version,
            supported_schema_version: crate::database::SCHEMA_VERSION,
            settings: serde_json::to_value(crate::settings::get_settings()).unwrap_or_default(),
            proxy_status,
            switch_history: serde_json::to_value(history).unwrap_or_default(),
            log_dir: crate::panic_hook::get_log_dir(),
            crash_log: crate::panic_hook::get_crash_log_path(),
        };
        let manifest = write_bundle(&input, &out).map_err(|e| e.to_string())?;
        log::info!("Diagnostics bundle written to {}", out.display());
        Ok(Some(DiagnosticsExport {
            path: out.display().to_string(),
            files: manifest.files.into_iter().map(|f| f.name).collect(),
        }))
    })
    .await
    .map_err(|e| e.to_string())?
}
