use rquickjs::{Context, Function, Runtime};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use url::{Host, Url};

use crate::error::AppError;

/// 执行用量查询脚本
///
/// SEC-05：脚本只在一个阻塞线程里 eval **一次**；同一个 JS 上下文先产出
/// `request` 配置，等待 HTTP 响应后再调用 `extractor`。模板变量不再拼接进
/// 源码，而是以冻结的全局对象 `vars` 提供（`{{apiKey}}` 等占位符被替换成
/// 不含任何值的随机令牌，eval 之后才在 request 配置的字符串里换成真实值）。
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

    // 1. 验证 base_url 的安全性（仅当提供了 base_url 时）
    // 自定义模板模式下，用户可能不使用模板变量，而是直接在脚本中写完整 URL
    if should_validate_base_url(base_url, is_custom_template) {
        validate_base_url(base_url)?;
    }

    // 2. 模板变量：源码中只留下随机令牌，真实值走冻结的全局对象
    let vars = TemplateVars::new(api_key, base_url, access_token, user_id);
    let script = vars.tokenize(script_code);

    // 3. 在阻塞线程中运行脚本会话（spawn_blocking + 内存/栈/时间限制）
    let (request_tx, request_rx) = tokio::sync::oneshot::channel::<Option<String>>();
    let (response_tx, response_rx) = std::sync::mpsc::channel::<String>();
    let session_vars = vars.clone();
    let session = tokio::task::spawn_blocking(move || {
        run_script_session(
            &script,
            &session_vars,
            move |request| {
                // 接收方已放弃时无需处理
                let _ = request_tx.send(request);
            },
            move || response_rx.recv().ok(),
        )
    });

    let request_config = match request_rx.await {
        Ok(Some(config)) => config,
        // 会话在产出 request 之前就失败了：返回它的错误
        _ => {
            drop(response_tx);
            return Err(join_session(session).await.err().unwrap_or_else(|| {
                AppError::localized(
                    "usage_script.request_missing",
                    "缺少 request 配置",
                    "Missing request config",
                )
            }));
        }
    };

    // 4. 解析 request 配置（令牌在这里才换成真实值）
    let request = match parse_request_config(&request_config, &vars) {
        Ok(r) => r,
        Err(e) => {
            drop(response_tx);
            let _ = session.await;
            return Err(e);
        }
    };

    // 5. 验证请求 URL（HTTPS 强制 + 同源检查）
    if let Err(e) = validate_request_url(&request.url, base_url, is_custom_template) {
        drop(response_tx);
        let _ = session.await;
        return Err(e);
    }

    // 6. 发送 HTTP 请求
    let response_data = match send_http_request(&request, timeout_secs).await {
        Ok(d) => d,
        Err(e) => {
            drop(response_tx);
            let _ = session.await;
            return Err(e);
        }
    };

    // 7. 交给同一个 JS 上下文执行 extractor（不再重新 eval 脚本）
    if response_tx.send(response_data).is_err() {
        // 会话线程已退出：返回它的错误
        return join_session(session).await;
    }
    let result = join_session(session).await?;

    // 8. 验证返回值格式
    validate_result(&result)?;

    Ok(result)
}

async fn join_session(
    session: tokio::task::JoinHandle<Result<Value, AppError>>,
) -> Result<Value, AppError> {
    session.await.map_err(|e| {
        AppError::localized(
            "usage_script.runtime_join_failed",
            format!("脚本执行线程异常: {e}"),
            format!("Script worker failed: {e}"),
        )
    })?
}

/// 单次脚本执行阶段（eval / extractor）的 CPU 时间上限
const SCRIPT_EVAL_TIMEOUT: Duration = Duration::from_secs(2);
/// JS 堆内存上限
const SCRIPT_MEMORY_LIMIT_BYTES: usize = 32 * 1024 * 1024;
/// JS 栈上限
const SCRIPT_MAX_STACK_BYTES: usize = 1024 * 1024;

