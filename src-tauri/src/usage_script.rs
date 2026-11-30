use rquickjs::{Context, Function, Runtime};
use serde_json::Value;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use url::{Host, Url};

use crate::error::AppError;

/// Largest response body a usage script may read (CCS-525).
pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

/// `UsageScript::origin` value for scripts imported through a deep link.
pub const ORIGIN_DEEPLINK: &str = "deeplink";

/// Whether a script may reach private/loopback/link-local addresses (CCS-525).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PrivateNetworkPolicy {
    /// Scripts the user wrote or picked from a template.
    #[default]
    Allow,
    /// Scripts imported via deep link: private ranges are refused unless the
    /// request host is one the user approved.
    Deny { approved_hosts: Vec<String> },
}

impl PrivateNetworkPolicy {
    pub fn for_script(script: &crate::provider::UsageScript) -> Self {
        if script.origin.as_deref() == Some(ORIGIN_DEEPLINK) {
            Self::Deny {
                approved_hosts: script.approved_private_hosts.clone().unwrap_or_default(),
            }
        } else {
            Self::Allow
        }
    }
}

/// 执行用量查询脚本（不限制私有网络；生产代码走 `execute_usage_script_with_policy`）
#[cfg(test)]
pub async fn execute_usage_script(
    script_code: &str,
    api_key: &str,
    base_url: &str,
    timeout_secs: u64,
    access_token: Option<&str>,
    user_id: Option<&str>,
    template_type: Option<&str>,
) -> Result<Value, AppError> {
    execute_usage_script_with_policy(
        script_code,
        api_key,
        base_url,
        timeout_secs,
        access_token,
        user_id,
        template_type,
        &PrivateNetworkPolicy::Allow,
    )
    .await
}

