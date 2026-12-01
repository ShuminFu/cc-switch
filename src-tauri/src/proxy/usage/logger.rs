//! Usage Logger - 记录 API 请求使用情况

use super::calculator::{CostBreakdown, CostCalculator, ModelPricing};
use super::parser::TokenUsage;
use crate::database::Database;
use crate::error::AppError;
use crate::proxy::kinds::PricingSource;
use crate::services::sql_helpers::{INPUT_TOKEN_SEMANTICS_FRESH, INPUT_TOKEN_SEMANTICS_TOTAL};
use crate::services::usage_stats::{find_model_pricing_row, is_placeholder_pricing_model};
use rust_decimal::Decimal;
use std::str::FromStr;

/// 请求日志
#[derive(Debug, Clone)]
pub struct RequestLog {
    pub request_id: String,
    pub provider_id: String,
    pub app_type: String,
    pub model: String,
    pub request_model: String,
    /// 写入时实际用于计价的模型名（pricing_model_source 解析后的结果）。
    /// 落库供回填使用：缺价行补价后必须按写入时的基准重算，而不是
    /// 用 model/request_model 猜——路由接管下三者可能各不相同。
    /// 错误行（未计价）为空字符串。
    pub pricing_model: String,
    pub usage: TokenUsage,
    pub cost: Option<CostBreakdown>,
    pub latency_ms: u64,
    pub first_token_ms: Option<u64>,
    pub status_code: u16,
    pub error_message: Option<String>,
    pub session_id: Option<String>,
    /// 供应商类型 (claude, claude_auth, codex, gemini, gemini_cli, openrouter)
    pub provider_type: Option<String>,
    /// 是否为流式请求
    pub is_streaming: bool,
    /// 成本倍数
    pub cost_multiplier: String,
    /// Inbound API key of the request (CCS-711), bound explicitly on every
    /// write path (CCS-1212).
    pub inbound_key_id: Option<String>,
}

/// 使用量记录器
pub struct UsageLogger<'a> {
    db: &'a Database,
}

impl<'a> UsageLogger<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }

    /// 记录成功的请求
    pub fn log_request(&self, log: &RequestLog) -> Result<(), AppError> {
        {
            let conn = crate::database::lock_conn!(self.db.conn);
            insert_request_log(&conn, log)?;
        }

        // 通知前端使用统计有更新（200ms 防抖合并，不阻塞写入路径）
        crate::usage_events::notify_log_recorded();

        Ok(())
    }
}

/// Inserts one `proxy_request_logs` row (the trace id is the current one).
/// Shared by [`UsageLogger::log_request`] and the batched writer (CCS-512).
pub(crate) fn insert_request_log(
    conn: &rusqlite::Connection,
    log: &RequestLog,
) -> Result<(), AppError> {
    insert_request_log_from(conn, log, super::writer::DATA_SOURCE_PROXY)
}

