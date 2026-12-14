//! 使用统计相关命令

use crate::error::AppError;
use crate::services::usage_stats::*;
use crate::store::AppState;
use rust_decimal::Decimal;
use std::str::FromStr;
use std::sync::Arc;
use tauri::State;

use crate::database::Database;

/// Run a usage query on the blocking pool so aggregation over the global
/// connection never stalls the IPC/main thread or an async worker (CCS-139).
async fn run_db<T, F>(state: &State<'_, AppState>, job: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce(&Database) -> Result<T, AppError> + Send + 'static,
{
    let db: Arc<Database> = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || job(&db))
        .await
        .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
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
    run_db(&state, move |db| {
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
    run_db(&state, move |db| {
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
    run_db(&state, move |db| {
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
    run_db(&state, move |db| {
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
    run_db(&state, move |db| {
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
    run_db(&state, move |db| {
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
    run_db(&state, move |db| db.get_request_detail(&request_id)).await
}

/// 获取模型定价列表
#[tauri::command]
pub async fn get_model_pricing(
    state: State<'_, AppState>,
) -> Result<Vec<ModelPricingInfo>, AppError> {
    run_db(&state, list_model_pricing).await
}

/// 读取模型定价列表。只读：内置定价只在启动/恢复时按种子修订写入一次，
/// 读取不再重新播种（否则用户删除的内置定价会立即被加回来）。
pub(crate) fn list_model_pricing(
    db: &crate::database::Database,
) -> Result<Vec<ModelPricingInfo>, AppError> {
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

    run_db(&state, move |db| {
        db.save_model_pricing(
            &model_id,
            &display_name,
            [
                &input_cost,
                &output_cost,
                &cache_read_cost,
                &cache_creation_cost,
            ],
        )
        .map(|_| ())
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
    run_db(&state, move |db| {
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
    run_db(&state, move |db| {
        db.delete_model_pricing(&model_id)?;
        log::info!("已删除模型定价: {model_id}");
        Ok(())
    })
    .await
}

/// 手动触发会话日志同步
///
/// 在阻塞线程上运行，与后台周期同步共用单飞锁：已有同步在运行时立即返回。
#[tauri::command]
pub async fn sync_session_usage(
    state: State<'_, AppState>,
) -> Result<crate::services::session_usage::SessionSyncResult, AppError> {
    let db = state.db.clone();
    let outcome =
        tauri::async_runtime::spawn_blocking(move || crate::services::session_usage::sync_all(&db))
            .await
            .map_err(|e| AppError::Message(format!("会话同步任务失败: {e}")))?;

    match outcome {
        Some(result) => result,
        None => Ok(crate::services::session_usage::SessionSyncResult {
            imported: 0,
            skipped: 0,
            files_scanned: 0,
            errors: vec!["Session usage sync is already running".to_string()],
        }),
    }
}

/// 获取数据来源分布
#[tauri::command]
pub async fn get_usage_data_sources(
    state: State<'_, AppState>,
) -> Result<Vec<crate::services::session_usage::DataSourceSummary>, AppError> {
    run_db(
        &state,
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
mod pricing_seed_tests {
    use super::*;
    use crate::database::Database;

    fn has_pricing(db: &Database, model_id: &str) -> bool {
        let conn = db.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM model_pricing WHERE model_id = ?1",
            [model_id],
            |row| row.get::<_, i64>(0),
        )
        .unwrap()
            > 0
    }

    #[test]
    #[serial_test::serial]
    fn deleted_builtin_price_stays_deleted_across_database_init() {
        let dir = tempfile::TempDir::new().unwrap();
        let original = std::env::var("CC_SWITCH_TEST_HOME").ok();
        std::env::set_var("CC_SWITCH_TEST_HOME", dir.path());

        let result = std::panic::catch_unwind(|| {
            let db = Database::init().unwrap();
            assert!(has_pricing(&db, "deepseek-v4-pro"));
            db.delete_model_pricing("deepseek-v4-pro").unwrap();
            list_model_pricing(&db).unwrap();
            assert!(!has_pricing(&db, "deepseek-v4-pro"));
            drop(db);

            let reopened = Database::init().unwrap();
            assert!(!has_pricing(&reopened, "deepseek-v4-pro"));
        });

        match original {
            Some(value) => std::env::set_var("CC_SWITCH_TEST_HOME", value),
            None => std::env::remove_var("CC_SWITCH_TEST_HOME"),
        }
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }

    #[test]
    fn listing_model_pricing_performs_no_writes() {
        let db = Database::memory().unwrap();
        let total_changes = || -> i64 {
            db.conn
                .lock()
                .unwrap()
                .query_row("SELECT total_changes()", [], |row| row.get(0))
                .unwrap()
        };
        let before = total_changes();
        let rows = list_model_pricing(&db).unwrap();
        assert!(!rows.is_empty());
        assert_eq!(total_changes(), before);
    }

    #[test]
    fn deleted_builtin_price_stays_deleted_after_list_and_reseed() {
        let db = Database::memory().unwrap();
        assert!(has_pricing(&db, "deepseek-v4-pro"));

        db.delete_model_pricing("deepseek-v4-pro").unwrap();
        list_model_pricing(&db).unwrap();
        db.ensure_model_pricing_seeded().unwrap();
        assert!(!has_pricing(&db, "deepseek-v4-pro"));

        // A newer seed revision adds built-ins that are missing but not deleted,
        // and still repairs untouched old values; the deleted ID stays absent.
        {
            let conn = db.conn.lock().unwrap();
            conn.execute("DELETE FROM model_pricing WHERE model_id = 'glm-4.7'", [])
                .unwrap();
            conn.execute(
                "UPDATE model_pricing SET input_cost_per_million = '0.28',
                     output_cost_per_million = '1.11', cache_read_cost_per_million = '0.03',
                     cache_creation_cost_per_million = '0'
                 WHERE model_id = 'glm-4.6'",
                [],
            )
            .unwrap();
            // Same revision: nothing happens.
            Database::ensure_model_pricing_seeded_on_conn(
                &conn,
                crate::database::MODEL_PRICING_SEED_REVISION,
            )
            .unwrap();
        }
        assert!(!has_pricing(&db, "glm-4.7"));
        {
            let conn = db.conn.lock().unwrap();
            Database::ensure_model_pricing_seeded_on_conn(
                &conn,
                crate::database::MODEL_PRICING_SEED_REVISION + 1,
            )
            .unwrap();
            let glm_46: String = conn
                .query_row(
                    "SELECT input_cost_per_million FROM model_pricing WHERE model_id = 'glm-4.6'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(glm_46, "0.6", "untouched old value is repaired");
        }
        assert!(has_pricing(&db, "glm-4.7"), "new built-in is added");
        assert!(
            !has_pricing(&db, "deepseek-v4-pro"),
            "deleted built-in stays deleted"
        );

        // Re-adding the price by hand lifts the tombstone.
        db.save_model_pricing("deepseek-v4-pro", "DeepSeek V4 Pro", ["1", "2", "0", "0"])
            .unwrap();
        assert!(has_pricing(&db, "deepseek-v4-pro"));
    }
}
