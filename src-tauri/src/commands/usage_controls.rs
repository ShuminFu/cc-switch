//! Cost-control and observability commands (CO-01..CO-10).

use crate::error::AppError;
use crate::services::usage_controls::{
    anomaly::{self, AnomalySettings},
    budget::{self, Budget, BudgetStatus},
    digest::{self, DigestSettings},
    export::{self, ExportDataset, ExportFilter, ExportFormat},
    forecast::{self, CostForecast},
    projects::ProjectStats,
    quota::{self, ProviderQuota, ProviderQuotaStatus},
    retention::{self, RetentionSettings, StorageInfo},
    webhook::{self, WebhookSettings, WebhookTestResult, WebhookUpdate},
};
use crate::services::usage_stats::insights::{CacheSavingsReport, LatencyReport, UnpricedUsage};
use crate::store::AppState;
use tauri::State;

async fn blocking<T, F>(state: &AppState, f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce(&AppState) -> Result<T, AppError> + Send + 'static,
{
    let state = state.clone();
    tauri::async_runtime::spawn_blocking(move || f(&state))
        .await
        .map_err(|e| AppError::Message(format!("background task failed: {e}")))?
}

fn all_budget_statuses(state: &AppState) -> Result<Vec<BudgetStatus>, AppError> {
    let now = chrono::Local::now();
    budget::list_budgets(&state.db)
        .iter()
        .map(|b| budget::status_of(&state.db, b, &now))
        .collect()
}

/// CO-01: every budget with its spend in the current period.
#[tauri::command]
pub async fn get_budgets(state: State<'_, AppState>) -> Result<Vec<BudgetStatus>, AppError> {
    blocking(&state, all_budget_statuses).await
}

/// CO-01: replace the budget list.
#[tauri::command]
pub async fn save_budgets(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    budgets: Vec<Budget>,
) -> Result<Vec<BudgetStatus>, AppError> {
    let result = blocking(&state, move |s| {
        budget::save_budgets(&s.db, &budgets)?;
        let _ = budget::check_thresholds(&s.db, chrono::Local::now());
        all_budget_statuses(s)
    })
    .await?;
    state.proxy_service.invalidate_limit_cache();
    crate::tray::schedule_tray_refresh(&app);
    Ok(result)
}

/// CO-02: month-end forecast (None with fewer than 3 days of data).
#[tauri::command]
pub async fn get_usage_forecast(
    state: State<'_, AppState>,
    app_type: Option<String>,
) -> Result<Option<CostForecast>, AppError> {
    blocking(&state, move |s| {
        forecast::current_month(&s.db, app_type.as_deref())
    })
    .await
}

/// CO-03: ask for a destination and export. Returns the written path, or
/// `None` when the user cancelled the dialog.
#[tauri::command]
pub async fn export_usage(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    dataset: ExportDataset,
    format: ExportFormat,
    filter: ExportFilter,
) -> Result<Option<String>, AppError> {
    use tauri_plugin_dialog::DialogExt;
    let ext = match format {
        ExportFormat::Csv => "csv",
        ExportFormat::Json => "json",
    };
    let name = format!(
        "cc-switch-usage-{}-{}.{ext}",
        match dataset {
            ExportDataset::Requests => "requests",
            ExportDataset::Daily => "daily",
            ExportDataset::Savings => "savings",
        },
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    );
    let Some(path) = app
        .dialog()
        .file()
        .add_filter(ext.to_uppercase(), &[ext])
        .set_file_name(&name)
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = path
        .into_path()
        .map_err(|e| AppError::InvalidInput(format!("invalid export path: {e}")))?;
    let shown = path.display().to_string();
    blocking(&state, move |s| {
        export::export_to_file(&s.db, dataset, format, &filter, &path)
    })
    .await?;
    Ok(Some(shown))
}

/// CO-04: usage grouped by project.
#[tauri::command]
pub async fn get_project_stats(
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
) -> Result<Vec<ProjectStats>, AppError> {
    blocking(&state, move |s| {
        s.db.get_project_stats(start_date, end_date, app_type.as_deref())
    })
    .await
}

/// OB-04: latency percentiles per provider and model.
#[tauri::command]
pub async fn get_latency_report(
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
) -> Result<LatencyReport, AppError> {
    blocking(&state, move |s| {
        s.db.get_latency_report(start_date, end_date, app_type.as_deref())
    })
    .await
}

/// OB-05: prompt-cache and response-cache savings.
#[tauri::command]
pub async fn get_cache_savings(
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
) -> Result<CacheSavingsReport, AppError> {
    blocking(&state, move |s| {
        s.db.get_cache_savings(start_date, end_date, app_type.as_deref())
    })
    .await
}

/// OB-06: usage of models without a price.
#[tauri::command]
pub async fn get_unpriced_usage(
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
) -> Result<UnpricedUsage, AppError> {
    blocking(&state, move |s| {
        s.db.get_unpriced_usage(start_date, end_date, app_type.as_deref())
    })
    .await
}

/// CO-06: quota configuration.
#[tauri::command]
pub fn get_usage_quotas(state: State<'_, AppState>) -> Result<Vec<ProviderQuota>, AppError> {
    Ok(quota::list_quotas(&state.db))
}

#[tauri::command]
pub fn save_usage_quotas(
    state: State<'_, AppState>,
    quotas: Vec<ProviderQuota>,
) -> Result<(), AppError> {
    quota::save_quotas(&state.db, &quotas)
}

/// CO-06: current usage of every quota window.
#[tauri::command]
pub async fn get_quota_status(
    state: State<'_, AppState>,
) -> Result<Vec<ProviderQuotaStatus>, AppError> {
    blocking(&state, |s| quota::statuses(&s.db)).await
}

/// CO-07: webhook settings (the secret is never returned).
#[tauri::command]
pub fn get_usage_webhook(state: State<'_, AppState>) -> Result<WebhookSettings, AppError> {
    Ok(webhook::get_settings(&state.db))
}

#[tauri::command]
pub fn save_usage_webhook(
    state: State<'_, AppState>,
    update: WebhookUpdate,
) -> Result<WebhookSettings, AppError> {
    webhook::save_settings(&state.db, update)
}

/// CO-07: send a test event now (no retries); OB-10: reports the HTTP status.
#[tauri::command]
pub async fn test_usage_webhook(state: State<'_, AppState>) -> Result<WebhookTestResult, AppError> {
    let db = state.db.clone();
    webhook::send_test(&db).await
}

/// CO-08: digest settings.
#[tauri::command]
pub fn get_usage_digest(state: State<'_, AppState>) -> Result<DigestSettings, AppError> {
    Ok(digest::get_settings(&state.db))
}

#[tauri::command]
pub fn save_usage_digest(
    state: State<'_, AppState>,
    settings: DigestSettings,
) -> Result<(), AppError> {
    digest::save_settings(&state.db, &settings)
}

/// CO-09: anomaly detection settings.
#[tauri::command]
pub fn get_anomaly_settings(state: State<'_, AppState>) -> Result<AnomalySettings, AppError> {
    Ok(anomaly::get_settings(&state.db))
}

#[tauri::command]
pub fn save_anomaly_settings(
    state: State<'_, AppState>,
    settings: AnomalySettings,
) -> Result<(), AppError> {
    anomaly::save_settings(&state.db, &settings)
}

/// CO-10: retention settings.
#[tauri::command]
pub fn get_retention_settings(state: State<'_, AppState>) -> Result<RetentionSettings, AppError> {
    Ok(retention::get_settings(&state.db))
}

/// CO-10: save retention and apply it right away. Returns pruned rows.
#[tauri::command]
pub async fn save_retention_settings(
    state: State<'_, AppState>,
    settings: RetentionSettings,
) -> Result<u32, AppError> {
    blocking(&state, move |s| {
        retention::save_settings(&s.db, &settings)?;
        retention::apply_at(&s.db, chrono::Local::now()).map(|n| n.min(u32::MAX as u64) as u32)
    })
    .await
}

/// CO-10: database size per table.
#[tauri::command]
pub async fn get_storage_info(state: State<'_, AppState>) -> Result<StorageInfo, AppError> {
    blocking(&state, |s| retention::storage_info(&s.db)).await
}

/// CO-10: VACUUM the database. Returns the number of bytes freed.
#[tauri::command]
pub async fn vacuum_database(state: State<'_, AppState>) -> Result<u32, AppError> {
    blocking(&state, |s| {
        retention::vacuum(&s.db).map(|n| n.min(u32::MAX as u64) as u32)
    })
    .await
}

/// OB-07: daily uptime history of every provider of `app_type` over the last
/// `days` local days (1..=90), from the hourly rollup.
#[tauri::command]
pub async fn get_provider_uptime(
    state: State<'_, AppState>,
    app_type: String,
    days: u32,
) -> Result<Vec<crate::database::dao::provider_uptime::ProviderUptime>, AppError> {
    blocking(&state, move |s| {
        let now = chrono::Local::now();
        s.db.rebuild_provider_uptime(Some(now.timestamp() - 2 * 3600))?;
        let first = now.date_naive() - chrono::Duration::days(i64::from(days.clamp(1, 90)) - 1);
        let since = crate::services::usage_controls::local_midnight_ts(&chrono::Local, first);
        s.db.provider_uptime(&app_type, since)
    })
    .await
}