/// 执行用量查询脚本（带私有网络策略）
#[allow(clippy::too_many_arguments)]
pub async fn execute_usage_script_with_policy(
    script_code: &str,
    api_key: &str,
    base_url: &str,
    timeout_secs: u64,
    access_token: Option<&str>,
    user_id: Option<&str>,
    template_type: Option<&str>,
    network: &PrivateNetworkPolicy,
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

    // 3. 在独立作用域中提取 request 配置（确保 Runtime/Context 在 await 前释放）
    //    脚本运行在阻塞线程上，并受时间/内存/栈限制约束，避免卡死 tokio worker。
    let script_deadline = script_time_limit(timeout_secs);
    let script_for_config = script_with_vars.clone();
    let request_config = run_blocking(move || {
        let script_with_vars = script_for_config;
        let (_runtime, context, interrupted) = new_sandboxed_context(script_deadline)?;

        context
            .with(|ctx| {
                // 执行用户代码，获取配置对象
                let config: rquickjs::Object = ctx.eval(script_with_vars.clone()).map_err(|e| {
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
            .map_err(|e| map_sandbox_error(e, script_deadline, &interrupted))
    })
    .await?; // Runtime 和 Context 在这里被 drop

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
    let response_data = send_http_request(&request, timeout_secs, network).await?;

    // 7. 在独立作用域中执行 extractor（确保 Runtime/Context 在函数结束前释放）
    let result: Value = run_blocking(move || {
        let (_runtime, context, interrupted) = new_sandboxed_context(script_deadline)?;

        context
            .with(|ctx| {
                // 重新 eval 获取配置对象
                let config: rquickjs::Object = ctx.eval(script_with_vars.clone()).map_err(|e| {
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
                let response_js: rquickjs::Value =
                    ctx.json_parse(response_data.as_str()).map_err(|e| {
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
            .map_err(|e| map_sandbox_error(e, script_deadline, &interrupted))
    })
    .await?; // Runtime 和 Context 在这里被 drop

    // 8. 验证返回值格式
    validate_result(&result)?;

    Ok(result)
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
    config: &RequestConfig,
    timeout_secs: u64,
    network: &PrivateNetworkPolicy,
) -> Result<String, AppError> {
    // 使用全局 HTTP 客户端（已包含代理配置）；深链脚本使用受限客户端（CCS-525）
    let client = match network {
        PrivateNetworkPolicy::Allow => crate::proxy::http_client::get(),
        PrivateNetworkPolicy::Deny { approved_hosts } => {
            guarded_client(&config.url, approved_hosts).await?
        }
    };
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
            "usage_script.http_error",
            format!("HTTP {status} : {preview}"),
            format!("HTTP {status} : {preview}"),
        ));
    }

    Ok(text)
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
    // 变量值以 JS 字符串字面量内容的形式转义后再替换：模板变量总是出现在
    // 字符串字面量（'..' / ".." / `..`）内部，转义后凭据中的引号、反斜杠、
    // `${` 或换行都无法跳出字面量注入代码。
    let mut replaced = script_code
        .replace("{{apiKey}}", &escape_js_string_content(api_key))
        .replace("{{baseUrl}}", &escape_js_string_content(base_url));

    if let Some(token) = access_token {
        replaced = replaced.replace("{{accessToken}}", &escape_js_string_content(token));
    }
    if let Some(uid) = user_id {
        replaced = replaced.replace("{{userId}}", &escape_js_string_content(uid));
    }

    replaced
}

/// 将任意文本转义为可安全嵌入任意 JS 字符串字面量（单引号、双引号、模板字符串）的内容。
fn escape_js_string_content(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '"' => out.push_str("\\\""),
            '`' => out.push_str("\\`"),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// 单个脚本阶段允许的最长 CPU 时间
const MAX_SCRIPT_SECS: u64 = 60;
const DEFAULT_SCRIPT_SECS: u64 = 10;
/// JS 堆上限
const SCRIPT_MEMORY_LIMIT: usize = 32 * 1024 * 1024;
/// JS 栈上限
const SCRIPT_STACK_LIMIT: usize = 1024 * 1024;

fn script_time_limit(timeout_secs: u64) -> std::time::Duration {
    let secs = if timeout_secs == 0 {
        DEFAULT_SCRIPT_SECS
    } else {
        timeout_secs.min(MAX_SCRIPT_SECS)
    };
    std::time::Duration::from_secs(secs)
}

/// 创建带有中断、内存和栈限制的 JS 运行时
type InterruptFlag = std::sync::Arc<std::sync::atomic::AtomicBool>;

fn new_sandboxed_context(
    limit: std::time::Duration,
) -> Result<(Runtime, Context, InterruptFlag), AppError> {
    let runtime = Runtime::new().map_err(|e| {
        AppError::localized(
            "usage_script.runtime_create_failed",
            format!("创建 JS 运行时失败: {e}"),
            format!("Failed to create JS runtime: {e}"),
        )
    })?;
    runtime.set_memory_limit(SCRIPT_MEMORY_LIMIT);
    runtime.set_max_stack_size(SCRIPT_STACK_LIMIT);
    let deadline = std::time::Instant::now() + limit;
    let interrupted: InterruptFlag = Default::default();
    let flag = interrupted.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        let expired = std::time::Instant::now() >= deadline;
        if expired {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        expired
    })));
    let context = Context::full(&runtime).map_err(|e| {
        AppError::localized(
            "usage_script.context_create_failed",
            format!("创建 JS 上下文失败: {e}"),
            format!("Failed to create JS context: {e}"),
        )
    })?;
    Ok((runtime, context, interrupted))
}

/// 把被中断/超内存的脚本错误转换为明确的错误类型
fn map_sandbox_error(
    err: AppError,
    limit: std::time::Duration,
    interrupted: &InterruptFlag,
) -> AppError {
    let msg = err.to_string();
    if interrupted.load(std::sync::atomic::Ordering::Relaxed) || msg.contains("interrupted") {
        AppError::localized(
            "usage_script.timeout",
            format!("脚本执行超时（超过 {} 秒）", limit.as_secs()),
            format!("Script execution timed out after {}s", limit.as_secs()),
        )
    } else if msg.contains("out of memory") {
        AppError::localized(
            "usage_script.out_of_memory",
            "脚本内存超出限制",
            "Script exceeded its memory limit",
        )
    } else {
        err
    }
}

/// 在阻塞线程池上运行脚本，避免阻塞异步运行时
async fn run_blocking<T, F>(f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
{
    tokio::task::spawn_blocking(f).await.map_err(|e| {
        AppError::localized(
            "usage_script.thread_failed",
            format!("脚本执行线程失败: {e}"),
            format!("Script worker failed: {e}"),
        )
    })?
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

fn response_too_large(cap: usize) -> AppError {
    AppError::localized(
        "usage_script.response_too_large",
        format!("响应超过 {} KB 上限", cap / 1024),
        format!("Response exceeds the {} KB limit", cap / 1024),
    )
}

/// Read a response body, failing once it exceeds `cap` bytes (CCS-525).
async fn read_body_capped(mut resp: reqwest::Response, cap: usize) -> Result<String, AppError> {
    if resp.content_length().is_some_and(|len| len > cap as u64) {
        return Err(response_too_large(cap));
    }
    let mut body: Vec<u8> = Vec::new();
    loop {
        let chunk = resp.chunk().await.map_err(|e| {
            AppError::localized(
                "usage_script.read_response_failed",
                format!("读取响应失败: {e}"),
                format!("Failed to read response: {e}"),
            )
        })?;
        let Some(chunk) = chunk else { break };
        if body.len() + chunk.len() > cap {
            return Err(response_too_large(cap));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Loopback, RFC 1918, link-local, CGNAT, unique-local and other
/// non-public addresses a deep-link script may not reach (CCS-525).
pub(crate) fn is_private_or_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 CGNAT
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_or_local(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (first & 0xfe00) == 0xfc00 // fc00::/7 unique local
                || (first & 0xffc0) == 0xfe80 // fe80::/10 link local
        }
    }
}

fn private_network_blocked(host: &str) -> AppError {
    AppError::localized(
        "usage_script.private_network_blocked",
        format!(
            "深链导入的脚本不能访问私有/本地网络地址 {host}；如确需访问，请在用量脚本设置中批准该主机"
        ),
        format!(
            "Scripts imported via deep link may not reach the private/local address {host}; approve the host in the usage script settings to allow it"
        ),
    )
}

/// Resolve the request host and refuse private/local targets unless the
/// host was approved. Returns the addresses the request must use.
pub(crate) async fn check_private_network(
    url: &str,
    approved_hosts: &[String],
) -> Result<Option<(String, Vec<SocketAddr>)>, AppError> {
    let parsed = Url::parse(url).map_err(|e| {
        AppError::localized(
            "usage_script.request_url_invalid",
            format!("请求 URL 无效: {e}"),
            format!("Invalid request URL: {e}"),
        )
    })?;
    let host = match parsed.host() {
        Some(Host::Domain(d)) => d.to_string(),
        Some(Host::Ipv4(ip)) => ip.to_string(),
        Some(Host::Ipv6(ip)) => ip.to_string(),
        None => return Err(private_network_blocked("")),
    };
    if approved_hosts.iter().any(|h| {
        h.trim()
            .trim_matches(['[', ']'])
            .eq_ignore_ascii_case(&host)
    }) {
        return Ok(None);
    }
    let port = parsed.port_or_known_default().unwrap_or(443);
    let lookup_host = host.clone();
    let addrs: Vec<SocketAddr> = tokio::task::spawn_blocking(move || {
        (lookup_host.as_str(), port)
            .to_socket_addrs()
            .map(|it| it.collect::<Vec<_>>())
    })
    .await
    .map_err(|e| AppError::Message(format!("dns lookup task failed: {e}")))?
    .map_err(|e| {
        AppError::localized(
            "usage_script.request_failed",
            format!("请求失败: 无法解析 {host}: {e}"),
            format!("Request failed: cannot resolve {host}: {e}"),
        )
    })?;
    if addrs.is_empty() || addrs.iter().any(|a| is_private_or_local(a.ip())) {
        return Err(private_network_blocked(&host));
    }
    Ok(Some((host, addrs)))
}

/// HTTP client for deep-link scripts: the host is pinned to the addresses
/// that passed the private-network check (no DNS rebinding) and redirects
/// are not followed (a redirect could point at a private address).
async fn guarded_client(url: &str, approved_hosts: &[String]) -> Result<reqwest::Client, AppError> {
    let Some((host, addrs)) = check_private_network(url, approved_hosts).await? else {
        return Ok(crate::proxy::http_client::get());
    };
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(&host, &addrs);
    if let Some(proxy_url) = crate::proxy::http_client::get_current_proxy_url() {
        if let Ok(proxy) = reqwest::Proxy::all(&proxy_url) {
            builder = builder.proxy(proxy);
        }
    }
    builder
        .build()
        .map_err(|e| AppError::Message(format!("failed to build HTTP client: {e}")))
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

    fn error_key(err: &AppError) -> &'static str {
        match err {
            AppError::Localized { key, .. } => key,
            _ => "",
        }
    }

    #[tokio::test]
    async fn infinite_loop_is_interrupted() {
        let started = std::time::Instant::now();
        let err = execute_usage_script("while (true) {}", "", "", 1, None, None, Some("custom"))
            .await
            .expect_err("infinite loop must not succeed");
        assert_eq!(error_key(&err), "usage_script.timeout", "{err}");
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
    }

    #[tokio::test]
    async fn runaway_allocation_hits_memory_limit() {
        let script = "let a = []; while (true) { a.push(new Array(100000).fill('xxxxxxxx')); }";
        let err = execute_usage_script(script, "", "", 30, None, None, Some("custom"))
            .await
            .expect_err("allocation bomb must fail");
        assert!(
            matches!(
                error_key(&err),
                "usage_script.out_of_memory"
                    | "usage_script.timeout"
                    | "usage_script.config_parse_failed"
            ),
            "{err}"
        );
    }

    #[tokio::test]
    async fn deep_recursion_fails_cleanly() {
        let script = "function f(n) { return f(n + 1) + 1; } f(0);";
        let err = execute_usage_script(script, "", "", 5, None, None, Some("custom"))
            .await
            .expect_err("stack overflow must fail");
        assert!(!error_key(&err).is_empty(), "{err}");
    }

    #[test]
    fn credentials_cannot_break_out_of_string_literals() {
        let key = "a\"b'c`d${globalThis.x=1}\\e\nf\u{2028}g";
        let script = build_script_with_vars(
            "({ d: \"{{apiKey}}\", s: '{{apiKey}}', t: `{{apiKey}}` })",
            key,
            "",
            None,
            None,
        );
        let runtime = Runtime::new().unwrap();
        let context = Context::full(&runtime).unwrap();
        context.with(|ctx| {
            let obj: rquickjs::Object = ctx.eval(script).unwrap();
            for field in ["d", "s", "t"] {
                let v: String = obj.get(field).unwrap();
                assert_eq!(v, key, "field {field}");
            }
            let injected: rquickjs::Value = ctx.globals().get("x").unwrap();
            assert!(injected.is_undefined());
        });
    }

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
}

#[cfg(test)]
mod response_cap_and_private_network_tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn error_key(err: &AppError) -> &'static str {
        match err {
            AppError::Localized { key, .. } => key,
            _ => "",
        }
    }

    /// One-shot HTTP server on 127.0.0.1 answering with `body`.
    async fn serve_once(body: Vec<u8>, with_length: bool) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await;
            let head = if with_length {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
            } else {
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_string()
            };
            let _ = sock.write_all(head.as_bytes()).await;
            let _ = sock.write_all(&body).await;
            let _ = sock.shutdown().await;
        });
        format!("http://{addr}/")
    }

    async fn fetch_capped(url: &str, cap: usize) -> Result<String, AppError> {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let resp = client.get(url).send().await.unwrap();
        read_body_capped(resp, cap).await
    }

    #[tokio::test]
    async fn body_within_cap_is_returned() {
        let url = serve_once(b"{\"ok\":true}".to_vec(), true).await;
        assert_eq!(fetch_capped(&url, 1024).await.unwrap(), "{\"ok\":true}");
    }

    #[tokio::test]
    async fn oversized_body_with_content_length_is_rejected() {
        let url = serve_once(vec![b'a'; MAX_RESPONSE_BYTES + 1], true).await;
        let err = fetch_capped(&url, MAX_RESPONSE_BYTES).await.unwrap_err();
        assert_eq!(error_key(&err), "usage_script.response_too_large");
    }

    #[tokio::test]
    async fn oversized_streamed_body_without_length_is_rejected() {
        let url = serve_once(vec![b'a'; MAX_RESPONSE_BYTES + 4096], false).await;
        let err = fetch_capped(&url, MAX_RESPONSE_BYTES).await.unwrap_err();
        assert_eq!(error_key(&err), "usage_script.response_too_large");
    }

    #[test]
    fn private_and_local_ranges_are_detected() {
        for ip in [
            IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(10, 1, 2, 3)),
            IpAddr::V4(Ipv4Addr::new(172, 16, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1)),
            IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)),
            IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(0, 0, 0, 0)),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
            IpAddr::V6("fd00::1".parse().unwrap()),
            IpAddr::V6("fe80::1".parse().unwrap()),
            IpAddr::V6("::ffff:192.168.0.1".parse().unwrap()),
        ] {
            assert!(is_private_or_local(ip), "{ip} should be private/local");
        }
        for ip in [
            IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)),
            IpAddr::V4(Ipv4Addr::new(100, 128, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(172, 32, 0, 1)),
            IpAddr::V6("2606:4700::1111".parse().unwrap()),
        ] {
            assert!(!is_private_or_local(ip), "{ip} should be public");
        }
    }

    #[tokio::test]
    async fn deeplink_policy_blocks_private_hosts() {
        for url in [
            "http://127.0.0.1:8080/api",
            "http://192.168.1.10/usage",
            "https://169.254.169.254/latest/meta-data",
            "http://[fe80::1]/x",
            "http://localhost:3000/x",
        ] {
            let err = check_private_network(url, &[]).await.unwrap_err();
            assert_eq!(
                error_key(&err),
                "usage_script.private_network_blocked",
                "{url}"
            );
        }
    }

    #[tokio::test]
    async fn approved_host_is_allowed() {
        let approved = vec!["192.168.1.10".to_string(), "[::1]".to_string()];
        assert!(
            check_private_network("http://192.168.1.10/usage", &approved)
                .await
                .unwrap()
                .is_none()
        );
        assert!(check_private_network("http://[::1]:8080/", &approved)
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn public_ip_literal_passes_and_is_pinned() {
        let (host, addrs) = check_private_network("https://8.8.8.8/v1/usage", &[])
            .await
            .unwrap()
            .expect("public address is checked and pinned");
        assert_eq!(host, "8.8.8.8");
        assert_eq!(addrs, vec!["8.8.8.8:443".parse::<SocketAddr>().unwrap()]);
    }

    #[tokio::test]
    async fn deeplink_script_cannot_reach_loopback_end_to_end() {
        let url = serve_once(b"{\"remaining\":1}".to_vec(), true).await;
        let script = format!(
            "({{ request: {{ url: \"{url}\", method: \"GET\" }}, extractor: function(r) {{ return {{ remaining: r.remaining, unit: \"USD\" }}; }} }})"
        );
        let err = execute_usage_script_with_policy(
            &script,
            "",
            "",
            5,
            None,
            None,
            Some("custom"),
            &PrivateNetworkPolicy::Deny {
                approved_hosts: vec![],
            },
        )
        .await
        .unwrap_err();
        assert_eq!(error_key(&err), "usage_script.private_network_blocked");
    }

    #[test]
    fn policy_follows_script_origin() {
        let mut script: crate::provider::UsageScript = serde_json::from_value(serde_json::json!({
            "enabled": true,
            "language": "javascript",
            "code": ""
        }))
        .unwrap();
        assert_eq!(
            PrivateNetworkPolicy::for_script(&script),
            PrivateNetworkPolicy::Allow
        );
        script.origin = Some(ORIGIN_DEEPLINK.to_string());
        script.approved_private_hosts = Some(vec!["nas.local".to_string()]);
        assert_eq!(
            PrivateNetworkPolicy::for_script(&script),
            PrivateNetworkPolicy::Deny {
                approved_hosts: vec!["nas.local".to_string()]
            }
        );
    }
}
