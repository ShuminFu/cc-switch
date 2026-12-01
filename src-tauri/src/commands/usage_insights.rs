//! Usage insight commands (USE-F1..F7): export, per-project attribution,
//! month-end forecast, what-if repricing, display currency, data quality and
//! quota windows.

use crate::error::AppError;
use crate::services::usage_stats::insights::export::{UsageExportRequest, UsageExportResult};
use crate::store::AppState;
use tauri::State;

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// Stream usage rows (requests or daily totals) to `filePath` as CSV or JSON
/// (USE-F1). The path comes from the save dialog.
#[tauri::command]
#[specta::specta]
#[allow(non_snake_case)]
pub async fn export_usage_data(
    state: State<'_, AppState>,
    request: UsageExportRequest,
    filePath: String,
) -> Result<UsageExportResult, AppError> {
    let db = state.db.clone();
    blocking(move || {
        let path = std::path::PathBuf::from(&filePath);
        let rows = db.export_usage(&request, &path)?;
        Ok(UsageExportResult {
            rows,
            file_path: path.to_string_lossy().to_string(),
        })
    })
    .await
}

/// Cost and usage grouped by project / working directory (USE-F2).
#[tauri::command]
#[specta::specta]
pub async fn get_project_stats(
    state: State<'_, AppState>,
    scope: crate::services::usage_stats::insights::UsageScope,
) -> Result<Vec<crate::services::usage_stats::insights::projects::ProjectStats>, AppError> {
    let db = state.db.clone();
    blocking(move || db.get_project_stats(&scope)).await
}

/// Month-to-date spend and month-end projection from the weekday-adjusted
/// trailing 7-day run rate (USE-F3). Dates in `scope` are ignored.
#[tauri::command]
#[specta::specta]
pub async fn get_month_forecast(
    state: State<'_, AppState>,
    scope: crate::services::usage_stats::insights::UsageScope,
) -> Result<crate::services::usage_stats::insights::forecast::MonthForecast, AppError> {
    let db = state.db.clone();
    blocking(move || db.get_month_forecast(&scope)).await
}

/// Price the tokens in `scope` on other models and report cache savings
/// (USE-F4). List prices on both sides; multipliers are left out.
#[tauri::command]
#[specta::specta]
pub async fn get_whatif_repricing(
    state: State<'_, AppState>,
    request: crate::services::usage_stats::insights::whatif::WhatIfRequest,
) -> Result<crate::services::usage_stats::insights::whatif::WhatIfReport, AppError> {
    let db = state.db.clone();
    blocking(move || db.get_whatif_repricing(&request)).await
}

/// Display currency, FX rates and per-provider billing currencies (USE-F5).
#[tauri::command]
#[specta::specta]
pub async fn get_fx_config(
    state: State<'_, AppState>,
) -> Result<crate::services::usage_stats::insights::fx::FxConfig, AppError> {
    let db = state.db.clone();
    blocking(move || db.get_fx_config()).await
}

/// Save the display-currency settings. Stored USD costs are never changed.
#[tauri::command]
#[specta::specta]
pub async fn save_fx_config(
    state: State<'_, AppState>,
    config: crate::services::usage_stats::insights::fx::FxConfig,
) -> Result<crate::services::usage_stats::insights::fx::FxConfig, AppError> {
    let db = state.db.clone();
    blocking(move || db.save_fx_config(config)).await
}

/// Fetch current USD rates (user-triggered). Fails without changing the
/// saved rates when offline.
#[tauri::command]
#[specta::specta]
pub async fn refresh_fx_rates(
    state: State<'_, AppState>,
) -> Result<crate::services::usage_stats::insights::fx::FxConfig, AppError> {
    use crate::services::usage_stats::insights::fx::{FxRateSource, OpenErApiSource};
    let source = OpenErApiSource;
    let fetched = source.fetch().await?;
    let db = state.db.clone();
    blocking(move || db.apply_fetched_fx_rates(&fetched, source.name())).await
}

/// Unpriced models, dedup hits per source, session sync errors and the last
/// sync per source (USE-F6).
#[tauri::command]
#[specta::specta]
pub async fn get_usage_data_quality(
    state: State<'_, AppState>,
    scope: crate::services::usage_stats::insights::UsageScope,
) -> Result<crate::services::usage_stats::insights::data_quality::DataQualityReport, AppError> {
    let db = state.db.clone();
    blocking(move || db.get_usage_data_quality(&scope)).await
}

/// Plan quota reset windows (with the spend inside each) for the trend chart
/// overlay (USE-F7). Reads the subscription quota already cached by the app;
/// never calls a vendor API.
#[tauri::command]
#[specta::specta]
pub async fn get_quota_windows(
    state: State<'_, AppState>,
    app_type: Option<String>,
) -> Result<Vec<crate::services::usage_stats::insights::quota_windows::QuotaWindow>, AppError> {
    use crate::services::usage_stats::insights::quota_windows::windows_from_quota;
    use std::str::FromStr;
    let apps: Vec<String> = match app_type.filter(|a| !a.is_empty() && a != "all") {
        Some(app) => vec![app],
        None => ["claude", "codex", "gemini"].map(String::from).to_vec(),
    };
    let mut windows = Vec::new();
    for app in &apps {
        let Ok(parsed) = crate::app_config::AppType::from_str(app) else {
            continue;
        };
        if let Some(w) = state
            .usage_cache
            .with_subscription(&parsed, |q| windows_from_quota(app, q))
        {
            windows.extend(w);
        }
    }
    if windows.is_empty() {
        return Ok(windows);
    }
    let db = state.db.clone();
    blocking(move || {
        db.fill_quota_window_spend(&mut windows, chrono::Utc::now().timestamp())?;
        Ok(windows)
    })
    .await
}