/// [`insert_request_log`] with the row's `data_source` (CCS-1010: shadow
/// mirrors are stored as `shadow`).
pub(crate) fn insert_request_log_from(
    conn: &rusqlite::Connection,
    log: &RequestLog,
    data_source: &str,
) -> Result<(), AppError> {
    {
        let (input_cost, output_cost, cache_read_cost, cache_creation_cost, total_cost) =
            if let Some(cost) = &log.cost {
                (
                    cost.input_cost.to_string(),
                    cost.output_cost.to_string(),
                    cost.cache_read_cost.to_string(),
                    cost.cache_creation_cost.to_string(),
                    cost.total_cost.to_string(),
                )
            } else {
                (
                    "0".to_string(),
                    "0".to_string(),
                    "0".to_string(),
                    "0".to_string(),
                    "0".to_string(),
                )
            };

        let created_at = chrono::Utc::now().timestamp();
        let input_token_semantics = if super::calculator::is_cache_inclusive_app(&log.app_type) {
            INPUT_TOKEN_SEMANTICS_TOTAL
        } else {
            INPUT_TOKEN_SEMANTICS_FRESH
        };

        // CCS-505: a successful request whose response carried no billable usage
        // still gets a row; the flag tells it apart from a real zero-token answer.
        let usage_missing = log.error_message.is_none() && !log.usage.has_billable_tokens();

        conn.execute(
            "INSERT OR REPLACE INTO proxy_request_logs (
                request_id, provider_id, app_type, model, request_model, pricing_model,
                input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens,
                input_token_semantics,
                input_cost_usd, output_cost_usd, cache_read_cost_usd, cache_creation_cost_usd, total_cost_usd,
                latency_ms, first_token_ms, status_code, error_message, session_id,
                provider_type, is_streaming, cost_multiplier, created_at, trace_id, usage_missing,
                inbound_key_id, data_source, cache_creation_1h_tokens
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30)",
            rusqlite::params![
                log.request_id,
                log.provider_id,
                log.app_type,
                log.model,
                log.request_model,
                log.pricing_model,
                log.usage.input_tokens,
                log.usage.output_tokens,
                log.usage.cache_read_tokens,
                log.usage.cache_creation_tokens,
                input_token_semantics,
                input_cost,
                output_cost,
                cache_read_cost,
                cache_creation_cost,
                total_cost,
                log.latency_ms as i64,
                log.first_token_ms.map(|v| v as i64),
                log.status_code as i64,
                log.error_message,
                log.session_id,
                log.provider_type,
                log.is_streaming as i64,
                log.cost_multiplier,
                created_at,
                crate::proxy::trace::current(),
                usage_missing as i64,
                log.inbound_key_id,
                data_source,
                // CCS-1004: the 1-hour share of the cache writes.
                log.usage
                    .cache_creation_1h_tokens
                    .min(log.usage.cache_creation_tokens),
            ],
        )
        .map_err(|e| AppError::Database(format!("记录请求日志失败: {e}")))?;
    }
    Ok(())
}

impl<'a> UsageLogger<'a> {
    /// 记录失败的请求
    ///
    /// 用于记录无法从上游获取 usage 信息的失败请求
    #[allow(dead_code, clippy::too_many_arguments)]
    pub fn log_error(
        &self,
        request_id: String,
        provider_id: String,
        app_type: String,
        model: String,
        status_code: u16,
        error_message: String,
        latency_ms: u64,
    ) -> Result<(), AppError> {
        let request_model = model.clone();
        let log = RequestLog {
            request_id,
            provider_id,
            app_type,
            model,
            request_model,
            // 错误行未经过计价，留空（回填的 has_usage 闸门也不会碰全 0 行）
            pricing_model: String::new(),
            usage: TokenUsage::default(),
            cost: None,
            latency_ms,
            first_token_ms: None,
            status_code,
            error_message: Some(error_message),
            session_id: None,
            provider_type: None,
            is_streaming: false,
            cost_multiplier: "1.0".to_string(),
            inbound_key_id: None,
        };

        self.log_request(&log)
    }

    /// 记录失败的请求（带更多上下文信息）
    ///
    /// 相比 log_error，这个方法接受更多参数以提供完整的请求上下文
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn log_error_with_context(
        &self,
        request_id: String,
        provider_id: String,
        app_type: String,
        model: String,
        status_code: u16,
        error_message: String,
        latency_ms: u64,
        is_streaming: bool,
        session_id: Option<String>,
        provider_type: Option<String>,
    ) -> Result<(), AppError> {
        let request_model = model.clone();
        let log = RequestLog {
            request_id,
            provider_id,
            app_type,
            model,
            request_model,
            // 错误行未经过计价，留空（回填的 has_usage 闸门也不会碰全 0 行）
            pricing_model: String::new(),
            usage: TokenUsage::default(),
            cost: None,
            latency_ms,
            first_token_ms: None,
            status_code,
            error_message: Some(error_message),
            session_id,
            provider_type,
            is_streaming,
            cost_multiplier: "1.0".to_string(),
            inbound_key_id: None,
        };

        self.log_request(&log)
    }

    /// 获取模型定价（命中缓存时不查库，CCS-511）
    pub fn get_model_pricing(&self, model_id: &str) -> Result<Option<ModelPricing>, AppError> {
        let cache = &self.db.pricing_cache;
        if let Some(cached) = cache.model(model_id) {
            return Ok(cached);
        }
        let generation = cache.generation();
        cache.note_db_load();
        let row = {
            let conn = crate::database::lock_conn!(self.db.conn);
            find_model_pricing_row(&conn, model_id)?
        };
        let pricing = match row {
            Some((input, output, cache_read, cache_creation)) => Some(
                ModelPricing::from_strings(&input, &output, &cache_read, &cache_creation)
                    .map_err(|e| AppError::Database(format!("解析定价数据失败: {e}")))?,
            ),
            None => None,
        };
        cache.store_model(generation, model_id, pricing.clone());
        Ok(pricing)
    }

