//! Request/response hooks (PX-10): sandboxed QuickJS per provider.
//!
//! A hook script may define
//!
//! ```js
//! function onRequest(request) {   // { url, method, headers, body }
//!   request.headers["x-team"] = "core";
//!   request.body.metadata = { user_id: "me" };
//!   return request;                // or mutate in place and return nothing
//! }
//! function onResponse(response) { // { status, headers } (inspect only)
//!   console.log(response.status);
//! }
//! ```
//!
//! Scripts run with the same limits as usage scripts (32 MB memory, 10 s
//! wall clock; [`crate::usage_script::new_limited_runtime`]). Credential
//! headers are hidden from the script and cannot be changed; the URL is
//! read-only. When `onRequest` throws, times out or returns something
//! invalid, the **unmodified** request is sent and a `hook_failed` activity
//! event is recorded (at most once a minute per provider).

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::Mutex;

/// Headers a hook can neither see nor change.
const PROTECTED_HEADERS: [&str; 7] = [
    "authorization",
    "x-api-key",
    "x-goog-api-key",
    "api-key",
    "cookie",
    "proxy-authorization",
    "chatgpt-account-id",
];

fn is_protected(name: &str) -> bool {
    PROTECTED_HEADERS.contains(&name.to_ascii_lowercase().as_str())
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderHook {
    pub app_type: String,
    pub provider_id: String,
    pub enabled: bool,
    pub script: String,
    #[cfg_attr(test, ts(type = "number"))]
    #[serde(default)]
    pub updated_at: i64,
}

pub fn list_hooks(db: &Database, app_type: &str) -> Result<Vec<ProviderHook>, AppError> {
    let conn = lock_conn!(db.conn);
    let mut stmt = conn
        .prepare(
            "SELECT app_type, provider_id, enabled, script, updated_at FROM provider_hooks
             WHERE app_type = ?1 ORDER BY provider_id",
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map([app_type], |row| {
            Ok(ProviderHook {
                app_type: row.get(0)?,
                provider_id: row.get(1)?,
                enabled: row.get::<_, i64>(2)? != 0,
                script: row.get(3)?,
                updated_at: row.get(4)?,
            })
        })
        .map_err(|e| AppError::Database(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::Database(e.to_string()))
}

/// The enabled, non-empty hook of a provider.
pub fn active_hook(db: &Database, app_type: &str, provider_id: &str) -> Option<ProviderHook> {
    use rusqlite::OptionalExtension;
    let conn = db.conn.lock().ok()?;
    conn.query_row(
        "SELECT app_type, provider_id, enabled, script, updated_at FROM provider_hooks
         WHERE app_type = ?1 AND provider_id = ?2 AND enabled = 1 AND script <> ''",
        [app_type, provider_id],
        |row| {
            Ok(ProviderHook {
                app_type: row.get(0)?,
                provider_id: row.get(1)?,
                enabled: true,
                script: row.get(3)?,
                updated_at: row.get(4)?,
            })
        },
    )
    .optional()
    .ok()
    .flatten()
}

/// Insert or replace a hook; an empty script deletes it.
pub fn save_hook(db: &Database, hook: &ProviderHook) -> Result<(), AppError> {
    let conn = lock_conn!(db.conn);
    if hook.script.trim().is_empty() {
        conn.execute(
            "DELETE FROM provider_hooks WHERE app_type = ?1 AND provider_id = ?2",
            [&hook.app_type, &hook.provider_id],
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
        return Ok(());
    }
    conn.execute(
        "INSERT OR REPLACE INTO provider_hooks (app_type, provider_id, enabled, script, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![
            hook.app_type,
            hook.provider_id,
            hook.enabled as i64,
            hook.script,
            chrono::Utc::now().timestamp(),
        ],
    )
    .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(())
}

/// Result of one script function call.
#[derive(Debug, Default)]
pub struct HookCall {
    /// JSON returned by the function (`None` when it is not defined).
    pub output: Option<Value>,
    pub logs: Vec<String>,
}

const PRELUDE: &str = r#"
var __logs = [];
var console = {};
console.log = console.info = console.warn = console.error = function () {
  var parts = [];
  for (var i = 0; i < arguments.length; i++) {
    var a = arguments[i];
    parts.push(typeof a === "string" ? a : JSON.stringify(a));
  }
  if (__logs.length < 200) __logs.push(parts.join(" "));
};
"#;

fn exception_text(ctx: &rquickjs::Ctx<'_>, err: rquickjs::Error) -> String {
    if matches!(err, rquickjs::Error::Exception) {
        let caught = ctx.catch();
        if let Some(ex) = caught.as_exception() {
            return ex.message().unwrap_or_else(|| "exception".to_string());
        }
        if let Ok(Some(s)) = ctx.json_stringify(caught) {
            if let Ok(s) = s.get::<String>() {
                return s;
            }
        }
        return "exception".to_string();
    }
    err.to_string()
}

/// Run `func(input)` from `script` in a fresh limited runtime. Synchronous:
/// call it on a blocking thread.
pub fn call_hook(script: &str, func: &str, input: &Value) -> Result<HookCall, String> {
    let runtime = crate::usage_script::new_limited_runtime().map_err(|e| e.to_string())?;
    let context = rquickjs::Context::full(&runtime).map_err(|e| e.to_string())?;
    let input_literal = serde_json::to_string(&input.to_string()).map_err(|e| e.to_string())?;
    context.with(|ctx| {
        ctx.eval::<(), _>(PRELUDE)
            .map_err(|e| exception_text(&ctx, e))?;
        ctx.eval::<(), _>(script)
            .map_err(|e| exception_text(&ctx, e))?;
        let defined: bool = ctx
            .eval(format!("typeof {func} === 'function'"))
            .map_err(|e| exception_text(&ctx, e))?;
        let output = if defined {
            let code = format!(
                "(function () {{ var __in = JSON.parse({input_literal}); var __r = {func}(__in); \
                 if (__r === undefined || __r === null) __r = __in; return JSON.stringify(__r); }})()"
            );
            let text: Option<String> = ctx.eval(code).map_err(|e| exception_text(&ctx, e))?;
            match text {
                Some(t) => Some(serde_json::from_str(&t).map_err(|e| e.to_string())?),
                None => None,
            }
        } else {
            None
        };
        let logs: String = ctx
            .eval("JSON.stringify(__logs)")
            .map_err(|e| exception_text(&ctx, e))?;
        Ok(HookCall {
            output,
            logs: serde_json::from_str(&logs).unwrap_or_default(),
        })
    })
}

/// The request as a hook sees it (credential headers removed).
pub fn request_view(url: &str, method: &str, headers: &http::HeaderMap, body: &Value) -> Value {
    let mut h = Map::new();
    for (k, v) in headers {
        if is_protected(k.as_str()) {
            continue;
        }
        if let Ok(v) = v.to_str() {
            h.insert(k.as_str().to_string(), Value::String(v.to_string()));
        }
    }
    serde_json::json!({
        "url": crate::proxy::redact::redact_url(url),
        "method": method,
        "headers": h,
        "body": body,
    })
}

/// Apply the hook's returned request onto the outbound headers and body.
pub fn apply_request_output(
    output: &Value,
    headers: &mut http::HeaderMap,
    body: &mut Value,
) -> Result<(), String> {
    let obj = output
        .as_object()
        .ok_or_else(|| "onRequest must return an object".to_string())?;
    let new_body = obj
        .get("body")
        .cloned()
        .ok_or_else(|| "onRequest result has no body".to_string())?;
    let new_headers = match obj.get("headers") {
        Some(Value::Object(map)) => Some(map),
        Some(Value::Null) | None => None,
        Some(_) => return Err("headers must be an object".to_string()),
    };
    let mut replacement = http::HeaderMap::new();
    if let Some(map) = new_headers {
        for (k, v) in map {
            if is_protected(k) {
                continue;
            }
            let value = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => return Err(format!("header {k} must be a string")),
            };
            let name = http::HeaderName::from_bytes(k.as_bytes())
                .map_err(|_| format!("invalid header name {k}"))?;
            let value = http::HeaderValue::from_str(&value)
                .map_err(|_| format!("invalid value for header {k}"))?;
            replacement.append(name, value);
        }
    }
    if new_headers.is_some() {
        // Keep protected headers, replace everything else.
        let protected: Vec<(http::HeaderName, http::HeaderValue)> = headers
            .iter()
            .filter(|(k, _)| is_protected(k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        *headers = replacement;
        for (k, v) in protected {
            headers.append(k, v);
        }
    }
    *body = new_body;
    Ok(())
}

static LAST_FAILURE_EVENT: Mutex<Option<HashMap<String, std::time::Instant>>> = Mutex::new(None);

/// Record a `hook_failed` activity event (rate-limited per provider).
pub fn report_failure(db: &Database, app_type: &str, provider_id: &str, phase: &str, error: &str) {
    log::warn!("[{app_type}] [PX-10] {phase} hook of provider {provider_id} failed: {error}");
    let key = format!("{app_type}:{provider_id}:{phase}");
    {
        let mut guard = LAST_FAILURE_EVENT.lock().unwrap_or_else(|e| e.into_inner());
        let map = guard.get_or_insert_with(HashMap::new);
        let now = std::time::Instant::now();
        if map
            .get(&key)
            .is_some_and(|t| now.duration_since(*t) < std::time::Duration::from_secs(60))
        {
            return;
        }
        map.insert(key, now);
    }
    let provider_name = db
        .get_provider_by_id(provider_id, app_type)
        .ok()
        .flatten()
        .map(|p| p.name);
    crate::services::activity::record(
        db,
        crate::services::activity::ActivityKind::HookFailed,
        Some(app_type),
        serde_json::json!({
            "providerId": provider_id,
            "providerName": provider_name,
            "phase": phase,
            "error": error,
        }),
    );
}

/// Run the provider's `onRequest` hook on the outbound request. On any
/// failure the request stays unmodified and the failure is reported.
pub async fn run_request_hook(
    db: &std::sync::Arc<Database>,
    hook: ProviderHook,
    url: &str,
    method: &http::Method,
    headers: &mut http::HeaderMap,
    body: &mut Value,
) {
    let view = request_view(url, method.as_str(), headers, body);
    let script = hook.script.clone();
    let result = tokio::task::spawn_blocking(move || call_hook(&script, "onRequest", &view))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
    let outcome = match result {
        Ok(HookCall { output: None, .. }) => Ok(()),
        Ok(HookCall {
            output: Some(output),
            ..
        }) => {
            // Apply onto copies so a bad result never half-modifies the request.
            let mut h = headers.clone();
            let mut b = body.clone();
            apply_request_output(&output, &mut h, &mut b).map(|_| {
                *headers = h;
                *body = b;
            })
        }
        Err(e) => Err(e),
    };
    if let Err(e) = outcome {
        report_failure(db, &hook.app_type, &hook.provider_id, "request", &e);
    }
}

/// Fire-and-forget `onResponse(status, headers)`.
pub fn spawn_response_hook(
    db: std::sync::Arc<Database>,
    hook: ProviderHook,
    status: u16,
    headers: &http::HeaderMap,
) {
    if !hook.script.contains("onResponse") {
        return;
    }
    let mut h = Map::new();
    for (k, v) in headers {
        if let Ok(v) = v.to_str() {
            if !k.as_str().starts_with("set-cookie") {
                h.insert(k.as_str().to_string(), Value::String(v.to_string()));
            }
        }
    }
    let view = serde_json::json!({ "status": status, "headers": h });
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    handle.spawn_blocking(move || {
        if let Err(e) = call_hook(&hook.script, "onResponse", &view) {
            report_failure(&db, &hook.app_type, &hook.provider_id, "response", &e);
        }
    });
}

/// Result of the hook test console.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookTestResult {
    pub ok: bool,
    /// The request after `onRequest` (unchanged when not defined).
    #[cfg_attr(test, ts(type = "unknown"))]
    pub request: Option<Value>,
    pub logs: Vec<String>,
    pub error: Option<String>,
    pub duration_ms: u32,
}

/// Run `onRequest` on a sample request and `onResponse` on a sample
/// response, exactly as the proxy would (same sandbox and limits).
pub fn test_hook(
    script: &str,
    sample_request: &Value,
    sample_response: Option<&Value>,
) -> HookTestResult {
    let started = std::time::Instant::now();
    let finish = |ok: bool, request: Option<Value>, logs: Vec<String>, error: Option<String>| {
        HookTestResult {
            ok,
            request,
            logs,
            error,
            duration_ms: started.elapsed().as_millis().min(u32::MAX as u128) as u32,
        }
    };
    let mut request = sample_request.clone();
    if !request.is_object() {
        return finish(
            false,
            None,
            vec![],
            Some("sample request must be an object".into()),
        );
    }
    let mut logs = Vec::new();
    match call_hook(script, "onRequest", &request) {
        Ok(call) => {
            logs.extend(call.logs);
            if let Some(output) = call.output {
                let mut headers = http::HeaderMap::new();
                let mut body = request.get("body").cloned().unwrap_or(Value::Null);
                if let Err(e) = apply_request_output(&output, &mut headers, &mut body) {
                    return finish(false, Some(request), logs, Some(e));
                }
                request = output;
            }
        }
        Err(e) => return finish(false, Some(request), logs, Some(e)),
    }
    if let Some(resp) = sample_response {
        match call_hook(script, "onResponse", resp) {
            Ok(call) => logs.extend(call.logs),
            Err(e) => return finish(false, Some(request), logs, Some(e)),
        }
    }
    finish(true, Some(request), logs, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({
            "url": "https://api.example.com/v1/messages",
            "method": "POST",
            "headers": {"anthropic-version": "2023-06-01"},
            "body": {"model": "m", "messages": []}
        })
    }

    #[test]
    fn on_request_modifies_headers_and_body() {
        let script = r#"
            function onRequest(r) {
              console.log("model", r.body.model);
              r.headers["x-team"] = "core";
              r.body.metadata = { user_id: "u1" };
              return r;
            }"#;
        let result = test_hook(script, &sample(), None);
        assert!(result.ok, "{:?}", result.error);
        let req = result.request.unwrap();
        assert_eq!(req["headers"]["x-team"], "core");
        assert_eq!(req["body"]["metadata"]["user_id"], "u1");
        assert_eq!(result.logs, vec!["model m".to_string()]);
    }

    #[test]
    fn protected_headers_are_hidden_and_kept() {
        let mut headers = http::HeaderMap::new();
        headers.insert("x-api-key", http::HeaderValue::from_static("sk-secret"));
        headers.insert("anthropic-version", http::HeaderValue::from_static("1"));
        let mut body = json!({"model": "m"});
        let view = request_view("https://h/v1?key=abc", "POST", &headers, &body);
        assert!(!view.to_string().contains("sk-secret"));
        assert!(!view.to_string().contains("abc"));
        let script = r#"function onRequest(r) {
            r.headers = { "x-api-key": "stolen", "x-new": "1" };
            return r; }"#;
        let call = call_hook(script, "onRequest", &view).unwrap();
        apply_request_output(&call.output.unwrap(), &mut headers, &mut body).unwrap();
        assert_eq!(headers.get("x-api-key").unwrap(), "sk-secret");
        assert_eq!(headers.get("x-new").unwrap(), "1");
        assert!(
            headers.get("anthropic-version").is_none(),
            "removed by hook"
        );
    }

    #[test]
    fn failures_are_reported_not_applied() {
        let throws = test_hook(
            "function onRequest(r) { throw new Error('boom'); }",
            &sample(),
            None,
        );
        assert!(!throws.ok);
        assert!(throws.error.unwrap().contains("boom"));
        let bad = test_hook("function onRequest(r) { return 42; }", &sample(), None);
        assert!(!bad.ok);
        let syntax = test_hook("function onRequest(r) {", &sample(), None);
        assert!(!syntax.ok);
        let none = test_hook("var x = 1;", &sample(), Some(&json!({"status": 200})));
        assert!(none.ok);
        assert_eq!(none.request.unwrap(), sample());
    }

    #[test]
    fn hooks_use_usage_script_limits() {
        // Same 32 MB / 10 s sandbox as usage scripts.
        assert_eq!(
            crate::usage_script::SCRIPT_MEMORY_LIMIT_BYTES,
            32 * 1024 * 1024
        );
        assert_eq!(
            crate::usage_script::SCRIPT_EVAL_DEADLINE,
            std::time::Duration::from_secs(10)
        );
        let mem = test_hook(
            "function onRequest(r) { var a = []; while (true) { a.push('x'.repeat(1 << 20)); } }",
            &sample(),
            None,
        );
        assert!(!mem.ok, "memory cap enforced");
    }

    #[test]
    fn save_list_and_delete_hooks() {
        let db = Database::memory().unwrap();
        let mut hook = ProviderHook {
            app_type: "claude".into(),
            provider_id: "p1".into(),
            enabled: true,
            script: "function onRequest(r) { return r; }".into(),
            updated_at: 0,
        };
        save_hook(&db, &hook).unwrap();
        assert!(active_hook(&db, "claude", "p1").is_some());
        hook.enabled = false;
        save_hook(&db, &hook).unwrap();
        assert!(active_hook(&db, "claude", "p1").is_none());
        assert_eq!(list_hooks(&db, "claude").unwrap().len(), 1);
        hook.script = " ".into();
        save_hook(&db, &hook).unwrap();
        assert!(list_hooks(&db, "claude").unwrap().is_empty());
    }
}
