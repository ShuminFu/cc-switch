//! 响应处理器模块
//!
//! 统一处理流式和非流式 API 响应

use super::{
    content_encoding::{decompress_body_with_limit, get_content_encoding, DecodeError},
    forwarder::ActiveConnectionGuard,
    handler_config::{StreamUsageEventFilter, UsageParserConfig},
    handler_context::{RequestContext, StreamingTimeoutConfig},
    hyper_client::ProxyResponse,
    provider_router::ProviderRouter,
    server::ProxyState,
    sse::{strip_sse_field, take_sse_block},
    types::AppProxyConfig,
    usage::{logger::UsageLogger, parser::TokenUsage},
    ProxyError,
};
use crate::database::PRICING_SOURCE_REQUEST;
use axum::http::{header::HeaderMap, HeaderName};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures::stream::{Stream, StreamExt};
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
    },
    time::{Duration, Instant},
};

// ============================================================================
// 响应头处理
// ============================================================================

/// RFC 2616 / RFC 7230 中定义的不应被代理继续转发的响应头。
const HOP_BY_HOP_RESPONSE_HEADERS: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "trailer",
    "trailers",
    "transfer-encoding",
    "upgrade",
];

/// 移除响应侧 hop-by-hop 头，以及 `Connection` 中点名的扩展头。
pub(crate) fn strip_hop_by_hop_response_headers(headers: &mut HeaderMap) {
    let connection_listed_headers: Vec<HeaderName> = headers
        .get_all(axum::http::header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .filter_map(|name| HeaderName::from_bytes(name.as_bytes()).ok())
        .collect();

    for name in HOP_BY_HOP_RESPONSE_HEADERS {
        headers.remove(*name);
    }

    for name in connection_listed_headers {
        headers.remove(name);
    }
}

/// 移除在重建响应体后会失真的实体头。
pub(crate) fn strip_entity_headers_for_rebuilt_body(headers: &mut HeaderMap) {
    headers.remove(axum::http::header::CONTENT_ENCODING);
    headers.remove(axum::http::header::CONTENT_LENGTH);
    headers.remove(axum::http::header::TRANSFER_ENCODING);
}

/// 非流式上游响应体解压后的大小上限：压缩炸弹（几 KB 的 gzip/zstd 膨胀成数 GB）
/// 不能在内存里无界展开。
pub(crate) const MAX_UPSTREAM_DECODED_BYTES: usize = 256 * 1024 * 1024;

/// 非流式响应体的整包读取超时（传给 [`read_decoded_body`]）。
///
/// 仅在故障转移开启且配置值非零时生效；否则返回 `Duration::ZERO`（不限时）。
pub(crate) fn non_streaming_body_timeout(cfg: &AppProxyConfig) -> Duration {
    if cfg.auto_failover_enabled && cfg.non_streaming_timeout > 0 {
        Duration::from_secs(cfg.non_streaming_timeout as u64)
    } else {
        Duration::ZERO
    }
}

/// 读取响应体并在需要时解压，确保 headers 与返回 body 一致。
///
/// `body_timeout`: 整包超时。当非零时用 `tokio::time::timeout` 包住 `.bytes()` 调用，
/// 防止上游发完响应头后卡住 body 导致请求永远挂住。
/// 传入 `Duration::ZERO` 表示不启用超时（故障转移关闭时）。
pub(crate) async fn read_decoded_body(
    response: ProxyResponse,
    tag: &str,
    body_timeout: Duration,
) -> Result<(HeaderMap, http::StatusCode, Bytes), ProxyError> {
    let mut headers = response.headers().clone();
    let status = response.status();
    let raw_bytes = if body_timeout.is_zero() {
        response.bytes().await?
    } else {
        tokio::time::timeout(body_timeout, response.bytes())
            .await
            .map_err(|_| {
                ProxyError::Timeout(format!(
                    "响应体读取超时: {}s（上游发完响应头后 body 未到达）",
                    body_timeout.as_secs()
                ))
            })??
    };

    log::debug!(
        "[{tag}] 已接收上游响应体: status={}, bytes={}, headers={}",
        status.as_u16(),
        raw_bytes.len(),
        format_headers(&headers)
    );

    let body_bytes =
        decode_response_body(&mut headers, raw_bytes, tag, MAX_UPSTREAM_DECODED_BYTES)?;
    Ok((headers, status, body_bytes))
}

/// 按 content-encoding 解压非流式响应体（解压结果不得超过 `max_decoded` 字节），
/// 解压成功时剥掉已失真的实体头。
fn decode_response_body(
    headers: &mut HeaderMap,
    raw_bytes: Bytes,
    tag: &str,
    max_decoded: usize,
) -> Result<Bytes, ProxyError> {
    let Some(encoding) = get_content_encoding(headers) else {
        return Ok(raw_bytes);
    };

    log::debug!("[{tag}] 解压非流式响应: content-encoding={encoding}");
    match decompress_body_with_limit(&encoding, &raw_bytes, max_decoded) {
        Ok(Some(decompressed)) => {
            strip_entity_headers_for_rebuilt_body(headers);
            Ok(Bytes::from(decompressed))
        }
        // 不支持的编码：原样透传且保留 content-encoding 头，
        // 让下游诊断/客户端知道这仍是压缩字节
        Ok(None) => Ok(raw_bytes),
        Err(DecodeError::TooLarge) => {
            log::warn!(
                "[{tag}] 上游响应解压后超过 {max_decoded} 字节 ({encoding}, 压缩体 {} 字节)，拒绝展开",
                raw_bytes.len()
            );
            Err(ProxyError::ForwardFailed(
                "upstream response too large after decompression".to_string(),
            ))
        }
        Err(DecodeError::Io(e)) => {
            log::warn!("[{tag}] 解压失败 ({encoding}): {e}，使用原始数据");
            Ok(raw_bytes)
        }
    }
}

// ============================================================================
// 公共接口
// ============================================================================

/// 检测响应是否为 SSE 流式响应
#[inline]
pub fn is_sse_response(response: &ProxyResponse) -> bool {
    response.is_sse()
}

/// 处理流式响应
pub async fn handle_streaming(
    response: ProxyResponse,
    ctx: &RequestContext,
    state: &ProxyState,
    parser_config: &UsageParserConfig,
    connection_guard: Option<ActiveConnectionGuard>,
    stream_health: Option<StreamHealthReporter>,
) -> Response {
    let status = response.status();
    log::debug!(
        "[{}] 已接收上游流式响应: status={}, headers={}",
        ctx.tag,
        status.as_u16(),
        format_headers(response.headers())
    );
    // 检查流式响应是否被压缩（SSE 通常不压缩，如果压缩则 SSE 解析会失败）
    if let Some(encoding) = get_content_encoding(response.headers()) {
        log::warn!(
            "[{}] 流式响应含 content-encoding={encoding}，SSE 解析可能失败。\
             上游在 accept-encoding 透传后压缩了 SSE 流。",
            ctx.tag
        );
    }

    let mut response_headers = response.headers().clone();
    strip_hop_by_hop_response_headers(&mut response_headers);

    let mut builder = axum::response::Response::builder().status(status);

    // 复制响应头
    for (key, value) in &response_headers {
        builder = builder.header(key, value);
    }

    // 创建字节流
    let stream = response.bytes_stream();

    // 创建使用量收集器；关闭 usage logging 时不要在流式热路径上解析每个 SSE event。
    let usage_collector = create_usage_collector(ctx, state, status.as_u16(), parser_config);

    // 获取流式超时配置
    let timeout_config = ctx.streaming_timeout_config();

    // 创建带日志和超时的透传流
    let logged_stream = create_logged_passthrough_stream(
        stream,
        ctx.tag,
        usage_collector,
        timeout_config,
        connection_guard,
        stream_health,
    );

    let body = axum::body::Body::from_stream(logged_stream);
    match builder.body(body) {
        Ok(resp) => resp,
        Err(e) => {
            log::error!("[{}] 构建流式响应失败: {e}", ctx.tag);
            ProxyError::Internal(format!("Failed to build streaming response: {e}")).into_response()
        }
    }
}

/// 处理非流式响应
pub async fn handle_non_streaming(
    response: ProxyResponse,
    ctx: &RequestContext,
    state: &ProxyState,
    parser_config: &UsageParserConfig,
    // guard 在函数 scope 内持有，整包响应读取完成后随函数返回一并 drop
    _connection_guard: Option<ActiveConnectionGuard>,
) -> Result<Response, ProxyError> {
    let body_timeout = non_streaming_body_timeout(&ctx.app_config);
    let (mut response_headers, status, body_bytes) =
        read_decoded_body(response, ctx.tag, body_timeout).await?;
    strip_hop_by_hop_response_headers(&mut response_headers);

    log::debug!(
        "[{}] 上游响应体内容: {}",
        ctx.tag,
        String::from_utf8_lossy(&body_bytes)
    );

    // 解析并记录使用量。关闭 usage logging 时直接跳过，避免非流式响应整包 JSON parse。
    if usage_logging_enabled(state) {
        if let Ok(json_value) = serde_json::from_slice::<Value>(&body_bytes) {
            // 解析使用量
            if let Some(usage) = (parser_config.response_parser)(&json_value) {
                // 归因优先级：usage 解析出的模型 → 响应 model 字段 → 映射后的出站
                // 模型（路由接管真值）→ 客户端请求模型。空字符串视为缺失。
                let model = usage
                    .model
                    .clone()
                    .filter(|m| !m.is_empty())
                    .or_else(|| {
                        json_value
                            .get("model")
                            .and_then(|m| m.as_str())
                            .filter(|m| !m.is_empty())
                            .map(str::to_string)
                    })
                    .or_else(|| ctx.outbound_model.clone())
                    .unwrap_or_else(|| ctx.request_model.clone());

                spawn_log_usage(
                    state,
                    ctx,
                    usage,
                    &model,
                    &ctx.request_model,
                    status.as_u16(),
                    false,
                );
            } else {
                let model = json_value
                    .get("model")
                    .and_then(|m| m.as_str())
                    .filter(|m| !m.is_empty())
                    .map(str::to_string)
                    .or_else(|| ctx.outbound_model.clone())
                    .unwrap_or_else(|| ctx.request_model.clone());
                spawn_log_usage(
                    state,
                    ctx,
                    TokenUsage::default(),
                    &model,
                    &ctx.request_model,
                    status.as_u16(),
                    false,
                );
                log::debug!(
                    "[{}] 未能解析 usage 信息，跳过记录",
                    parser_config.app_type_str
                );
            }
        } else {
            log::debug!(
                "[{}] <<< 响应 (非 JSON): {} bytes",
                ctx.tag,
                body_bytes.len()
            );
            spawn_log_usage(
                state,
                ctx,
                TokenUsage::default(),
                ctx.outbound_model.as_deref().unwrap_or(&ctx.request_model),
                &ctx.request_model,
                status.as_u16(),
                false,
            );
        }
    } else {
        log::debug!("[{}] usage logging 已关闭，跳过非流式 usage 解析", ctx.tag);
    }

    // 构建响应
    let mut builder = axum::response::Response::builder().status(status);
    for (key, value) in response_headers.iter() {
        builder = builder.header(key, value);
    }

    let body = axum::body::Body::from(body_bytes);
    builder.body(body).map_err(|e| {
        log::error!("[{}] 构建响应失败: {e}", ctx.tag);
        ProxyError::Internal(format!("Failed to build response: {e}"))
    })
}

/// 通用响应处理入口
///
/// 根据响应类型自动选择流式或非流式处理
pub async fn process_response(
    response: ProxyResponse,
    ctx: &RequestContext,
    state: &ProxyState,
    parser_config: &UsageParserConfig,
    connection_guard: Option<ActiveConnectionGuard>,
    stream_health: Option<StreamHealthReporter>,
) -> Result<Response, ProxyError> {
    if is_sse_response(&response) {
        Ok(handle_streaming(
            response,
            ctx,
            state,
            parser_config,
            connection_guard,
            stream_health,
        )
        .await)
    } else {
        handle_non_streaming(response, ctx, state, parser_config, connection_guard).await
    }
}

// ============================================================================
// SSE 使用量收集器
// ============================================================================

type UsageCallbackWithTiming = Arc<dyn Fn(Vec<Value>, Option<u64>) + Send + Sync + 'static>;

/// SSE 使用量收集器保留哪些已解析的事件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageRetention {
    /// 保留全部命中的事件（Claude：用量分散在 message_start 与 message_delta 中）。
    All,
    /// 只保留首个 data 事件与最近一个命中的事件。用量取自最后一个带 usage 的事件
    /// （OpenAI 末尾 chunk、Responses 终止事件、Gemini 累计 usageMetadata），模型名
    /// 可能取自首个事件（Gemini modelVersion、模型提取器的回退），中间事件都用不到。
    /// 首个 data 事件即使未命中预过滤器也会保留：OpenAI 兼容流常在内容 chunk 带
    /// `"model"` 与 `"usage":null`、末尾 usage chunk 却不带 model，只留 usage chunk
    /// 会让归因模型退回出站/请求模型。
    FirstAndLast,
}

