//! 使用统计相关命令

use crate::error::AppError;
use crate::services::usage_stats::*;
use crate::store::AppState;
use rust_decimal::Decimal;
use std::str::FromStr;
use tauri::State;

/// FIX-04：统计类查询可能扫描大量日志，放到阻塞线程池执行，
/// 既不阻塞 UI 主线程，也不占用 tokio worker
async fn run_db_blocking<T, F>(f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Message(crate::tr!("db.taskPanicked", e)))?
}

/// 获取使用量汇总
#[tauri::command]
pub async fn get_usage_summary(
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<UsageSummary, AppError> {
    let db = state.db.clone();
    run_db_blocking(move || {
        db.get_usage_summary(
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
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<UsageSummaryByApp>, AppError> {
    let db = state.db.clone();
    run_db_blocking(move || {
        db.get_usage_summary_by_app(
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
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<DailyStats>, AppError> {
    let db = state.db.clone();
    run_db_blocking(move || {
        db.get_daily_trends(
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
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<ProviderStats>, AppError> {
    let db = state.db.clone();
    run_db_blocking(move || {
        db.get_provider_stats(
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
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<ModelStats>, AppError> {
    let db = state.db.clone();
    run_db_blocking(move || {
        db.get_model_stats(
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
    state: State<'_, AppState>,
    filters: LogFilters,
    page: u32,
    page_size: u32,
) -> Result<PaginatedLogs, AppError> {
    let db = state.db.clone();
    run_db_blocking(move || db.get_request_logs(&filters, page, page_size)).await
}

/// UX-06：请求日志导出。路径只来自用户在保存对话框中的选择，
/// 前端只提供文件名与内容（CSV/JSON 由前端按当前筛选生成）。
#[tauri::command]
pub async fn save_request_log_export<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    default_name: String,
    content: String,
) -> Result<Option<String>, AppError> {
    use tauri_plugin_dialog::DialogExt;
    let ext = if default_name.to_ascii_lowercase().ends_with(".json") {
        "json"
    } else {
        "csv"
    };
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter(ext.to_ascii_uppercase(), &[ext])
            .set_file_name(&default_name)
            .blocking_save_file()
    })
    .await
    .map_err(|e| AppError::Message(crate::tr!("db.taskPanicked", e)))?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let path = picked
        .simplified()
        .into_path()
        .map_err(|e| AppError::Message(crate::tr!("common.resolvePickedFileFailed", e)))?;
    crate::config::atomic_write(&path, content.as_bytes())?;
    Ok(Some(path.to_string_lossy().to_string()))
}

/// 获取单个请求详情
#[tauri::command]
pub async fn get_request_detail(
    state: State<'_, AppState>,
    request_id: String,
) -> Result<Option<RequestLogDetail>, AppError> {
    let db = state.db.clone();
    run_db_blocking(move || db.get_request_detail(&request_id)).await
}

/// 获取模型定价列表
#[tauri::command]
pub async fn get_model_pricing(
    state: State<'_, AppState>,
) -> Result<Vec<ModelPricingInfo>, AppError> {
    super::run_blocking(|| {
        log::info!("获取模型定价列表");
        state.db.ensure_model_pricing_seeded()?;

        let db = state.db.clone();
        let conn = crate::database::lock_conn!(db.conn);

        // 检查表是否存在
        let table_exists: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='model_pricing'",
                [],
                |row| row.get::<_, i64>(0).map(|count| count > 0),
            )
            .unwrap_or(false);

        if !table_exists {
            log::error!("model_pricing 表不存在,可能需要重启应用以触发数据库迁移");
            return Ok(Vec::new());
        }

        let mut stmt = conn.prepare(
            "SELECT model_id, display_name, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
         FROM model_pricing
         ORDER BY display_name",
        )?;

        let rows = stmt.query_map([], |row| {
            Ok(ModelPricingInfo {
                model_id: row.get(0)?,
                display_name: row.get(1)?,
                input_cost_per_million: row.get(2)?,
                output_cost_per_million: row.get(3)?,
                cache_read_cost_per_million: row.get(4)?,
                cache_creation_cost_per_million: row.get(5)?,
            })
        })?;

        let mut pricing = Vec::new();
        for row in rows {
            pricing.push(row?);
        }

        log::info!("成功获取 {} 条模型定价数据", pricing.len());
        Ok(pricing)
    })
}

/// 更新模型定价
#[tauri::command]
pub async fn update_model_pricing(
    state: State<'_, AppState>,
    model_id: String,
    display_name: String,
    input_cost: String,
    output_cost: String,
    cache_read_cost: String,
    cache_creation_cost: String,
) -> Result<(), AppError> {
    super::run_blocking(|| {
        let db = state.db.clone();
        let model_id = model_id.trim().to_string();
        let display_name = display_name.trim().to_string();
        if model_id.is_empty() {
            return Err(AppError::localized(
                "usage.modelIdRequired",
                crate::tr!("usage.modelIdRequired"),
            ));
        }
        if display_name.is_empty() {
            return Err(AppError::localized(
                "usage.displayNameRequired",
                crate::tr!("usage.displayNameRequired"),
            ));
        }

        for (label, value) in [
            ("input_cost", &input_cost),
            ("output_cost", &output_cost),
            ("cache_read_cost", &cache_read_cost),
            ("cache_creation_cost", &cache_creation_cost),
        ] {
            let parsed = Decimal::from_str(value.trim()).map_err(|e| {
                AppError::localized(
                    "usage.invalidPrice",
                    crate::tr!("usage.priceInvalid", label, value, e),
                )
            })?;
            if parsed < Decimal::ZERO {
                return Err(AppError::localized(
                    "usage.invalidPrice",
                    crate::tr!("usage.priceNegative", label, value),
                ));
            }
        }

        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT OR REPLACE INTO model_pricing (
                model_id, display_name, input_cost_per_million, output_cost_per_million,
                cache_read_cost_per_million, cache_creation_cost_per_million
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    model_id,
                    display_name,
                    input_cost.trim(),
                    output_cost.trim(),
                    cache_read_cost.trim(),
                    cache_creation_cost.trim()
                ],
            )
            .map_err(|e| AppError::Database(crate::tr!("usage.updatePricingFailed", e)))?;
        }

        if let Err(e) = db.backfill_missing_usage_costs_for_model(&model_id) {
            log::warn!("模型定价更新后回填历史用量成本失败 (model_id={model_id}): {e}");
        }

        Ok(())
    })
}

/// 检查 Provider 使用限额
#[tauri::command]
pub async fn check_provider_limits(
    state: State<'_, AppState>,
    provider_id: String,
    app_type: String,
) -> Result<crate::services::usage_stats::ProviderLimitStatus, AppError> {
    super::run_blocking(|| state.db.check_provider_limits(&provider_id, &app_type))
}

/// 删除模型定价
#[tauri::command]
pub async fn delete_model_pricing(
    state: State<'_, AppState>,
    model_id: String,
) -> Result<(), AppError> {
    super::run_blocking(|| {
        let db = state.db.clone();
        let conn = crate::database::lock_conn!(db.conn);

        conn.execute(
            "DELETE FROM model_pricing WHERE model_id = ?1",
            rusqlite::params![model_id],
        )
        .map_err(|e| AppError::Database(crate::tr!("usage.deletePricingFailed", e)))?;

        log::info!("已删除模型定价: {model_id}");
        Ok(())
    })
}

/// 手动触发会话日志同步
#[tauri::command]
pub async fn sync_session_usage(
    state: State<'_, AppState>,
) -> Result<crate::services::session_usage::SessionSyncResult, AppError> {
    super::run_blocking(|| {
        // 同步 Claude 会话日志
        let mut result = crate::services::session_usage::sync_claude_session_logs(&state.db)?;

        // 同步 Codex 使用数据
        match crate::services::session_usage_codex::sync_codex_usage(&state.db) {
            Ok(codex_result) => {
                result.imported += codex_result.imported;
                result.skipped += codex_result.skipped;
                result.files_scanned += codex_result.files_scanned;
                result.errors.extend(codex_result.errors);
            }
            Err(e) => {
                result.errors.push(crate::tr!("usage.codexSyncFailed", e));
            }
        }

        // 同步 Gemini 使用数据
        match crate::services::session_usage_gemini::sync_gemini_usage(&state.db) {
            Ok(gemini_result) => {
                result.imported += gemini_result.imported;
                result.skipped += gemini_result.skipped;
                result.files_scanned += gemini_result.files_scanned;
                result.errors.extend(gemini_result.errors);
            }
            Err(e) => {
                result.errors.push(crate::tr!("usage.geminiSyncFailed", e));
            }
        }

        // 同步 OpenCode 使用数据
        match crate::services::session_usage_opencode::sync_opencode_usage(&state.db) {
            Ok(opencode_result) => {
                result.imported += opencode_result.imported;
                result.skipped += opencode_result.skipped;
                result.files_scanned += opencode_result.files_scanned;
                result.errors.extend(opencode_result.errors);
            }
            Err(e) => {
                result
                    .errors
                    .push(crate::tr!("usage.opencodeSyncFailed", e));
            }
        }

        Ok(result)
    })
}

/// 获取数据来源分布
#[tauri::command]
pub async fn get_usage_data_sources(
    state: State<'_, AppState>,
) -> Result<Vec<crate::services::session_usage::DataSourceSummary>, AppError> {
    super::run_blocking(|| crate::services::session_usage::get_data_source_breakdown(&state.db))
}

/// 模型定价信息
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPricingInfo {
    pub model_id: String,
    pub display_name: String,
    pub input_cost_per_million: String,
    pub output_cost_per_million: String,
    pub cache_read_cost_per_million: String,
    pub cache_creation_cost_per_million: String,
}

/// REF-06: this domain's commands, combined in `commands::invoke_handler`.
pub(super) fn handlers() -> super::DomainHandlers {
    super::domain_handlers![
        get_usage_summary,
        get_usage_summary_by_app,
        get_usage_trends,
        get_provider_stats,
        get_model_stats,
        get_request_logs,
        save_request_log_export,
        get_request_detail,
        get_model_pricing,
        update_model_pricing,
        delete_model_pricing,
        check_provider_limits,
        sync_session_usage,
        get_usage_data_sources,
    ]
}