/// 模板变量：`{{name}}` 占位符 → 随机令牌 → 真实值
#[derive(Clone)]
struct TemplateVars {
    /// (占位符, 令牌, 值)
    entries: Vec<(&'static str, String, String)>,
    /// 暴露给脚本的 `vars` 对象（JSON）
    json: String,
}

impl TemplateVars {
    fn new(
        api_key: &str,
        base_url: &str,
        access_token: Option<&str>,
        user_id: Option<&str>,
    ) -> Self {
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let mut entries = Vec::new();
        let mut obj = serde_json::Map::new();
        let mut add = |placeholder: &'static str, name: &str, value: &str| {
            entries.push((
                placeholder,
                format!("__ccswitch_var_{name}_{nonce}__"),
                value.to_string(),
            ));
            obj.insert(name.to_string(), Value::String(value.to_string()));
        };
        add("{{apiKey}}", "apiKey", api_key);
        add("{{baseUrl}}", "baseUrl", base_url);
        if let Some(token) = access_token {
            add("{{accessToken}}", "accessToken", token);
        }
        if let Some(uid) = user_id {
            add("{{userId}}", "userId", uid);
        }
        let json = Value::Object(obj).to_string();
        Self { entries, json }
    }

    /// 把源码中的占位符替换为令牌（令牌只含 `[A-Za-z0-9_]`，不会破坏任何字面量）
    fn tokenize(&self, script: &str) -> String {
        let mut out = script.to_string();
        for (placeholder, token, _) in &self.entries {
            out = out.replace(placeholder, token);
        }
        out
    }

    /// 在 eval 产出的数据里把令牌换成真实值
    fn resolve_str(&self, s: &str) -> String {
        let mut out = s.to_string();
        for (_, token, value) in &self.entries {
            if out.contains(token.as_str()) {
                out = out.replace(token.as_str(), value);
            }
        }
        out
    }

    fn resolve_value(&self, v: Value) -> Value {
        match v {
            Value::String(s) => Value::String(self.resolve_str(&s)),
            Value::Array(a) => Value::Array(a.into_iter().map(|x| self.resolve_value(x)).collect()),
            Value::Object(o) => Value::Object(
                o.into_iter()
                    .map(|(k, x)| (self.resolve_str(&k), self.resolve_value(x)))
                    .collect(),
            ),
            other => other,
        }
    }
}

fn parse_request_config(json: &str, vars: &TemplateVars) -> Result<RequestConfig, AppError> {
    let raw: Value = serde_json::from_str(json).map_err(|e| {
        AppError::localized(
            "usage_script.request_format_invalid",
            format!("request 配置格式错误: {e}"),
            format!("Invalid request config format: {e}"),
        )
    })?;
    serde_json::from_value(vars.resolve_value(raw)).map_err(|e| {
        AppError::localized(
            "usage_script.request_format_invalid",
            format!("request 配置格式错误: {e}"),
            format!("Invalid request config format: {e}"),
        )
    })
}

/// 可重置的执行期限（每个阶段重新计时）
struct Deadline {
    base: Instant,
    /// 相对 base 的毫秒数
    at_ms: AtomicU64,
    timed_out: AtomicBool,
}

impl Deadline {
    fn new() -> Arc<Self> {
        let d = Arc::new(Self {
            base: Instant::now(),
            at_ms: AtomicU64::new(0),
            timed_out: AtomicBool::new(false),
        });
        d.restart();
        d
    }

    fn restart(&self) {
        let at = self.base.elapsed() + SCRIPT_EVAL_TIMEOUT;
        self.at_ms.store(at.as_millis() as u64, Ordering::Relaxed);
    }

    fn expired(&self) -> bool {
        self.base.elapsed().as_millis() as u64 >= self.at_ms.load(Ordering::Relaxed)
    }
}

