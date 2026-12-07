use rquickjs::{Context, Function, Runtime};
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use url::{Host, Url};

use crate::error::AppError;

/// Wall-clock budget for each JS phase (config evaluation, extractor call).
const JS_EXEC_TIMEOUT: Duration = Duration::from_secs(5);
/// Heap limit for each QuickJS runtime. A parsed 4 MiB JSON response alone can
/// exceed 32 MiB, so this leaves headroom for legitimate extractors.
const JS_MEMORY_LIMIT: usize = 64 * 1024 * 1024;
/// Largest response body handed to the extractor.
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
/// Native stack budget for each QuickJS runtime. This is the default of the
/// QuickJS bundled with rquickjs 0.8; the engine bundled with 0.11 defaults
/// to 1 MiB, so the limit is set explicitly. Deep recursion fails with a
/// RangeError and most of the 2 MiB blocking-thread stack stays free.
const JS_STACK_LIMIT: usize = 256 * 1024;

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

    // 3. 在阻塞线程池中提取 request 配置（受时间/内存限制，Runtime 在该线程内创建并释放）
    let config_script = script_with_vars.clone();
    let request = run_js_blocking(move || {
        eval_request_config(&config_script, Instant::now() + JS_EXEC_TIMEOUT)
    })
    .await?;

    // 4. 验证请求 URL（HTTPS 强制 + 同源检查）
    validate_request_url(&request.url, base_url, is_custom_template)?;

    // 5. 发送 HTTP 请求
    let response_data = send_http_request(&request, timeout_secs).await?;

    // 6. 在阻塞线程池中执行 extractor（同样受时间/内存限制）
    let result = run_js_blocking(move || {
        run_extractor(
            &script_with_vars,
            &response_data,
            Instant::now() + JS_EXEC_TIMEOUT,
        )
    })
    .await?;

    // 7. 验证返回值格式
    validate_result(&result)?;

    Ok(result)
}

/// Run a JS phase on the blocking pool so a busy script never pins an async
/// worker. The QuickJS runtime must be created inside `job` (it is `!Send`, and
/// its stack-limit baseline is taken on the creating thread).
async fn run_js_blocking<T, F>(job: F) -> Result<T, AppError>
where
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
    T: Send + 'static,
{
    run_js_blocking_within(job, JS_EXEC_TIMEOUT + JS_TASK_GRACE).await
}

/// Extra time a JS phase may take past its own deadline before the caller
/// stops waiting for it.
const JS_TASK_GRACE: Duration = Duration::from_secs(2);

/// Await `job` on the blocking pool for at most `limit`. The interrupt handler
/// normally stops a script at its deadline; this outer bound only guarantees
/// that the caller gets `usage_script.js_timeout` back if some path is not
/// interruptible. It cannot stop the blocking thread itself.
async fn run_js_blocking_within<T, F>(job: F, limit: Duration) -> Result<T, AppError>
where
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
    T: Send + 'static,
{
    match tokio::time::timeout(limit, tokio::task::spawn_blocking(job)).await {
        Ok(joined) => joined.map_err(|e| {
            AppError::localized(
                "usage_script.js_task_failed",
                format!("脚本执行任务失败: {e}"),
                format!("Script execution task failed: {e}"),
            )
        })?,
        Err(_) => {
            log::warn!(
                "usage script JS phase still running after {limit:?}; no longer waiting for it"
            );
            Err(js_timeout_error())
        }
    }
}

/// Create a QuickJS runtime with heap and stack limits and an interrupt
/// handler that aborts execution once `deadline` has passed.
fn sandboxed_runtime(deadline: Instant) -> Result<Runtime, AppError> {
    let runtime = Runtime::new().map_err(|e| {
        AppError::localized(
            "usage_script.runtime_create_failed",
            format!("创建 JS 运行时失败: {e}"),
            format!("Failed to create JS runtime: {e}"),
        )
    })?;
    runtime.set_memory_limit(JS_MEMORY_LIMIT);
    runtime.set_max_stack_size(JS_STACK_LIMIT);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    Ok(runtime)
}

