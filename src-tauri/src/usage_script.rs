use rquickjs::{CatchResultExt, Context, Ctx, Function, Runtime};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use url::{Host, Url};

use crate::error::AppError;

/// 每个 JS 运行时的内存上限
const JS_MEMORY_LIMIT_BYTES: usize = 32 * 1024 * 1024;
/// 每个 JS 运行时的栈上限
const JS_MAX_STACK_BYTES: usize = 512 * 1024;
/// 每个 JS 阶段（解析 request / 执行 extractor）的执行时间预算
const JS_PHASE_BUDGET: Duration = Duration::from_secs(2);
/// 用量查询响应体上限
const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
/// 整体执行的兜底余量（叠加在 HTTP 超时与两个 JS 阶段预算之上）
const OVERALL_DEADLINE_SLACK: Duration = Duration::from_secs(5);

/// 执行用量查询脚本
///
/// 用户脚本在受限的 QuickJS 运行时中执行（内存/栈上限 + 执行时间预算），
/// 且运行在 `spawn_blocking` 线程上，不会占用 tokio 异步工作线程。
pub async fn execute_usage_script(
    script_code: &str,
    api_key: &str,
    base_url: &str,
    timeout_secs: u64,
    access_token: Option<&str>,
    user_id: Option<&str>,
    template_type: Option<&str>,
) -> Result<Value, AppError> {
    let overall =
        clamp_request_timeout(timeout_secs) + JS_PHASE_BUDGET * 2 + OVERALL_DEADLINE_SLACK;
    tokio::time::timeout(
        overall,
        execute_usage_script_inner(
            script_code,
            api_key,
            base_url,
            timeout_secs,
            access_token,
            user_id,
            template_type,
            JS_PHASE_BUDGET,
        ),
    )
    .await
    .map_err(|_| {
        AppError::localized(
            "usage_script.overall_timeout",
            format!("用量脚本执行超时（{} 秒）", overall.as_secs()),
            format!("Usage script timed out after {} s", overall.as_secs()),
        )
    })?
}

#[allow(clippy::too_many_arguments)]
async fn execute_usage_script_inner(
    script_code: &str,
    api_key: &str,
    base_url: &str,
    timeout_secs: u64,
    access_token: Option<&str>,
    user_id: Option<&str>,
    template_type: Option<&str>,
    phase_budget: Duration,
) -> Result<Value, AppError> {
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

    // 3. 在阻塞线程中执行脚本，提取 request 配置
    let script = script_with_vars.clone();
    let request_config = run_js_blocking(move || run_request_phase(&script, phase_budget)).await?;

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
    let response_data = send_http_request(&request, timeout_secs).await?;

    // 7. 在阻塞线程中执行 extractor
    let result = run_js_blocking(move || {
        run_extractor_phase(&script_with_vars, &response_data, phase_budget)
    })
    .await?;

    // 8. 验证返回值格式
    validate_result(&result)?;

    Ok(result)
}

/// 在 `spawn_blocking` 线程上运行 JS 阶段，避免阻塞 tokio 异步工作线程
async fn run_js_blocking<T, F>(f: F) -> Result<T, AppError>
where
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f).await.map_err(|e| {
        AppError::localized(
            "usage_script.worker_failed",
            format!("脚本执行线程异常: {e}"),
            format!("Script worker failed: {e}"),
        )
    })?
}

/// 受限的 QuickJS 运行时（内存/栈上限 + 中断处理器实现的执行时间预算）
struct Sandbox {
    // 字段顺序：context 必须先于 runtime 释放
    context: Context,
    _runtime: Runtime,
    interrupted: Arc<AtomicBool>,
}

