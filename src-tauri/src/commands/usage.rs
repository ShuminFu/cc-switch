//! 使用统计相关命令
//!
//! 所有命令都会持有 SQLite 全局连接锁做聚合查询或扫描会话日志，因此统一
//! 是 `async` 命令，并把 DB 工作放进阻塞线程池（CMD-08 / PERF-12），
//! 避免仪表盘查询卡住 UI 线程。

use super::timed_blocking_with_state;
use crate::error::AppError;
use crate::services::model_pricing::{ModelPricingInfo, ModelsDevSyncConfig, ModelsDevSyncState};
use crate::services::usage_stats::*;
use crate::store::AppState;
use tauri::{AppHandle, State};

/// 获取使用量汇总
#[tauri::command]
pub async fn get_usage_summary(
    handle: AppHandle,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<UsageSummary, AppError> {
    timed_blocking_with_state("get_usage_summary", handle, move |state| {
        state.db.get_usage_summary(
            start_date,
            end_date,
            app_type.as_deref(),
            provider_name.as_deref(),
            model.as_deref(),
        )
    })
    .await
}

/// 获取按 app_type 拆分的使用量汇总
#[tauri::command]
pub async fn get_usage_summary_by_app(
    handle: AppHandle,
    start_date: Option<i64>,
    end_date: Option<i64>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<UsageSummaryByApp>, AppError> {
    timed_blocking_with_state("get_usage_summary_by_app", handle, move |state| {
        state.db.get_usage_summary_by_app(
            start_date,
            end_date,
            provider_name.as_deref(),
            model.as_deref(),
        )
    })
    .await
}

/// 获取每日趋势
#[tauri::command]
pub async fn get_usage_trends(
    handle: AppHandle,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<DailyStats>, AppError> {
    timed_blocking_with_state("get_usage_trends", handle, move |state| {
        state.db.get_daily_trends(
            start_date,
            end_date,
            app_type.as_deref(),
            provider_name.as_deref(),
            model.as_deref(),
        )
    })
    .await
}

/// 获取 Provider 统计
#[tauri::command]
pub async fn get_provider_stats(
    handle: AppHandle,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<ProviderStats>, AppError> {
    timed_blocking_with_state("get_provider_stats", handle, move |state| {
        state.db.get_provider_stats(
            start_date,
            end_date,
            app_type.as_deref(),
            provider_name.as_deref(),
            model.as_deref(),
        )
    })
    .await
}

/// 获取模型统计
#[tauri::command]
pub async fn get_model_stats(
    handle: AppHandle,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<ModelStats>, AppError> {
    timed_blocking_with_state("get_model_stats", handle, move |state| {
        state.db.get_model_stats(
            start_date,
            end_date,
            app_type.as_deref(),
            provider_name.as_deref(),
            model.as_deref(),
        )
    })
    .await
}

/// 获取请求日志列表
#[tauri::command]
pub async fn get_request_logs(
    handle: AppHandle,
    filters: LogFilters,
    page: u32,
    page_size: u32,
) -> Result<PaginatedLogs, AppError> {
    timed_blocking_with_state("get_request_logs", handle, move |state| {
        state.db.get_request_logs(&filters, page, page_size)
    })
    .await
}

/// 获取单个请求详情
#[tauri::command]
pub async fn get_request_detail(
    handle: AppHandle,
    request_id: String,
) -> Result<Option<RequestLogDetail>, AppError> {
    timed_blocking_with_state("get_request_detail", handle, move |state| {
        state.db.get_request_detail(&request_id)
    })
    .await
}

/// 获取模型定价列表
#[tauri::command]
pub async fn get_model_pricing(
    handle: AppHandle,
) -> Result<Vec<crate::services::model_pricing::ModelPricingRow>, AppError> {
    timed_blocking_with_state("get_model_pricing", handle, |state| {
        log::info!("获取模型定价列表");
        state.db.ensure_model_pricing_seeded()?;
        crate::services::model_pricing::sync_local_model_pricing(&state.db)?;
        let pricing = crate::services::model_pricing::list_model_pricing_rows(&state.db)?;
        log::info!("成功获取 {} 条模型定价数据", pricing.len());
        Ok(pricing)
    })
    .await
}

/// 更新模型定价（校验与规范化由 services::model_pricing 负责）
#[tauri::command]
#[specta::specta]
pub async fn update_model_pricing(
    handle: AppHandle,
    model_id: String,
    display_name: String,
    input_cost: String,
    output_cost: String,
    cache_read_cost: String,
    cache_creation_cost: String,
) -> Result<(), AppError> {
    timed_blocking_with_state("update_model_pricing", handle, move |state| {
        crate::services::model_pricing::update_model_pricing(
            &state.db,
            ModelPricingInfo {
                model_id,
                display_name,
                input_cost_per_million: input_cost,
                output_cost_per_million: output_cost,
                cache_read_cost_per_million: cache_read_cost,
                cache_creation_cost_per_million: cache_creation_cost,
            },
        )?;
        Ok(())
    })
    .await
}

/// 批量更新模型定价（models.dev 自动同步仅触发一次历史成本回填）
#[tauri::command]
#[specta::specta]
pub async fn update_model_pricing_batch(
    handle: AppHandle,
    entries: Vec<ModelPricingInfo>,
) -> Result<usize, AppError> {
    timed_blocking_with_state("update_model_pricing_batch", handle, move |state| {
        crate::services::model_pricing::update_model_pricing_batch(&state.db, entries)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_models_dev_sync_config(handle: AppHandle) -> Result<ModelsDevSyncState, AppError> {
    timed_blocking_with_state("get_models_dev_sync_config", handle, |state| {
        crate::services::model_pricing::get_models_dev_sync_state(&state.db)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_models_dev_sync_config(
    handle: AppHandle,
    config: ModelsDevSyncConfig,
) -> Result<(), AppError> {
    timed_blocking_with_state("save_models_dev_sync_config", handle, move |state| {
        crate::services::model_pricing::save_models_dev_sync_config(&state.db, config)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn record_models_dev_sync_result(
    handle: AppHandle,
    synced_at: Option<i64>,
    error: Option<String>,
) -> Result<(), AppError> {
    timed_blocking_with_state("record_models_dev_sync_result", handle, move |state| {
        crate::services::model_pricing::record_models_dev_sync_result(&state.db, synced_at, error)
    })
    .await
}

/// 检查 Provider 使用限额
#[tauri::command]
pub async fn check_provider_limits(
    handle: AppHandle,
    provider_id: String,
    app_type: String,
) -> Result<crate::services::usage_stats::ProviderLimitStatus, AppError> {
    // Validate the webview-supplied app id before it reaches the DAO (CMD-23).
    let app_type = <crate::app_config::AppType as std::str::FromStr>::from_str(&app_type)?
        .as_str()
        .to_string();
    timed_blocking_with_state("check_provider_limits", handle, move |state| {
        state.db.check_provider_limits(&provider_id, &app_type)
    })
    .await
}

/// 删除模型定价
#[tauri::command]
#[specta::specta]
pub async fn delete_model_pricing(handle: AppHandle, model_id: String) -> Result<(), AppError> {
    timed_blocking_with_state("delete_model_pricing", handle, move |state| {
        crate::services::model_pricing::delete_model_pricing(&state.db, &model_id)?;
        log::info!("已删除模型定价: {model_id}");
        Ok(())
    })
    .await
}

/// Set a pricing row's currency and declared input modalities
/// (PRODUCT-40, PROV-33). `input_modalities: None` means unknown.
#[tauri::command]
#[specta::specta]
pub async fn set_model_pricing_metadata(
    handle: AppHandle,
    model_id: String,
    currency: String,
    input_modalities: Option<Vec<String>>,
) -> Result<(), AppError> {
    timed_blocking_with_state("set_model_pricing_metadata", handle, move |state| {
        state
            .db
            .set_model_pricing_metadata(&model_id, &currency, input_modalities.as_deref())?;
        if let Err(e) = state.db.backfill_missing_usage_costs_for_model(&model_id) {
            log::warn!("模型定价货币更新后回填历史用量成本失败 (model_id={model_id}): {e}");
        }
        Ok(())
    })
    .await
}

/// Effective FX rates for pricing rows not quoted in USD (units per 1 USD).
#[tauri::command]
#[specta::specta]
pub async fn get_pricing_fx_rates(
    handle: AppHandle,
) -> Result<std::collections::BTreeMap<String, String>, AppError> {
    timed_blocking_with_state("get_pricing_fx_rates", handle, |state| {
        state.db.get_pricing_fx_rates()
    })
    .await
}

/// Store FX rates (units per 1 USD) used to convert non-USD pricing rows.
#[tauri::command]
#[specta::specta]
pub async fn set_pricing_fx_rates(
    handle: AppHandle,
    rates: std::collections::BTreeMap<String, String>,
) -> Result<(), AppError> {
    timed_blocking_with_state("set_pricing_fx_rates", handle, move |state| {
        state.db.set_pricing_fx_rates(&rates)
    })
    .await
}

/// 手动触发会话日志同步
#[tauri::command]
pub async fn sync_session_usage(
    state: State<'_, AppState>,
) -> Result<crate::services::session_usage::SessionSyncResult, AppError> {
    let db = state.db.clone();
    let _guard = crate::services::session_usage::session_sync_mutex()
        .lock()
        .await;
    tauri::async_runtime::spawn_blocking(move || {
        crate::services::session_usage::sync_all_unlocked(&db)
    })
    .await
    .map_err(|error| AppError::Message(format!("会话用量同步任务失败: {error}")))
}

/// Codex reset 成功后，无论重导是否导入新行或返回错误，都必须通知前端刷新。
/// 调用方应只在 reset 成功后调用，避免把未发生的数据变更误报为重建完成。
fn finish_codex_rebuild(
    result: Result<crate::services::session_usage::SessionSyncResult, AppError>,
) -> Result<crate::services::session_usage::SessionSyncResult, AppError> {
    crate::usage_events::notify_log_recorded();
    result
}

/// 备份数据库后，仅重建 Codex session 用量。锁覆盖 backup → reset → import
/// 整个序列，避免后台同步在清理和重导之间插入数据。
#[tauri::command]
#[specta::specta]
pub async fn rebuild_codex_usage(
    state: State<'_, AppState>,
) -> Result<crate::services::session_usage::SessionSyncResult, AppError> {
    let db = state.db.clone();
    let _guard = crate::services::session_usage::session_sync_mutex()
        .lock()
        .await;
    tauri::async_runtime::spawn_blocking(move || {
        // A destructive reset: take a safety backup so repeated rebuilds do not
        // rotate genuine periodic (auto) backups out or reset their timer.
        db.backup_database_file_of_kind(crate::database::backup::BackupKind::Safety, None)?;
        db.reset_codex_usage()?;
        let result = crate::services::session_usage_codex::sync_codex_usage(&db);
        finish_codex_rebuild(result)
    })
    .await
    .map_err(|error| AppError::Message(format!("Codex 用量重建任务失败: {error}")))?
}

/// 获取数据来源分布
#[tauri::command]
pub async fn get_usage_data_sources(
    handle: AppHandle,
) -> Result<Vec<crate::services::session_usage::DataSourceSummary>, AppError> {
    timed_blocking_with_state("get_usage_data_sources", handle, |state| {
        crate::services::session_usage::get_data_source_breakdown(&state.db)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_rebuild_notifies_when_reimport_is_empty() {
        crate::usage_events::take_test_notify_count();

        let result = finish_codex_rebuild(Ok(
            crate::services::session_usage::SessionSyncResult::default(),
        ))
        .expect("空重导应成功");

        assert_eq!(result.imported, 0);
        assert_eq!(crate::usage_events::take_test_notify_count(), 1);
    }

    #[test]
    fn codex_rebuild_notifies_when_reimport_fails_after_reset() {
        crate::usage_events::take_test_notify_count();

        let result = finish_codex_rebuild(Err(AppError::Message(
            "synthetic reimport failure".to_string(),
        )));

        assert!(result.is_err());
        assert_eq!(crate::usage_events::take_test_notify_count(), 1);
    }
}