/// SSE 使用量收集器
#[derive(Clone)]
pub struct SseUsageCollector {
    inner: Arc<SseUsageCollectorInner>,
}

struct SseUsageCollectorInner {
    events: Mutex<Vec<Value>>,
    retention: UsageRetention,
    first_data_event_time: OnceLock<Instant>,
    start_time: Instant,
    on_complete: UsageCallbackWithTiming,
    should_collect: Option<StreamUsageEventFilter>,
    finished: AtomicBool,
}

impl SseUsageCollector {
    /// 创建使用量收集器；`should_collect` 用来在 hot path 跳过与 usage 无关的事件，
    /// `retention` 决定命中的事件保留多少。
    pub fn new(
        start_time: Instant,
        should_collect: Option<StreamUsageEventFilter>,
        retention: UsageRetention,
        callback: impl Fn(Vec<Value>, Option<u64>) + Send + Sync + 'static,
    ) -> Self {
        let on_complete: UsageCallbackWithTiming = Arc::new(callback);
        Self {
            inner: Arc::new(SseUsageCollectorInner {
                events: Mutex::new(Vec::new()),
                retention,
                first_data_event_time: OnceLock::new(),
                start_time,
                on_complete,
                should_collect,
                finished: AtomicBool::new(false),
            }),
        }
    }

    pub fn should_collect(&self, data: &str) -> bool {
        self.inner
            .should_collect
            .map(|filter| filter(data))
            .unwrap_or(true)
    }

    /// 记录首个 SSE data 事件的到达时间（`first_token_ms` 的来源），与该事件是否
    /// 携带 usage 无关；只有第一次调用生效，返回本次调用是否就是首个 data 事件。
    fn mark_first_data_event(&self) -> bool {
        let first_data_event_time = &self.inner.first_data_event_time;
        first_data_event_time.get().is_none() && first_data_event_time.set(Instant::now()).is_ok()
    }

    /// 处理一个非 `[DONE]` 的 SSE data 行：记录首个 data 事件；命中预过滤器的事件
    /// 解析后推入，FirstAndLast 下首个 data 事件无论是否命中也推入（见
    /// [`UsageRetention::FirstAndLast`]）。All 模式（Claude）只认过滤器。
    /// 返回事件是否被保留。
    pub(crate) fn observe_data(&self, data: &str) -> bool {
        let is_first_data_event = !data.trim().is_empty() && self.mark_first_data_event();
        let keep_as_first =
            is_first_data_event && self.inner.retention == UsageRetention::FirstAndLast;
        (keep_as_first || self.should_collect(data))
            && serde_json::from_str::<Value>(data)
                .map(|event| self.push(event))
                .is_ok()
    }

    fn events(&self) -> MutexGuard<'_, Vec<Value>> {
        self.inner
            .events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// 推送 SSE 事件
    pub fn push(&self, event: Value) {
        let mut events = self.events();
        match self.inner.retention {
            UsageRetention::FirstAndLast if events.len() >= 2 => {
                let last = events.len() - 1;
                events[last] = event;
            }
            _ => events.push(event),
        }
    }

    /// 完成收集并触发回调
    pub fn finish(&self) {
        if self.inner.finished.swap(true, Ordering::SeqCst) {
            return;
        }

        let events = std::mem::take(&mut *self.events());
        let first_token_ms = self
            .inner
            .first_data_event_time
            .get()
            .map(|t| t.duration_since(self.inner.start_time).as_millis() as u64);

        (self.inner.on_complete)(events, first_token_ms);
    }
}

struct SseUsageFinishGuard {
    collector: Option<SseUsageCollector>,
}

impl SseUsageFinishGuard {
    fn new(collector: SseUsageCollector) -> Self {
        Self {
            collector: Some(collector),
        }
    }

    fn disarm(&mut self) {
        self.collector = None;
    }
}

impl Drop for SseUsageFinishGuard {
    fn drop(&mut self) {
        if let Some(collector) = self.collector.take() {
            // 用量回调会 tokio::spawn 写库任务，需要 runtime 上下文
            if tokio::runtime::Handle::try_current().is_ok() {
                collector.finish();
            } else {
                log::warn!("SSE 用量收尾保护触发时 Tokio runtime 不可用，跳过 finish");
            }
        }
    }
}

// ============================================================================
// 流式响应的熔断器 / 健康度记账
// ============================================================================

/// 流式（SSE）响应的熔断器与 Provider 健康度记账。
///
/// SSE 响应要到流结束才知道成败，所以 forwarder 在响应头阶段不为 SSE 记成功，
/// 而是把 reporter 随 `ForwardResult` 交给 [`create_logged_passthrough_stream`]，
/// 由流的结局记一次结果：
/// - 流正常结束 → 成功；首字节/静默期超时或上游流错误 → 失败。
/// - 已交给透传流（attached）却在出结果前被 drop（客户端中途断开）→ 结果未知，
///   不计入健康度，只释放占用的 HalfOpen 探测名额。
/// - 从未交给透传流（SSE 被聚合成 JSON 等非流式路径消费）→ drop 时记成功，
///   与响应头阶段记账的旧语义一致。
///
/// 格式转换器会把上游传输错误改写成带内 error 事件后正常结束，透传流看不到错误，
/// 所以转换路径还要用 [`observe_upstream_errors`] 包住转换前的上游字节流。
/// 上游自己发出带内 `error` 事件、随后正常 EOF 的流仍记为成功：带内错误的形状
/// 因协议而异，这里不解析事件内容。
pub(crate) struct StreamHealthReporter {
    shared: Arc<StreamHealthState>,
}

struct StreamHealthState {
    router: Arc<ProviderRouter>,
    provider_id: String,
    app_type: String,
    used_half_open_permit: bool,
    reported: AtomicBool,
    attached: AtomicBool,
}

impl StreamHealthReporter {
    pub(crate) fn new(
        router: Arc<ProviderRouter>,
        provider_id: String,
        app_type: String,
        used_half_open_permit: bool,
    ) -> Self {
        Self {
            shared: Arc::new(StreamHealthState {
                router,
                provider_id,
                app_type,
                used_half_open_permit,
                reported: AtomicBool::new(false),
                attached: AtomicBool::new(false),
            }),
        }
    }

    /// 标记已交给透传流：此后未出结果就被 drop 视为客户端中途断开。
    pub(crate) fn attach(&self) {
        self.shared.attached.store(true, Ordering::SeqCst);
    }

    pub(crate) fn report_success(&self) {
        self.shared.report(true, None);
    }

