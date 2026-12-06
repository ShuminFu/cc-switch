use rquickjs::{Context, Ctx, Function, Runtime};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use url::{Host, Url};

use crate::error::AppError;

/// 用量脚本沙箱的资源上限（每个 JS 阶段独立计时、独立内存配额）
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScriptLimits {
    /// 单个 JS 阶段（请求配置 / extractor）的最长执行时间
    stage_timeout: Duration,
    /// QuickJS 运行时堆内存上限
    memory_bytes: usize,
    /// HTTP 响应体最大字节数
    max_response_bytes: usize,
}

impl ScriptLimits {
    pub(crate) fn for_timeout(timeout_secs: u64) -> Self {
        Self {
            stage_timeout: Duration::from_secs(timeout_secs.clamp(2, 10)),
            memory_bytes: 64 * 1024 * 1024,
            max_response_bytes: 2 * 1024 * 1024,
        }
    }
}

/// 执行用量查询脚本
pub async fn execute_usage_script(
    script_code: &str,
    api_key: &str,
    base_url: &str,
    timeout_secs: u64,
    access_token: Option<&str>,
    user_id: Option<&str>,
    template_type: Option<&str>,
) -> Result<Value, AppError> {
    // 使用全局 HTTP 客户端（已包含代理配置）
    let client = crate::proxy::http_client::get();
    execute_usage_script_with(
        &client,
        &ScriptLimits::for_timeout(timeout_secs),
        script_code,
        api_key,
        base_url,
        timeout_secs,
        access_token,
        user_id,
        template_type,
    )
    .await
}

/// 以指定 HTTP 客户端和资源上限执行用量查询脚本
#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_usage_script_with(
    client: &reqwest::Client,
    limits: &ScriptLimits,
    script_code: &str,
    api_key: &str,
    base_url: &str,
    timeout_secs: u64,
    access_token: Option<&str>,
    user_id: Option<&str>,
    template_type: Option<&str>,
) -> Result<Value, AppError> {
    let limits = *limits;

    // 检测是否为自定义模板模式
    // 优先使用前端传递的 template_type
    let is_custom_template = template_type.map(|t| t == "custom").unwrap_or(false);

    // 1. 替换模板变量，避免泄露敏感信息
    let script_with_vars =
        build_script_with_vars(script_code, api_key, base_url, access_token, user_id);

    // 2. 验证 base_url 的安全性（仅当提供了 base_url 时）
    // 自定义模板模式下，用户可能不使用模板变量，而是直接在脚本中写完整 URL
    if should_validate_base_url(base_url, is_custom_template) {
        validate_base_url(base_url)?;
    }

    // 3. 在阻塞线程池中提取 request 配置，避免脚本长时间占用异步 worker
    let request_config = {
        let script = script_with_vars.clone();
        run_js_stage(limits.stage_timeout, move || {
            eval_request_config(&script, &limits)
        })
        .await?
    };

    // 4. 解析 request 配置
    let request: RequestConfig = serde_json::from_str(&request_config).map_err(|e| {
        AppError::localized(
            "usage_script.request_format_invalid",
            format!("request 配置格式错误: {e}"),
            format!("Invalid request config format: {e}"),
        )
    })?;

    // 5. 验证请求 URL（HTTPS 强制 + 同源检查）
    validate_request_url(&request.url, base_url, is_custom_template)?;

    // 6. 发送 HTTP 请求
    let response_data =
        send_http_request(client, &request, timeout_secs, limits.max_response_bytes).await?;

    // 7. 在阻塞线程池中执行 extractor
    let result: Value = run_js_stage(limits.stage_timeout, move || {
        run_extractor(&script_with_vars, &response_data, &limits)
    })
    .await?;

    // 8. 验证返回值格式
    validate_result(&result)?;

    Ok(result)
}

/// 等待 JS 阶段时在 `stage_timeout` 之外额外给予的宽限时间
const STAGE_JOIN_GRACE: Duration = Duration::from_secs(1);

/// 超时后被放弃、但阻塞线程仍在执行的 JS 阶段数量上限。
///
/// 只限制被放弃的阶段：正常阶段毫秒级完成，托盘可能并行查询多个供应商，
/// 限制全部运行中的阶段会误拒正常查询。
const MAX_ABANDONED_JS_STAGES: usize = 2;

static ABANDONED_JS_STAGES: AbandonedStages = AbandonedStages::new(MAX_ABANDONED_JS_STAGES);

/// 统计超时后仍占用阻塞线程的 JS 阶段，达到上限后拒绝启动新阶段。
struct AbandonedStages {
    count: AtomicUsize,
    max: usize,
}

impl AbandonedStages {
    const fn new(max: usize) -> Self {
        Self {
            count: AtomicUsize::new(0),
            max,
        }
    }

    fn is_full(&self) -> bool {
        self.count.load(Ordering::Acquire) >= self.max
    }
}

const STAGE_RUNNING: u8 = 0;
const STAGE_DONE: u8 = 1;
const STAGE_ABANDONED: u8 = 2;

/// 随阶段闭包一起移入阻塞线程：阶段返回、panic，或任务在开始前被取消而丢弃
/// 闭包时都会 Drop；若该阶段已被计为放弃，此时才从计数中移除。
struct StageCompletion {
    state: Arc<AtomicU8>,
    abandoned: &'static AbandonedStages,
}

