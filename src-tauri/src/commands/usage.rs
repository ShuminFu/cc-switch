//! 使用统计相关命令
//!
//! 所有命令都是 async 并通过 [`run_db`] 在阻塞线程池上访问数据库：Tauri 2
//! 在主线程（UI 事件循环）上执行同步命令，而聚合查询与会话日志全量重扫
//! 耗时较长，还要等待与代理写入共享的连接锁，放在主线程会冻结窗口。

use crate::database::Database;
use crate::error::AppError;
use crate::services::session_usage::{DataSourceSummary, SessionSyncResult};
use crate::services::usage_stats::*;
use crate::store::AppState;
use rust_decimal::Decimal;
use std::str::FromStr;
use std::sync::Arc;
use tauri::State;

/// 在阻塞线程池上执行数据库工作并等待结果。
async fn run_db<T, F>(db: Arc<Database>, f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce(&Database) -> Result<T, AppError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || f(&db))
        .await
        .map_err(|e| AppError::Message(format!("后台任务失败: {e}")))?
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

/// 获取模型定价列表
#[tauri::command]
pub async fn get_model_pricing(
    state: State<'_, AppState>,
) -> Result<Vec<ModelPricingInfo>, AppError> {
    run_db(state.db.clone(), |db| {
        log::info!("获取模型定价列表");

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
    .await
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
        let display_name = display_name.trim().to_string();
        if model_id.trim().is_empty() {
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

        // 传原样 ID（不 trim）：编辑早期未 trim 保存的定价行时，DAO 要按原样 ID
        // 删除旧行，否则旧行会作为重复项一直留着。DAO 自己负责 trim 和归一化。
        let stored_id = db.upsert_model_pricing(
            &model_id,
            &display_name,
            input_cost.trim(),
            output_cost.trim(),
            cache_read_cost.trim(),
            cache_creation_cost.trim(),
        )?;
        if stored_id != model_id.trim() {
            log::info!("模型定价 ID 已归一化保存: {model_id} -> {stored_id}");
        }

        if let Err(e) = db.backfill_missing_usage_costs_for_model(&stored_id) {
            log::warn!("模型定价更新后回填历史用量成本失败 (model_id={stored_id}): {e}");
        }

        Ok(())
    })
    .await
}

/// 列出用过却查不到定价的模型（成本按 0 记录）
#[tauri::command]
pub async fn get_unpriced_models(
    state: State<'_, AppState>,
) -> Result<Vec<UnpricedModel>, AppError> {
    run_db(state.db.clone(), |db| db.get_unpriced_models()).await
}

/// 获取单个会话（Claude Code / Codex / Gemini CLI）的用量与估算成本
#[tauri::command]
pub async fn get_session_usage(
    state: State<'_, AppState>,
    app_type: String,
    session_id: String,
) -> Result<Option<SessionUsageSummary>, AppError> {
    run_db(state.db.clone(), move |db| {
        db.get_session_usage(&app_type, &session_id)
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
        if model_id.trim().is_empty() {
            return Err(AppError::localized(
                "usage.modelIdRequired",
                "模型 ID 不能为空",
                "Model ID is required",
            ));
        }

        db.delete_model_pricing(&model_id)?;

        log::info!("已删除模型定价: {model_id}");
        Ok(())
    })
    .await
}

/// 手动触发会话日志同步
#[tauri::command]
pub async fn sync_session_usage(state: State<'_, AppState>) -> Result<SessionSyncResult, AppError> {
    run_db(
        state.db.clone(),
        crate::services::session_usage::sync_all_session_sources,
    )
    .await
}

/// 获取数据来源分布
#[tauri::command]
pub async fn get_usage_data_sources(
    state: State<'_, AppState>,
) -> Result<Vec<DataSourceSummary>, AppError> {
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
    use super::*;
    use crate::database::lock_conn;

    #[test]
    fn run_db_passes_through_ok_and_err() -> Result<(), AppError> {
        let db = Arc::new(Database::memory()?);

        let value = tauri::async_runtime::block_on(run_db(db.clone(), |db| {
            let conn = lock_conn!(db.conn);
            Ok(conn.query_row("SELECT 41 + 1", [], |row| row.get::<_, i64>(0))?)
        }))?;
        assert_eq!(value, 42);

        let err = tauri::async_runtime::block_on(run_db(db, |_| {
            Err::<(), _>(AppError::Message("boom".to_string()))
        }))
        .unwrap_err();
        assert!(matches!(err, AppError::Message(ref msg) if msg == "boom"));

        Ok(())
    }
}