    pub(crate) fn report_failure(&self, msg: String) {
        self.shared.report(false, Some(msg));
    }
}

impl StreamHealthState {
    /// 每个 reporter 至多记一次结果。
    fn report(&self, success: bool, error_msg: Option<String>) {
        if self.reported.swap(true, Ordering::SeqCst) {
            return;
        }
        let router = self.router.clone();
        let provider_id = self.provider_id.clone();
        let app_type = self.app_type.clone();
        let used_half_open_permit = self.used_half_open_permit;
        spawn_on_current_runtime(async move {
            if let Err(e) = router
                .record_result(
                    &provider_id,
                    &app_type,
                    used_half_open_permit,
                    success,
                    error_msg,
                )
                .await
            {
                log::warn!(
                    "[{app_type}] 记录流式响应结果失败: provider_id={provider_id}, success={success}, error={e}"
                );
            }
        });
    }
}

impl Drop for StreamHealthReporter {
    fn drop(&mut self) {
        let state = &self.shared;
        if state.reported.load(Ordering::SeqCst) {
            return;
        }
        if !state.attached.load(Ordering::SeqCst) {
            state.report(true, None);
            return;
        }
        if !state.used_half_open_permit {
            return;
        }
        let router = state.router.clone();
        let provider_id = state.provider_id.clone();
        let app_type = state.app_type.clone();
        spawn_on_current_runtime(async move {
            router
                .release_permit_neutral(&provider_id, &app_type, true)
                .await;
        });
    }
}

/// 包住格式转换之前的上游字节流：上游传输错误直接记为该流的失败。
///
/// 转换器会把这类错误改写成带内 error 事件并正常结束，之后透传流再记的成功
/// 会因"至多一次"被忽略。
pub(crate) fn observe_upstream_errors(
    stream: impl Stream<Item = Result<Bytes, std::io::Error>> + Send,
    reporter: Option<&StreamHealthReporter>,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    let state = reporter.map(|reporter| reporter.shared.clone());
    stream.inspect(move |item| {
        if let (Err(e), Some(state)) = (item, &state) {
            state.report(false, Some(format!("流式响应中断: {e}")));
        }
    })
}

fn spawn_on_current_runtime(task: impl std::future::Future<Output = ()> + Send + 'static) {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => {
            handle.spawn(task);
        }
        Err(_) => log::warn!("Tokio runtime 不可用，跳过流式响应的熔断器记账"),
    }
}

// ============================================================================
// 内部辅助函数
// ============================================================================

/// 创建使用量收集器
fn create_usage_collector(
    ctx: &RequestContext,
    state: &ProxyState,
    status_code: u16,
    parser_config: &UsageParserConfig,
) -> Option<SseUsageCollector> {
    if !usage_logging_enabled(state) {
        return None;
    }

    let state = state.clone();
    let provider_id = ctx.provider.id.clone();
    let request_model = ctx.request_model.clone();
    // 流式事件缺失模型名时的归因兜底：映射后的出站模型（路由接管真值）优先，
    // 其次才是客户端请求别名
    let fallback_model = ctx
        .outbound_model
        .clone()
        .unwrap_or_else(|| ctx.request_model.clone());
    // 用 ctx 的 app_type 而不是 parser_config 的：Claude Desktop 流式透传复用
    // CLAUDE_PARSER_CONFIG（app_type_str="claude"），按 parser_config 记账会把
    // claude-desktop 的行错记到 claude 名下，导致供应商计价覆盖解析不到。
    let app_type_str = ctx.app_type_str;
    let tag = ctx.tag;
    let start_time = ctx.start_time;
    let stream_parser = parser_config.stream_parser;
    let model_extractor = parser_config.model_extractor;
    let session_id = ctx.session_id.clone();

    Some(SseUsageCollector::new(
        start_time,
        parser_config.stream_event_filter,
        parser_config.usage_retention,
        move |events, first_token_ms| {
            if let Some(usage) = stream_parser(&events) {
                let model = model_extractor(&events, &fallback_model);
                let latency_ms = start_time.elapsed().as_millis() as u64;

                let state = state.clone();
                let provider_id = provider_id.clone();
                let session_id = session_id.clone();
                let request_model = request_model.clone();
                let outbound_model = fallback_model.clone();

                tokio::spawn(async move {
                    log_usage_internal(
                        &state,
                        &provider_id,
                        app_type_str,
                        &model,
                        &request_model,
                        &outbound_model,
                        usage,
                        latency_ms,
                        first_token_ms,
                        true, // is_streaming
                        status_code,
                        Some(session_id),
                    )
                    .await;
                });
            } else {
                let model = model_extractor(&events, &fallback_model);
                let latency_ms = start_time.elapsed().as_millis() as u64;
                let state = state.clone();
                let provider_id = provider_id.clone();
                let session_id = session_id.clone();
                let request_model = request_model.clone();
                let outbound_model = fallback_model.clone();

                tokio::spawn(async move {
                    log_usage_internal(
                        &state,
                        &provider_id,
                        app_type_str,
                        &model,
                        &request_model,
                        &outbound_model,
                        TokenUsage::default(),
                        latency_ms,
                        first_token_ms,
                        true, // is_streaming
                        status_code,
                        Some(session_id),
                    )
                    .await;
                });
                log::debug!("[{tag}] 流式响应缺少 usage 统计，跳过消费记录");
            }
        },
    ))
}

/// 异步记录使用量
fn spawn_log_usage(
    state: &ProxyState,
    ctx: &RequestContext,
    usage: TokenUsage,
    model: &str,
    request_model: &str,
    status_code: u16,
    is_streaming: bool,
) {
    if !usage_logging_enabled(state) {
        return;
    }

    let state = state.clone();
    let provider_id = ctx.provider.id.clone();
    let app_type_str = ctx.app_type_str.to_string();
    let model = model.to_string();
    let request_model = request_model.to_string();
    // 「按请求计价」模式的锚点：映射后的出站模型，无映射时等于 request_model
    let outbound_model = ctx
        .outbound_model
        .clone()
        .unwrap_or_else(|| ctx.request_model.clone());
    let latency_ms = ctx.latency_ms();
    let session_id = ctx.session_id.clone();

    tokio::spawn(async move {
        log_usage_internal(
            &state,
            &provider_id,
            &app_type_str,
            &model,
            &request_model,
            &outbound_model,
            usage,
            latency_ms,
            None,
            is_streaming,
            status_code,
            Some(session_id),
        )
        .await;
    });
}

pub(crate) fn usage_logging_enabled(state: &ProxyState) -> bool {
    state
        .config
        .try_read()
        .map(|config| config.enable_logging)
        .unwrap_or(true)
}

/// 写入一行请求日志（成功请求，含 usage 与计费）。关闭 usage logging 时不写。
///
/// `outbound_model` 是「按请求计价」模式的锚点：实际发往上游的模型
/// （路由接管映射后的真值，无映射时等于 request_model）。该模式的语义是
/// 「按代理发出的请求计价、不信任上游回显」，接管场景下发出的请求模型是
/// 映射后的 Y 而非客户端别名 X，按 X 计价会用错定价表行。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn log_usage_internal(
    state: &ProxyState,
    provider_id: &str,
    app_type: &str,
    model: &str,
    request_model: &str,
    outbound_model: &str,
    usage: TokenUsage,
    latency_ms: u64,
    first_token_ms: Option<u64>,
    is_streaming: bool,
    status_code: u16,
    session_id: Option<String>,
) {
    if !usage_logging_enabled(state) {
        return;
    }

    let (multiplier, pricing_model_source) = UsageLogger::new(&state.db)
        .resolve_pricing_config(provider_id, app_type)
        .await;
    let pricing_model = if pricing_model_source == PRICING_SOURCE_REQUEST {
        outbound_model
    } else {
        model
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

    let db = state.db.clone();
    let provider_id = provider_id.to_string();
    let app_type = app_type.to_string();
    let model = model.to_string();
    let request_model = request_model.to_string();
    let pricing_model = pricing_model.to_string();
    // 定价查询与 INSERT 是持全局连接锁的同步 SQLite IO，放到阻塞线程池执行，
    // 不占用 tokio worker。
    let write = tokio::task::spawn_blocking(move || {
        UsageLogger::new(&db).log_with_calculation(
            request_id,
            provider_id,
            app_type,
            model,
            request_model,
            pricing_model,
            usage,
            multiplier,
            latency_ms,
            first_token_ms,
            status_code,
            session_id,
            None, // provider_type
            is_streaming,
        )
    });
    match write.await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => log::warn!("[USG-001] 记录使用量失败: {e}"),
        Err(e) => log::warn!("[USG-001] 记录使用量任务异常退出: {e}"),
    }
}

/// 落库的错误信息上限。上游错误体最多 64 KiB 原样进入错误信息，故障期间
/// 每个失败请求都整段落库会让数据库迅速膨胀。
pub(crate) const MAX_LOGGED_ERROR_MESSAGE_BYTES: usize = 4096;

/// 按字节上限截断错误信息：截断点落在 UTF-8 字符边界上，并追加截断标记。
/// 未超限时原样返回。
pub(crate) fn truncate_error_message(mut msg: String, max_bytes: usize) -> String {
    if msg.len() <= max_bytes {
        return msg;
    }
    let mut end = max_bytes;
    while !msg.is_char_boundary(end) {
        end -= 1;
    }
    msg.truncate(end);
    msg.push_str("…(truncated)");
    msg
}

/// 没有上游 usage 可记的失败请求（如转发失败）的请求日志行。
pub(crate) struct ErrorLogRow {
    pub provider_id: String,
    pub app_type: String,
    pub model: String,
    pub status_code: u16,
    pub error_message: String,
    pub latency_ms: u64,
    pub is_streaming: bool,
    pub session_id: Option<String>,
}