    /// 获取有效的倍率与计费模式来源（字符串形式，见 [`Self::resolve_pricing`]）
    #[cfg(test)]
    pub async fn resolve_pricing_config(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> (Decimal, String) {
        let (multiplier, source) = self.resolve_pricing(provider_id, app_type).await;
        (multiplier, source.as_str().to_string())
    }

    /// 获取有效的倍率与计费模式来源（供应商优先，未配置则回退全局默认）
    ///
    /// 结果按 `(provider_id, app_type)` 缓存；`providers` / `proxy_config` 的任何写入
    /// 都会让缓存失效（CCS-511）。
    #[allow(dead_code)]
    pub async fn resolve_pricing(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> (Decimal, PricingSource) {
        let cache = &self.db.pricing_cache;
        if let Some(config) = cache.config(provider_id, app_type) {
            return config;
        }
        let generation = cache.generation();
        cache.note_db_load();
        let config = self.resolve_pricing_uncached(provider_id, app_type).await;
        cache.store_config(generation, provider_id, app_type, config);
        config
    }

    async fn resolve_pricing_uncached(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> (Decimal, PricingSource) {
        // Claude Desktop 网关没有独立的全局计费配置（proxy_config 的 CHECK 仅
        // 允许 claude/codex/gemini，前端也只暴露三项），全局默认继承 claude；
        // 供应商级 meta 覆盖仍按 claude-desktop 查找（providers 表按该 app_type 存）。
        let default_app_type = if app_type == "claude-desktop" {
            "claude"
        } else {
            app_type
        };
        let default_multiplier_raw =
            match self.db.get_default_cost_multiplier(default_app_type).await {
                Ok(value) => value,
                Err(e) => {
                    log::warn!("[USG-003] 获取默认倍率失败 (app_type={app_type}): {e}");
                    "1".to_string()
                }
            };
        let default_multiplier = match Decimal::from_str(&default_multiplier_raw) {
            Ok(value) => value,
            Err(e) => {
                log::warn!(
                    "[USG-003] 默认倍率解析失败 (app_type={app_type}): {default_multiplier_raw} - {e}"
                );
                Decimal::from(1)
            }
        };

        let default_pricing_source_raw =
            match self.db.get_pricing_model_source(default_app_type).await {
                Ok(value) => value,
                Err(e) => {
                    log::warn!("[USG-003] 获取默认计费模式失败 (app_type={app_type}): {e}");
                    PricingSource::Response.as_str().to_string()
                }
            };
        let default_pricing_source = PricingSource::parse(&default_pricing_source_raw)
            .unwrap_or_else(|| {
                log::warn!(
                    "[USG-003] 默认计费模式无效 (app_type={app_type}): {default_pricing_source_raw}"
                );
                PricingSource::Response
            });

        let provider = self
            .db
            .get_provider_by_id(provider_id, app_type)
            .ok()
            .flatten();

        let (provider_multiplier, provider_pricing_source) = provider
            .as_ref()
            .and_then(|p| p.meta.as_ref())
            .map(|meta| {
                (
                    meta.cost_multiplier.as_deref(),
                    meta.pricing_model_source.as_deref(),
                )
            })
            .unwrap_or((None, None));

        let cost_multiplier = match provider_multiplier {
            Some(value) => match Decimal::from_str(value) {
                Ok(parsed) => parsed,
                Err(e) => {
                    log::warn!(
                        "[USG-003] 供应商倍率解析失败 (provider_id={provider_id}): {value} - {e}"
                    );
                    default_multiplier
                }
            },
            None => default_multiplier,
        };

        let pricing_model_source = match provider_pricing_source {
            Some(value) => PricingSource::parse(value).unwrap_or_else(|| {
                log::warn!("[USG-003] 供应商计费模式无效 (provider_id={provider_id}): {value}");
                default_pricing_source
            }),
            None => default_pricing_source,
        };

        (cost_multiplier, pricing_model_source)
    }

    /// 计算并记录请求
    #[allow(clippy::too_many_arguments, dead_code)]
    pub fn log_with_calculation(
        &self,
        request_id: String,
        provider_id: String,
        app_type: String,
        model: String,
        request_model: String,
        pricing_model: String,
        usage: TokenUsage,
        cost_multiplier: Decimal,
        latency_ms: u64,
        first_token_ms: Option<u64>,
        status_code: u16,
        session_id: Option<String>,
        provider_type: Option<String>,
        is_streaming: bool,
    ) -> Result<(), AppError> {
        let log = self.calculated_log(
            request_id,
            provider_id,
            app_type,
            model,
            request_model,
            pricing_model,
            usage,
            cost_multiplier,
            latency_ms,
            first_token_ms,
            status_code,
            session_id,
            provider_type,
            is_streaming,
        )?;
        self.log_request(&log)
    }

    /// The row [`Self::log_with_calculation`] writes: priced with the model
    /// pricing table, not yet inserted.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn calculated_log(
        &self,
        request_id: String,
        provider_id: String,
        app_type: String,
        model: String,
        request_model: String,
        pricing_model: String,
        usage: TokenUsage,
        cost_multiplier: Decimal,
        latency_ms: u64,
        first_token_ms: Option<u64>,
        status_code: u16,
        session_id: Option<String>,
        provider_type: Option<String>,
        is_streaming: bool,
    ) -> Result<RequestLog, AppError> {
        let pricing = self.get_model_pricing(&pricing_model)?;

        let has_usage = usage.input_tokens > 0
            || usage.output_tokens > 0
            || usage.cache_read_tokens > 0
            || usage.cache_creation_tokens > 0;

        if pricing.is_none() && has_usage && !is_placeholder_pricing_model(&pricing_model) {
            log::warn!("[USG-002] 模型定价未找到，成本将记录为 0: {pricing_model}");
        }

        let cost = CostCalculator::try_calculate_for_app(
            &app_type,
            &usage,
            pricing.as_ref(),
            cost_multiplier,
        );

        Ok(RequestLog {
            request_id,
            provider_id,
            app_type,
            model,
            request_model,
            pricing_model,
            usage,
            cost,
            latency_ms,
            first_token_ms,
            status_code,
            error_message: None,
            session_id,
            provider_type,
            is_streaming,
            cost_multiplier: cost_multiplier.to_string(),
            inbound_key_id: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CCS-506: gateways that return an empty or malformed id must not
    /// overwrite earlier rows through `INSERT OR REPLACE`.
    #[tokio::test]
    async fn responses_with_empty_or_malformed_ids_produce_separate_rows() -> Result<(), AppError> {
        let db = Database::memory()?;
        let logger = UsageLogger::new(&db);
        let response = |id: &str| {
            serde_json::json!({
                "id": id,
                "model": "test-model",
                "usage": {"input_tokens": 10, "output_tokens": 5}
            })
        };
        let log = |usage: TokenUsage| {
            logger.log_with_calculation(
                usage.dedup_request_id(),
                "provider-1".to_string(),
                "claude".to_string(),
                "test-model".to_string(),
                "test-model".to_string(),
                "test-model".to_string(),
                usage,
                Decimal::from(1),
                100,
                None,
                200,
                None,
                None,
                false,
            )
        };
        let count = || -> i64 {
            let conn = db.conn.lock().unwrap();
            conn.query_row("SELECT COUNT(*) FROM proxy_request_logs", [], |r| r.get(0))
                .unwrap()
        };

        // Two responses with `id: ""` → two rows (outside a request scope).
        for _ in 0..2 {
            log(TokenUsage::from_claude_response(&response("")).unwrap())?;
        }
        assert_eq!(count(), 2);

        // Same, inside one trace scope (e.g. a client re-sending a trace id).
        crate::proxy::trace::scope("constanttrace".to_string(), async {
            for id in ["", "same-constant-id"] {
                for _ in 0..2 {
                    log(TokenUsage::from_claude_response(&response(id)).unwrap()).unwrap();
                }
            }
        })
        .await;
        assert_eq!(count(), 6);

        // A well-formed id still deduplicates (shared with session logs).
        for _ in 0..2 {
            log(TokenUsage::from_claude_response(&response("msg_01AbCdEf")).unwrap())?;
        }
        assert_eq!(count(), 7);
        let conn = crate::database::lock_conn!(db.conn);
        let traced: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM proxy_request_logs WHERE request_id LIKE 'trace:constanttrace:%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(traced, 4, "malformed ids fall back to the trace id");
        Ok(())
    }

    #[test]
    fn upstream_id_shapes() {
        use crate::proxy::usage::parser::is_well_formed_upstream_id as ok;
        assert!(ok("msg_01XFDUDYJgAACzvnptvVoYEL"));
        assert!(ok("chatcmpl-abc123"));
        assert!(ok("resp_67ccd2bed1ec8190"));
        assert!(!ok(""));
        assert!(!ok("msg_"));
        assert!(!ok("constant"));
        assert!(!ok("msg_has space"));
        assert!(!ok("gen-12345"));
    }

    #[test]
    fn test_log_request() -> Result<(), AppError> {
        let db = Database::memory()?;

        // 插入测试定价
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('test-model', 'Test Model', '3.0', '15.0')",
                [],
            )
            .unwrap();
        }

        let logger = UsageLogger::new(&db);

        let usage = TokenUsage {
            input_tokens: 1000,
            output_tokens: 500,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            model: None,
            cache_creation_1h_tokens: 0,
            message_id: None,
        };

        logger.log_with_calculation(
            "req-123".to_string(),
            "provider-1".to_string(),
            "claude".to_string(),
            "test-model".to_string(),
            "req-model".to_string(),
            "test-model".to_string(),
            usage,
            Decimal::from(1),
            100,
            None,
            200,
            None,
            Some("claude".to_string()),
            false,
        )?;

        // 验证记录已插入
        let conn = crate::database::lock_conn!(db.conn);
        let (count, request_model): (i64, String) = conn
            .query_row(
                "SELECT COUNT(*), request_model FROM proxy_request_logs WHERE request_id = 'req-123'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(request_model, "req-model");
        Ok(())
    }

    #[test]
    fn test_log_error() -> Result<(), AppError> {
        let db = Database::memory()?;
        let logger = UsageLogger::new(&db);

        logger.log_error(
            "req-error".to_string(),
            "provider-1".to_string(),
            "claude".to_string(),
            "unknown-model".to_string(),
            500,
            "Internal Server Error".to_string(),
            50,
        )?;

        // 验证错误记录已插入
        let conn = crate::database::lock_conn!(db.conn);
        let (status, error): (i64, Option<String>) = conn
            .query_row(
                "SELECT status_code, error_message FROM proxy_request_logs WHERE request_id = 'req-error'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(status, 500);
        assert_eq!(error, Some("Internal Server Error".to_string()));
        Ok(())
    }

    #[test]
    fn grokbuild_logs_total_input_token_semantics() -> Result<(), AppError> {
        let db = Database::memory()?;
        let logger = UsageLogger::new(&db);
        let log = RequestLog {
            request_id: "grok-semantics".to_string(),
            provider_id: "grok-provider".to_string(),
            app_type: "grokbuild".to_string(),
            model: "grok-4.5".to_string(),
            request_model: "grok-4.5".to_string(),
            pricing_model: String::new(),
            usage: TokenUsage::default(),
            cost: None,
            latency_ms: 1,
            first_token_ms: None,
            status_code: 200,
            error_message: None,
            session_id: None,
            provider_type: Some("grokbuild".to_string()),
            is_streaming: false,
            cost_multiplier: "1".to_string(),
            inbound_key_id: None,
        };

        logger.log_request(&log)?;

        let conn = crate::database::lock_conn!(db.conn);
        let semantics: i64 = conn.query_row(
            "SELECT input_token_semantics FROM proxy_request_logs WHERE request_id = 'grok-semantics'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(semantics, INPUT_TOKEN_SEMANTICS_TOTAL);
        Ok(())
    }

    /// CCS-1212: the inbound key id is a field of the row, so a direct
    /// `insert_request_log` call (backfill, replay) keeps its attribution.
    #[test]
    fn direct_insert_keeps_the_inbound_key() -> Result<(), AppError> {
        let db = Database::memory()?;
        let log = RequestLog {
            request_id: "direct-key".to_string(),
            provider_id: "p".to_string(),
            app_type: "claude".to_string(),
            model: "m".to_string(),
            request_model: "m".to_string(),
            pricing_model: String::new(),
            usage: TokenUsage::default(),
            cost: None,
            latency_ms: 1,
            first_token_ms: None,
            status_code: 200,
            error_message: None,
            session_id: None,
            provider_type: None,
            is_streaming: false,
            cost_multiplier: "1".to_string(),
            inbound_key_id: Some("key-direct".to_string()),
        };
        let conn = crate::database::lock_conn!(db.conn);
        insert_request_log(&conn, &log)?;
        let key: Option<String> = conn.query_row(
            "SELECT inbound_key_id FROM proxy_request_logs WHERE request_id = 'direct-key'",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(key.as_deref(), Some("key-direct"));
        Ok(())
    }

    /// CCS-511: on a warm cache, resolving pricing for a request does not
    /// touch the database; pricing and provider edits invalidate it.
    #[tokio::test]
    async fn warm_pricing_cache_needs_no_queries() -> Result<(), AppError> {
        let db = Database::memory()?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('cache-probe-model', 'Cache Probe', '1', '0')",
                [],
            )?;
        }
        let logger = UsageLogger::new(&db);
        let mut request = 0;
        let mut log_and_read_cost = |multiplier: Decimal| -> Result<Decimal, AppError> {
            request += 1;
            let request_id = format!("cache-probe-{request}");
            logger.log_with_calculation(
                request_id.clone(),
                "cache-provider".to_string(),
                "claude".to_string(),
                "cache-probe-model".to_string(),
                "cache-probe-model".to_string(),
                "cache-probe-model".to_string(),
                TokenUsage {
                    input_tokens: 1_000_000,
                    ..Default::default()
                },
                multiplier,
                1,
                None,
                200,
                None,
                None,
                false,
            )?;
            let conn = crate::database::lock_conn!(db.conn);
            let cost: String = conn.query_row(
                "SELECT total_cost_usd FROM proxy_request_logs WHERE request_id = ?1",
                [request_id],
                |row| row.get(0),
            )?;
            Ok(Decimal::from_str(&cost).unwrap())
        };

        // Cold: one config load + one pricing load.
        let (multiplier, _) = logger
            .resolve_pricing_config("cache-provider", "claude")
            .await;
        assert_eq!(log_and_read_cost(multiplier)?, Decimal::from(1));
        let warm_loads = db.pricing_cache.db_loads();
        assert_eq!(warm_loads, 2);

        for _ in 0..100 {
            let (multiplier, source) = logger
                .resolve_pricing_config("cache-provider", "claude")
                .await;
            assert_eq!(source, crate::database::PRICING_SOURCE_RESPONSE);
            assert_eq!(log_and_read_cost(multiplier)?, Decimal::from(1));
        }
        assert_eq!(
            db.pricing_cache.db_loads(),
            warm_loads,
            "warm requests must not query pricing"
        );

        // A pricing update is visible on the next request.
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "UPDATE model_pricing SET input_cost_per_million = '2' WHERE model_id = 'cache-probe-model'",
                [],
            )?;
        }
        let (multiplier, _) = logger
            .resolve_pricing_config("cache-provider", "claude")
            .await;
        assert_eq!(log_and_read_cost(multiplier)?, Decimal::from(2));

        // So is a provider edit (cost multiplier in provider meta).
        let mut provider = crate::provider::Provider::with_id(
            "cache-provider".to_string(),
            "Cache Provider".to_string(),
            serde_json::json!({}),
            None,
        );
        provider.meta = Some(crate::provider::ProviderMeta {
            cost_multiplier: Some("3".to_string()),
            ..Default::default()
        });
        db.save_provider("claude", &provider)?;
        let (multiplier, _) = logger
            .resolve_pricing_config("cache-provider", "claude")
            .await;
        assert_eq!(multiplier, Decimal::from(3));
        assert_eq!(log_and_read_cost(multiplier)?, Decimal::from(6));
        Ok(())
    }
}
