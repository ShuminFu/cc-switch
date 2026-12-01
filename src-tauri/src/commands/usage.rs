//! 使用统计相关命令

use crate::error::AppError;
use crate::services::usage_stats::*;
use crate::store::AppState;
use rust_decimal::Decimal;
use std::str::FromStr;
use tauri::State;

/// 获取使用量汇总
#[tauri::command]
#[specta::specta]
pub async fn get_usage_summary(
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<UsageSummary, AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        db.get_usage_summary(
            start_date,
            end_date,
            app_type.as_deref(),
            provider_name.as_deref(),
            model.as_deref(),
        )
    })
    .await
    .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 获取按 app_type 拆分的使用量汇总
#[tauri::command]
#[specta::specta]
pub async fn get_usage_summary_by_app(
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<UsageSummaryByApp>, AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        db.get_usage_summary_by_app(
            start_date,
            end_date,
            provider_name.as_deref(),
            model.as_deref(),
        )
    })
    .await
    .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 获取每日趋势
#[tauri::command]
#[specta::specta]
pub async fn get_usage_trends(
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<DailyStats>, AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        db.get_daily_trends(
            start_date,
            end_date,
            app_type.as_deref(),
            provider_name.as_deref(),
            model.as_deref(),
        )
    })
    .await
    .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 获取 Provider 统计
#[tauri::command]
#[specta::specta]
pub async fn get_provider_stats(
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<ProviderStats>, AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        db.get_provider_stats(
            start_date,
            end_date,
            app_type.as_deref(),
            provider_name.as_deref(),
            model.as_deref(),
        )
    })
    .await
    .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 获取模型统计
#[tauri::command]
#[specta::specta]
pub async fn get_model_stats(
    state: State<'_, AppState>,
    start_date: Option<i64>,
    end_date: Option<i64>,
    app_type: Option<String>,
    provider_name: Option<String>,
    model: Option<String>,
) -> Result<Vec<ModelStats>, AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        db.get_model_stats(
            start_date,
            end_date,
            app_type.as_deref(),
            provider_name.as_deref(),
            model.as_deref(),
        )
    })
    .await
    .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 获取请求日志列表
#[tauri::command]
#[specta::specta]
pub async fn get_request_logs(
    state: State<'_, AppState>,
    filters: LogFilters,
    page: u32,
    page_size: u32,
) -> Result<PaginatedLogs, AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.get_request_logs(&filters, page, page_size))
        .await
        .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 获取单个请求详情
#[tauri::command]
#[specta::specta]
pub async fn get_request_detail(
    state: State<'_, AppState>,
    request_id: String,
) -> Result<Option<RequestLogDetail>, AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.get_request_detail(&request_id))
        .await
        .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 获取模型定价列表
#[tauri::command]
#[specta::specta]
pub async fn get_model_pricing(
    state: State<'_, AppState>,
) -> Result<Vec<ModelPricingInfo>, AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        log::info!("获取模型定价列表");
        db.ensure_model_pricing_seeded()?;

        let db = db.clone();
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
                    cache_read_cost_per_million, cache_creation_cost_per_million,
                    long_context_threshold, long_context_input_cost_per_million,
                    long_context_output_cost_per_million, cache_creation_1h_cost_per_million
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
                long_context_threshold: row.get(6)?,
                long_context_input_cost_per_million: row.get(7)?,
                long_context_output_cost_per_million: row.get(8)?,
                cache_creation_1h_cost_per_million: row.get(9)?,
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
    .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 更新模型定价
#[tauri::command]
#[specta::specta]
#[allow(clippy::too_many_arguments)]
pub async fn update_model_pricing(
    state: State<'_, AppState>,
    model_id: String,
    display_name: String,
    input_cost: String,
    output_cost: String,
    cache_read_cost: String,
    cache_creation_cost: String,
    tiers: Option<PricingTiersInput>,
) -> Result<(), AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = db.clone();
        let tiers = tiers.map(|t| t.normalized()).transpose()?;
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
            .map_err(|e| AppError::Database(format!("更新模型定价失败: {e}")))?;
            // 编辑器显式给出的分档（USE-11）；留空的项为 NULL，由下面的内置分档补齐
            if let Some(t) = &tiers {
                conn.execute(
                    "UPDATE model_pricing SET long_context_threshold = ?2,
                         long_context_input_cost_per_million = ?3,
                         long_context_output_cost_per_million = ?4,
                         cache_creation_1h_cost_per_million = ?5
                     WHERE model_id = ?1",
                    rusqlite::params![
                        model_id,
                        t.long_context_threshold,
                        t.long_context_input_cost,
                        t.long_context_output_cost,
                        t.cache_creation_1h_cost
                    ],
                )
                .map_err(|e| AppError::Database(format!("更新分档定价失败: {e}")))?;
            }
            // 整行替换会清掉分档列：按新的基础价重新派生内置分档（USE-11）
            if let Err(e) = crate::database::Database::seed_model_pricing_tiers(&conn) {
                log::warn!("重新派生模型分档定价失败 (model_id={model_id}): {e}");
            }
        }

        if let Err(e) = db.backfill_missing_usage_costs_for_model(&model_id) {
            log::warn!("模型定价更新后回填历史用量成本失败 (model_id={model_id}): {e}");
        }

        Ok(())
    })
    .await
    .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 按当前定价重算某模型的历史成本（USE-10）：`apply=false` 仅预览