/// 创建带资源限制的 QuickJS 运行时与上下文，并注入冻结的 `vars`
fn new_sandboxed_context(vars_json: &str) -> Result<(Runtime, Context, Arc<Deadline>), AppError> {
    let runtime = Runtime::new().map_err(|e| {
        AppError::localized(
            "usage_script.runtime_create_failed",
            format!("创建 JS 运行时失败: {e}"),
            format!("Failed to create JS runtime: {e}"),
        )
    })?;
    runtime.set_memory_limit(SCRIPT_MEMORY_LIMIT_BYTES);
    runtime.set_max_stack_size(SCRIPT_MAX_STACK_BYTES);

    let deadline = Deadline::new();
    let handler_deadline = deadline.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        if handler_deadline.expired() {
            handler_deadline.timed_out.store(true, Ordering::Relaxed);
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

    context.with(|ctx| -> Result<(), AppError> {
        let setup_err = |e: rquickjs::Error| {
            AppError::localized(
                "usage_script.context_create_failed",
                format!("注入模板变量失败: {e}"),
                format!("Failed to inject template variables: {e}"),
            )
        };
        let vars_obj = ctx.json_parse(vars_json.to_string()).map_err(setup_err)?;
        ctx.globals()
            .set("__ccswitch_vars", vars_obj)
            .map_err(setup_err)?;
        // 常量源码，不含任何用户数据
        ctx.eval::<(), _>(
            "Object.defineProperty(globalThis, 'vars', { value: Object.freeze(globalThis.__ccswitch_vars), writable: false, enumerable: false, configurable: true }); delete globalThis.__ccswitch_vars;",
        )
        .map_err(setup_err)
    })?;

    Ok((runtime, context, deadline))
}

/// 把 JS 错误转换为 AppError：区分超时、内存超限，并带上异常信息
fn map_js_error(
    ctx: &rquickjs::Ctx<'_>,
    deadline: &Deadline,
    key: &'static str,
    zh: &str,
    en: &str,
    e: rquickjs::Error,
) -> AppError {
    if deadline.timed_out.load(Ordering::Relaxed) {
        return AppError::localized(
            "usage_script.timeout",
            format!("脚本执行超时（超过 {} 秒）", SCRIPT_EVAL_TIMEOUT.as_secs()),
            format!(
                "Script execution timed out (over {}s)",
                SCRIPT_EVAL_TIMEOUT.as_secs()
            ),
        );
    }
    let msg = if e.is_exception() {
        let caught = ctx.catch();
        caught
            .as_exception()
            .and_then(|ex| ex.message())
            .or_else(|| caught.as_string().and_then(|s| s.to_string().ok()))
            .unwrap_or_else(|| e.to_string())
    } else {
        e.to_string()
    };
    if msg.contains("out of memory") || matches!(e, rquickjs::Error::Allocation) {
        return AppError::localized(
            "usage_script.memory_limit",
            format!(
                "脚本超出内存限制（{} MB）",
                SCRIPT_MEMORY_LIMIT_BYTES / 1024 / 1024
            ),
            format!(
                "Script exceeded the memory limit ({} MB)",
                SCRIPT_MEMORY_LIMIT_BYTES / 1024 / 1024
            ),
        );
    }
    AppError::localized(key, format!("{zh}: {msg}"), format!("{en}: {msg}"))
}

fn js_to_json_string<'js>(
    ctx: &rquickjs::Ctx<'js>,
    value: rquickjs::Value<'js>,
    deadline: &Deadline,
    key: &'static str,
    zh: &str,
    en: &str,
) -> Result<String, AppError> {
    ctx.json_stringify(value)
        .map_err(|e| map_js_error(ctx, deadline, key, zh, en, e))?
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

/// 脚本会话：eval 一次 → `on_request(request JSON)` → `await_response()` →
/// 在同一个上下文里调用 `extractor(response)`。
///
/// `on_request(None)` 表示阶段 1 失败（错误由返回值给出）；
/// `await_response` 返回 `None` 表示调用方放弃（例如 URL 校验失败），此时直接结束。
fn run_script_session(
    script: &str,
    vars: &TemplateVars,
    on_request: impl FnOnce(Option<String>),
    await_response: impl FnOnce() -> Option<String>,
) -> Result<Value, AppError> {
    let (_runtime, context, deadline) = match new_sandboxed_context(&vars.json) {
        Ok(v) => v,
        Err(e) => {
            on_request(None);
            return Err(e);
        }
    };
    context.with(|ctx| {
        let mut on_request = Some(on_request);
        let mut report = |r: Option<String>| {
            if let Some(f) = on_request.take() {
                f(r);
            }
        };

        // 阶段 1：eval 并取出 request
        let eval_result = (|| -> Result<(rquickjs::Object<'_>, String), AppError> {
            let config: rquickjs::Object = ctx.eval(script.to_string()).map_err(|e| {
                map_js_error(
                    &ctx,
                    &deadline,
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
            let json = js_to_json_string(
                &ctx,
                request,
                &deadline,
                "usage_script.request_serialize_failed",
                "序列化 request 失败",
                "Failed to serialize request",
            )?;
            Ok((config, json))
        })();

        let config = match eval_result {
            Ok((config, json)) => {
                report(Some(json));
                config
            }
            Err(e) => {
                report(None);
                return Err(e);
            }
        };

        // 阶段 2：等待 HTTP 响应（此时不计入脚本 CPU 时间）
        let Some(response_data) = await_response() else {
            return Err(AppError::localized(
                "usage_script.cancelled",
                "脚本执行已取消",
                "Script execution cancelled",
            ));
        };
        deadline.restart();

        let extractor: Function = config.get("extractor").map_err(|e| {
            AppError::localized(
                "usage_script.extractor_missing",
                format!("缺少 extractor 函数: {e}"),
                format!("Missing extractor function: {e}"),
            )
        })?;
        let response_js: rquickjs::Value = ctx.json_parse(response_data).map_err(|e| {
            map_js_error(
                &ctx,
                &deadline,
                "usage_script.response_parse_failed",
                "解析响应 JSON 失败",
                "Failed to parse response JSON",
                e,
            )
        })?;
        let result_js: rquickjs::Value = extractor.call((response_js,)).map_err(|e| {
            map_js_error(
                &ctx,
                &deadline,
                "usage_script.extractor_exec_failed",
                "执行 extractor 失败",
                "Failed to execute extractor",
                e,
            )
        })?;
        let result_json = js_to_json_string(
            &ctx,
            result_js,
            &deadline,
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

    /// 测试用：同步跑完整个会话，返回 (request JSON, extractor 结果)
    fn run_session(
        script: &str,
        vars: &TemplateVars,
        response: &str,
    ) -> (Option<String>, Result<Value, AppError>) {
        let mut seen = None;
        let response = response.to_string();
        let result = run_script_session(
            &vars.tokenize(script),
            vars,
            |r| seen = r,
            move || Some(response),
        );
        (seen, result)
    }

    fn no_vars() -> TemplateVars {
        TemplateVars::new("", "", None, None)
    }

    fn error_key(err: &AppError) -> Option<&str> {
        match err {
            AppError::Localized { key, .. } => Some(key),
            _ => None,
        }
    }

    #[test]
    fn infinite_loop_is_interrupted_with_timeout_error() {
        let start = Instant::now();
        let (req, result) = run_session(
            "while(true){}; ({request:{url:'x',method:'GET'}})",
            &no_vars(),
            "{}",
        );
        let err = result.expect_err("infinite loop must be interrupted");
        assert!(req.is_none());
        assert!(start.elapsed() < Duration::from_secs(3));
        assert_eq!(error_key(&err), Some("usage_script.timeout"), "{err}");
    }

    #[test]
    fn infinite_loop_in_extractor_is_interrupted() {
        let start = Instant::now();
        let (req, result) = run_session(
            "({request:{url:'https://h',method:'GET'}, extractor: function(r){ while(true){} }})",
            &no_vars(),
            "{}",
        );
        assert!(req.is_some());
        let err = result.expect_err("extractor loop must be interrupted");
        assert!(start.elapsed() < Duration::from_secs(3));
        assert_eq!(error_key(&err), Some("usage_script.timeout"), "{err}");
    }

    #[test]
    fn huge_allocation_hits_memory_limit() {
        // 2^30 chars (1 GiB) requested; the 32 MB heap limit trips first.
        let (_, result) = run_session(
            "let s='x'; for(let i=0;i<30;i++){ s = s + s; } ({request:{url:s,method:'GET'}})",
            &no_vars(),
            "{}",
        );
        let err = result.expect_err("allocation must fail");
        assert_eq!(error_key(&err), Some("usage_script.memory_limit"), "{err}");
        let en = crate::i18n::with_lang(crate::i18n::Lang::En, || err.to_string());
        assert!(en.contains("memory limit"), "{en}");
    }

    #[test]
    fn huge_array_allocation_hits_memory_limit() {
        let (_, result) = run_session(
            "const a=[]; for(;;){ a.push(new Array(100000).fill(1)); }",
            &no_vars(),
            "{}",
        );
        let err = result.expect_err("allocation must fail");
        assert_eq!(error_key(&err), Some("usage_script.memory_limit"), "{err}");
    }

    #[test]
    fn script_is_evaluated_only_once() {
        // A counter on globalThis survives into the extractor only if the
        // same context is reused; a second eval would reset it to 1.
        let script = "globalThis.n = (globalThis.n || 0) + 1; ({ request: { url: 'https://h', method: 'GET' }, extractor: function(r){ return { remaining: globalThis.n, isValid: r.ok }; } })";
        let (req, result) = run_session(script, &no_vars(), r#"{"ok":true}"#);
        assert!(req.is_some());
        let v = result.expect("extractor runs");
        assert_eq!(v["remaining"], 1);
        assert_eq!(v["isValid"], true);
    }

    #[test]
    fn cancelled_session_does_not_run_extractor() {
        let script = "({ request: { url: 'https://h', method: 'GET' }, extractor: function(){ return {}; } })";
        let vars = no_vars();
        let result = run_script_session(script, &vars, |_| {}, || None);
        let err = result.expect_err("cancelled");
        assert_eq!(error_key(&err), Some("usage_script.cancelled"));
    }

    #[test]
    fn template_values_are_not_spliced_into_source() {
        let script = r#"({ request: { url: "{{baseUrl}}/u", method: "GET", headers: { "Authorization": "Bearer {{apiKey}}" } } })"#;
        let vars = TemplateVars::new("sk-secret-value", "https://api.example.com", None, None);
        let source = vars.tokenize(script);
        assert!(!source.contains("sk-secret-value"));
        assert!(!source.contains("api.example.com"));
        assert!(!source.contains("{{apiKey}}"));
    }

    #[test]
    fn template_vars_cannot_break_out_of_string_literal() {
        let script = r#"({ request: { url: "https://api.example.com/u", method: "GET", headers: { "Authorization": "Bearer {{apiKey}}" } } })"#;
        let evil_key = r#"abc"}}); globalThis.pwned = 1; ({"x":"#;
        let vars = TemplateVars::new(evil_key, "", None, None);
        let (req, _) = run_session(script, &vars, "{}");
        let request = parse_request_config(&req.expect("script evaluates"), &vars).unwrap();
        assert_eq!(
            request.headers.get("Authorization").map(String::as_str),
            Some(format!("Bearer {evil_key}").as_str())
        );
    }

    #[test]
    fn template_vars_with_quotes_and_backslashes_round_trip() {
        let script = "({ request: { url: 'https://h/{{userId}}', method: 'GET', headers: { k: `{{apiKey}}` } } })";
        let key = "a'b`c\\d${x}\"";
        let vars = TemplateVars::new(key, "", None, Some("u'1"));
        let (req, _) = run_session(script, &vars, "{}");
        let request = parse_request_config(&req.expect("evaluates"), &vars).unwrap();
        assert_eq!(request.headers.get("k").map(String::as_str), Some(key));
        assert_eq!(request.url, "https://h/u'1");
    }

    #[test]
    fn vars_global_is_frozen_and_readable() {
        let script = "let threw = false; try { vars.apiKey = 'changed'; } catch (e) { threw = true; } ({ request: { url: 'https://h/' + vars.userId, method: 'GET', headers: { k: vars.apiKey, frozen: String(Object.isFrozen(vars) && threw) } } })";
        let vars = TemplateVars::new("k\"1", "https://h", None, Some("42"));
        let (req, result) = run_session(script, &vars, "{}");
        let request = parse_request_config(&req.expect("evaluates"), &vars).unwrap();
        assert_eq!(request.url, "https://h/42");
        assert_eq!(request.headers.get("k").map(String::as_str), Some("k\"1"));
        assert_eq!(
            request.headers.get("frozen").map(String::as_str),
            Some("true")
        );
        // No extractor in this script: the session reports it.
        assert!(result.is_err());
    }

    #[test]
    fn unset_optional_vars_keep_placeholder() {
        let vars = TemplateVars::new("k", "b", None, None);
        assert_eq!(vars.tokenize("{{accessToken}}"), "{{accessToken}}");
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
