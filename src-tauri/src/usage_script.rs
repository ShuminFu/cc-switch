use rquickjs::{Context, Function, Runtime};
use serde_json::Value;
use std::collections::HashMap;
use url::{Host, Url};

use crate::error::AppError;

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

    // 3. 在沙箱中执行脚本提取 request 配置（SEC-05：spawn_blocking + 内存/栈/时间限制）
    let script_for_request = script_with_vars.clone();
    let request_config = run_blocking_js(move || eval_request_config(&script_for_request)).await?;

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

    // 7. 在沙箱中执行 extractor（JS 运行时不能跨 await 存活，因此这里需重新 eval 一次脚本）
    let result: Value =
        run_blocking_js(move || eval_extractor(&script_with_vars, &response_data)).await?;

    // 8. 验证返回值格式
    validate_result(&result)?;

    Ok(result)
}

/// 单次脚本执行的 CPU 时间上限
const SCRIPT_EVAL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
/// JS 堆内存上限
const SCRIPT_MEMORY_LIMIT_BYTES: usize = 32 * 1024 * 1024;
/// JS 栈上限
const SCRIPT_MAX_STACK_BYTES: usize = 1024 * 1024;

/// 在阻塞线程池中运行 JS（避免占用 tokio worker）
async fn run_blocking_js<T, F>(f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
{
    tokio::task::spawn_blocking(f).await.map_err(|e| {
        AppError::localized(
            "usage_script.runtime_join_failed",
            format!("脚本执行线程异常: {e}"),
            format!("Script worker failed: {e}"),
        )
    })?
}

/// 创建带资源限制的 QuickJS 运行时与上下文
fn new_sandboxed_context() -> Result<
    (
        Runtime,
        Context,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    ),
    AppError,
> {
    let runtime = Runtime::new().map_err(|e| {
        AppError::localized(
            "usage_script.runtime_create_failed",
            format!("创建 JS 运行时失败: {e}"),
            format!("Failed to create JS runtime: {e}"),
        )
    })?;
    runtime.set_memory_limit(SCRIPT_MEMORY_LIMIT_BYTES);
    runtime.set_max_stack_size(SCRIPT_MAX_STACK_BYTES);

    let timed_out = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = timed_out.clone();
    let deadline = std::time::Instant::now() + SCRIPT_EVAL_TIMEOUT;
    runtime.set_interrupt_handler(Some(Box::new(move || {
        if std::time::Instant::now() >= deadline {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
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
    Ok((runtime, context, timed_out))
}

/// 若因超时被中断，把底层错误替换为明确的超时错误
fn map_js_error(
    timed_out: &std::sync::atomic::AtomicBool,
    key: &'static str,
    zh: &str,
    en: &str,
    e: impl std::fmt::Display,
) -> AppError {
    if timed_out.load(std::sync::atomic::Ordering::Relaxed) {
        return AppError::localized(
            "usage_script.timeout",
            format!("脚本执行超时（超过 {} 秒）", SCRIPT_EVAL_TIMEOUT.as_secs()),
            format!(
                "Script execution timed out (over {}s)",
                SCRIPT_EVAL_TIMEOUT.as_secs()
            ),
        );
    }
    let msg = e.to_string();
    if msg.contains("out of memory") {
        return AppError::localized(
            "usage_script.memory_limit",
            "脚本超出内存限制",
            "Script exceeded the memory limit",
        );
    }
    AppError::localized(key, format!("{zh}: {msg}"), format!("{en}: {msg}"))
}

fn js_to_json_string<'js>(
    ctx: &rquickjs::Ctx<'js>,
    value: rquickjs::Value<'js>,
    timed_out: &std::sync::atomic::AtomicBool,
    key: &'static str,
    zh: &str,
    en: &str,
) -> Result<String, AppError> {
    ctx.json_stringify(value)
        .map_err(|e| map_js_error(timed_out, key, zh, en, e))?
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

/// 执行脚本并提取 `request` 配置（JSON 字符串）
fn eval_request_config(script: &str) -> Result<String, AppError> {
    let (_runtime, context, timed_out) = new_sandboxed_context()?;
    context.with(|ctx| {
        let config: rquickjs::Object = ctx.eval(script.to_string()).map_err(|e| {
            map_js_error(
                &timed_out,
                "usage_script.config_parse_failed",
                "解析配置失败",
                "Failed to parse config",
                e,
            )
        })?;
        let request: rquickjs::Value = config.get("request").map_err(|e| {
            AppError::localized(
                "usage_script.request_missing",
                format!("缺少 request 配置: {e}"),
                format!("Missing request config: {e}"),
            )
        })?;
        if request.is_undefined() || request.is_null() {
            return Err(AppError::localized(
                "usage_script.request_missing",
                "缺少 request 配置",
                "Missing request config",
            ));
        }
        js_to_json_string(
            &ctx,
            request,
            &timed_out,
            "usage_script.request_serialize_failed",
            "序列化 request 失败",
            "Failed to serialize request",
        )
    })
}

/// 执行脚本中的 `extractor(response)`
fn eval_extractor(script: &str, response_data: &str) -> Result<Value, AppError> {
    let (_runtime, context, timed_out) = new_sandboxed_context()?;
    context.with(|ctx| {
        let config: rquickjs::Object = ctx.eval(script.to_string()).map_err(|e| {
            map_js_error(
                &timed_out,
                "usage_script.config_reparse_failed",
                "重新解析配置失败",
                "Failed to re-parse config",
                e,
            )
        })?;
        let extractor: Function = config.get("extractor").map_err(|e| {
            AppError::localized(
                "usage_script.extractor_missing",
                format!("缺少 extractor 函数: {e}"),
                format!("Missing extractor function: {e}"),
            )
        })?;
        let response_js: rquickjs::Value = ctx.json_parse(response_data).map_err(|e| {
            map_js_error(
                &timed_out,
                "usage_script.response_parse_failed",
                "解析响应 JSON 失败",
                "Failed to parse response JSON",
                e,
            )
        })?;
        let result_js: rquickjs::Value = extractor.call((response_js,)).map_err(|e| {
            map_js_error(
                &timed_out,
                "usage_script.extractor_exec_failed",
                "执行 extractor 失败",
                "Failed to execute extractor",
                e,
            )
        })?;
        let result_json = js_to_json_string(
            &ctx,
            result_js,
            &timed_out,
            "usage_script.result_serialize_failed",
            "序列化结果失败",
            "Failed to serialize result",
        )?;
        serde_json::from_str(&result_json).map_err(|e| {
            AppError::localized(
                "usage_script.json_parse_failed",
                format!("JSON 解析失败: {e}"),
                format!("JSON parse failed: {e}"),
            )
        })
    })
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
    let text = resp.text().await.map_err(|e| {
        AppError::localized(
            "usage_script.read_response_failed",
            format!("读取响应失败: {e}"),
            format!("Failed to read response: {e}"),
        )
    })?;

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

/// 把值转义为可安全嵌入 JS 字符串字面量（'...' / "..." / `...`）内部的形式
///
/// 模板变量几乎总是写在引号内（如 `"Bearer {{apiKey}}"`），旧实现原样拼接，
/// 值中的引号 / 反斜杠 / `${` 会破坏脚本甚至注入代码（SEC-05）。
fn escape_js_string_fragment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\u0022"),
            '\'' => out.push_str("\\u0027"),
            '`' => out.push_str("\\u0060"),
            '$' => out.push_str("\\u0024"),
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

/// 构建替换变量后的脚本，保持与旧版脚本的兼容性
fn build_script_with_vars(
    script_code: &str,
    api_key: &str,
    base_url: &str,
    access_token: Option<&str>,
    user_id: Option<&str>,
) -> String {
    let mut replaced = script_code
        .replace("{{apiKey}}", &escape_js_string_fragment(api_key))
        .replace("{{baseUrl}}", &escape_js_string_fragment(base_url));

    if let Some(token) = access_token {
        replaced = replaced.replace("{{accessToken}}", &escape_js_string_fragment(token));
    }
    if let Some(uid) = user_id {
        replaced = replaced.replace("{{userId}}", &escape_js_string_fragment(uid));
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
    fn infinite_loop_is_interrupted_with_timeout_error() {
        let start = std::time::Instant::now();
        let err = eval_request_config("while(true){}; ({request:{url:'x',method:'GET'}})")
            .expect_err("infinite loop must be interrupted");
        assert!(start.elapsed() < std::time::Duration::from_secs(4));
        assert!(
            err.to_string().to_lowercase().contains("timed out")
                || err.to_string().contains("超时"),
            "{err}"
        );
    }

    #[test]
    fn huge_allocation_hits_memory_limit() {
        let err = eval_request_config(
            "let s='x'; for(let i=0;i<40;i++){ s = s + s; } ({request:{url:s,method:'GET'}})",
        )
        .expect_err("allocation must fail");
        let msg = err.to_string();
        assert!(!msg.is_empty());
    }

    #[test]
    fn template_vars_cannot_break_out_of_string_literal() {
        let script = r#"({ request: { url: "https://api.example.com/u", method: "GET", headers: { "Authorization": "Bearer {{apiKey}}" } } })"#;
        let evil_key = r#"abc"}}); globalThis.pwned = 1; ({"x":"#;
        let built = build_script_with_vars(script, evil_key, "", None, None);
        let json = eval_request_config(&built).expect("script still evaluates");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["headers"]["Authorization"], format!("Bearer {evil_key}"));
    }

    #[test]
    fn template_vars_with_quotes_and_backslashes_round_trip() {
        let script = "({ request: { url: 'https://h/{{userId}}', method: 'GET', headers: { k: `{{apiKey}}` } } })";
        let key = "a'b`c\\d${x}";
        let built = build_script_with_vars(script, key, "", None, Some("u'1"));
        let json = eval_request_config(&built).expect("evaluates");
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["headers"]["k"], key);
        assert_eq!(v["url"], "https://h/u'1");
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