/// 写入一行失败请求日志，不等待写入完成。关闭 usage logging 时不写；
/// 错误信息按 [`MAX_LOGGED_ERROR_MESSAGE_BYTES`] 截断。
pub(crate) fn spawn_log_error_row(state: &ProxyState, row: ErrorLogRow) {
    if !usage_logging_enabled(state) {
        return;
    }

    let db = state.db.clone();
    let error_message = truncate_error_message(row.error_message, MAX_LOGGED_ERROR_MESSAGE_BYTES);
    let request_id = uuid::Uuid::new_v4().to_string();
    tokio::task::spawn_blocking(move || {
        if let Err(e) = UsageLogger::new(&db).log_error_with_context(
            request_id,
            row.provider_id,
            row.app_type,
            row.model,
            row.status_code,
            error_message,
            row.latency_ms,
            row.is_streaming,
            row.session_id,
            None,
        ) {
            log::warn!("记录失败请求日志失败: {e}");
        }
    });
}

/// 创建带日志记录和超时控制的透传流
///
/// `stream_health` 存在时，由流的结局向熔断器记账（见 [`StreamHealthReporter`]）。
pub fn create_logged_passthrough_stream(
    stream: impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static,
    tag: &'static str,
    usage_collector: Option<SseUsageCollector>,
    timeout_config: StreamingTimeoutConfig,
    connection_guard: Option<ActiveConnectionGuard>,
    stream_health: Option<StreamHealthReporter>,
) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
    if let Some(reporter) = &stream_health {
        reporter.attach();
    }
    async_stream::stream! {
        let _conn_guard = connection_guard;
        // 结果必须在 yield 错误之前记：下游收到错误后可能直接 drop 本流。
        let stream_health = stream_health;
        let mut buffer = String::new();
        let mut utf8_remainder: Vec<u8> = Vec::new();
        let mut collector = usage_collector;
        let mut finish_guard = collector.clone().map(SseUsageFinishGuard::new);
        let inspect_sse_events =
            collector.is_some() || log::log_enabled!(log::Level::Debug);
        let mut is_first_chunk = true;

        // 超时配置
        let first_byte_timeout = if timeout_config.first_byte_timeout > 0 {
            Some(Duration::from_secs(timeout_config.first_byte_timeout))
        } else {
            None
        };
        let idle_timeout = if timeout_config.idle_timeout > 0 {
            Some(Duration::from_secs(timeout_config.idle_timeout))
        } else {
            None
        };

        tokio::pin!(stream);

        loop {
            // 选择超时时间：首字节超时或静默期超时
            let timeout_duration = if is_first_chunk {
                first_byte_timeout
            } else {
                idle_timeout
            };

            let chunk_result = match timeout_duration {
                Some(duration) => {
                    match tokio::time::timeout(duration, stream.next()).await {
                        Ok(Some(chunk)) => Some(chunk),
                        Ok(None) => None, // 流结束
                        Err(_) => {
                            // 超时
                            let timeout_type = if is_first_chunk { "首字节" } else { "静默期" };
                            log::error!("[{tag}] 流式响应{}超时 ({}秒)", timeout_type, duration.as_secs());
                            if let Some(reporter) = &stream_health {
                                reporter.report_failure(format!(
                                    "流式响应{timeout_type}超时 ({}秒)",
                                    duration.as_secs()
                                ));
                            }
                            yield Err(std::io::Error::other(format!("流式响应{timeout_type}超时")));
                            break;
                        }
                    }
                }
                None => stream.next().await, // 无超时限制
            };

            match chunk_result {
                Some(Ok(bytes)) => {
                    if is_first_chunk {
                        log::debug!(
                            "[{tag}] 已接收上游流式首包: bytes={}",
                            bytes.len()
                        );
                    }
                    is_first_chunk = false;
                    if inspect_sse_events {
                        crate::proxy::sse::append_utf8_safe(&mut buffer, &mut utf8_remainder, &bytes);

                        // 尝试解析并记录完整的 SSE 事件
                        while let Some(event_text) = take_sse_block(&mut buffer) {
                            if !event_text.trim().is_empty() {
                                // 提取 data 部分；只有 usage collector 存在时才解析 JSON。
                                for line in event_text.lines() {
                                    if let Some(data) = strip_sse_field(line, "data") {
                                        let data_trimmed = data.trim();
                                        if data_trimmed != "[DONE]" {
                                            let collected = collector
                                                .as_ref()
                                                .is_some_and(|c| c.observe_data(data));
                                            if collected {
                                                log::debug!("[{tag}] <<< SSE 事件: {data}");
                                            } else {
                                                log::debug!("[{tag}] <<< SSE 数据: {data}");
                                            }
                                        } else {
                                            log::debug!("[{tag}] <<< SSE: [DONE]");
                                        }
                                    }
                                }
                            }
                        }
                    }

                    yield Ok(bytes);
                }
                Some(Err(e)) => {
                    log::error!("[{tag}] 流错误: {e}");
                    if let Some(reporter) = &stream_health {
                        reporter.report_failure(format!("流式响应中断: {e}"));
                    }
                    yield Err(std::io::Error::other(e.to_string()));
                    break;
                }
                None => {
                    // 流正常结束
                    if let Some(reporter) = &stream_health {
                        reporter.report_success();
                    }
                    break;
                }
            }
        }

        if let Some(c) = collector.take() {
            c.finish();
        }
        if let Some(guard) = &mut finish_guard {
            guard.disarm();
        }
    }
}