impl Drop for StageCompletion {
    fn drop(&mut self) {
        if self.state.swap(STAGE_DONE, Ordering::AcqRel) == STAGE_ABANDONED {
            self.abandoned.count.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// 在 tokio 阻塞线程池中运行一个 JS 阶段（rquickjs Runtime 为 !Send，须在闭包内创建）。
///
/// 中断处理器只在执行 JS 字节码时被调用，正则回溯、对超长类数组对象调用
/// `Array.prototype.indexOf` 等原生循环无法被它打断，因此等待本身也设上限：
/// 超过 `stage_timeout` + 宽限时间即报告超时并放弃结果（已在运行的阻塞线程
/// 无法被强行终止，尚未开始的任务会被取消）。被放弃且仍在运行的阶段最多
/// [`MAX_ABANDONED_JS_STAGES`] 个，达到上限时直接报错而不再启动新阶段，避免
/// 反复查询把 CPU 和共享的阻塞线程池耗尽。
async fn run_js_stage<T, F>(stage_timeout: Duration, stage: F) -> Result<T, AppError>
where
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
    T: Send + 'static,
{
    run_js_stage_in(&ABANDONED_JS_STAGES, stage_timeout, stage).await
}

async fn run_js_stage_in<T, F>(
    abandoned: &'static AbandonedStages,
    stage_timeout: Duration,
    stage: F,
) -> Result<T, AppError>
where
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
    T: Send + 'static,
{
    if abandoned.is_full() {
        return Err(script_busy_error());
    }

    let state = Arc::new(AtomicU8::new(STAGE_RUNNING));
    let completion = StageCompletion {
        state: state.clone(),
        abandoned,
    };
    let mut task = tokio::task::spawn_blocking(move || {
        let _completion = completion;
        stage()
    });
    match tokio::time::timeout(stage_timeout + STAGE_JOIN_GRACE, &mut task).await {
        Ok(joined) => joined.map_err(|e| {
            AppError::localized(
                "usage_script.runtime_task_failed",
                format!("JS 运行时任务失败: {e}"),
                format!("JS runtime task failed: {e}"),
            )
        })?,
        Err(_) => {
            task.abort();
            // 先计数再标记：StageCompletion 只会撤销已经计入的放弃，计数不会下溢
            abandoned.count.fetch_add(1, Ordering::AcqRel);
            if state
                .compare_exchange(
                    STAGE_RUNNING,
                    STAGE_ABANDONED,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_err()
            {
                abandoned.count.fetch_sub(1, Ordering::AcqRel);
            }
            Err(script_timeout_error())
        }
    }
}

fn script_busy_error() -> AppError {
    AppError::localized(
        "usage_script.busy",
        "之前超时的用量脚本仍在运行，请稍后再试",
        "Previous usage scripts are still running after timing out; try again later",
    )
}

fn script_timeout_error() -> AppError {
    AppError::localized(
        "usage_script.timeout",
        "脚本执行超时",
        "Script execution timed out",
    )
}

/// 创建带内存上限和执行截止时间的 QuickJS 运行时。
///
/// 不调用 `set_max_stack_size`：QuickJS 默认的 256 KiB JS 栈上限已能让无限递归
/// 抛出 RangeError，且在 tokio 阻塞线程（2 MiB 栈）上是安全的。
fn new_limited_runtime(
    limits: &ScriptLimits,
    interrupted: Arc<AtomicBool>,
) -> Result<Runtime, AppError> {
    let runtime = Runtime::new().map_err(|e| {
        AppError::localized(
            "usage_script.runtime_create_failed",
            format!("创建 JS 运行时失败: {e}"),
            format!("Failed to create JS runtime: {e}"),
        )
    })?;
    runtime.set_memory_limit(limits.memory_bytes);

    let deadline = Instant::now() + limits.stage_timeout;
    runtime.set_interrupt_handler(Some(Box::new(move || {
        let hit = Instant::now() >= deadline;
        if hit {
            interrupted.store(true, Ordering::Relaxed);
        }
        hit
    })));

    Ok(runtime)
}

/// 被中断处理器终止的阶段统一报告为超时，覆盖中断引发的任何下游错误
fn finish_js_stage<T>(
    result: Result<T, AppError>,
    interrupted: &AtomicBool,
) -> Result<T, AppError> {
    result.map_err(|e| {
        if interrupted.load(Ordering::Relaxed) {
            script_timeout_error()
        } else {
            e
        }
    })
}

/// 将 QuickJS 错误映射为 AppError：内存超限单独识别，其余交给 `fallback`
fn map_js_error(
    ctx: &Ctx<'_>,
    err: rquickjs::Error,
    fallback: impl FnOnce(rquickjs::Error) -> AppError,
) -> AppError {
    let out_of_memory = match &err {
        rquickjs::Error::Allocation => true,
        rquickjs::Error::Exception => ctx
            .catch()
            .as_exception()
            .and_then(|exception| exception.message())
            .is_some_and(|message| message.contains("out of memory")),
        _ => false,
    };

    if out_of_memory {
        AppError::localized(
            "usage_script.memory_limit",
            "脚本内存超出限制",
            "Script exceeded memory limit",
        )
    } else {
        fallback(err)
    }
}

/// 执行脚本并提取 request 配置，返回其 JSON 字符串
fn eval_request_config(script: &str, limits: &ScriptLimits) -> Result<String, AppError> {
    let interrupted = Arc::new(AtomicBool::new(false));
    let runtime = new_limited_runtime(limits, interrupted.clone())?;
    let context = Context::full(&runtime).map_err(|e| {
        AppError::localized(
            "usage_script.context_create_failed",
            format!("创建 JS 上下文失败: {e}"),
            format!("Failed to create JS context: {e}"),
        )
    })?;

    let result = context.with(|ctx| {
        // 执行用户代码，获取配置对象
        let config: rquickjs::Object = ctx.eval(script).map_err(|e| {
            map_js_error(&ctx, e, |e| {
                AppError::localized(
                    "usage_script.config_parse_failed",
                    format!("解析配置失败: {e}"),
                    format!("Failed to parse config: {e}"),
                )
            })
        })?;

        // 提取 request 配置
        let request: rquickjs::Object = config.get("request").map_err(|e| {
            AppError::localized(
                "usage_script.request_missing",
                format!("缺少 request 配置: {e}"),
                format!("Missing request config: {e}"),
            )
        })?;

        // 将 request 转换为 JSON 字符串
        let request_json: String = ctx
            .json_stringify(request)
            .map_err(|e| {
                AppError::localized(
                    "usage_script.request_serialize_failed",
                    format!("序列化 request 失败: {e}"),
                    format!("Failed to serialize request: {e}"),
                )
            })?
            .ok_or_else(|| {
                AppError::localized(
                    "usage_script.serialize_none",
                    "序列化返回 None",
                    "Serialization returned None",
                )
            })?
            .get()
            .map_err(|e| {
                AppError::localized(
                    "usage_script.get_string_failed",
                    format!("获取字符串失败: {e}"),
                    format!("Failed to get string: {e}"),
                )
            })?;

        Ok::<_, AppError>(request_json)
    });

    finish_js_stage(result, &interrupted)
}

/// 重新执行脚本，以响应数据调用 extractor 并返回其结果
fn run_extractor(script: &str, response: &str, limits: &ScriptLimits) -> Result<Value, AppError> {
    let interrupted = Arc::new(AtomicBool::new(false));
    let runtime = new_limited_runtime(limits, interrupted.clone())?;
    let context = Context::full(&runtime).map_err(|e| {
        AppError::localized(
            "usage_script.context_create_failed",
            format!("创建 JS 上下文失败: {e}"),
            format!("Failed to create JS context: {e}"),
        )
    })?;

    let result = context.with(|ctx| {
        // 重新 eval 获取配置对象
        let config: rquickjs::Object = ctx.eval(script).map_err(|e| {
            map_js_error(&ctx, e, |e| {
                AppError::localized(
                    "usage_script.config_reparse_failed",
                    format!("重新解析配置失败: {e}"),
                    format!("Failed to re-parse config: {e}"),
                )
            })
        })?;

        // 提取 extractor 函数
        let extractor: Function = config.get("extractor").map_err(|e| {
            AppError::localized(
                "usage_script.extractor_missing",
                format!("缺少 extractor 函数: {e}"),
                format!("Missing extractor function: {e}"),
            )
        })?;

        // 将响应数据转换为 JS 值
        let response_js: rquickjs::Value = ctx.json_parse(response).map_err(|e| {
            map_js_error(&ctx, e, |e| {
                AppError::localized(
                    "usage_script.response_parse_failed",
                    format!("解析响应 JSON 失败: {e}"),
                    format!("Failed to parse response JSON: {e}"),
                )
            })
        })?;

        // 调用 extractor(response)
        let result_js: rquickjs::Value = extractor.call((response_js,)).map_err(|e| {
            map_js_error(&ctx, e, |e| {
                AppError::localized(
                    "usage_script.extractor_exec_failed",
                    format!("执行 extractor 失败: {e}"),
                    format!("Failed to execute extractor: {e}"),
                )
            })
        })?;

        // 转换为 JSON 字符串
        let result_json: String = ctx
            .json_stringify(result_js)
            .map_err(|e| {
                AppError::localized(
                    "usage_script.result_serialize_failed",
                    format!("序列化结果失败: {e}"),
                    format!("Failed to serialize result: {e}"),
                )
            })?
            .ok_or_else(|| {
                AppError::localized(
                    "usage_script.serialize_none",
                    "序列化返回 None",
                    "Serialization returned None",
                )
            })?
            .get()
            .map_err(|e| {
                AppError::localized(
                    "usage_script.get_string_failed",
                    format!("获取字符串失败: {e}"),
                    format!("Failed to get string: {e}"),
                )
            })?;

        // 解析为 serde_json::Value
        serde_json::from_str(&result_json).map_err(|e| {
            AppError::localized(
                "usage_script.json_parse_failed",
                format!("JSON 解析失败: {e}"),
                format!("JSON parse failed: {e}"),
            )
        })
    });

    finish_js_stage(result, &interrupted)
}

/// 请求配置结构
#[derive(Debug, serde::Deserialize)]
struct RequestConfig {
    url: String,
    method: String,
    #[serde(default)]
    headers: HashMap<String, String>,
    #[serde(default)]
    body: Option<String>,
}

/// 发送 HTTP 请求
async fn send_http_request(
    client: &reqwest::Client,
    config: &RequestConfig,
    timeout_secs: u64,
    max_response_bytes: usize,
) -> Result<String, AppError> {
    // 约束超时范围，防止异常配置导致长时间阻塞（最小 2 秒，最大 30 秒）
    let request_timeout = std::time::Duration::from_secs(timeout_secs.clamp(2, 30));

    // 严格校验 HTTP 方法，非法值不回退为 GET
    let method: reqwest::Method = config.method.parse().map_err(|_| {
        AppError::localized(
            "usage_script.invalid_http_method",
            format!("不支持的 HTTP 方法: {}", config.method),
            format!("Unsupported HTTP method: {}", config.method),
        )
    })?;

    let mut req = client
        .request(method.clone(), &config.url)
        .timeout(request_timeout);

    // 添加请求头
    for (k, v) in &config.headers {
        req = req.header(k, v);
    }

    // 添加请求体
    if let Some(body) = &config.body {
        req = req.body(body.clone());
    }

    // 发送请求
    let resp = req.send().await.map_err(|e| {
        AppError::localized(
            "usage_script.request_failed",
            format!("请求失败: {e}"),
            format!("Request failed: {e}"),
        )
    })?;

    let status = resp.status();
    if status.is_success() && resp.content_length() > Some(max_response_bytes as u64) {
        return Err(response_too_large_error(max_response_bytes));
    }

    // 错误响应体只用于生成预览，超出上限时截断即可，仍按 http_error 报告
    let (text, truncated) = read_body_limited(resp, max_response_bytes).await?;

    if !status.is_success() {
        let preview = if text.len() > 200 {
            let mut safe_cut = 200usize;
            while !text.is_char_boundary(safe_cut) {
                safe_cut = safe_cut.saturating_sub(1);
            }
            format!("{}...", &text[..safe_cut])
        } else {
            text.clone()
        };
        return Err(AppError::localized(
            "usage_script.http_error",
            format!("HTTP {status} : {preview}"),
            format!("HTTP {status} : {preview}"),
        ));
    }

    if truncated {
        return Err(response_too_large_error(max_response_bytes));
    }

    Ok(text)
}

/// 分块读取响应体，最多保留 `max_bytes` 字节；返回（文本，是否超出上限）
async fn read_body_limited(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> Result<(String, bool), AppError> {
    let read_failed = |e: reqwest::Error| {
        AppError::localized(
            "usage_script.read_response_failed",
            format!("读取响应失败: {e}"),
            format!("Failed to read response: {e}"),
        )
    };
    let content_type = resp.headers().get(http::header::CONTENT_TYPE).cloned();
    let mut body: Vec<u8> = Vec::new();
    let mut truncated = false;

    while let Some(chunk) = resp.chunk().await.map_err(read_failed)? {
        let remaining = max_bytes - body.len();
        if chunk.len() > remaining {
            body.extend_from_slice(&chunk[..remaining]);
            truncated = true;
            break;
        }
        body.extend_from_slice(&chunk);
    }

    // 用已读取的字节重建响应再调用 text()，保持原有解码语义：
    // 优先 Content-Type 中的 charset，BOM 嗅探，非法序列替换为 U+FFFD
    let mut buffered = http::Response::new(body);
    if let Some(content_type) = content_type {
        buffered
            .headers_mut()
            .insert(http::header::CONTENT_TYPE, content_type);
    }
    let text = reqwest::Response::from(buffered)
        .text()
        .await
        .map_err(read_failed)?;
    Ok((text, truncated))
}

fn response_too_large_error(max_bytes: usize) -> AppError {
    AppError::localized(
        "usage_script.response_too_large",
        format!("响应体超过 {max_bytes} 字节上限"),
        format!("Response body exceeds the {max_bytes}-byte limit"),
    )
}

/// 验证脚本返回值（支持单对象或数组）
fn validate_result(result: &Value) -> Result<(), AppError> {
    // 如果是数组，验证每个元素
    if let Some(arr) = result.as_array() {
        if arr.is_empty() {
            return Err(AppError::localized(
                "usage_script.empty_array",
                "脚本返回的数组不能为空",
                "Script returned empty array",
            ));
        }
        for (idx, item) in arr.iter().enumerate() {
            validate_single_usage(item).map_err(|e| {
                AppError::localized(
                    "usage_script.array_validation_failed",
                    format!("数组索引[{idx}]验证失败: {e}"),
                    format!("Validation failed at index [{idx}]: {e}"),
                )
            })?;
        }
        return Ok(());
    }

    // 如果是单对象，直接验证（向后兼容）
    validate_single_usage(result)
}

/// 验证单个用量数据对象
fn validate_single_usage(result: &Value) -> Result<(), AppError> {
    let obj = result.as_object().ok_or_else(|| {
        AppError::localized(
            "usage_script.must_return_object",
            "脚本必须返回对象或对象数组",
            "Script must return object or array of objects",
        )
    })?;

    // 所有字段均为可选，只进行类型检查
    if obj.contains_key("isValid")
        && !result["isValid"].is_null()
        && !result["isValid"].is_boolean()
    {
        return Err(AppError::localized(
            "usage_script.isvalid_type_error",
            "isValid 必须是布尔值或 null",
            "isValid must be boolean or null",
        ));
    }
    if obj.contains_key("invalidMessage")
        && !result["invalidMessage"].is_null()
        && !result["invalidMessage"].is_string()
    {
        return Err(AppError::localized(
            "usage_script.invalidmessage_type_error",
            "invalidMessage 必须是字符串或 null",
            "invalidMessage must be string or null",
        ));
    }
    if obj.contains_key("remaining")
        && !result["remaining"].is_null()
        && !result["remaining"].is_number()
    {
        return Err(AppError::localized(
            "usage_script.remaining_type_error",
            "remaining 必须是数字或 null",
            "remaining must be number or null",
        ));
    }
    if obj.contains_key("unit") && !result["unit"].is_null() && !result["unit"].is_string() {
        return Err(AppError::localized(
            "usage_script.unit_type_error",
            "unit 必须是字符串或 null",
            "unit must be string or null",
        ));
    }
    if obj.contains_key("total") && !result["total"].is_null() && !result["total"].is_number() {
        return Err(AppError::localized(
            "usage_script.total_type_error",
            "total 必须是数字或 null",
            "total must be number or null",
        ));
    }
    if obj.contains_key("used") && !result["used"].is_null() && !result["used"].is_number() {
        return Err(AppError::localized(
            "usage_script.used_type_error",
            "used 必须是数字或 null",
            "used must be number or null",
        ));
    }
    if obj.contains_key("planName")
        && !result["planName"].is_null()
        && !result["planName"].is_string()
    {
        return Err(AppError::localized(
            "usage_script.planname_type_error",
            "planName 必须是字符串或 null",
            "planName must be string or null",
        ));
    }
    if obj.contains_key("extra") && !result["extra"].is_null() && !result["extra"].is_string() {
        return Err(AppError::localized(
            "usage_script.extra_type_error",
            "extra 必须是字符串或 null",
            "extra must be string or null",
        ));
    }

    Ok(())
}

/// 构建替换变量后的脚本，保持与旧版脚本的兼容性
fn build_script_with_vars(
    script_code: &str,
    api_key: &str,
    base_url: &str,
    access_token: Option<&str>,
    user_id: Option<&str>,
) -> String {
    let mut replaced = script_code
        .replace("{{apiKey}}", api_key)
        .replace("{{baseUrl}}", base_url);

    if let Some(token) = access_token {
        replaced = replaced.replace("{{accessToken}}", token);
    }
    if let Some(uid) = user_id {
        replaced = replaced.replace("{{userId}}", uid);
    }

    replaced
}

/// 验证 base_url 的基本安全性
fn validate_base_url(base_url: &str) -> Result<(), AppError> {
    if base_url.is_empty() {
        return Err(AppError::localized(
            "usage_script.base_url_empty",
            "base_url 不能为空",
            "base_url cannot be empty",
        ));
    }

    // 解析 URL
    let parsed_url = Url::parse(base_url).map_err(|e| {
        AppError::localized(
            "usage_script.base_url_invalid",
            format!("无效的 base_url: {e}"),
            format!("Invalid base_url: {e}"),
        )
    })?;

    let is_loopback = is_loopback_host(&parsed_url);

    // 必须是 HTTPS（允许 localhost 用于开发）
    if parsed_url.scheme() != "https" && !is_loopback {
        return Err(AppError::localized(
            "usage_script.base_url_https_required",
            "base_url 必须使用 HTTPS 协议（localhost 除外）",
            "base_url must use HTTPS (localhost allowed)",
        ));
    }

    // 检查主机名格式有效性
    let hostname = parsed_url.host_str().ok_or_else(|| {
        AppError::localized(
            "usage_script.base_url_hostname_missing",
            "base_url 必须包含有效的主机名",
            "base_url must include a valid hostname",
        )
    })?;

    // 基本的主机名格式检查
    if hostname.is_empty() {
        return Err(AppError::localized(
            "usage_script.base_url_hostname_empty",
            "base_url 主机名不能为空",
            "base_url hostname cannot be empty",
        ));
    }

    Ok(())
}

fn should_validate_base_url(base_url: &str, is_custom_template: bool) -> bool {
    !base_url.is_empty() && !is_custom_template
}

/// 验证请求 URL 是否安全（HTTPS 强制 + 同源检查）
fn validate_request_url(
    request_url: &str,
    base_url: &str,
    is_custom_template: bool,
) -> Result<(), AppError> {
    // 解析请求 URL
    let parsed_request = Url::parse(request_url).map_err(|e| {
        AppError::localized(
            "usage_script.request_url_invalid",
            format!("无效的请求 URL: {e}"),
            format!("Invalid request URL: {e}"),
        )
    })?;

    let is_request_loopback = is_loopback_host(&parsed_request);

    // 必须使用 HTTPS（允许 localhost 用于开发）
    // 自定义模板模式下，允许用户自行决定是否使用 HTTP（用户需自行承担安全风险）
    if !is_custom_template && parsed_request.scheme() != "https" && !is_request_loopback {
        return Err(AppError::localized(
            "usage_script.request_https_required",
            "请求 URL 必须使用 HTTPS 协议（localhost 除外）",
            "Request URL must use HTTPS (localhost allowed)",
        ));
    }

    // 如果提供了 base_url（非空），则进行同源检查
    // 🔧 自定义模板模式下，用户可以自由访问任意 HTTPS 域名，跳过同源检查
    if !base_url.is_empty() && !is_custom_template {
        // 解析 base URL
        let parsed_base = Url::parse(base_url).map_err(|e| {
            AppError::localized(
                "usage_script.base_url_invalid",
                format!("无效的 base_url: {e}"),
                format!("Invalid base_url: {e}"),
            )
        })?;

        // 核心安全检查：必须与 base_url 同源（相同域名和端口）
        if parsed_request.host_str() != parsed_base.host_str() {
            return Err(AppError::localized(
                "usage_script.request_host_mismatch",
                format!(
                    "请求域名 {} 与 base_url 域名 {} 不匹配（必须是同源请求）",
                    parsed_request.host_str().unwrap_or("unknown"),
                    parsed_base.host_str().unwrap_or("unknown")
                ),
                format!(
                    "Request host {} must match base_url host {} (same-origin required)",
                    parsed_request.host_str().unwrap_or("unknown"),
                    parsed_base.host_str().unwrap_or("unknown")
                ),
            ));
        }

        // 检查端口是否匹配（考虑默认端口）
        // 使用 port_or_known_default() 会自动处理默认端口（http->80, https->443）
        match (
            parsed_request.port_or_known_default(),
            parsed_base.port_or_known_default(),
        ) {
            (Some(request_port), Some(base_port)) if request_port == base_port => {
                // 端口匹配，继续执行
            }
            (Some(request_port), Some(base_port)) => {
                return Err(AppError::localized(
                    "usage_script.request_port_mismatch",
                    format!("请求端口 {request_port} 必须与 base_url 端口 {base_port} 匹配"),
                    format!("Request port {request_port} must match base_url port {base_port}"),
                ));
            }
            _ => {
                // 理论上不会发生，因为 port_or_known_default() 应该总是返回 Some
                return Err(AppError::localized(
                    "usage_script.request_port_unknown",
                    "无法确定端口号",
                    "Unable to determine port number",
                ));
            }
        }
    }

    Ok(())
}

/// 判断 URL 是否指向本机（localhost / loopback）
fn is_loopback_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_https_bypass_prevention() {
        // 非本地域名的 HTTP 应该被拒绝
        let result = validate_base_url("http://127.0.0.1.evil.com/api");
        assert!(
            result.is_err(),
            "Should reject HTTP for non-localhost domains"
        );
    }

    #[test]
    fn test_custom_template_allows_http_lan_request_with_different_base_url() {
        assert!(
            !should_validate_base_url("http://10.37.192.156:8090/anthropic", true),
            "Custom scripts should not validate an unused provider base_url fallback"
        );

        let result = validate_request_url(
            "http://10.37.192.156:18344/user/balance",
            "http://10.37.192.156:8090/anthropic",
            true,
        );
        assert!(
            result.is_ok(),
            "Custom usage scripts should be able to call an explicit HTTP quota endpoint"
        );
    }

    #[test]
    fn test_port_comparison() {
        // 测试端口比较逻辑是否正确处理默认端口和显式端口

        // 测试用例：(base_url, request_url, should_match)
        let test_cases = vec![
            // HTTPS默认端口测试
            (
                "https://api.example.com",
                "https://api.example.com/v1/test",
                true,
            ),
            (
                "https://api.example.com",
                "https://api.example.com:443/v1/test",
                true,
            ),
            (
                "https://api.example.com:443",
                "https://api.example.com/v1/test",
                true,
            ),
            (
                "https://api.example.com:443",
                "https://api.example.com:443/v1/test",
                true,
            ),
            // 端口不匹配测试
            (
                "https://api.example.com",
                "https://api.example.com:8443/v1/test",
                false,
            ),
            (
                "https://api.example.com:443",
                "https://api.example.com:8443/v1/test",
                false,
            ),
        ];

        for (base_url, request_url, should_match) in test_cases {
            let result = validate_request_url(request_url, base_url, false);

            if should_match {
                assert!(
                    result.is_ok(),
                    "应该匹配的URL被拒绝: base_url={}, request_url={}, error={}",
                    base_url,
                    request_url,
                    result.unwrap_err()
                );
            } else {
                assert!(
                    result.is_err(),
                    "应该不匹配的URL被允许: base_url={}, request_url={}",
                    base_url,
                    request_url
                );
            }
        }
    }

    fn localized_key(err: AppError) -> &'static str {
        match err {
            AppError::Localized { key, .. } => key,
            other => panic!("expected a localized error, got: {other}"),
        }
    }

    fn short_stage_limits() -> ScriptLimits {
        ScriptLimits {
            stage_timeout: Duration::from_millis(300),
            ..ScriptLimits::for_timeout(10)
        }
    }

    #[test]
    fn script_limits_clamp_stage_timeout() {
        assert_eq!(
            ScriptLimits::for_timeout(0).stage_timeout,
            Duration::from_secs(2)
        );
        assert_eq!(
            ScriptLimits::for_timeout(5).stage_timeout,
            Duration::from_secs(5)
        );
        assert_eq!(
            ScriptLimits::for_timeout(30).stage_timeout,
            Duration::from_secs(10)
        );
    }

    #[test]
    fn eval_request_config_happy_path() {
        let script = "({ request: { url: 'https://api.example.com/usage', method: 'GET' } })";
        let json = eval_request_config(script, &ScriptLimits::for_timeout(10))
            .expect("valid script must produce a request config");
        let request: RequestConfig = serde_json::from_str(&json).expect("request config JSON");
        assert_eq!(request.url, "https://api.example.com/usage");
        assert_eq!(request.method, "GET");
    }

    #[test]
    fn eval_request_config_times_out_on_infinite_loop() {
        let started = Instant::now();
        let err = eval_request_config("while(true){}", &short_stage_limits())
            .expect_err("infinite loop must be interrupted");
        assert_eq!(localized_key(err), "usage_script.timeout");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "interrupt took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn run_extractor_times_out() {
        let script =
            "({request:{url:'https://x.test',method:'GET'}, extractor:function(r){for(;;){}}})";
        let started = Instant::now();
        let err = run_extractor(script, "{}", &short_stage_limits())
            .expect_err("looping extractor must be interrupted");
        assert_eq!(localized_key(err), "usage_script.timeout");
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "interrupt took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn eval_memory_limit_enforced() {
        let limits = ScriptLimits {
            stage_timeout: Duration::from_secs(5),
            memory_bytes: 8 * 1024 * 1024,
            ..ScriptLimits::for_timeout(10)
        };
        let err = eval_request_config("let a=[]; for(;;) a.push('x'.repeat(1<<20))", &limits)
            .expect_err("unbounded allocation must fail");
        assert_eq!(localized_key(err), "usage_script.memory_limit");
    }

    /// 单线程运行时下，若脚本阶段内联执行，计时任务要等脚本被中断后才能推进
    #[tokio::test]
    async fn looping_script_does_not_block_async_worker() {
        let started = Instant::now();
        let (result, ticked_at) = tokio::join!(
            execute_usage_script("while(true){}", "", "", 2, None, None, Some("custom")),
            async {
                tokio::time::sleep(Duration::from_millis(50)).await;
                started.elapsed()
            }
        );

        assert_eq!(
            localized_key(result.expect_err("loop must time out")),
            "usage_script.timeout"
        );
        assert!(
            ticked_at < Duration::from_secs(1),
            "async worker was blocked for {ticked_at:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    /// 模拟中断处理器无法打断的原生调用（如正则灾难性回溯）：等待仍按时结束
    #[tokio::test]
    async fn stage_wait_is_bounded_when_script_cannot_be_interrupted() {
        let started = Instant::now();
        let result: Result<(), AppError> = run_js_stage(Duration::from_millis(100), || {
            std::thread::sleep(Duration::from_secs(3));
            Ok(())
        })
        .await;

        assert_eq!(
            localized_key(result.expect_err("stuck stage must time out")),
            "usage_script.timeout"
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "waited {:?} for a stuck stage",
            started.elapsed()
        );
    }

    /// 无法中断的阶段超时后仍占用阻塞线程：超过上限时新查询立即失败且不再启动阶段，
    /// 被放弃的阶段真正结束后恢复正常
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn abandoned_stages_are_capped() {
        static ABANDONED: AbandonedStages = AbandonedStages::new(2);

        // 丢弃发送端即放行对应阶段（断言失败时随栈展开一并放行，避免运行时关闭时卡住）
        let mut releases = Vec::new();
        let mut stuck = Vec::new();
        for _ in 0..ABANDONED.max {
            let (release, wait) = std::sync::mpsc::channel::<()>();
            releases.push(release);
            stuck.push(run_js_stage_in(
                &ABANDONED,
                Duration::from_millis(50),
                move || {
                    let _ = wait.recv();
                    Ok(())
                },
            ));
        }
        for result in futures::future::join_all(stuck).await {
            assert_eq!(
                localized_key(result.expect_err("stuck stage must time out")),
                "usage_script.timeout"
            );
        }
        assert_eq!(ABANDONED.count.load(Ordering::SeqCst), ABANDONED.max);

        let ran = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let result: Result<(), AppError> =
            run_js_stage_in(&ABANDONED, Duration::from_millis(50), {
                let ran = ran.clone();
                move || {
                    ran.store(true, Ordering::SeqCst);
                    Ok(())
                }
            })
            .await;
        assert_eq!(
            localized_key(result.expect_err("cap reached")),
            "usage_script.busy"
        );
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "busy check waited {:?}",
            started.elapsed()
        );
        assert!(
            !ran.load(Ordering::SeqCst),
            "busy stage must not be spawned"
        );

        drop(releases);
        let deadline = Instant::now() + Duration::from_secs(5);
        while ABANDONED.count.load(Ordering::SeqCst) > 0 {
            assert!(
                Instant::now() < deadline,
                "abandoned stages were not released"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        let value = run_js_stage_in(&ABANDONED, Duration::from_millis(50), || Ok(42))
            .await
            .expect("stage must run once abandoned stages have finished");
        assert_eq!(value, 42);
    }

    /// 在超时前完成或 panic 的阶段不计入放弃数
    #[tokio::test]
    async fn finished_stages_are_not_counted_as_abandoned() {
        static ABANDONED: AbandonedStages = AbandonedStages::new(1);

        let ok: Result<u8, AppError> =
            run_js_stage_in(&ABANDONED, Duration::from_millis(50), || Ok(1)).await;
        assert_eq!(ok.expect("fast stage succeeds"), 1);

        let panicked: Result<(), AppError> =
            run_js_stage_in(&ABANDONED, Duration::from_millis(50), || panic!("boom")).await;
        assert_eq!(
            localized_key(panicked.expect_err("panicking stage fails")),
            "usage_script.runtime_task_failed"
        );

        assert_eq!(ABANDONED.count.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn deep_recursion_is_an_error() {
        let err = eval_request_config(
            "function f(){return f()} f()",
            &ScriptLimits::for_timeout(10),
        )
        .expect_err("unbounded recursion must throw");
        assert_eq!(localized_key(err), "usage_script.config_parse_failed");
    }
}

/// 针对本地回环 HTTP 服务器的端到端测试。
///
/// 使用 `no_proxy()` 的独立客户端，不依赖全局 HTTP 客户端，也不受环境中
/// HTTP(S)_PROXY 的影响。
#[cfg(test)]
mod e2e {
    use super::*;
    use axum::body::{Body, Bytes};
    use axum::extract::State;
    use axum::http::{
        header::{AUTHORIZATION, CONTENT_TYPE},
        HeaderMap, StatusCode,
    };
    use axum::routing::get;
    use axum::{Json, Router};
    use serde_json::json;
    use std::convert::Infallible;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Mutex;

    const API_KEY: &str = "sk-e2e-test";
    const BIG_BODY_BYTES: usize = 3 * 1024 * 1024;
    const SCRIPT_TEMPLATE: &str = "({
        request: {
            url: '__URL__',
            method: 'GET',
            headers: { Authorization: 'Bearer {{apiKey}}' }
        },
        extractor: __EXTRACTOR__
    })";
    const USAGE_EXTRACTOR: &str = "function (r) {
        return { remaining: r.balance, unit: 'USD', planName: r.plan, isValid: true };
    }";
    const IDENTITY_EXTRACTOR: &str = "function (r) { return r; }";

    #[derive(Clone, Default)]
    struct ServerState {
        hits: Arc<AtomicUsize>,
        authorization: Arc<Mutex<Option<String>>>,
    }

    struct TestServer {
        port: u16,
        state: ServerState,
    }

    impl TestServer {
        async fn start() -> Self {
            let state = ServerState::default();
            let app = Router::new()
                .route("/ok", get(ok))
                .route("/err", get(server_error))
                .route("/text", get(text))
                .route("/big", get(big))
                .route("/big-chunked", get(big_chunked))
                .route("/latin1", get(latin1))
                .with_state(state.clone());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind loopback listener");
            let port = listener.local_addr().expect("local addr").port();
            tokio::spawn(async move {
                axum::serve(listener, app).await.expect("serve test app");
            });
            Self { port, state }
        }

        fn base_url(&self) -> String {
            format!("http://127.0.0.1:{}", self.port)
        }

        /// 一个与测试服务器不同的回环端口（不会被连接）
        fn other_port(&self) -> u16 {
            self.port.checked_add(1).unwrap_or(self.port - 1)
        }

        fn hits(&self) -> usize {
            self.state.hits.load(Ordering::SeqCst)
        }

        fn authorization(&self) -> Option<String> {
            self.state
                .authorization
                .lock()
                .expect("authorization lock")
                .clone()
        }
    }

    async fn ok(State(state): State<ServerState>, headers: HeaderMap) -> Json<Value> {
        state.hits.fetch_add(1, Ordering::SeqCst);
        *state.authorization.lock().expect("authorization lock") = headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Json(json!({ "balance": 12.5, "plan": "pro" }))
    }

    async fn server_error(State(state): State<ServerState>) -> (StatusCode, String) {
        state.hits.fetch_add(1, Ordering::SeqCst);
        (StatusCode::INTERNAL_SERVER_ERROR, "e".repeat(300))
    }

    async fn text(State(state): State<ServerState>) -> &'static str {
        state.hits.fetch_add(1, Ordering::SeqCst);
        "not json"
    }

    async fn big(State(state): State<ServerState>) -> String {
        state.hits.fetch_add(1, Ordering::SeqCst);
        "a".repeat(BIG_BODY_BYTES)
    }

    /// 不带 content-length 的分块响应，覆盖读取循环中的上限检查
    async fn big_chunked(State(state): State<ServerState>) -> Body {
        state.hits.fetch_add(1, Ordering::SeqCst);
        let chunk = Bytes::from(vec![b'a'; 64 * 1024]);
        let chunks =
            (0..BIG_BODY_BYTES / chunk.len()).map(move |_| Ok::<_, Infallible>(chunk.clone()));
        Body::from_stream(futures::stream::iter(chunks))
    }

    /// 声明了非 UTF-8 charset 的响应（"café" 中的 é 为 Latin-1 字节 0xE9）
    async fn latin1(
        State(state): State<ServerState>,
    ) -> ([(axum::http::HeaderName, &'static str); 1], &'static [u8]) {
        state.hits.fetch_add(1, Ordering::SeqCst);
        (
            [(CONTENT_TYPE, "application/json; charset=iso-8859-1")],
            b"{\"balance\":1,\"plan\":\"caf\xe9\"}",
        )
    }

    fn usage_script(url: &str, extractor: &str) -> String {
        SCRIPT_TEMPLATE
            .replace("__URL__", url)
            .replace("__EXTRACTOR__", extractor)
    }

    async fn run(
        script: &str,
        base_url: &str,
        template_type: Option<&str>,
    ) -> Result<Value, AppError> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("build loopback client");
        execute_usage_script_with(
            &client,
            &ScriptLimits::for_timeout(5),
            script,
            API_KEY,
            base_url,
            5,
            None,
            None,
            template_type,
        )
        .await
    }

    fn expect_key(result: Result<Value, AppError>) -> &'static str {
        match result {
            Err(AppError::Localized { key, .. }) => key,
            other => panic!("expected a localized error, got: {other:?}"),
        }
    }

    #[tokio::test]
    async fn success_extracts_usage_and_substitutes_api_key() {
        let server = TestServer::start().await;
        let script = usage_script("{{baseUrl}}/ok", USAGE_EXTRACTOR);

        let result = run(&script, &server.base_url(), Some("general"))
            .await
            .expect("usage query must succeed");

        assert_eq!(
            result,
            json!({ "remaining": 12.5, "unit": "USD", "planName": "pro", "isValid": true })
        );
        assert_eq!(
            server.authorization().as_deref(),
            Some("Bearer sk-e2e-test")
        );
        assert_eq!(server.hits(), 1);
    }

    #[tokio::test]
    async fn http_error_reports_truncated_preview() {
        let server = TestServer::start().await;
        let script = usage_script("{{baseUrl}}/err", IDENTITY_EXTRACTOR);

        match run(&script, &server.base_url(), Some("general")).await {
            Err(AppError::Localized { key, en, .. }) => {
                assert_eq!(key, "usage_script.http_error");
                let expected_tail = format!(" : {}...", "e".repeat(200));
                assert!(en.starts_with("HTTP 500"), "message: {en}");
                assert!(en.ends_with(&expected_tail), "message: {en}");
            }
            other => panic!("expected http_error, got: {other:?}"),
        }
    }

    #[tokio::test]
    async fn non_json_body_is_a_parse_error() {
        let server = TestServer::start().await;
        let script = usage_script("{{baseUrl}}/text", IDENTITY_EXTRACTOR);

        let result = run(&script, &server.base_url(), Some("general")).await;

        assert_eq!(expect_key(result), "usage_script.response_parse_failed");
    }

    #[tokio::test]
    async fn invalid_extractor_results_are_rejected() {
        let server = TestServer::start().await;

        let wrong_type = usage_script(
            "{{baseUrl}}/ok",
            "function (r) { return { remaining: 'x' }; }",
        );
        let result = run(&wrong_type, &server.base_url(), Some("general")).await;
        assert_eq!(expect_key(result), "usage_script.remaining_type_error");

        let empty = usage_script("{{baseUrl}}/ok", "function (r) { return []; }");
        let result = run(&empty, &server.base_url(), Some("general")).await;
        assert_eq!(expect_key(result), "usage_script.empty_array");
    }

    #[tokio::test]
    async fn cross_origin_requests_are_rejected_before_sending() {
        let server = TestServer::start().await;

        let other_host = usage_script(
            &format!("http://localhost:{}/ok", server.port),
            USAGE_EXTRACTOR,
        );
        let result = run(&other_host, &server.base_url(), Some("general")).await;
        assert_eq!(expect_key(result), "usage_script.request_host_mismatch");
        assert_eq!(server.hits(), 0);

        // 请求指向真实服务器，base_url 使用另一个端口：命中数为 0 证明请求未发出
        let same_host = usage_script(&format!("{}/ok", server.base_url()), USAGE_EXTRACTOR);
        let other_port_base = format!("http://127.0.0.1:{}", server.other_port());
        let result = run(&same_host, &other_port_base, Some("general")).await;
        assert_eq!(expect_key(result), "usage_script.request_port_mismatch");
        assert_eq!(server.hits(), 0);
    }

    #[tokio::test]
    async fn custom_template_allows_other_loopback_port() {
        let server = TestServer::start().await;
        let script = usage_script(&format!("{}/ok", server.base_url()), USAGE_EXTRACTOR);
        let other_port_base = format!("http://127.0.0.1:{}", server.other_port());

        let result = run(&script, &other_port_base, Some("custom"))
            .await
            .expect("custom template may call another loopback port");

        assert_eq!(result["remaining"], json!(12.5));
        assert_eq!(server.hits(), 1);
    }

    #[tokio::test]
    async fn oversized_body_is_rejected() {
        let server = TestServer::start().await;

        let with_length = usage_script("{{baseUrl}}/big", IDENTITY_EXTRACTOR);
        let result = run(&with_length, &server.base_url(), Some("general")).await;
        assert_eq!(expect_key(result), "usage_script.response_too_large");

        let chunked = usage_script("{{baseUrl}}/big-chunked", IDENTITY_EXTRACTOR);
        let result = run(&chunked, &server.base_url(), Some("general")).await;
        assert_eq!(expect_key(result), "usage_script.response_too_large");

        assert_eq!(server.hits(), 2);
    }

    #[tokio::test]
    async fn response_charset_from_content_type_is_honored() {
        let server = TestServer::start().await;
        let script = usage_script("{{baseUrl}}/latin1", USAGE_EXTRACTOR);

        let result = run(&script, &server.base_url(), Some("general"))
            .await
            .expect("latin-1 response must decode");

        assert_eq!(result["planName"], json!("café"));
    }
}