#[tauri::command]
#[specta::specta]
#[allow(non_snake_case)]
pub async fn reprice_model_history(
    state: State<'_, AppState>,
    modelId: String,
    startDate: Option<i64>,
    endDate: Option<i64>,
    apply: bool,
) -> Result<crate::services::usage_stats::RepriceSummary, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        db.reprice_model_history(&modelId, startDate, endDate, apply)
    })
    .await
    .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 日汇总的时区信息（USE-22）：时区变化后提示旧日期按当时时区分桶
#[tauri::command]
#[specta::specta]
pub async fn get_rollup_timezone_info(
    state: State<'_, AppState>,
) -> Result<crate::database::RollupTimezoneInfo, AppError> {
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.rollup_timezone_info())
        .await
        .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 检查 Provider 使用限额
#[tauri::command]
#[specta::specta]
pub async fn check_provider_limits(
    state: State<'_, AppState>,
    provider_id: String,
    app_type: String,
) -> Result<crate::services::usage_stats::ProviderLimitStatus, AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.check_provider_limits(&provider_id, &app_type))
        .await
        .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 删除模型定价
#[tauri::command]
#[specta::specta]
pub async fn delete_model_pricing(
    state: State<'_, AppState>,
    model_id: String,
) -> Result<(), AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let db = db.clone();
        let conn = crate::database::lock_conn!(db.conn);

        conn.execute(
            "DELETE FROM model_pricing WHERE model_id = ?1",
            rusqlite::params![model_id],
        )
        .map_err(|e| AppError::Database(format!("删除模型定价失败: {e}")))?;

        log::info!("已删除模型定价: {model_id}");
        Ok(())
    })
    .await
    .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 手动触发会话日志同步
#[tauri::command]
#[specta::specta]
pub async fn sync_session_usage(
    state: State<'_, AppState>,
) -> Result<crate::services::session_usage::SessionSyncResult, AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // 同步 Claude 会话日志
        let mut result = crate::services::session_usage::sync_claude_session_logs(&db)?;

        // 同步 Codex 使用数据
        match crate::services::session_usage_codex::sync_codex_usage(&db) {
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
        match crate::services::session_usage_gemini::sync_gemini_usage(&db) {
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
        match crate::services::session_usage_opencode::sync_opencode_usage(&db) {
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

        // 同步 Grok Build 使用数据（FEAT-11）
        match crate::services::session_usage_grok::sync_grok_usage(&db) {
            Ok(grok_result) => {
                result.imported += grok_result.imported;
                result.skipped += grok_result.skipped;
                result.files_scanned += grok_result.files_scanned;
                result.errors.extend(grok_result.errors);
            }
            Err(e) => {
                result.errors.push(format!("Grok Build 同步失败: {e}"));
            }
        }

        Ok(result)
    })
    .await
    .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 获取数据来源分布
#[tauri::command]
#[specta::specta]
pub async fn get_usage_data_sources(
    state: State<'_, AppState>,
) -> Result<Vec<crate::services::session_usage::DataSourceSummary>, AppError> {
    // 统计查询/同步可能扫描大量数据：放到阻塞线程池，避免阻塞主线程与 UI（USE-05）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::services::session_usage::get_data_source_breakdown(&db)
    })
    .await
    .map_err(|e| AppError::Message(format!("usage task failed: {e}")))?
}