fn format_headers(headers: &HeaderMap) -> String {
    headers
        .iter()
        .map(|(key, value)| {
            let value_str = value.to_str().unwrap_or("<non-utf8>");
            format!("{key}={value_str}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::Database;
    use crate::error::AppError;
    use crate::provider::ProviderMeta;
    use crate::proxy::failover_switch::FailoverSwitchManager;
    use crate::proxy::provider_router::ProviderRouter;
    use crate::proxy::providers::{
        codex_chat_history::CodexChatHistoryStore, gemini_shadow::GeminiShadowStore,
    };
    use crate::proxy::types::{ProxyConfig, ProxyStatus};
    use rust_decimal::Decimal;
    use std::collections::HashMap;
    use std::str::FromStr;
    use std::sync::Arc;
    use tokio::sync::RwLock;

    fn gzip_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_ENCODING,
            axum::http::HeaderValue::from_static("gzip"),
        );
        headers.insert(
            axum::http::header::CONTENT_LENGTH,
            axum::http::HeaderValue::from_static("123"),
        );
        headers
    }

    fn gzip(payload: &[u8]) -> Bytes {
        use std::io::Write;
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(payload).unwrap();
        Bytes::from(encoder.finish().unwrap())
    }

    #[test]
    fn non_streaming_body_timeout_requires_failover_and_a_positive_timeout() {
        let cfg = |auto_failover_enabled, non_streaming_timeout| AppProxyConfig {
            app_type: "codex".to_string(),
            enabled: true,
            auto_failover_enabled,
            max_retries: 0,
            streaming_first_byte_timeout: 0,
            streaming_idle_timeout: 0,
            non_streaming_timeout,
            circuit_failure_threshold: 4,
            circuit_success_threshold: 2,
            circuit_timeout_seconds: 60,
            circuit_error_rate_threshold: 0.6,
            circuit_min_requests: 10,
        };

        assert_eq!(
            non_streaming_body_timeout(&cfg(true, 30)),
            Duration::from_secs(30)
        );
        assert_eq!(non_streaming_body_timeout(&cfg(true, 0)), Duration::ZERO);
        assert_eq!(non_streaming_body_timeout(&cfg(false, 30)), Duration::ZERO);
        assert_eq!(non_streaming_body_timeout(&cfg(false, 0)), Duration::ZERO);
    }

    #[test]
    fn decode_response_body_rejects_output_over_the_cap() {
        let mut headers = gzip_headers();
        let raw = gzip(&vec![0u8; 64 * 1024]);

        let err = decode_response_body(&mut headers, raw, "Test", 1024).unwrap_err();

        assert!(
            matches!(&err, ProxyError::ForwardFailed(msg) if msg.contains("too large")),
            "{err:?}"
        );
    }

    #[test]
    fn decode_response_body_decodes_within_the_cap_and_strips_entity_headers() {
        let payload = br#"{"ok":true}"#;
        let mut headers = gzip_headers();

        let body = decode_response_body(&mut headers, gzip(payload), "Test", payload.len())
            .expect("decoded body");

        assert_eq!(&body[..], &payload[..]);
        assert!(!headers.contains_key(axum::http::header::CONTENT_ENCODING));
        assert!(!headers.contains_key(axum::http::header::CONTENT_LENGTH));
    }

    #[test]
    fn decode_response_body_keeps_raw_bytes_for_unsupported_or_corrupt_encodings() {
        let mut headers = gzip_headers();
        let raw = Bytes::from_static(b"not gzip");
        let body = decode_response_body(&mut headers, raw.clone(), "Test", 1024).unwrap();
        assert_eq!(body, raw);
        assert!(headers.contains_key(axum::http::header::CONTENT_ENCODING));

        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::CONTENT_ENCODING,
            axum::http::HeaderValue::from_static("snappy"),
        );
        let body = decode_response_body(&mut headers, raw.clone(), "Test", 1024).unwrap();
        assert_eq!(body, raw);
        assert!(headers.contains_key(axum::http::header::CONTENT_ENCODING));
    }

    #[test]
    fn test_strip_sse_field_accepts_optional_space() {
        assert_eq!(
            super::strip_sse_field("data: {\"ok\":true}", "data"),
            Some("{\"ok\":true}")
        );
        assert_eq!(
            super::strip_sse_field("data:{\"ok\":true}", "data"),
            Some("{\"ok\":true}")
        );
        assert_eq!(
            super::strip_sse_field("event: message_start", "event"),
            Some("message_start")
        );
        assert_eq!(
            super::strip_sse_field("event:message_start", "event"),
            Some("message_start")
        );
        assert_eq!(super::strip_sse_field("id:1", "data"), None);
    }

    #[test]
    fn test_strip_hop_by_hop_response_headers_removes_standard_headers() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::CONNECTION,
            axum::http::HeaderValue::from_static("keep-alive"),
        );
        headers.insert(
            axum::http::header::HeaderName::from_static("keep-alive"),
            axum::http::HeaderValue::from_static("timeout=5"),
        );
        headers.insert(
            axum::http::header::TRANSFER_ENCODING,
            axum::http::HeaderValue::from_static("chunked"),
        );
        headers.insert(
            axum::http::header::HeaderName::from_static("proxy-connection"),
            axum::http::HeaderValue::from_static("keep-alive"),
        );
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/json"),
        );
        headers.insert(
            axum::http::header::CONTENT_LENGTH,
            axum::http::HeaderValue::from_static("12"),
        );

        strip_hop_by_hop_response_headers(&mut headers);

        assert!(!headers.contains_key(axum::http::header::CONNECTION));
        assert!(!headers.contains_key("keep-alive"));
        assert!(!headers.contains_key(axum::http::header::TRANSFER_ENCODING));
        assert!(!headers.contains_key("proxy-connection"));
        assert_eq!(
            headers.get(axum::http::header::CONTENT_TYPE),
            Some(&axum::http::HeaderValue::from_static("application/json"))
        );
        assert_eq!(
            headers.get(axum::http::header::CONTENT_LENGTH),
            Some(&axum::http::HeaderValue::from_static("12"))
        );
    }

    #[test]
    fn test_strip_hop_by_hop_response_headers_removes_connection_listed_extensions() {
        let mut headers = HeaderMap::new();
        headers.append(
            axum::http::header::CONNECTION,
            axum::http::HeaderValue::from_static("x-trace-hop, x-debug-hop"),
        );
        headers.append(
            axum::http::header::CONNECTION,
            axum::http::HeaderValue::from_static("upgrade"),
        );
        headers.insert(
            axum::http::header::HeaderName::from_static("x-trace-hop"),
            axum::http::HeaderValue::from_static("trace"),
        );
        headers.insert(
            axum::http::header::HeaderName::from_static("x-debug-hop"),
            axum::http::HeaderValue::from_static("debug"),
        );
        headers.insert(
            axum::http::header::UPGRADE,
            axum::http::HeaderValue::from_static("websocket"),
        );
        headers.insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("text/event-stream"),
        );

        strip_hop_by_hop_response_headers(&mut headers);

        assert!(!headers.contains_key(axum::http::header::CONNECTION));
        assert!(!headers.contains_key("x-trace-hop"));
        assert!(!headers.contains_key("x-debug-hop"));
        assert!(!headers.contains_key(axum::http::header::UPGRADE));
        assert_eq!(
            headers.get(axum::http::header::CONTENT_TYPE),
            Some(&axum::http::HeaderValue::from_static("text/event-stream"))
        );
    }

    // ===== StreamHealthReporter =====

    const STREAM_PROVIDER: &str = "stream-provider";
    const STREAM_APP: &str = "claude";

    async fn stream_test_router(failure_threshold: u32) -> Arc<ProviderRouter> {
        let db = Arc::new(Database::memory().unwrap());
        // provider_health 有外键约束：记账前 provider 行必须存在。
        insert_provider(&db, STREAM_PROVIDER, STREAM_APP, ProviderMeta::default()).unwrap();
        db.update_circuit_breaker_config(&crate::proxy::circuit_breaker::CircuitBreakerConfig {
            failure_threshold,
            timeout_seconds: 0,
            ..Default::default()
        })
        .await
        .unwrap();
        Arc::new(ProviderRouter::new(db))
    }

    fn stream_reporter(
        router: &Arc<ProviderRouter>,
        used_half_open_permit: bool,
    ) -> StreamHealthReporter {
        StreamHealthReporter::new(
            router.clone(),
            STREAM_PROVIDER.to_string(),
            STREAM_APP.to_string(),
            used_half_open_permit,
        )
    }

    /// 结果记账是 spawn 出去的：最多等 2 秒，直到 total_requests 达到 `min_total`。
    async fn settled_stream_stats(
        router: &ProviderRouter,
        min_total: u32,
    ) -> crate::proxy::circuit_breaker::CircuitBreakerStats {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        loop {
            let stats = router
                .get_circuit_breaker_stats(STREAM_PROVIDER, STREAM_APP)
                .await;
            match stats {
                Some(stats)
                    if stats.total_requests >= min_total
                        || tokio::time::Instant::now() >= deadline =>
                {
                    return stats
                }
                None if tokio::time::Instant::now() >= deadline => {
                    panic!("breaker never recorded a result")
                }
                _ => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        }
    }

    /// 把熔断器推到 HalfOpen 并占住唯一的探测名额。
    async fn hold_half_open_permit(router: &ProviderRouter) {
        router
            .record_result(STREAM_PROVIDER, STREAM_APP, false, false, Some("x".into()))
            .await
            .unwrap();
        let permit = router
            .allow_provider_request(STREAM_PROVIDER, STREAM_APP)
            .await;
        assert!(permit.allowed && permit.used_half_open_permit);
        assert!(
            !router
                .allow_provider_request(STREAM_PROVIDER, STREAM_APP)
                .await
                .allowed
        );
    }

    /// 名额被释放后，下一次 allow 会放行新的探测（释放是 spawn 出去的，最多等 2 秒）。
    async fn wait_for_probe_admitted(router: &ProviderRouter) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        loop {
            let permit = router
                .allow_provider_request(STREAM_PROVIDER, STREAM_APP)
                .await;
            if permit.allowed {
                assert!(permit.used_half_open_permit);
                return;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "half-open permit was never released"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// HalfOpen 探测既没记成功也没记失败：计数仍只有把熔断器打开的那次失败。
    async fn assert_only_the_initial_failure(router: &ProviderRouter) {
        let stats = settled_stream_stats(router, 1).await;
        assert_eq!(stats.total_requests, 1);
        assert_eq!(stats.failed_requests, 1);
        assert_eq!(stats.consecutive_successes, 0);
        assert_eq!(
            stats.state,
            crate::proxy::circuit_breaker::CircuitState::HalfOpen
        );
    }

    fn no_timeouts() -> StreamingTimeoutConfig {
        StreamingTimeoutConfig {
            first_byte_timeout: 0,
            idle_timeout: 0,
        }
    }

    #[tokio::test]
    async fn stream_health_reports_only_the_first_outcome() {
        let router = stream_test_router(5).await;
        let reporter = stream_reporter(&router, false);
        reporter.attach();
        reporter.report_failure("boom".to_string());
        reporter.report_success();
        drop(reporter);

        let stats = settled_stream_stats(&router, 1).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        let later = settled_stream_stats(&router, 1).await;
        assert_eq!(stats.failed_requests, 1);
        assert_eq!(later.total_requests, 1);
        assert_eq!(later.failed_requests, 1);
        assert_eq!(later.consecutive_failures, 1);
    }

    #[tokio::test]
    async fn unattached_stream_health_records_success_on_drop() {
        let router = stream_test_router(5).await;
        drop(stream_reporter(&router, false));

        let stats = settled_stream_stats(&router, 1).await;
        assert_eq!(stats.total_requests, 1);
        assert_eq!(stats.failed_requests, 0);
    }

    #[tokio::test]
    async fn attached_stream_health_dropped_unreported_only_releases_the_permit() {
        let router = stream_test_router(1).await;
        hold_half_open_permit(&router).await;

        let reporter = stream_reporter(&router, true);
        reporter.attach();
        drop(reporter);

        wait_for_probe_admitted(&router).await;
        assert_only_the_initial_failure(&router).await;
    }

    #[tokio::test]
    async fn passthrough_records_success_on_clean_end_and_failure_on_stream_error() {
        let router = stream_test_router(5).await;
        let chunk = || Ok(Bytes::from_static(b"data: {}\n\n"));

        let clean: Vec<_> = create_logged_passthrough_stream(
            futures::stream::iter([chunk()]),
            "Test",
            None,
            no_timeouts(),
            None,
            Some(stream_reporter(&router, false)),
        )
        .collect()
        .await;
        assert!(clean.iter().all(Result::is_ok));
        let stats = settled_stream_stats(&router, 1).await;
        assert_eq!((stats.total_requests, stats.failed_requests), (1, 0));

        let broken: Vec<_> = create_logged_passthrough_stream(
            futures::stream::iter([chunk(), Err(std::io::Error::other("reset"))]),
            "Test",
            None,
            no_timeouts(),
            None,
            Some(stream_reporter(&router, false)),
        )
        .collect()
        .await;
        assert!(broken.last().is_some_and(Result::is_err));
        let stats = settled_stream_stats(&router, 2).await;
        assert_eq!((stats.total_requests, stats.failed_requests), (2, 1));
        assert_eq!(stats.consecutive_failures, 1);
    }

    #[tokio::test]
    async fn upstream_error_swallowed_by_a_converter_still_records_a_failure() {
        let router = stream_test_router(5).await;
        let reporter = stream_reporter(&router, false);
        let upstream = futures::stream::iter([
            Ok(Bytes::from_static(
                b"data: {\"id\":\"c1\",\"model\":\"m\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hi\"}}]}\n\n",
            )),
            Err(std::io::Error::other("connection reset")),
        ]);
        // 转换器把上游错误改写成带内 error 事件后正常结束
        let converted = crate::proxy::providers::streaming::create_anthropic_sse_stream(
            observe_upstream_errors(upstream, Some(&reporter)),
        );

        let items: Vec<_> = create_logged_passthrough_stream(
            converted,
            "Test",
            None,
            no_timeouts(),
            None,
            Some(reporter),
        )
        .collect()
        .await;
        assert!(items.iter().all(Result::is_ok));

        let stats = settled_stream_stats(&router, 1).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(stats.failed_requests, 1);
        let later = settled_stream_stats(&router, 1).await;
        assert_eq!((later.total_requests, later.failed_requests), (1, 1));
    }

    #[tokio::test]
    async fn client_dropping_the_stream_mid_way_records_nothing_and_releases_the_permit() {
        let router = stream_test_router(1).await;
        hold_half_open_permit(&router).await;

        let upstream = futures::stream::iter([Ok(Bytes::from_static(b"data: {}\n\n"))])
            .chain(futures::stream::pending());
        let mut stream = Box::pin(create_logged_passthrough_stream(
            upstream,
            "Test",
            None,
            no_timeouts(),
            None,
            Some(stream_reporter(&router, true)),
        ));
        assert!(stream.next().await.is_some_and(|item| item.is_ok()));
        drop(stream);

        wait_for_probe_admitted(&router).await;
        assert_only_the_initial_failure(&router).await;
    }

    fn build_state(db: Arc<Database>) -> ProxyState {
        ProxyState {
            db: db.clone(),
            config: Arc::new(RwLock::new(ProxyConfig::default())),
            status: Arc::new(RwLock::new(ProxyStatus::default())),
            start_time: Arc::new(RwLock::new(None)),
            current_providers: Arc::new(RwLock::new(HashMap::new())),
            provider_router: Arc::new(ProviderRouter::new(db.clone())),
            gemini_shadow: Arc::new(GeminiShadowStore::default()),
            codex_chat_history: Arc::new(CodexChatHistoryStore::default()),
            app_handle: None,
            failover_manager: Arc::new(FailoverSwitchManager::new(db)),
        }
    }

    fn seed_pricing(db: &Database) -> Result<(), AppError> {
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params!["resp-model", "Resp Model", "1.0", "0"],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        conn.execute(
            "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params!["req-model", "Req Model", "2.0", "0"],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    fn insert_provider(
        db: &Database,
        id: &str,
        app_type: &str,
        meta: ProviderMeta,
    ) -> Result<(), AppError> {
        let meta_json =
            serde_json::to_string(&meta).map_err(|e| AppError::Database(e.to_string()))?;
        let conn = crate::database::lock_conn!(db.conn);
        conn.execute(
            "INSERT INTO providers (id, app_type, name, settings_config, meta)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, app_type, "Test Provider", "{}", meta_json],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        Ok(())
    }

    #[tokio::test]
    async fn test_log_usage_uses_provider_override_config() -> Result<(), AppError> {
        let db = Arc::new(Database::memory()?);
        let app_type = "claude";

        db.set_default_cost_multiplier(app_type, "1.5").await?;
        db.set_pricing_model_source(app_type, "response").await?;
        seed_pricing(&db)?;

        let meta = ProviderMeta {
            cost_multiplier: Some("2".to_string()),
            pricing_model_source: Some("request".to_string()),
            ..ProviderMeta::default()
        };
        insert_provider(&db, "provider-1", app_type, meta)?;

        let state = build_state(db.clone());
        let usage = TokenUsage {
            input_tokens: 1_000_000,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            model: None,
            message_id: None,
        };

        log_usage_internal(
            &state,
            "provider-1",
            app_type,
            "resp-model",
            "req-model",
            "req-model",
            usage,
            10,
            None,
            false,
            200,
            None,
        )
        .await;

        let conn = crate::database::lock_conn!(db.conn);
        let (model, request_model, total_cost, cost_multiplier): (String, String, String, String) =
            conn.query_row(
                "SELECT model, request_model, total_cost_usd, cost_multiplier
                 FROM proxy_request_logs WHERE provider_id = ?1",
                ["provider-1"],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        assert_eq!(model, "resp-model");
        assert_eq!(request_model, "req-model");
        assert_eq!(
            Decimal::from_str(&cost_multiplier).unwrap(),
            Decimal::from_str("2").unwrap()
        );
        assert_eq!(
            Decimal::from_str(&total_cost).unwrap(),
            Decimal::from_str("4").unwrap()
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_request_pricing_mode_anchors_to_outbound_model() -> Result<(), AppError> {
        let db = Arc::new(Database::memory()?);
        let app_type = "claude";

        db.set_pricing_model_source(app_type, "request").await?;
        seed_pricing(&db)?;
        {
            let conn = crate::database::lock_conn!(db.conn);
            conn.execute(
                "INSERT OR REPLACE INTO model_pricing (model_id, display_name, input_cost_per_million, output_cost_per_million)
                 VALUES ('outbound-model', 'Outbound Model', '4.0', '0')",
                [],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        }

        insert_provider(&db, "provider-3", app_type, ProviderMeta::default())?;

        let state = build_state(db.clone());
        let usage = TokenUsage {
            input_tokens: 1_000_000,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            model: None,
            message_id: None,
        };

        // 路由接管场景：客户端请求 req-model（$2/M），代理实际发出 outbound-model
        // （$4/M），上游回显 resp-model。「按请求计价」必须锚定实际发出的模型。
        log_usage_internal(
            &state,
            "provider-3",
            app_type,
            "resp-model",
            "req-model",
            "outbound-model",
            usage,
            10,
            None,
            false,
            200,
            None,
        )
        .await;

        let conn = crate::database::lock_conn!(db.conn);
        let (model, request_model, total_cost): (String, String, String) = conn
            .query_row(
                "SELECT model, request_model, total_cost_usd
                 FROM proxy_request_logs WHERE provider_id = ?1",
                ["provider-3"],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        // model / request_model 列不受计价锚点影响
        assert_eq!(model, "resp-model");
        assert_eq!(request_model, "req-model");
        // 按 outbound-model（$4/M）计价，而不是 req-model（$2/M）或 resp-model（$1/M）
        assert_eq!(
            Decimal::from_str(&total_cost).unwrap(),
            Decimal::from_str("4").unwrap()
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_claude_desktop_inherits_claude_global_defaults() -> Result<(), AppError> {
        let db = Arc::new(Database::memory()?);

        // 全局计费配置只有 claude/codex/gemini 三行；claude-desktop 的
        // 全局默认必须继承 claude，而不是静默落回工厂默认（1 / response）
        db.set_default_cost_multiplier("claude", "1.5").await?;
        db.set_pricing_model_source("claude", "request").await?;

        let logger = UsageLogger::new(&db);
        let (multiplier, source) = logger
            .resolve_pricing_config("nonexistent-provider", "claude-desktop")
            .await;

        assert_eq!(multiplier, Decimal::from_str("1.5").unwrap());
        assert_eq!(source, "request");
        Ok(())
    }

    #[tokio::test]
    async fn test_log_usage_falls_back_to_global_defaults() -> Result<(), AppError> {
        let db = Arc::new(Database::memory()?);
        let app_type = "claude";

        db.set_default_cost_multiplier(app_type, "1.5").await?;
        db.set_pricing_model_source(app_type, "response").await?;
        seed_pricing(&db)?;

        let meta = ProviderMeta::default();
        insert_provider(&db, "provider-2", app_type, meta)?;

        let state = build_state(db.clone());
        let usage = TokenUsage {
            input_tokens: 1_000_000,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            model: None,
            message_id: None,
        };

        log_usage_internal(
            &state,
            "provider-2",
            app_type,
            "resp-model",
            "req-model",
            "req-model",
            usage,
            10,
            None,
            false,
            200,
            None,
        )
        .await;

        let conn = crate::database::lock_conn!(db.conn);
        let (total_cost, cost_multiplier): (String, String) = conn
            .query_row(
                "SELECT total_cost_usd, cost_multiplier
                 FROM proxy_request_logs WHERE provider_id = ?1",
                ["provider-2"],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| AppError::Database(e.to_string()))?;

        assert_eq!(
            Decimal::from_str(&cost_multiplier).unwrap(),
            Decimal::from_str("1.5").unwrap()
        );
        assert_eq!(
            Decimal::from_str(&total_cost).unwrap(),
            Decimal::from_str("1.5").unwrap()
        );
        Ok(())
    }

    // ===== 请求日志写入 =====

    const TRUNCATION_MARKER: &str = "…(truncated)";

    fn request_log_rows(db: &Database, provider_id: &str) -> Vec<Option<String>> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT error_message FROM proxy_request_logs WHERE provider_id = ?1")
            .unwrap();
        stmt.query_map([provider_id], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// 失败请求日志在阻塞线程池里异步写入：最多等 2 秒，直到出现至少一行。
    async fn settled_request_log_rows(db: &Database, provider_id: &str) -> Vec<Option<String>> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        loop {
            let rows = request_log_rows(db, provider_id);
            if !rows.is_empty() || tokio::time::Instant::now() >= deadline {
                return rows;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn error_row(provider_id: &str, error_message: String) -> ErrorLogRow {
        ErrorLogRow {
            provider_id: provider_id.to_string(),
            app_type: "claude".to_string(),
            model: "req-model".to_string(),
            status_code: 502,
            error_message,
            latency_ms: 7,
            is_streaming: true,
            session_id: Some("session-1".to_string()),
        }
    }

    #[test]
    fn truncate_error_message_keeps_short_messages_unchanged() {
        assert_eq!(truncate_error_message("boom".to_string(), 4096), "boom");
        let exact = "a".repeat(4096);
        assert_eq!(truncate_error_message(exact.clone(), 4096), exact);
    }

    #[test]
    fn truncate_error_message_cuts_ascii_at_the_limit() {
        let truncated = truncate_error_message("a".repeat(10_000), 4096);
        assert_eq!(truncated.len(), 4096 + TRUNCATION_MARKER.len());
        assert_eq!(
            truncated.strip_suffix(TRUNCATION_MARKER),
            Some(&*"a".repeat(4096))
        );
    }

    #[test]
    fn truncate_error_message_cuts_cjk_on_a_char_boundary() {
        // "错" 占 3 字节：4096 不是字符边界，截断点必须退到 4095。
        let truncated = truncate_error_message("错".repeat(5_000), 4096);
        let kept = truncated
            .strip_suffix(TRUNCATION_MARKER)
            .expect("truncation marker");
        assert_eq!(kept.len(), 4095);
        assert!(kept.chars().all(|c| c == '错'));
        assert!(truncated.len() <= 4096 + TRUNCATION_MARKER.len());
    }

    #[tokio::test]
    async fn error_row_is_not_written_when_logging_is_disabled() {
        let db = Arc::new(Database::memory().unwrap());
        let state = build_state(db.clone());
        state.config.write().await.enable_logging = false;

        spawn_log_error_row(&state, error_row("disabled-provider", "boom".to_string()));

        // 用一行开启日志后写入的行确认阻塞线程池已经跑过，再断言关闭时那行不存在。
        state.config.write().await.enable_logging = true;
        spawn_log_error_row(&state, error_row("enabled-provider", "boom".to_string()));
        assert_eq!(
            settled_request_log_rows(&db, "enabled-provider")
                .await
                .len(),
            1
        );
        assert!(request_log_rows(&db, "disabled-provider").is_empty());
    }

    #[tokio::test]
    async fn error_row_stores_a_truncated_message() {
        let db = Arc::new(Database::memory().unwrap());
        let state = build_state(db.clone());

        spawn_log_error_row(&state, error_row("provider-err", "x".repeat(100 * 1024)));

        let rows = settled_request_log_rows(&db, "provider-err").await;
        assert_eq!(rows.len(), 1);
        let message = rows[0].as_deref().expect("error_message");
        assert_eq!(
            message.len(),
            MAX_LOGGED_ERROR_MESSAGE_BYTES + TRUNCATION_MARKER.len()
        );
        assert!(message.ends_with(TRUNCATION_MARKER));

        let conn = db.conn.lock().unwrap();
        let (app_type, model, status, latency, streaming, session): (
            String,
            String,
            i64,
            i64,
            i64,
            Option<String>,
        ) = conn
            .query_row(
                "SELECT app_type, model, status_code, latency_ms, is_streaming, session_id
                 FROM proxy_request_logs WHERE provider_id = 'provider-err'",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(
            (
                app_type.as_str(),
                model.as_str(),
                status,
                latency,
                streaming
            ),
            ("claude", "req-model", 502, 7, 1)
        );
        assert_eq!(session.as_deref(), Some("session-1"));
    }

    #[tokio::test]
    async fn log_usage_internal_writes_nothing_when_logging_is_disabled() {
        let db = Arc::new(Database::memory().unwrap());
        let state = build_state(db.clone());
        state.config.write().await.enable_logging = false;

        log_usage_internal(
            &state,
            "provider-off",
            "claude",
            "resp-model",
            "req-model",
            "req-model",
            TokenUsage {
                input_tokens: 10,
                output_tokens: 5,
                ..TokenUsage::default()
            },
            10,
            None,
            false,
            200,
            None,
        )
        .await;

        assert!(request_log_rows(&db, "provider-off").is_empty());
    }

    // ===== SSE usage 收集 =====

    const CLAUDE_STREAM_FIXTURE: &str = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_01FixtureClaude\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-sonnet-4-5-20250929\",\"content\":[],\"stop_reason\":null,\"stop_sequence\":null,\"usage\":{\"input_tokens\":2095,\"cache_creation_input_tokens\":0,\"cache_read_input_tokens\":12800,\"output_tokens\":1}}}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: ping\n",
        "data: {\"type\": \"ping\"}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\" world\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":503}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n",
    );

    /// OpenAI 兼容上游（stream_options.include_usage）在每个 chunk 都带 `"usage":null`。
    const OPENAI_STREAM_WITH_NULL_USAGE_FIXTURE: &str = concat!(
        "data: {\"id\":\"chatcmpl-fixture\",\"object\":\"chat.completion.chunk\",\"created\":1735689600,\"model\":\"gpt-4o-2024-08-06\",\"system_fingerprint\":\"fp_fixture\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\",\"refusal\":null},\"logprobs\":null,\"finish_reason\":null}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-fixture\",\"object\":\"chat.completion.chunk\",\"created\":1735689600,\"model\":\"gpt-4o-2024-08-06\",\"system_fingerprint\":\"fp_fixture\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hel\"},\"logprobs\":null,\"finish_reason\":null}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-fixture\",\"object\":\"chat.completion.chunk\",\"created\":1735689600,\"model\":\"gpt-4o-2024-08-06\",\"system_fingerprint\":\"fp_fixture\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"lo\"},\"logprobs\":null,\"finish_reason\":null}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-fixture\",\"object\":\"chat.completion.chunk\",\"created\":1735689600,\"model\":\"gpt-4o-2024-08-06\",\"system_fingerprint\":\"fp_fixture\",\"choices\":[{\"index\":0,\"delta\":{},\"logprobs\":null,\"finish_reason\":\"stop\"}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-fixture\",\"object\":\"chat.completion.chunk\",\"created\":1735689600,\"model\":\"gpt-4o-2024-08-06\",\"system_fingerprint\":\"fp_fixture\",\"choices\":[],\"usage\":{\"prompt_tokens\":1200,\"completion_tokens\":85,\"total_tokens\":1285,\"prompt_tokens_details\":{\"cached_tokens\":1024,\"audio_tokens\":0},\"completion_tokens_details\":{\"reasoning_tokens\":0,\"audio_tokens\":0}}}\n\n",
        "data: [DONE]\n\n",
    );

    const OPENAI_STREAM_FIXTURE: &str = concat!(
        "data: {\"id\":\"chatcmpl-fixture\",\"object\":\"chat.completion.chunk\",\"created\":1735689600,\"model\":\"gpt-4o-2024-08-06\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\n",
        "data: {\"id\":\"chatcmpl-fixture\",\"object\":\"chat.completion.chunk\",\"created\":1735689600,\"model\":\"gpt-4o-2024-08-06\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Hello\"},\"finish_reason\":null}]}\n\n",
        "data: {\"id\":\"chatcmpl-fixture\",\"object\":\"chat.completion.chunk\",\"created\":1735689600,\"model\":\"gpt-4o-2024-08-06\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: {\"id\":\"chatcmpl-fixture\",\"object\":\"chat.completion.chunk\",\"created\":1735689600,\"model\":\"gpt-4o-2024-08-06\",\"choices\":[],\"usage\":{\"prompt_tokens\":1200,\"completion_tokens\":85,\"total_tokens\":1285,\"prompt_tokens_details\":{\"cached_tokens\":1024}}}\n\n",
        "data: [DONE]\n\n",
    );

    /// OpenAI 兼容上游：内容 chunk 带 `"model"` 与 `"usage":null`，末尾 usage chunk
    /// 不带 `"model"`。
    const OPENAI_STREAM_FINAL_CHUNK_WITHOUT_MODEL_FIXTURE: &str = concat!(
        "data: {\"id\":\"chatcmpl-nomodel\",\"object\":\"chat.completion.chunk\",\"model\":\"upstream-real-model\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"Hi\"},\"finish_reason\":null}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-nomodel\",\"object\":\"chat.completion.chunk\",\"model\":\"upstream-real-model\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"!\"},\"finish_reason\":null}],\"usage\":null}\n\n",
        "data: {\"id\":\"chatcmpl-nomodel\",\"object\":\"chat.completion.chunk\",\"model\":\"upstream-real-model\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":null}\n\n",
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":2,\"total_tokens\":12}}\n\n",
        "data: [DONE]\n\n",
    );

    const CODEX_RESPONSES_STREAM_FIXTURE: &str = concat!(
        "event: response.created\n",
        "data: {\"type\":\"response.created\",\"sequence_number\":0,\"response\":{\"id\":\"resp_fixture\",\"object\":\"response\",\"created_at\":1735689600,\"status\":\"in_progress\",\"model\":\"gpt-5-codex\",\"output\":[],\"usage\":null}}\n\n",
        "event: response.in_progress\n",
        "data: {\"type\":\"response.in_progress\",\"sequence_number\":1,\"response\":{\"id\":\"resp_fixture\",\"object\":\"response\",\"created_at\":1735689600,\"status\":\"in_progress\",\"model\":\"gpt-5-codex\",\"output\":[],\"usage\":null}}\n\n",
        "event: response.output_item.added\n",
        "data: {\"type\":\"response.output_item.added\",\"sequence_number\":2,\"output_index\":0,\"item\":{\"id\":\"msg_fixture\",\"type\":\"message\",\"status\":\"in_progress\",\"content\":[],\"role\":\"assistant\"}}\n\n",
        "event: response.output_text.delta\n",
        "data: {\"type\":\"response.output_text.delta\",\"sequence_number\":3,\"item_id\":\"msg_fixture\",\"output_index\":0,\"content_index\":0,\"delta\":\"Hi\"}\n\n",
        "event: response.output_text.done\n",
        "data: {\"type\":\"response.output_text.done\",\"sequence_number\":4,\"item_id\":\"msg_fixture\",\"output_index\":0,\"content_index\":0,\"text\":\"Hi\"}\n\n",
        "event: response.completed\n",
        "data: {\"type\":\"response.completed\",\"sequence_number\":5,\"response\":{\"id\":\"resp_fixture\",\"object\":\"response\",\"created_at\":1735689600,\"status\":\"completed\",\"model\":\"gpt-5-codex\",\"output\":[{\"id\":\"msg_fixture\",\"type\":\"message\",\"status\":\"completed\",\"content\":[{\"type\":\"output_text\",\"text\":\"Hi\",\"annotations\":[]}],\"role\":\"assistant\"}],\"usage\":{\"input_tokens\":5000,\"input_tokens_details\":{\"cached_tokens\":4096},\"output_tokens\":300,\"output_tokens_details\":{\"reasoning_tokens\":128},\"total_tokens\":5300}}}\n\n",
    );

    /// Gemini 每个 chunk 都带累计的 usageMetadata。
    const GEMINI_STREAM_FIXTURE: &str = concat!(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Hel\"}],\"role\":\"model\"},\"index\":0}],\"usageMetadata\":{\"promptTokenCount\":812,\"candidatesTokenCount\":3,\"totalTokenCount\":915,\"cachedContentTokenCount\":512,\"thoughtsTokenCount\":100},\"modelVersion\":\"gemini-2.5-pro\",\"responseId\":\"resp-gemini-fixture\"}\r\n\r\n",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"lo\"}],\"role\":\"model\"},\"index\":0}],\"usageMetadata\":{\"promptTokenCount\":812,\"candidatesTokenCount\":40,\"totalTokenCount\":952,\"cachedContentTokenCount\":512,\"thoughtsTokenCount\":100},\"modelVersion\":\"gemini-2.5-pro\",\"responseId\":\"resp-gemini-fixture\"}\r\n\r\n",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"!\"}],\"role\":\"model\"},\"finishReason\":\"STOP\",\"index\":0}],\"usageMetadata\":{\"promptTokenCount\":812,\"candidatesTokenCount\":120,\"totalTokenCount\":1032,\"cachedContentTokenCount\":512,\"thoughtsTokenCount\":100},\"modelVersion\":\"gemini-2.5-pro\",\"responseId\":\"resp-gemini-fixture\"}\r\n\r\n",
    );

    #[test]
    fn first_and_last_retention_keeps_only_the_first_and_latest_event() {
        let collector = SseUsageCollector::new(
            Instant::now(),
            None,
            UsageRetention::FirstAndLast,
            |_, _| {},
        );
        for n in 0..5 {
            collector.push(serde_json::json!({ "n": n }));
        }
        assert_eq!(
            *collector.events(),
            [serde_json::json!({ "n": 0 }), serde_json::json!({ "n": 4 })]
        );
    }

    struct CollectedUsage {
        events: Vec<Value>,
        first_token_ms: Option<u64>,
        latency_ms: u64,
    }

    impl CollectedUsage {
        /// (input, output, cache_read, cache_creation, usage.model, 归因模型)
        fn parsed(
            &self,
            config: &UsageParserConfig,
        ) -> (u32, u32, u32, u32, Option<String>, String) {
            let usage = (config.stream_parser)(&self.events).expect("usage");
            let model = (config.model_extractor)(&self.events, "fallback-model");
            (
                usage.input_tokens,
                usage.output_tokens,
                usage.cache_read_tokens,
                usage.cache_creation_tokens,
                usage.model,
                model,
            )
        }
    }

    /// 把 SSE 夹具切成 37 字节的小块，模拟跨行、跨事件边界的网络分包。
    fn sse_chunks(sse: &'static str) -> impl Stream<Item = Result<Bytes, std::io::Error>> + Send {
        futures::stream::iter(
            sse.as_bytes()
                .chunks(37)
                .map(|chunk| Ok(Bytes::from_static(chunk)))
                .collect::<Vec<_>>(),
        )
    }

    async fn collect_usage(
        stream: impl Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static,
        config: &UsageParserConfig,
    ) -> CollectedUsage {
        let start_time = Instant::now();
        let sink = Arc::new(Mutex::new(None));
        let collector = {
            let sink = sink.clone();
            SseUsageCollector::new(
                start_time,
                config.stream_event_filter,
                config.usage_retention,
                move |events, first_token_ms| {
                    *sink.lock().unwrap() = Some(CollectedUsage {
                        events,
                        first_token_ms,
                        latency_ms: start_time.elapsed().as_millis() as u64,
                    });
                },
            )
        };
        let items: Vec<_> = create_logged_passthrough_stream(
            stream,
            "Test",
            Some(collector),
            no_timeouts(),
            None,
            None,
        )
        .collect()
        .await;
        assert!(items.iter().all(Result::is_ok));
        let collected = sink.lock().unwrap().take();
        collected.expect("collector finished")
    }

    #[tokio::test]
    async fn claude_stream_usage_matches_recorded_values() {
        use crate::proxy::handler_config::CLAUDE_PARSER_CONFIG;

        let collected =
            collect_usage(sse_chunks(CLAUDE_STREAM_FIXTURE), &CLAUDE_PARSER_CONFIG).await;

        assert_eq!(
            collected.parsed(&CLAUDE_PARSER_CONFIG),
            (
                2095,
                503,
                12800,
                0,
                Some("claude-sonnet-4-5-20250929".to_string()),
                "claude-sonnet-4-5-20250929".to_string()
            )
        );
        // Claude 需要 message_start 与 message_delta 两个事件
        assert_eq!(collected.events.len(), 2);
    }

    #[tokio::test]
    async fn openai_stream_usage_matches_recorded_values_with_and_without_null_usage_noise() {
        use crate::proxy::handler_config::OPENAI_PARSER_CONFIG;

        for fixture in [OPENAI_STREAM_WITH_NULL_USAGE_FIXTURE, OPENAI_STREAM_FIXTURE] {
            let collected = collect_usage(sse_chunks(fixture), &OPENAI_PARSER_CONFIG).await;
            assert_eq!(
                collected.parsed(&OPENAI_PARSER_CONFIG),
                (
                    1200,
                    85,
                    1024,
                    0,
                    Some("gpt-4o-2024-08-06".to_string()),
                    "gpt-4o-2024-08-06".to_string()
                )
            );
            // 中间 `"usage":null` 的 chunk 不解析，只留下首个 data 事件与末尾的 usage chunk
            assert_eq!(collected.events.len(), 2);
            assert!(collected.events[1]["usage"].is_object());
        }
    }

    #[tokio::test]
    async fn openai_stream_model_falls_back_to_first_chunk_when_usage_chunk_has_no_model() {
        use crate::proxy::handler_config::OPENAI_PARSER_CONFIG;

        let collected = collect_usage(
            sse_chunks(OPENAI_STREAM_FINAL_CHUNK_WITHOUT_MODEL_FIXTURE),
            &OPENAI_PARSER_CONFIG,
        )
        .await;

        assert_eq!(
            collected.parsed(&OPENAI_PARSER_CONFIG),
            (10, 2, 0, 0, None, "upstream-real-model".to_string())
        );
        assert!(collected.events.len() <= 2, "{:?}", collected.events);
    }

    #[test]
    fn all_retention_keeps_only_events_matching_the_filter() {
        use crate::proxy::handler_config::claude_stream_usage_event_filter;

        let collector = SseUsageCollector::new(
            Instant::now(),
            Some(claude_stream_usage_event_filter),
            UsageRetention::All,
            |_, _| {},
        );

        assert!(!collector.observe_data(r#"{"type":"ping"}"#));
        assert!(collector.observe_data(r#"{"type":"message_start","message":{}}"#));
        assert!(!collector.observe_data(r#"{"type":"content_block_stop","index":0}"#));
        assert_eq!(
            *collector.events(),
            [serde_json::json!({"type": "message_start", "message": {}})]
        );
        assert!(collector.inner.first_data_event_time.get().is_some());
    }

    #[tokio::test]
    async fn codex_responses_stream_usage_matches_recorded_values() {
        use crate::proxy::handler_config::CODEX_PARSER_CONFIG;

        let collected = collect_usage(
            sse_chunks(CODEX_RESPONSES_STREAM_FIXTURE),
            &CODEX_PARSER_CONFIG,
        )
        .await;

        assert_eq!(
            collected.parsed(&CODEX_PARSER_CONFIG),
            (
                5000,
                300,
                4096,
                0,
                Some("gpt-5-codex".to_string()),
                "gpt-5-codex".to_string()
            )
        );
        // 首个 data 事件（response.created）与终止事件
        let types: Vec<_> = collected
            .events
            .iter()
            .map(|event| event["type"].as_str())
            .collect();
        assert_eq!(
            types,
            [Some("response.created"), Some("response.completed")]
        );
    }

    #[tokio::test]
    async fn gemini_stream_usage_matches_recorded_values() {
        use crate::proxy::handler_config::GEMINI_PARSER_CONFIG;

        let collected =
            collect_usage(sse_chunks(GEMINI_STREAM_FIXTURE), &GEMINI_PARSER_CONFIG).await;

        assert_eq!(
            collected.parsed(&GEMINI_PARSER_CONFIG),
            (
                812,
                220,
                512,
                0,
                Some("gemini-2.5-pro".to_string()),
                "gemini-2.5-pro".to_string()
            )
        );
        // 每个 chunk 都带累计 usage：只保留首尾两个
        let totals: Vec<_> = collected
            .events
            .iter()
            .map(|event| event["usageMetadata"]["totalTokenCount"].as_u64())
            .collect();
        assert_eq!(totals, [Some(915), Some(1032)]);
    }

    #[tokio::test]
    async fn first_token_ms_comes_from_the_first_data_event() {
        use crate::proxy::handler_config::OPENAI_PARSER_CONFIG;

        let events: Vec<&'static str> = OPENAI_STREAM_FIXTURE.split_inclusive("\n\n").collect();
        let delayed = futures::stream::iter(events).then(|event| async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            Ok(Bytes::from_static(event.as_bytes()))
        });

        let collected = collect_usage(delayed, &OPENAI_PARSER_CONFIG).await;

        // 用量只在最后一个 chunk 出现，但首包时间应取第一个 data 事件
        let first_token_ms = collected.first_token_ms.expect("first_token_ms");
        assert!(
            first_token_ms + 150 <= collected.latency_ms,
            "first_token_ms={first_token_ms}, latency_ms={}",
            collected.latency_ms
        );
    }
}