impl Sandbox {
    fn new(budget: Duration) -> Result<Self, AppError> {
        let runtime = Runtime::new().map_err(|e| {
            AppError::localized(
                "usage_script.runtime_create_failed",
                format!("创建 JS 运行时失败: {e}"),
                format!("Failed to create JS runtime: {e}"),
            )
        })?;
        runtime.set_memory_limit(JS_MEMORY_LIMIT_BYTES);
        runtime.set_max_stack_size(JS_MAX_STACK_BYTES);

        let interrupted = Arc::new(AtomicBool::new(false));
        let flag = interrupted.clone();
        let deadline = Instant::now() + budget;
        runtime.set_interrupt_handler(Some(Box::new(move || {
            if Instant::now() >= deadline {
                flag.store(true, Ordering::SeqCst);
                true
            } else {
                false
            }
        })));

        let context = Context::full(&runtime).map_err(|e| {
            AppError::localized(
                "usage_script.context_create_failed",
                format!("创建 JS 上下文失败: {e}"),
                format!("Failed to create JS context: {e}"),
            )
        })?;

        Ok(Self {
            context,
            _runtime: runtime,
            interrupted,
        })
    }

    /// 把 JS 错误映射为 AppError：超时 / 内存不足使用确定的错误键，其余交给 `fallback`
    fn map_js_error(&self, message: String, fallback: impl FnOnce(String) -> AppError) -> AppError {
        if self.interrupted.load(Ordering::SeqCst) {
            return AppError::localized(
                "usage_script.script_timeout",
                format!(
                    "脚本执行超时（超过 {} 秒），已被中止",
                    JS_PHASE_BUDGET.as_secs()
                ),
                format!(
                    "Script exceeded its {} s execution budget and was stopped",
                    JS_PHASE_BUDGET.as_secs()
                ),
            );
        }
        let lower = message.to_ascii_lowercase();
        if lower.contains("out of memory") || lower.contains("allocation") {
            return AppError::localized(
                "usage_script.out_of_memory",
                format!(
                    "脚本内存占用超过上限（{} MiB），已被中止",
                    JS_MEMORY_LIMIT_BYTES / 1024 / 1024
                ),
                format!(
                    "Script exceeded the {} MiB memory limit and was stopped",
                    JS_MEMORY_LIMIT_BYTES / 1024 / 1024
                ),
            );
        }
        if lower.contains("stack overflow") || lower.contains("maximum call stack") {
            return AppError::localized(
                "usage_script.stack_overflow",
                "脚本调用栈溢出，已被中止",
                "Script overflowed the call stack and was stopped",
            );
        }
        fallback(message)
    }
}

/// 把 rquickjs 结果中的异常展开为可读消息
fn caught_message<'js, T>(ctx: &Ctx<'js>, result: rquickjs::Result<T>) -> Result<T, String> {
    result.catch(ctx).map_err(|e| e.to_string())
}

fn stringify_js<'js>(
    sandbox: &Sandbox,
    ctx: &Ctx<'js>,
    value: rquickjs::Value<'js>,
    key: &'static str,
    zh: &'static str,
    en: &'static str,
) -> Result<String, AppError> {
    caught_message(ctx, ctx.json_stringify(value))
        .map_err(|m| {
            sandbox.map_js_error(m, |m| {
                AppError::localized(key, format!("{zh}: {m}"), format!("{en}: {m}"))
            })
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
        })
}

/// 阶段一：执行脚本并提取 request 配置（JSON 字符串）
fn run_request_phase(script: &str, budget: Duration) -> Result<String, AppError> {
    let sandbox = Sandbox::new(budget)?;
    sandbox.context.with(|ctx| {
        // 执行用户代码，获取配置对象
        let config: rquickjs::Object =
            caught_message(&ctx, ctx.eval(script.to_string())).map_err(|m| {
                sandbox.map_js_error(m, |m| {
                    AppError::localized(
                        "usage_script.config_parse_failed",
                        format!("解析配置失败: {m}"),
                        format!("Failed to parse config: {m}"),
                    )
                })
            })?;

        // 提取 request 配置
        let request: rquickjs::Value =
            caught_message(&ctx, config.get("request")).map_err(|m| {
                sandbox.map_js_error(m, |m| {
                    AppError::localized(
                        "usage_script.request_missing",
                        format!("缺少 request 配置: {m}"),
                        format!("Missing request config: {m}"),
                    )
                })
            })?;
        if !request.is_object() {
            return Err(AppError::localized(
                "usage_script.request_missing",
                "缺少 request 配置",
                "Missing request config",
            ));
        }

        // 将 request 转换为 JSON 字符串
        stringify_js(
            &sandbox,
            &ctx,
            request,
            "usage_script.request_serialize_failed",
            "序列化 request 失败",
            "Failed to serialize request",
        )
    })
}

