//! 使用统计相关命令

use crate::database::Database;
use crate::error::AppError;
use crate::services::request_log_csv::{
    export_request_logs_csv_to_path, resolve_csv_export_path, RequestLogCsvExport,
};
use crate::services::usage_stats::*;
use crate::store::AppState;
use rust_decimal::Decimal;
use std::str::FromStr;
use std::sync::Arc;
use tauri::State;

/// Run a database closure on the blocking thread pool.
///
/// Sync `#[tauri::command]` functions run inline on the main thread, so a slow
/// query (or a background job holding the DB mutex) froze the window. Do not
/// "fix" that with `#[tauri::command(async)]` on a sync body either: it would
/// only move the blocking work onto an async worker shared with the local proxy.
async fn run_db<T, F>(db: Arc<Database>, f: F) -> Result<T, AppError>
where
    F: FnOnce(&Database) -> Result<T, AppError> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || f(&db))
        .await
        .map_err(|e| AppError::Message(format!("数据库任务执行失败: {e}")))?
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
    run_db(state.db.clone(), move |db| {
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
    run_db(state.db.clone(), move |db| {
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
    run_db(state.db.clone(), move |db| {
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
    run_db(state.db.clone(), move |db| {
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
    run_db(state.db.clone(), move |db| {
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
    run_db(state.db.clone(), move |db| {
        db.get_request_logs(&filters, page, page_size)
    })
    .await
}

/// 把符合筛选条件的请求日志导出为 CSV 文件。
///
/// CSV 内容不经过 IPC：只传入保存路径（必须是绝对路径且以 .csv 结尾），
/// 返回写入行数与是否被截断。
#[tauri::command]
pub async fn export_request_logs_csv(
    state: State<'_, AppState>,
    filters: LogFilters,
    file_path: String,
) -> Result<RequestLogCsvExport, AppError> {
    let path = resolve_csv_export_path(&file_path)?;
    run_db(state.db.clone(), move |db| {
        export_request_logs_csv_to_path(db, &filters, &path)
    })
    .await
}

/// 获取单个请求详情
#[tauri::command]
pub async fn get_request_detail(
    state: State<'_, AppState>,
    request_id: String,
) -> Result<Option<RequestLogDetail>, AppError> {
    run_db(state.db.clone(), move |db| {
        db.get_request_detail(&request_id)
    })
    .await
}

/// 获取单个会话（Claude Code / Codex）的用量汇总；其他供应商或无记录时返回 None
#[tauri::command]
pub async fn get_session_usage(
    state: State<'_, AppState>,
    provider_id: String,
    session_id: String,
) -> Result<Option<SessionUsageSummary>, AppError> {
    run_db(state.db.clone(), move |db| {
        db.get_session_usage(&provider_id, &session_id)
    })
    .await
}

/// 获取模型定价列表
#[tauri::command]
pub async fn get_model_pricing(
    state: State<'_, AppState>,
) -> Result<Vec<ModelPricingInfo>, AppError> {
    run_db(state.db.clone(), list_model_pricing).await
}

fn list_model_pricing(db: &Database) -> Result<Vec<ModelPricingInfo>, AppError> {
    log::info!("获取模型定价列表");
    // Tombstone-aware: fills in new built-ins (e.g. after importing an old export)
    // without resurrecting prices the user deleted.
    db.ensure_model_pricing_seeded()?;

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
    run_db(state.db.clone(), move |db| {
        let model_id = model_id.trim().to_string();
        let display_name = display_name.trim().to_string();
        if model_id.is_empty() {
            return Err(AppError::localized(
                "usage.modelIdRequired",
                "模型 ID 不能为空",
                "Model ID is required",
            ));
        }
        if display_name.is_empty() {
            return Err(AppError::localized(
                "usage.displayNameRequired",
                "显示名称不能为空",
                "Display name is required",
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
                    format!("{label} 价格无效: {value} - {e}"),
                    format!("{label} price is invalid: {value} - {e}"),
                )
            })?;
            if parsed < Decimal::ZERO {
                return Err(AppError::localized(
                    "usage.invalidPrice",
                    format!("{label} 价格必须为非负数: {value}"),
                    format!("{label} price must be non-negative: {value}"),
                ));
            }
        }

        // Also clears a deletion tombstone, so re-adding a deleted built-in sticks.
        db.upsert_model_pricing(
            &model_id,
            &display_name,
            input_cost.trim(),
            output_cost.trim(),
            cache_read_cost.trim(),
            cache_creation_cost.trim(),
        )?;

        if let Err(e) = db.backfill_missing_usage_costs_for_model(&model_id) {
            log::warn!("模型定价更新后回填历史用量成本失败 (model_id={model_id}): {e}");
        }

        Ok(())
    })
    .await
}

/// 检查 Provider 使用限额
#[tauri::command]
pub async fn check_provider_limits(
    state: State<'_, AppState>,
    provider_id: String,
    app_type: String,
) -> Result<crate::services::usage_stats::ProviderLimitStatus, AppError> {
    run_db(state.db.clone(), move |db| {
        db.check_provider_limits(&provider_id, &app_type)
    })
    .await
}

/// 删除模型定价
#[tauri::command]
pub async fn delete_model_pricing(
    state: State<'_, AppState>,
    model_id: String,
) -> Result<(), AppError> {
    run_db(state.db.clone(), move |db| {
        // Records a tombstone so built-in seeding does not resurrect the row.
        db.delete_model_pricing(&model_id)?;

        log::info!("已删除模型定价: {model_id}");
        Ok(())
    })
    .await
}

/// 手动触发会话日志同步
#[tauri::command]
pub async fn sync_session_usage(
    state: State<'_, AppState>,
) -> Result<crate::services::session_usage::SessionSyncResult, AppError> {
    run_db(state.db.clone(), sync_all_session_usage).await
}

fn sync_all_session_usage(
    db: &Database,
) -> Result<crate::services::session_usage::SessionSyncResult, AppError> {
    // 同步 Claude 会话日志
    let mut result = crate::services::session_usage::sync_claude_session_logs(db)?;

    // 同步 Codex 使用数据
    match crate::services::session_usage_codex::sync_codex_usage(db) {
        Ok(codex_result) => {
            result.imported += codex_result.imported;
            result.skipped += codex_result.skipped;
            result.files_scanned += codex_result.files_scanned;
            result.errors.extend(codex_result.errors);
        }
        Err(e) => {
            result.errors.push(format!("Codex 同步失败: {e}"));
        }
    }

    // 同步 Gemini 使用数据
    match crate::services::session_usage_gemini::sync_gemini_usage(db) {
        Ok(gemini_result) => {
            result.imported += gemini_result.imported;
            result.skipped += gemini_result.skipped;
            result.files_scanned += gemini_result.files_scanned;
            result.errors.extend(gemini_result.errors);
        }
        Err(e) => {
            result.errors.push(format!("Gemini 同步失败: {e}"));
        }
    }

    // 同步 OpenCode 使用数据
    match crate::services::session_usage_opencode::sync_opencode_usage(db) {
        Ok(opencode_result) => {
            result.imported += opencode_result.imported;
            result.skipped += opencode_result.skipped;
            result.files_scanned += opencode_result.files_scanned;
            result.errors.extend(opencode_result.errors);
        }
        Err(e) => {
            result.errors.push(format!("OpenCode 同步失败: {e}"));
        }
    }

    Ok(result)
}

/// 获取数据来源分布
#[tauri::command]
pub async fn get_usage_data_sources(
    state: State<'_, AppState>,
) -> Result<Vec<crate::services::session_usage::DataSourceSummary>, AppError> {
    run_db(
        state.db.clone(),
        crate::services::session_usage::get_data_source_breakdown,
    )
    .await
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

#[cfg(test)]
mod tests {
    use super::run_db;
    use crate::database::Database;
    use crate::error::AppError;
    use std::sync::Arc;

    #[tokio::test]
    async fn run_db_returns_closure_value() -> Result<(), AppError> {
        let db = Arc::new(Database::memory()?);
        db.set_setting("run_db_probe", "42")?;

        let value = run_db(db.clone(), |db| db.get_setting("run_db_probe")).await?;
        assert_eq!(value.as_deref(), Some("42"));

        let err = run_db(db, |_db| -> Result<(), AppError> {
            Err(AppError::Message("closure error".to_string()))
        })
        .await
        .expect_err("closure errors are passed through");
        assert!(matches!(err, AppError::Message(ref m) if m == "closure error"));
        Ok(())
    }

    #[tokio::test]
    async fn run_db_maps_panic_to_error() -> Result<(), AppError> {
        let db = Arc::new(Database::memory()?);
        let result = run_db(db.clone(), |_db| -> Result<(), AppError> {
            panic!("boom inside run_db");
        })
        .await;
        assert!(
            matches!(result, Err(AppError::Message(_))),
            "a panicking closure must yield Err, got {result:?}"
        );

        // The database is still usable afterwards.
        let ok = run_db(db, |db| db.get_setting("missing")).await?;
        assert_eq!(ok, None);
        Ok(())
    }

    #[tokio::test]
    async fn run_db_runs_off_the_calling_thread() -> Result<(), AppError> {
        let db = Arc::new(Database::memory()?);
        let caller = std::thread::current().id();
        let worker = run_db(db, |_db| Ok(std::thread::current().id())).await?;
        assert_ne!(worker, caller, "work must run on the blocking pool");
        Ok(())
    }
}