fn create_context(runtime: &Runtime) -> Result<Context, AppError> {
    Context::full(runtime).map_err(|e| {
        AppError::localized(
            "usage_script.context_create_failed",
            format!("创建 JS 上下文失败: {e}"),
            format!("Failed to create JS context: {e}"),
        )
    })
}

fn js_timeout_error() -> AppError {
    AppError::localized(
        "usage_script.js_timeout",
        "脚本执行超时",
        "Script execution timed out",
    )
}

/// A JS error raised at or after the deadline was caused by the interrupt
/// handler (or by work cut short by it): report it as a timeout.
fn map_js_error(err: AppError, deadline: Instant) -> AppError {
    if Instant::now() >= deadline {
        js_timeout_error()
    } else {
        err
    }
}

/// Evaluate the usage script and extract its `request` config.
fn eval_request_config(script: &str, deadline: Instant) -> Result<RequestConfig, AppError> {
    let runtime = sandboxed_runtime(deadline)?;
    let context = create_context(&runtime)?;

    let request_json = context
        .with(|ctx| {
            // 执行用户代码，获取配置对象
            let config: rquickjs::Object = ctx.eval(script).map_err(|e| {
                AppError::localized(
                    "usage_script.config_parse_failed",
                    format!("解析配置失败: {e}"),
                    format!("Failed to parse config: {e}"),
                )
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
        })
        .map_err(|e| map_js_error(e, deadline))?;

    // 解析 request 配置
    serde_json::from_str(&request_json).map_err(|e| {
        AppError::localized(
            "usage_script.request_format_invalid",
            format!("request 配置格式错误: {e}"),
            format!("Invalid request config format: {e}"),
        )
    })
}

/// Re-evaluate the usage script and call `extractor(response)`.
fn run_extractor(script: &str, response_json: &str, deadline: Instant) -> Result<Value, AppError> {
    let runtime = sandboxed_runtime(deadline)?;
    let context = create_context(&runtime)?;

    context
        .with(|ctx| {
            // 重新 eval 获取配置对象
            let config: rquickjs::Object = ctx.eval(script).map_err(|e| {
                AppError::localized(
                    "usage_script.config_reparse_failed",
                    format!("重新解析配置失败: {e}"),
                    format!("Failed to re-parse config: {e}"),
                )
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
            let response_js: rquickjs::Value = ctx.json_parse(response_json).map_err(|e| {
                AppError::localized(
                    "usage_script.response_parse_failed",
                    format!("解析响应 JSON 失败: {e}"),
                    format!("Failed to parse response JSON: {e}"),
                )
            })?;

            // 调用 extractor(response)
            let result_js: rquickjs::Value = extractor.call((response_js,)).map_err(|e| {
                AppError::localized(
                    "usage_script.extractor_exec_failed",
                    format!("执行 extractor 失败: {e}"),
                    format!("Failed to execute extractor: {e}"),
                )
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
        })
        .map_err(|e| map_js_error(e, deadline))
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
    send_http_request_with(&client, config, timeout_secs).await
}

/// [`send_http_request`] with an explicit client (tests pass a direct one, so
/// they neither depend on the global client nor on proxy environment variables).
async fn send_http_request_with(
    client: &reqwest::Client,
    config: &RequestConfig,
    timeout_secs: u64,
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
    let mut resp = req.send().await.map_err(|e| {
        AppError::localized(
            "usage_script.request_failed",
            format!("请求失败: {e}"),
            format!("Request failed: {e}"),
        )
    })?;

    let status = resp.status();
    let encoding = response_encoding(resp.headers());

    // 分块读取响应体，超过 MAX_RESPONSE_BYTES 即停止（时长已由请求超时约束）
    let mut body: Vec<u8> = Vec::new();
    let mut too_large = false;
    while let Some(chunk) = resp.chunk().await.map_err(|e| {
        AppError::localized(
            "usage_script.read_response_failed",
            format!("读取响应失败: {e}"),
            format!("Failed to read response: {e}"),
        )
    })? {
        if !append_capped(&mut body, &chunk, MAX_RESPONSE_BYTES) {
            too_large = true;
            break;
        }
    }
    // 与 `Response::text()` 一致：按 Content-Type 的 charset（默认 UTF-8）解码，
    // 嗅探并去除 BOM，非法字节替换为 U+FFFD
    let (decoded, _, _) = encoding.decode(&body);
    let text = decoded.into_owned();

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

    if too_large {
        let limit_mib = MAX_RESPONSE_BYTES / (1024 * 1024);
        return Err(AppError::localized(
            "usage_script.response_too_large",
            format!("响应体过大（超过 {limit_mib} MiB）"),
            format!("Response body is too large (over {limit_mib} MiB)"),
        ));
    }

    Ok(text)
}

/// The body encoding reqwest's `Response::text()` would use: the Content-Type
/// `charset` parameter if it names a known encoding, otherwise UTF-8. Decoding
/// with [`encoding_rs::Encoding::decode`] then sniffs and strips a BOM, exactly
/// like `text()` (which `send_http_request_with` cannot call because it caps
/// the body while reading).
fn response_encoding(headers: &reqwest::header::HeaderMap) -> &'static encoding_rs::Encoding {
    headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<mime::Mime>().ok())
        .and_then(|mime| {
            mime.get_param(mime::CHARSET)
                .and_then(|charset| encoding_rs::Encoding::for_label(charset.as_str().as_bytes()))
        })
        .unwrap_or(encoding_rs::UTF_8)
}

/// Append `chunk` to `body` unless that would make it exceed `max_bytes`.
/// Returns `false` (leaving the first `max_bytes` bytes in `body`) when the
/// cap is exceeded.
fn append_capped(body: &mut Vec<u8>, chunk: &[u8], max_bytes: usize) -> bool {
    let room = max_bytes.saturating_sub(body.len());
    if chunk.len() > room {
        body.extend_from_slice(&chunk[..room]);
        return false;
    }
    body.extend_from_slice(chunk);
    true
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

    fn deadline_in(ms: u64) -> Instant {
        Instant::now() + Duration::from_millis(ms)
    }

    fn error_key(err: &AppError) -> Option<&'static str> {
        match err {
            AppError::Localized { key, .. } => Some(key),
            _ => None,
        }
    }

    const SAMPLE_SCRIPT: &str = r#"({
        request: {
            url: "https://api.example.com/v1/usage",
            method: "GET",
            headers: { "Authorization": "Bearer test-key" }
        },
        extractor: function (response) {
            return { isValid: true, remaining: response.balance, unit: "USD" };
        }
    })"#;

    #[test]
    fn eval_request_config_and_run_extractor_keep_working() {
        let request = eval_request_config(SAMPLE_SCRIPT, deadline_in(5_000)).expect("config");
        assert_eq!(request.url, "https://api.example.com/v1/usage");
        assert_eq!(request.method, "GET");
        assert_eq!(
            request.headers.get("Authorization").map(String::as_str),
            Some("Bearer test-key")
        );

        let result = run_extractor(SAMPLE_SCRIPT, r#"{"balance": 12.5}"#, deadline_in(5_000))
            .expect("extractor");
        assert_eq!(
            result,
            serde_json::json!({ "isValid": true, "remaining": 12.5, "unit": "USD" })
        );
        validate_result(&result).expect("valid usage result");
    }

    #[test]
    fn eval_config_infinite_loop_times_out() {
        for script in ["while(true){}", "try { while(true){} } catch (e) {} ({})"] {
            let started = Instant::now();
            let err = eval_request_config(script, deadline_in(200))
                .expect_err("an infinite loop must not succeed");
            assert_eq!(error_key(&err), Some("usage_script.js_timeout"), "{script}");
            assert!(started.elapsed() < Duration::from_secs(2), "{script}");
        }
    }

    #[test]
    fn extractor_infinite_loop_times_out() {
        let script = r#"({
            request: { url: "https://api.example.com", method: "GET" },
            extractor: function (response) { while (true) {} }
        })"#;
        let started = Instant::now();
        let err = run_extractor(script, "{}", deadline_in(200))
            .expect_err("an infinite extractor must not succeed");
        assert_eq!(error_key(&err), Some("usage_script.js_timeout"));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn memory_bomb_is_rejected() {
        let started = Instant::now();
        let result = eval_request_config(
            "let a=[]; while(true) a.push(new Array(1e6).fill(1))",
            deadline_in(2_000),
        );
        assert!(
            result.is_err(),
            "memory bomb must fail (out of memory or timeout)"
        );
        assert!(started.elapsed() < Duration::from_secs(10));

        // The process (and a fresh runtime) still work afterwards.
        eval_request_config(SAMPLE_SCRIPT, deadline_in(5_000)).expect("runtime still usable");
    }

    #[test]
    fn js_error_before_deadline_keeps_its_own_key() {
        let err = eval_request_config("this is not javascript (", deadline_in(5_000))
            .expect_err("syntax error");
        assert_eq!(error_key(&err), Some("usage_script.config_parse_failed"));

        let err = run_extractor(
            r#"({ request: {}, extractor: function () { throw new Error("boom"); } })"#,
            "{}",
            deadline_in(5_000),
        )
        .expect_err("throwing extractor");
        assert_eq!(error_key(&err), Some("usage_script.extractor_exec_failed"));
    }

    /// Deepest recursion `runtime` allows before QuickJS throws a RangeError.
    fn max_recursion_depth(runtime: &Runtime) -> i32 {
        let context = create_context(runtime).expect("context");
        context.with(|ctx| {
            ctx.eval::<i32, _>("var d = 0; function f() { d++; f(); } try { f(); } catch (e) {} d")
                .expect("recursion probe")
        })
    }

    #[test]
    fn sandboxed_runtime_keeps_the_256_kib_stack_limit() {
        let sandboxed =
            max_recursion_depth(&sandboxed_runtime(deadline_in(5_000)).expect("runtime"));
        let engine_default = max_recursion_depth(&Runtime::new().expect("runtime"));
        assert!(sandboxed > 0);
        // The engine's own default (1 MiB in rquickjs 0.11) allows about four
        // times the depth of JS_STACK_LIMIT.
        assert!(
            sandboxed * 2 < engine_default,
            "sandboxed depth {sandboxed} vs engine default {engine_default}"
        );
    }

    #[test]
    fn runaway_recursion_fails_without_crashing() {
        let err = eval_request_config("function f() { return f() + 1; } f()", deadline_in(5_000))
            .expect_err("runaway recursion must fail");
        assert_eq!(error_key(&err), Some("usage_script.config_parse_failed"));

        let err = run_extractor(
            r#"({ request: {}, extractor: function () { function f() { return f() + 1; } return f(); } })"#,
            "{}",
            deadline_in(5_000),
        )
        .expect_err("runaway recursion must fail");
        assert_eq!(error_key(&err), Some("usage_script.extractor_exec_failed"));
    }

    /// Catastrophic backtracking: the run time doubles with every extra "a",
    /// so unless the regex engine polls the interrupt handler this runs for
    /// hours past any deadline.
    const BACKTRACKING_REGEX: &str = r#"/(a+)+$/.test("a".repeat(40) + "b")"#;

    /// Runs `job` on its own thread and fails the test if it has not returned
    /// within `limit`, so a regression fails fast instead of hanging the suite.
    fn finishes_within<T: Send + 'static>(
        limit: Duration,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        rx.recv_timeout(limit)
            .unwrap_or_else(|_| panic!("JS did not return within {limit:?}"))
    }

    #[test]
    fn regex_backtracking_in_config_times_out() {
        let script = format!(
            r#"({{ request: {{ url: "https://api.example.com", method: "GET", ok: {BACKTRACKING_REGEX} }} }})"#
        );
        let started = Instant::now();
        let err = finishes_within(Duration::from_secs(2), move || {
            eval_request_config(&script, deadline_in(300))
        })
        .expect_err("a backtracking regex must not succeed");
        assert_eq!(error_key(&err), Some("usage_script.js_timeout"));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn regex_backtracking_in_extractor_times_out() {
        let script = format!(
            r#"({{
                request: {{ url: "https://api.example.com", method: "GET" }},
                extractor: function (response) {{ return {{ isValid: {BACKTRACKING_REGEX} }}; }}
            }})"#
        );
        let started = Instant::now();
        let err = finishes_within(Duration::from_secs(2), move || {
            run_extractor(&script, "{}", deadline_in(300))
        })
        .expect_err("a backtracking regex must not succeed");
        assert_eq!(error_key(&err), Some("usage_script.js_timeout"));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn run_js_blocking_stops_waiting_after_its_limit() {
        let started = Instant::now();
        let err = run_js_blocking_within(
            || {
                std::thread::sleep(Duration::from_millis(500));
                Ok(())
            },
            Duration::from_millis(50),
        )
        .await
        .expect_err("a job past the limit must not be awaited");
        assert_eq!(error_key(&err), Some("usage_script.js_timeout"));
        assert!(started.elapsed() < Duration::from_millis(400));

        let value = run_js_blocking_within(|| Ok(7), Duration::from_secs(5))
            .await
            .expect("a quick job returns its value");
        assert_eq!(value, 7);
    }

    #[test]
    fn append_capped_stops_past_the_limit() {
        let mut body = Vec::new();
        assert!(append_capped(&mut body, b"abcd", 6));
        assert!(
            append_capped(&mut body, b"ef", 6),
            "exactly at the limit is fine"
        );
        assert!(!append_capped(&mut body, b"g", 6));
        assert_eq!(body, b"abcdef");

        let mut body = Vec::new();
        assert!(!append_capped(&mut body, b"0123456789", 4));
        assert_eq!(body, b"0123");
    }

    /// A client that always connects directly, so loopback test servers are
    /// reached regardless of the developer's proxy environment variables.
    fn direct_client() -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("build direct client")
    }

    /// Serve one HTTP response with a body of `body_len` bytes on 127.0.0.1.
    fn spawn_body_server(
        status_line: &'static str,
        body_len: usize,
    ) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local listener");
        let port = listener.local_addr().expect("local addr").port();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let head = format!(
                    "HTTP/1.1 {status_line}\r\ncontent-type: application/json\r\ncontent-length: {body_len}\r\nconnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
                // The client may hang up once it has read enough; ignore write errors.
                let _ = stream.write_all(&vec![b' '; body_len]);
                let _ = stream.flush();
            }
        });
        (format!("http://127.0.0.1:{port}/usage"), handle)
    }

    fn get_request(url: String) -> RequestConfig {
        RequestConfig {
            url,
            method: "GET".to_string(),
            headers: HashMap::new(),
            body: None,
        }
    }

    #[tokio::test]
    async fn send_http_request_rejects_response_over_limit() {
        let (url, handle) = spawn_body_server("200 OK", MAX_RESPONSE_BYTES + 1);

        let err = send_http_request_with(&direct_client(), &get_request(url), 10)
            .await
            .expect_err("oversized body must be rejected");
        assert_eq!(error_key(&err), Some("usage_script.response_too_large"));
        handle.join().expect("server thread");
    }

    #[tokio::test]
    async fn send_http_request_accepts_response_at_limit() {
        let (url, handle) = spawn_body_server("200 OK", MAX_RESPONSE_BYTES);

        let text = send_http_request_with(&direct_client(), &get_request(url), 10)
            .await
            .expect("a body of exactly the limit is accepted");
        assert_eq!(text.len(), MAX_RESPONSE_BYTES);
        handle.join().expect("server thread");
    }

    #[tokio::test]
    async fn send_http_request_reports_http_error_even_when_body_is_huge() {
        let (url, handle) = spawn_body_server("500 Internal Server Error", MAX_RESPONSE_BYTES + 1);

        let err = send_http_request_with(&direct_client(), &get_request(url), 10)
            .await
            .expect_err("HTTP 500");
        assert_eq!(error_key(&err), Some("usage_script.http_error"));
        handle.join().expect("server thread");
    }

    /// Serve `conns` identical HTTP 200 responses with the given Content-Type
    /// and raw body bytes on 127.0.0.1.
    fn spawn_raw_server(
        content_type: &'static str,
        body: Vec<u8>,
        conns: usize,
    ) -> (String, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind local listener");
        let port = listener.local_addr().expect("local addr").port();
        let handle = std::thread::spawn(move || {
            for _ in 0..conns {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 4096];
                    let _ = stream.read(&mut buf);
                    let head = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&body);
                    let _ = stream.flush();
                }
            }
        });
        (format!("http://127.0.0.1:{port}/usage"), handle)
    }

    /// Fetch `url` once with `Response::text()` and once through
    /// `send_http_request_with`, returning both decoded bodies.
    async fn text_and_capped(url: String) -> (String, String) {
        let via_text = direct_client()
            .get(&url)
            .send()
            .await
            .expect("request via text()")
            .text()
            .await
            .expect("decode via text()");
        let via_capped = send_http_request_with(&direct_client(), &get_request(url), 10)
            .await
            .expect("request via send_http_request_with");
        (via_text, via_capped)
    }

    #[tokio::test]
    async fn send_http_request_strips_utf8_bom_like_text() {
        for content_type in ["application/json; charset=utf-8", "application/json"] {
            let mut body = vec![0xEF, 0xBB, 0xBF];
            body.extend_from_slice(br#"{"balance":12.3}"#);
            let (url, handle) = spawn_raw_server(content_type, body, 2);

            let (via_text, text) = text_and_capped(url).await;
            handle.join().expect("server thread");
            assert_eq!(text, via_text, "{content_type}: must decode like text()");
            assert_eq!(text, r#"{"balance":12.3}"#, "{content_type}: BOM stripped");

            let script = r#"({
                request: {},
                extractor: function (r) {
                    return { isValid: true, remaining: r.balance, unit: "USD" };
                }
            })"#;
            let result = run_extractor(script, &text, deadline_in(5_000))
                .expect("BOM-prefixed JSON must still parse");
            assert_eq!(result["remaining"], 12.3);
        }
    }

    #[tokio::test]
    async fn send_http_request_honours_content_type_charset() {
        let mut body = br#"{"plan":""#.to_vec();
        body.extend_from_slice(&[0xCC, 0xD7, 0xB2, 0xCD]); // "套餐" in GBK
        body.extend_from_slice(br#""}"#);
        let (url, handle) = spawn_raw_server("application/json; charset=gbk", body, 2);

        let (via_text, text) = text_and_capped(url).await;
        handle.join().expect("server thread");
        assert_eq!(text, via_text, "must decode like text()");
        assert_eq!(text, r#"{"plan":"套餐"}"#);
    }

    /// End-to-end through the public entry point. Network-free: with a custom
    /// template and an empty base_url nothing is validated up front, and the
    /// config phase fails before any HTTP request. Takes about JS_EXEC_TIMEOUT
    /// (5 s) because the production deadline is used.
    #[tokio::test]
    async fn execute_usage_script_rejects_infinite_loop() {
        let started = Instant::now();
        let err = execute_usage_script("while(true){}", "", "", 10, None, None, Some("custom"))
            .await
            .expect_err("an infinite loop must not hang");
        assert_eq!(error_key(&err), Some("usage_script.js_timeout"));
        assert!(started.elapsed() < JS_EXEC_TIMEOUT + Duration::from_secs(5));
    }
}
