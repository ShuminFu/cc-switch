//! The one usage-logging path of the proxy (CCS-505).
//!
//! Every proxied request that reached an upstream — passthrough or bridged,
//! streaming or not — ends here exactly once:
//!
//! - [`UsageRecord`] is built from the request context, the parsed usage and
//!   the stream timing;
//! - [`spawn_record`] / [`record`] resolve the pricing config, feed the TTFT
//!   histogram ([`crate::proxy::metrics`]) and write the row on the blocking
//!   pool — never with a synchronous SQLite write on a tokio worker.
//! - With usage logging off the record is still priced in memory and every
//!   accounting hook runs (budgets, key budgets, TPM correction, latency,
//!   cost metric); only the row is not stored (CCS-902).
//!
//! One missing-usage policy applies to every path: a request whose response
//! carried no billable usage still gets a row, flagged `usage_missing = 1`.

use super::parser::TokenUsage;
use super::writer::UsageWrite;
use crate::proxy::handler_context::RequestContext;
use crate::proxy::kinds::PricingSource;
use crate::proxy::server::ProxyState;

/// A usage row about to be written.
#[derive(Debug, Clone)]
pub(crate) struct UsageRecord {
    pub provider_id: String,
    pub app_type: &'static str,
    /// Model the response was attributed to (upstream echo → outbound → request).
    pub model: String,
    /// Model the client asked for.
    pub request_model: String,
    /// Model actually sent upstream; the anchor of "price by request" mode.
    pub outbound_model: String,
    pub usage: TokenUsage,
    pub latency_ms: u64,
    pub first_token_ms: Option<u64>,
    pub is_streaming: bool,
    pub status_code: u16,
    pub session_id: Option<String>,
    /// Inbound API key the request was made with (CCS-711).
    pub inbound_key_id: Option<String>,
    /// Model sent upstream: the metrics label of success and error alike
    /// (CCS-1009).
    pub metrics_model: String,
    /// Budget reservations of the request, released once its cost was
    /// added to the counters (CCS-1007).
    pub reservations: Vec<std::sync::Arc<crate::proxy::routing::budget::Reservation>>,
    /// Raw prompt-size estimate of the request (CCS-1312 calibration; 0 =
    /// unknown).
    pub token_estimate: u64,
}

impl UsageRecord {
    /// Builds the record of `ctx`'s request. `model` is the attributed model
    /// (see [`attributed_model`]).
    pub fn for_request(
        ctx: &RequestContext,
        usage: TokenUsage,
        model: String,
        status_code: u16,
        is_streaming: bool,
        first_token_ms: Option<u64>,
    ) -> Self {
        Self {
            provider_id: ctx.provider.id.clone(),
            app_type: ctx.app_type_str,
            model,
            request_model: ctx.request_model.clone(),
            outbound_model: outbound_model(ctx),
            usage,
            latency_ms: ctx.latency_ms(),
            first_token_ms,
            is_streaming,
            status_code,
            session_id: Some(ctx.session_id.clone()),
            inbound_key_id: ctx.inbound_key_id.clone(),
            metrics_model: outbound_model(ctx),
            reservations: ctx.reservations.clone(),
            token_estimate: ctx.token_estimate(),
        }
    }
}

/// Model sent upstream (after routing / mapping); the request model when the
/// forwarder did not report one.
pub(crate) fn outbound_model(ctx: &RequestContext) -> String {
    ctx.outbound_model
        .clone()
        .unwrap_or_else(|| ctx.request_model.clone())
}

/// Attribution order for a response's model: model parsed with the usage →
/// response `model` field → outbound model → request model. Empty strings
/// count as missing (bridges synthesize `model: ""` for upstreams without an
/// echo).
pub(crate) fn attributed_model(
    usage_model: Option<&str>,
    response_model: Option<&str>,
    ctx: &RequestContext,
) -> String {
    usage_model
        .filter(|m| !m.is_empty())
        .or_else(|| response_model.filter(|m| !m.is_empty()))
        .map(str::to_string)
        .unwrap_or_else(|| outbound_model(ctx))
}

/// Whether usage logging is enabled in the proxy config.
pub(crate) fn logging_enabled(state: &ProxyState) -> bool {
    state
        .config
        .try_read()
        .map(|config| config.enable_logging)
        .unwrap_or(true)
}

/// Feeds the in-memory metrics (CCS-707); runs whether or not usage logging
/// is enabled.
fn observe(record: &UsageRecord) {
    crate::proxy::otel::record_usage(record);
    // CCS-1312: the reported input calibrates the local token estimate.
    if (200..300).contains(&record.status_code) && record.token_estimate > 0 {
        let u = &record.usage;
        let fresh = crate::proxy::usage::calculator::InputTokenSemantics::for_app(record.app_type)
            .billable_input(u);
        let actual =
            u64::from(fresh) + u64::from(u.cache_read_tokens) + u64::from(u.cache_creation_tokens);
        crate::proxy::token_estimate::calibration().observe(
            record.app_type,
            &record.provider_id,
            &record.request_model,
            record.token_estimate,
            actual,
        );
    }
    let metrics = crate::proxy::metrics::global();
    if let Some(ms) = record.first_token_ms {
        metrics.first_token(ms);
    }
    metrics.observe_request(&crate::proxy::metrics::RequestObservation {
        app: record.app_type,
        provider: &record.provider_id,
        model: &record.metrics_model,
        status_code: record.status_code,
        latency_ms: record.latency_ms,
        first_token_ms: record.first_token_ms,
        input_tokens: record.usage.input_tokens as u64,
        output_tokens: record.usage.output_tokens as u64,
        cache_read_tokens: record.usage.cache_read_tokens as u64,
        cache_creation_tokens: record.usage.cache_creation_tokens as u64,
        local_error: false,
    });
}