/// 模型定价信息
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelPricingInfo {
    pub model_id: String,
    pub display_name: String,
    pub input_cost_per_million: String,
    pub output_cost_per_million: String,
    pub cache_read_cost_per_million: String,
    pub cache_creation_cost_per_million: String,
    /// 长上下文分档（USE-11）：上下文超过该 token 数时使用 long_context_* 价格
    pub long_context_threshold: Option<i64>,
    pub long_context_input_cost_per_million: Option<String>,
    pub long_context_output_cost_per_million: Option<String>,
    /// 1 小时缓存写入价；为空时按 5 分钟价计算
    pub cache_creation_1h_cost_per_million: Option<String>,
}

/// 编辑器提交的分档定价（USE-11）。空字符串表示"使用内置默认"（存为 NULL）。
#[derive(Debug, Clone, Default, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PricingTiersInput {
    #[specta(optional)]
    pub long_context_threshold: Option<i64>,
    #[specta(optional)]
    pub long_context_input_cost: Option<String>,
    #[specta(optional)]
    pub long_context_output_cost: Option<String>,
    // specta 会把 `1h` 转成 `1H`，与 serde 的 camelCase 不一致；显式命名让两者一致
    #[serde(rename = "cacheCreation1hCost")]
    #[specta(optional)]
    pub cache_creation_1h_cost: Option<String>,
}

impl PricingTiersInput {
    /// 去掉空白、空串转 NULL，并校验数值（阈值为正整数，价格为非负小数）。
    pub(crate) fn normalized(self) -> Result<Self, AppError> {
        let price = |label: &str, v: Option<String>| -> Result<Option<String>, AppError> {
            let Some(v) = v.map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) else {
                return Ok(None);
            };
            match Decimal::from_str(&v) {
                Ok(d) if d >= Decimal::ZERO => Ok(Some(v)),
                _ => Err(AppError::localized(
                    "usage.invalidPrice",
                    format!("{label} 价格必须为非负数: {v}"),
                    format!("{label} price must be non-negative: {v}"),
                )),
            }
        };
        if let Some(t) = self.long_context_threshold {
            if t <= 0 {
                return Err(AppError::localized(
                    "usage.invalidThreshold",
                    format!("长上下文阈值必须为正整数: {t}"),
                    format!("Long-context threshold must be a positive integer: {t}"),
                ));
            }
        }
        Ok(Self {
            long_context_threshold: self.long_context_threshold,
            long_context_input_cost: price("long_context_input", self.long_context_input_cost)?,
            long_context_output_cost: price("long_context_output", self.long_context_output_cost)?,
            cache_creation_1h_cost: price("cache_creation_1h", self.cache_creation_1h_cost)?,
        })
    }
}

#[cfg(test)]
mod pricing_tiers_input_tests {
    use super::PricingTiersInput;

    /// 显式的 `cacheCreation1hCost` 与原先 serde camelCase 推导出的键一致，
    /// 缺省字段仍为 None（REF-02：生成的 TS 现在与线上格式一致）
    #[test]
    fn wire_keys_match_serde_camel_case() {
        let t: PricingTiersInput = serde_json::from_value(serde_json::json!({
            "longContextThreshold": 1,
            "longContextInputCost": "2",
            "longContextOutputCost": "3",
            "cacheCreation1hCost": "4"
        }))
        .unwrap();
        assert_eq!(t.long_context_threshold, Some(1));
        assert_eq!(t.long_context_input_cost.as_deref(), Some("2"));
        assert_eq!(t.long_context_output_cost.as_deref(), Some("3"));
        assert_eq!(t.cache_creation_1h_cost.as_deref(), Some("4"));

        let empty: PricingTiersInput = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(empty.long_context_threshold.is_none() && empty.cache_creation_1h_cost.is_none());
    }

    #[test]
    fn blanks_become_null_and_invalid_values_are_rejected() {
        let t = PricingTiersInput {
            long_context_threshold: Some(200_000),
            long_context_input_cost: Some(" 6 ".into()),
            long_context_output_cost: Some("".into()),
            cache_creation_1h_cost: None,
        }
        .normalized()
        .unwrap();
        assert_eq!(t.long_context_input_cost.as_deref(), Some("6"));
        assert_eq!(t.long_context_output_cost, None);

        for bad in [
            PricingTiersInput {
                long_context_threshold: Some(0),
                ..Default::default()
            },
            PricingTiersInput {
                cache_creation_1h_cost: Some("-1".into()),
                ..Default::default()
            },
            PricingTiersInput {
                long_context_input_cost: Some("abc".into()),
                ..Default::default()
            },
        ] {
            assert!(bad.normalized().is_err());
        }
    }
}