/// 阶段二：重新执行脚本，调用 extractor(response) 并返回结果
fn run_extractor_phase(
    script: &str,
    response_data: &str,
    budget: Duration,
) -> Result<Value, AppError> {
    let sandbox = Sandbox::new(budget)?;
    let result_json = sandbox.context.with(|ctx| {
        // 重新 eval 获取配置对象
        let config: rquickjs::Object =
            caught_message(&ctx, ctx.eval(script.to_string())).map_err(|m| {
                sandbox.map_js_error(m, |m| {
                    AppError::localized(
                        "usage_script.config_reparse_failed",
                        format!("重新解析配置失败: {m}"),
                        format!("Failed to re-parse config: {m}"),
                    )
                })
            })?;

        // 提取 extractor 函数
        let extractor: Function = caught_message(&ctx, config.get("extractor")).map_err(|m| {
            AppError::localized(
                "usage_script.extractor_missing",
                format!("缺少 extractor 函数: {m}"),
                format!("Missing extractor function: {m}"),
            )
        })?;

        // 将响应数据转换为 JS 值
        let response_js: rquickjs::Value = caught_message(&ctx, ctx.json_parse(response_data))
            .map_err(|m| {
                sandbox.map_js_error(m, |m| {
                    AppError::localized(
                        "usage_script.response_parse_failed",
                        format!("解析响应 JSON 失败: {m}"),
                        format!("Failed to parse response JSON: {m}"),
                    )
                })
            })?;

        // 调用 extractor(response)
        let result_js: rquickjs::Value = caught_message(&ctx, extractor.call((response_js,)))
            .map_err(|m| {
                sandbox.map_js_error(m, |m| {
                    AppError::localized(
                        "usage_script.extractor_exec_failed",
                        format!("执行 extractor 失败: {m}"),
                        format!("Failed to execute extractor: {m}"),
                    )
                })
            })?;

        // 转换为 JSON 字符串
        stringify_js(
            &sandbox,
            &ctx,
            result_js,
            "usage_script.result_serialize_failed",
            "序列化结果失败",
            "Failed to serialize result",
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
}

/// 约束超时范围，防止异常配置导致长时间阻塞（最小 2 秒，最大 30 秒）
fn clamp_request_timeout(timeout_secs: u64) -> Duration {
    Duration::from_secs(timeout_secs.clamp(2, 30))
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
async fn send_http_request(config: &RequestConfig, timeout_secs: u64) -> Result<String, AppError> {
    // 使用全局 HTTP 客户端（已包含代理配置）
    let client = crate::proxy::http_client::get();
    let request_timeout = clamp_request_timeout(timeout_secs);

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
    let text = read_body_capped(resp, MAX_RESPONSE_BYTES).await?;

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
            HTTP_ERROR_KEY,
            format!("HTTP {status} : {preview}"),
            format!("HTTP {status} : {preview}"),
        ));
    }

    Ok(text)
}

const HTTP_ERROR_KEY: &str = "usage_script.http_error";

/// Upstream HTTP status of a non-2xx script request error (built just above
/// with `HTTP {status} : …`), for the structured `httpStatus` field.
pub(crate) fn http_error_status(err: &AppError) -> Option<u16> {
    match err {
        AppError::Localized { key, en, .. } if *key == HTTP_ERROR_KEY => en
            .strip_prefix("HTTP ")?
            .split_whitespace()
            .next()?
            .parse()
            .ok(),
        _ => None,
    }
}

fn response_too_large_error(limit: usize) -> AppError {
    AppError::localized(
        "usage_script.response_too_large",
        format!("响应体超过上限（{} KiB）", limit / 1024),
        format!("Response body exceeds the {} KiB limit", limit / 1024),
    )
}

/// 逐块读取响应体，超过 `limit` 立即中止（Content-Length 过大时直接拒绝），不会完整缓冲超大响应
async fn read_body_capped(mut resp: reqwest::Response, limit: usize) -> Result<String, AppError> {
    if resp.content_length().is_some_and(|len| len > limit as u64) {
        return Err(response_too_large_error(limit));
    }

    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| {
        AppError::localized(
            "usage_script.read_response_failed",
            format!("读取响应失败: {e}"),
            format!("Failed to read response: {e}"),
        )
    })? {
        if buf.len() + chunk.len() > limit {
            return Err(response_too_large_error(limit));
        }
        buf.extend_from_slice(&chunk);
    }

    Ok(String::from_utf8_lossy(&buf).into_owned())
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

    // ===== 沙箱执行测试（回环 HTTP 服务器） =====

    use std::sync::atomic::AtomicUsize;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct TestServer {
        base_url: String,
        hits: Arc<AtomicUsize>,
    }

    /// 启动一个最小 HTTP 服务器；`body` 为响应体，`chunked` 时不发送 Content-Length
    async fn spawn_server(body: Vec<u8>, chunked: bool) -> TestServer {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = hits.clone();
        let body = Arc::new(body);
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                hits_clone.fetch_add(1, Ordering::SeqCst);
                let body = body.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 1024];
                    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        match sock.read(&mut tmp).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&tmp[..n]),
                        }
                    }
                    if chunked {
                        let _ = sock
                            .write_all(
                                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
                            )
                            .await;
                        for part in body.chunks(64 * 1024) {
                            let header = format!("{:x}\r\n", part.len());
                            if sock.write_all(header.as_bytes()).await.is_err()
                                || sock.write_all(part).await.is_err()
                                || sock.write_all(b"\r\n").await.is_err()
                            {
                                return;
                            }
                        }
                        let _ = sock.write_all(b"0\r\n\r\n").await;
                    } else {
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = sock.write_all(header.as_bytes()).await;
                        let _ = sock.write_all(&body).await;
                    }
                    let _ = sock.shutdown().await;
                });
            }
        });
        TestServer {
            base_url: format!("http://{addr}"),
            hits,
        }
    }

    fn script(extractor: &str) -> String {
        format!(
            r#"({{
                request: {{ url: "{{{{baseUrl}}}}/usage", method: "GET", headers: {{}} }},
                extractor: {extractor}
            }})"#
        )
    }

    async fn run(script_code: &str, base_url: &str) -> Result<Value, AppError> {
        execute_usage_script(script_code, "sk-test", base_url, 5, None, None, None).await
    }

    fn error_key(err: &AppError) -> &'static str {
        match err {
            AppError::Localized { key, .. } => key,
            _ => "<not localized>",
        }
    }

    #[tokio::test]
    async fn executes_happy_path_object_result() {
        let server = spawn_server(br#"{"balance": 12.5}"#.to_vec(), false).await;
        let result = run(
            &script(
                "function (r) { return { isValid: true, remaining: r.balance, unit: 'USD' }; }",
            ),
            &server.base_url,
        )
        .await
        .expect("script result");
        assert_eq!(result["remaining"], serde_json::json!(12.5));
        assert_eq!(result["unit"], serde_json::json!("USD"));
        assert_eq!(server.hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn executes_happy_path_array_result() {
        let server = spawn_server(
            br#"{"plans": [{"n": "a", "left": 1}, {"n": "b", "left": 2}]}"#.to_vec(),
            false,
        )
        .await;
        let result = run(
            &script("r => r.plans.map(p => ({ planName: p.n, remaining: p.left }))"),
            &server.base_url,
        )
        .await
        .expect("script result");
        let arr = result.as_array().expect("array");
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[1]["planName"], serde_json::json!("b"));
    }

    #[tokio::test]
    async fn extractor_exception_is_reported_with_its_message() {
        let server = spawn_server(br#"{}"#.to_vec(), false).await;
        let err = run(
            &script("r => { throw new Error('boom-from-extractor'); }"),
            &server.base_url,
        )
        .await
        .expect_err("extractor throws");
        assert_eq!(error_key(&err), "usage_script.extractor_exec_failed");
        assert!(err.to_string().contains("boom-from-extractor"), "{err}");
    }

    #[tokio::test(flavor = "current_thread")]
    async fn extractor_infinite_loop_times_out_while_other_tasks_progress() {
        let server = spawn_server(br#"{}"#.to_vec(), false).await;

        // 即使在单线程运行时上，脚本也在阻塞线程中执行，其它异步任务必须能继续推进
        let ticks = Arc::new(AtomicUsize::new(0));
        let ticks_clone = ticks.clone();
        let ticker = tokio::spawn(async move {
            for _ in 0..5 {
                tokio::time::sleep(Duration::from_millis(50)).await;
                ticks_clone.fetch_add(1, Ordering::SeqCst);
            }
        });

        let started = Instant::now();
        let err = run(&script("r => { while (true) {} }"), &server.base_url)
            .await
            .expect_err("must be interrupted");
        let elapsed = started.elapsed();

        assert_eq!(error_key(&err), "usage_script.script_timeout");
        assert!(elapsed < Duration::from_secs(3), "took {elapsed:?}");
        ticker.await.expect("ticker");
        assert_eq!(ticks.load(Ordering::SeqCst), 5);
    }

    #[tokio::test]
    async fn top_level_infinite_loop_times_out_without_sending_a_request() {
        let server = spawn_server(br#"{}"#.to_vec(), false).await;
        let started = Instant::now();
        let err = run("while (true) {}", &server.base_url)
            .await
            .expect_err("must be interrupted");
        assert_eq!(error_key(&err), "usage_script.script_timeout");
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(server.hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn catching_the_interrupt_does_not_escape_the_deadline() {
        let server = spawn_server(br#"{}"#.to_vec(), false).await;
        let started = Instant::now();
        let err = run(
            &script("r => { for (;;) { try { while (true) {} } catch (e) {} } }"),
            &server.base_url,
        )
        .await
        .expect_err("must be interrupted");
        assert_eq!(error_key(&err), "usage_script.script_timeout");
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[tokio::test]
    async fn memory_bomb_returns_error_instead_of_aborting() {
        let server = spawn_server(br#"{}"#.to_vec(), false).await;
        let err = run(
            &script("r => { let s = 'x'; while (true) { s += s; } }"),
            &server.base_url,
        )
        .await
        .expect_err("memory bomb must fail");
        assert!(
            matches!(
                error_key(&err),
                "usage_script.out_of_memory" | "usage_script.script_timeout"
            ),
            "unexpected error: {err}"
        );

        let err = run(
            "let a = []; while (true) { a.push(new Array(10000).fill(1)); }",
            "",
        )
        .await
        .expect_err("array bomb must fail");
        assert_eq!(error_key(&err), "usage_script.out_of_memory", "{err}");

        // 进程仍然可用：后续脚本照常执行
        let result = run(&script("r => ({ remaining: 1 })"), &server.base_url)
            .await
            .expect("still works");
        assert_eq!(result["remaining"], serde_json::json!(1));
    }

    #[tokio::test]
    async fn deep_recursion_returns_error() {
        let err = run("function f(n) { return f(n + 1) + 1; } f(0);", "")
            .await
            .expect_err("stack overflow");
        assert_eq!(error_key(&err), "usage_script.stack_overflow", "{err}");
    }

    #[tokio::test]
    async fn oversized_response_with_content_length_is_rejected() {
        let body = vec![b' '; MAX_RESPONSE_BYTES + 1];
        let server = spawn_server(body, false).await;
        let err = run(&script("r => ({})"), &server.base_url)
            .await
            .expect_err("too large");
        assert_eq!(error_key(&err), "usage_script.response_too_large");
    }

    #[tokio::test]
    async fn oversized_chunked_response_is_rejected_while_streaming() {
        // 8 MiB 的分块响应：读取在超过 1 MiB 时即中止
        let body = vec![b' '; 8 * MAX_RESPONSE_BYTES];
        let server = spawn_server(body, true).await;
        let err = run(&script("r => ({})"), &server.base_url)
            .await
            .expect_err("too large");
        assert_eq!(error_key(&err), "usage_script.response_too_large");
    }
}