/// Records `record` in the background. With logging disabled the record is
/// still priced and accounted, just not stored (CCS-902).
pub(crate) fn spawn_record(state: &ProxyState, record: UsageRecord) {
    observe(&record);
    let state = state.clone();
    crate::proxy::trace::spawn(async move {
        write(&state, record).await;
    });
}

/// Records the usage of a non-streaming `response` (`None`: not JSON) parsed
/// with `parser`. Missing usage still yields a row (`usage_missing = 1`).
pub(crate) fn spawn_response_record(
    state: &ProxyState,
    ctx: &RequestContext,
    response: Option<&serde_json::Value>,
    parser: crate::proxy::handler_config::ResponseUsageParser,
    status_code: u16,
) {
    spawn_record(state, response_record(ctx, response, parser, status_code));
}

/// The record [`spawn_response_record`] writes.
pub(crate) fn response_record(
    ctx: &RequestContext,
    response: Option<&serde_json::Value>,
    parser: crate::proxy::handler_config::ResponseUsageParser,
    status_code: u16,
) -> UsageRecord {
    let usage = response.and_then(parser).unwrap_or_else(|| {
        log::debug!("[{}] 未能解析 usage 信息，记为 usage_missing", ctx.tag);
        TokenUsage::default()
    });
    let model = attributed_model(
        usage.model.as_deref(),
        response
            .and_then(|r| r.get("model"))
            .and_then(|m| m.as_str()),
        ctx,
    );
    UsageRecord::for_request(ctx, usage, model, status_code, false, None)
}

/// Records `record` and waits for the write (or, with logging disabled, for
/// the in-memory accounting).
pub(crate) async fn record(state: &ProxyState, record: UsageRecord) {
    observe(&record);
    write(state, record).await;
}

/// Prices the row on the writer thread and runs the accounting hooks
/// (spend counters, key budgets, TPM correction, latency, cost metric).
/// The row itself is stored only when usage logging is enabled (CCS-902).
async fn write(state: &ProxyState, record: UsageRecord) {
    let persist = logging_enabled(state);
    let UsageRecord {
        provider_id,
        app_type,
        model,
        request_model,
        outbound_model,
        usage,
        latency_ms,
        first_token_ms,
        is_streaming,
        status_code,
        session_id,
        inbound_key_id,
        metrics_model,
        reservations,
        token_estimate: _,
    } = record;

    // CCS-512: pricing config comes from the routing snapshot, the row is
    // written by the batched writer — no database call on this task.
    let snapshot = state.provider_router.snapshot().await;
    let (multiplier, pricing_model_source) = match &snapshot {
        Ok(snapshot) => snapshot.app(app_type).pricing_for(&provider_id),
        Err(e) => {
            log::warn!("[USG-003] 读取路由快照失败，按默认计价: {e}");
            (rust_decimal::Decimal::ONE, PricingSource::Response)
        }
    };
    // 「按请求计价」：按代理发出的请求计价、不信任上游回显。接管场景下发出的请求模型
    // 是映射后的出站模型而非客户端别名。
    let pricing_model = if pricing_model_source == PricingSource::Request {
        outbound_model
    } else {
        model.clone()
    };

    let request_id = usage.dedup_request_id();

    log::debug!(
        "[{app_type}] 记录请求日志: id={request_id}, provider={provider_id}, model={model}, streaming={is_streaming}, status={status_code}, latency_ms={latency_ms}, first_token_ms={first_token_ms:?}, session={}, input={}, output={}, cache_read={}, cache_creation={}",
        session_id.as_deref().unwrap_or("none"),
        usage.input_tokens,
        usage.output_tokens,
        usage.cache_read_tokens,
        usage.cache_creation_tokens
    );

    let row = UsageWrite {
        request_id,
        provider_id,
        app_type: app_type.to_string(),
        model,
        request_model,
        pricing_model,
        usage,
        multiplier,
        latency_ms,
        first_token_ms,
        status_code,
        session_id,
        is_streaming,
        inbound_key_id,
        persist,
        data_source: super::writer::DATA_SOURCE_PROXY,
    };
    // CCS-701: the stored row feeds the spend counters (budget alerts).
    let routing_on_written = snapshot
        .ok()
        .and_then(|snapshot| state.provider_router.on_usage_written(snapshot));
    // CCS-707 / CCS-711: the priced row also feeds the cost metric and the
    // inbound key's budget counters.
    // CCS-1007: the reservations are released after the actual cost was
    // added (they drop with this callback).
    let on_written: Option<super::writer::OnWritten> =
        Some(Box::new(move |log: &super::logger::RequestLog| {
            let _reservations = reservations;
            if let Some(callback) = routing_on_written {
                callback(log);
            }
            let Some(cost) = log.cost.as_ref() else {
                return;
            };
            use rust_decimal::prelude::ToPrimitive;
            let cost = cost.total_cost.to_f64().unwrap_or(0.0);
            crate::proxy::metrics::global().add_cost(
                app_type,
                &log.provider_id,
                &metrics_model,
                cost,
            );
            if let Some(key_id) = &log.inbound_key_id {
                crate::proxy::inbound_keys::add_spend(key_id, cost);
            }
        }));
    if state
        .provider_router
        .writer()
        .usage(row, on_written)
        .await
        .is_err()
    {
        log::warn!("[USG-001] 记录使用量任务失败: writer stopped");
    }
}
