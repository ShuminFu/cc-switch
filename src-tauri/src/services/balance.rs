//! 供应商余额查询服务
//!
//! 支持 DeepSeek、StepFun、SiliconFlow、OpenRouter、Novita AI 的账户余额查询。
//! 返回 UsageResult 格式，与现有用量系统无缝对接。
//!
//! 错误通道语义（与 coding_plan / subscription 两个服务保持一致）：
//! - `Err(String)` = 瞬时传输失败（网络不可达/超时/读体中断）。前端 invoke reject，
//!   react-query 触发 retry 并保留上一次成功的 data（天然 keep-last-good）。
//! - `Ok(success:false)` = 确定性失败（空 key/未知供应商/鉴权/非 2xx/响应体非法 JSON），
//!   立即透出错误文案。判定按 reqwest 错误种类在折叠点完成，不依赖错误文案匹配。

use crate::provider::{UsageData, UsageErrorKind, UsageResult};
use std::time::Duration;

// ── 供应商检测 ──────────────────────────────────────────────

enum BalanceProvider {
    DeepSeek,
    /// StepFun China (`api.stepfun.com`, balances in CNY).
    StepFun,
    /// StepFun international (`api.stepfun.ai`, balances in USD).
    StepFunIntl,
    SiliconFlow,
    SiliconFlowEn,
    OpenRouter,
    NovitaAI,
}

fn detect_provider(base_url: &str) -> Option<BalanceProvider> {
    let url = base_url.to_lowercase();
    if url.contains("api.deepseek.com") {
        Some(BalanceProvider::DeepSeek)
    } else if url.contains("api.stepfun.ai") {
        // International keys only work on the .ai platform.
        Some(BalanceProvider::StepFunIntl)
    } else if url.contains("api.stepfun.com") {
        Some(BalanceProvider::StepFun)
    } else if url.contains("api.siliconflow.cn") {
        Some(BalanceProvider::SiliconFlow)
    } else if url.contains("api.siliconflow.com") {
        Some(BalanceProvider::SiliconFlowEn)
    } else if url.contains("openrouter.ai") {
        Some(BalanceProvider::OpenRouter)
    } else if url.contains("api.novita.ai") {
        Some(BalanceProvider::NovitaAI)
    } else {
        None
    }
}

fn make_error(kind: UsageErrorKind, msg: String) -> UsageResult {
    UsageResult::failure(kind, None, msg)
}

fn make_auth_error(status: reqwest::StatusCode) -> UsageResult {
    UsageResult {
        success: false,
        data: Some(vec![UsageData {
            plan_name: None,
            remaining: None,
            total: None,
            used: None,
            unit: None,
            is_valid: Some(false),
            invalid_message: Some(format!("Authentication failed (HTTP {status})")),
            extra: None,
        }]),
        error: Some(format!("Authentication failed (HTTP {status})")),
        error_kind: Some(UsageErrorKind::Auth),
        http_status: Some(status.as_u16()),
    }
}

impl BalanceProvider {
    /// Balance endpoint of the vendor.
    fn endpoint(&self) -> &'static str {
        match self {
            // Response: { balance_infos: [{ currency, total_balance, granted_balance, topped_up_balance }], is_available }
            BalanceProvider::DeepSeek => "https://api.deepseek.com/user/balance",
            // Response: { object, type, balance, total_cash_balance, total_voucher_balance }
            BalanceProvider::StepFun => "https://api.stepfun.com/v1/accounts",
            BalanceProvider::StepFunIntl => "https://api.stepfun.ai/v1/accounts",
            // Response: { code, data: { balance, chargeBalance, totalBalance, status } }
            BalanceProvider::SiliconFlow => "https://api.siliconflow.cn/v1/user/info",
            BalanceProvider::SiliconFlowEn => "https://api.siliconflow.com/v1/user/info",
            // Response: { data: { total_credits, total_usage } }
            BalanceProvider::OpenRouter => "https://openrouter.ai/api/v1/credits",
            // Response: { availableBalance, cashBalance, creditLimit, outstandingInvoices }
            BalanceProvider::NovitaAI => "https://api.novita.ai/v3/user/balance",
        }
    }

    /// Map a successful (2xx, valid JSON) response body to a [`UsageResult`].
    fn parse_response(&self, body: &serde_json::Value) -> UsageResult {
        match self {
            BalanceProvider::DeepSeek => parse_deepseek(body),
            BalanceProvider::StepFun => parse_stepfun(body, true),
            BalanceProvider::StepFunIntl => parse_stepfun(body, false),
            BalanceProvider::SiliconFlow => parse_siliconflow(body, true),
            BalanceProvider::SiliconFlowEn => parse_siliconflow(body, false),
            BalanceProvider::OpenRouter => parse_openrouter(body),
            BalanceProvider::NovitaAI => parse_novita(body),
        }
    }
}

/// GET `url` with the API key and return the JSON body.
///
/// Transient transport failures are `Err`; deterministic failures (auth,
/// non-2xx, invalid JSON) are `Ok(Err(result))` with the result to return.
async fn fetch_balance_json(
    url: &str,
    api_key: &str,
) -> Result<Result<serde_json::Value, UsageResult>, String> {
    let client = crate::proxy::http_client::get();

    let resp = client
        .get(url)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(15))
        .send()
        .await;

    let resp = match resp {
        Ok(r) => r,
        Err(e) => return Err(format!("Network error: {e}")),
    };

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Ok(Err(make_auth_error(status)));
    }
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Ok(Err(UsageResult::failure(
            UsageErrorKind::from_http_status(status.as_u16()),
            Some(status.as_u16()),
            format!("API error (HTTP {status}): {body}"),
        )));
    }

    // 先 bytes() 再解析：读体失败（超时/连接中断）是瞬时 → Err；拿到完整响应体
    // 后解析失败才是确定性。reqwest 的 json() 把读体错误也包成 decode，无法区分。
    let raw = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => return Err(format!("Failed to read response: {e}")),
    };
    match serde_json::from_slice(&raw) {
        Ok(v) => Ok(Ok(v)),
        Err(e) => Ok(Err(make_error(
            UsageErrorKind::Parse,
            format!("Failed to parse response: {e}"),
        ))),
    }
}

/// Query `provider`'s balance at `url` (the vendor endpoint, or a test server).
async fn query_balance_at(
    provider: &BalanceProvider,
    url: &str,
    api_key: &str,
) -> Result<UsageResult, String> {
    Ok(match fetch_balance_json(url, api_key).await? {
        Ok(body) => provider.parse_response(&body),
        Err(result) => result,
    })
}

// ── DeepSeek ────────────────────────────────────────────────

fn parse_deepseek(body: &serde_json::Value) -> UsageResult {
    let is_available = body
        .get("is_available")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let mut data = Vec::new();

    if let Some(infos) = body.get("balance_infos").and_then(|v| v.as_array()) {
        for info in infos {
            let currency = info
                .get("currency")
                .and_then(|v| v.as_str())
                .unwrap_or("CNY");
            let total = parse_f64_field(info, "total_balance");

            data.push(UsageData {
                plan_name: Some(currency.to_string()),
                remaining: total,
                total: None,
                used: None,
                unit: Some(currency.to_string()),
                is_valid: Some(is_available),
                invalid_message: if !is_available {
                    Some("Insufficient balance".to_string())
                } else {
                    None
                },
                extra: None,
            });
        }
    }

    UsageResult {
        success: true,
        data: if data.is_empty() { None } else { Some(data) },
        error: None,
        error_kind: None,
        http_status: None,
    }
}

// ── StepFun ─────────────────────────────────────────────────

/// StepFun `/v1/accounts`. The unit comes from the response's `currency`
/// when present, otherwise from the region (CN platform: CNY, international: USD).
fn parse_stepfun(body: &serde_json::Value, is_cn: bool) -> UsageResult {
    let Some(balance) = parse_f64_field(body, "balance") else {
        return missing_field("balance");
    };
    let unit = body
        .get("currency")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_uppercase)
        .unwrap_or_else(|| if is_cn { "CNY" } else { "USD" }.to_string());

    UsageResult {
        success: true,
        data: Some(vec![UsageData {
            plan_name: Some(if is_cn { "StepFun" } else { "StepFun (EN)" }.to_string()),
            remaining: Some(balance),
            total: None,
            used: None,
            unit: Some(unit),
            is_valid: Some(true),
            invalid_message: None,
            extra: None,
        }]),
        error: None,
        error_kind: None,
        http_status: None,
    }
}

// ── SiliconFlow ─────────────────────────────────────────────

fn parse_siliconflow(body: &serde_json::Value, is_cn: bool) -> UsageResult {
    let data = match body.get("data") {
        Some(d) => d,
        None => {
            return make_error(
                UsageErrorKind::Parse,
                "Missing 'data' field in response".to_string(),
            )
        }
    };

    let Some(total_balance) = parse_f64_field(data, "totalBalance") else {
        return missing_field("totalBalance");
    };

    let unit = if is_cn { "CNY" } else { "USD" };
    let plan_name = if is_cn {
        "SiliconFlow"
    } else {
        "SiliconFlow (EN)"
    };

    UsageResult {
        success: true,
        data: Some(vec![UsageData {
            plan_name: Some(plan_name.to_string()),
            remaining: Some(total_balance),
            total: None,
            used: None,
            unit: Some(unit.to_string()),
            is_valid: Some(true),
            invalid_message: None,
            extra: None,
        }]),
        error: None,
        error_kind: None,
        http_status: None,
    }
}

// ── OpenRouter ──────────────────────────────────────────────

fn parse_openrouter(body: &serde_json::Value) -> UsageResult {
    let data = body.get("data").unwrap_or(body);
    let Some(total_credits) = parse_f64_field(data, "total_credits") else {
        return missing_field("total_credits");
    };
    let Some(total_usage) = parse_f64_field(data, "total_usage") else {
        return missing_field("total_usage");
    };
    let remaining = total_credits - total_usage;

    UsageResult {
        success: true,
        data: Some(vec![UsageData {
            plan_name: Some("OpenRouter".to_string()),
            remaining: Some(remaining),
            total: Some(total_credits),
            used: Some(total_usage),
            unit: Some("USD".to_string()),
            is_valid: Some(remaining > 0.0),
            invalid_message: if remaining <= 0.0 {
                Some("No credits remaining".to_string())
            } else {
                None
            },
            extra: None,
        }]),
        error: None,
        error_kind: None,
        http_status: None,
    }
}

// ── Novita AI ───────────────────────────────────────────────
// 金额单位：0.0001 USD

fn parse_novita(body: &serde_json::Value) -> UsageResult {
    // Novita 金额单位为 0.0001 USD，需除以 10000 转为 USD
    let Some(available) = parse_f64_field(body, "availableBalance") else {
        return missing_field("availableBalance");
    };
    let available = available / 10000.0;

    UsageResult {
        success: true,
        data: Some(vec![UsageData {
            plan_name: Some("Novita AI".to_string()),
            remaining: Some(available),
            total: None,
            used: None,
            unit: Some("USD".to_string()),
            is_valid: Some(available > 0.0),
            invalid_message: if available <= 0.0 {
                Some("No balance remaining".to_string())
            } else {
                None
            },
            extra: None,
        }]),
        error: None,
        error_kind: None,
        http_status: None,
    }
}

// ── 工具函数 ────────────────────────────────────────────────

/// 响应缺少必需的余额字段：报告解析错误，而不是编造 0 余额或“已用尽”。
fn missing_field(field: &str) -> UsageResult {
    make_error(
        UsageErrorKind::Parse,
        format!("Response missing '{field}' field"),
    )
}

/// 解析 JSON 字段为 f64，兼容数字和字符串格式
fn parse_f64_field(obj: &serde_json::Value, field: &str) -> Option<f64> {
    obj.get(field).and_then(|v| {
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
    })
}

// ── 公开入口 ────────────────────────────────────────────────

/// 查询余额。瞬时传输失败返回 `Err`（前端 reject → retry + 保留上次成功值），
/// 确定性失败返回 `Ok(success:false)`（见模块级文档）。
pub async fn get_balance(base_url: &str, api_key: &str) -> Result<UsageResult, String> {
    if api_key.trim().is_empty() {
        return Ok(UsageResult {
            success: false,
            data: None,
            error: Some("API key is empty".to_string()),
            error_kind: Some(UsageErrorKind::NotConfigured),
            http_status: None,
        });
    }

    let provider = match detect_provider(base_url) {
        Some(p) => p,
        None => {
            return Ok(UsageResult {
                success: false,
                data: None,
                error: Some("Unknown balance provider".to_string()),
                error_kind: Some(UsageErrorKind::NotConfigured),
                http_status: None,
            })
        }
    };

    query_balance_at(&provider, provider.endpoint(), api_key).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::loopback::{
        ensure_no_proxy_for_loopback, http_response, refused_base_url, spawn_once_server,
    };
    use serde_json::json;

    /// A missing balance field is a parse error (success:false), never an
    /// invented isValid:false entry.
    fn assert_missing(result: &UsageResult, field: &str) {
        assert!(!result.success);
        assert!(result.data.is_none(), "no fabricated entry");
        assert_eq!(result.error_kind, Some(UsageErrorKind::Parse));
        assert_eq!(
            result.error.as_deref(),
            Some(format!("Response missing '{field}' field").as_str())
        );
    }

    fn only_entry(result: &UsageResult) -> &UsageData {
        let data = result.data.as_ref().expect("data");
        assert_eq!(data.len(), 1);
        &data[0]
    }

    #[test]
    fn detects_each_vendor_from_base_url() {
        let cases = [
            (
                "https://api.deepseek.com/v1",
                "https://api.deepseek.com/user/balance",
            ),
            (
                "https://api.stepfun.com/v1",
                "https://api.stepfun.com/v1/accounts",
            ),
            (
                "https://API.StepFun.ai",
                "https://api.stepfun.ai/v1/accounts",
            ),
            (
                "https://api.stepfun.ai/step_plan/v1",
                "https://api.stepfun.ai/v1/accounts",
            ),
            (
                "https://api.siliconflow.cn/v1",
                "https://api.siliconflow.cn/v1/user/info",
            ),
            (
                "https://api.siliconflow.com/v1",
                "https://api.siliconflow.com/v1/user/info",
            ),
            (
                "https://openrouter.ai/api/v1",
                "https://openrouter.ai/api/v1/credits",
            ),
            (
                "https://api.novita.ai/openai",
                "https://api.novita.ai/v3/user/balance",
            ),
        ];
        for (base_url, endpoint) in cases {
            let provider = detect_provider(base_url).expect(base_url);
            assert_eq!(provider.endpoint(), endpoint, "{base_url}");
        }
        assert!(detect_provider("https://example.com").is_none());
    }

    /// The usage-script BALANCE_PROVIDERS entry must offer the balance
    /// template for both StepFun hosts the backend routes.
    #[test]
    fn frontend_balance_table_covers_both_stepfun_hosts() {
        let src = include_str!("../../../src/components/usageScript/templates.ts");
        let line = src
            .lines()
            .find(|l| l.contains("id: \"stepfun\""))
            .expect("stepfun entry in BALANCE_PROVIDERS");
        assert!(line.contains(r"/api\.stepfun\.(ai|com)/i"), "{line}");
        assert!(matches!(
            detect_provider("https://api.stepfun.ai/v1"),
            Some(BalanceProvider::StepFunIntl)
        ));
        assert!(matches!(
            detect_provider("https://api.stepfun.com/v1"),
            Some(BalanceProvider::StepFun)
        ));
    }

    #[test]
    fn deepseek_complete_and_partial_payloads() {
        let result = parse_deepseek(&json!({
            "is_available": true,
            "balance_infos": [
                { "currency": "CNY", "total_balance": "110.50", "granted_balance": "10" },
                { "currency": "USD", "total_balance": 2.5 }
            ]
        }));
        assert!(result.success);
        let data = result.data.expect("data");
        assert_eq!(data.len(), 2);
        assert_eq!(data[0].remaining, Some(110.5));
        assert_eq!(data[0].unit.as_deref(), Some("CNY"));
        assert_eq!(data[1].remaining, Some(2.5));
        assert_eq!(data[1].is_valid, Some(true));
        assert!(data[1].invalid_message.is_none());

        // Partial: unavailable account, entry without currency or balance.
        let result = parse_deepseek(&json!({ "is_available": false, "balance_infos": [{}] }));
        let entry = only_entry(&result);
        assert_eq!(entry.unit.as_deref(), Some("CNY"));
        assert_eq!(entry.remaining, None);
        assert_eq!(entry.is_valid, Some(false));
        assert_eq!(
            entry.invalid_message.as_deref(),
            Some("Insufficient balance")
        );

        // No balance_infos: success without data.
        let result = parse_deepseek(&json!({}));
        assert!(result.success);
        assert!(result.data.is_none());
    }

    #[test]
    fn stepfun_complete_and_partial_payloads() {
        let result = parse_stepfun(&json!({ "object": "account", "balance": "12.34" }), true);
        assert!(result.success);
        let entry = only_entry(&result);
        assert_eq!(entry.remaining, Some(12.34));
        assert_eq!(entry.unit.as_deref(), Some("CNY"));
        assert_eq!(entry.plan_name.as_deref(), Some("StepFun"));

        // International platform: USD by default, or whatever the response reports.
        let result = parse_stepfun(&json!({ "object": "account", "balance": 3.5 }), false);
        let entry = only_entry(&result);
        assert_eq!(entry.remaining, Some(3.5));
        assert_eq!(entry.unit.as_deref(), Some("USD"));
        assert_eq!(entry.plan_name.as_deref(), Some("StepFun (EN)"));
        let result = parse_stepfun(&json!({ "balance": 1, "currency": "cny" }), false);
        assert_eq!(only_entry(&result).unit.as_deref(), Some("CNY"));

        // Missing / non-numeric balance: parse error, never a fabricated 0.
        for body in [
            json!({ "object": "account" }),
            json!({ "balance": "n/a" }),
            json!({}),
        ] {
            assert_missing(&parse_stepfun(&body, true), "balance");
        }
    }

    #[test]
    fn siliconflow_complete_and_partial_payloads() {
        let body = json!({ "code": 20000, "data": { "balance": "1", "totalBalance": "8.8" } });
        let cn = parse_siliconflow(&body, true);
        let entry = only_entry(&cn);
        assert_eq!(entry.remaining, Some(8.8));
        assert_eq!(entry.unit.as_deref(), Some("CNY"));
        assert_eq!(entry.plan_name.as_deref(), Some("SiliconFlow"));
        let en = parse_siliconflow(&body, false);
        let entry = only_entry(&en);
        assert_eq!(entry.unit.as_deref(), Some("USD"));
        assert_eq!(entry.plan_name.as_deref(), Some("SiliconFlow (EN)"));

        let partial = parse_siliconflow(&json!({ "data": { "balance": "1" } }), true);
        assert_missing(&partial, "totalBalance");
        assert_missing(
            &parse_siliconflow(&json!({ "data": {} }), false),
            "totalBalance",
        );

        let missing = parse_siliconflow(&json!({ "code": 401 }), true);
        assert!(!missing.success);
        assert_eq!(
            missing.error.as_deref(),
            Some("Missing 'data' field in response")
        );
    }

    #[test]
    fn openrouter_remaining_is_credits_minus_usage() {
        let result = parse_openrouter(&json!({
            "data": { "total_credits": 20.0, "total_usage": "5.5" }
        }));
        let entry = only_entry(&result);
        assert_eq!(entry.total, Some(20.0));
        assert_eq!(entry.used, Some(5.5));
        assert_eq!(entry.remaining, Some(14.5));
        assert_eq!(entry.is_valid, Some(true));

        // Fields at top level are accepted; missing fields are parse errors.
        let result = parse_openrouter(&json!({ "total_credits": 3.0, "total_usage": 1 }));
        assert_eq!(only_entry(&result).remaining, Some(2.0));
        assert_missing(
            &parse_openrouter(&json!({ "total_credits": 3.0 })),
            "total_usage",
        );
        assert_missing(&parse_openrouter(&json!({ "data": {} })), "total_credits");
        // Genuinely exhausted credits are still flagged.
        let result = parse_openrouter(&json!({ "data": { "total_credits": 1, "total_usage": 1 } }));
        let entry = only_entry(&result);
        assert_eq!(entry.remaining, Some(0.0));
        assert_eq!(entry.is_valid, Some(false));
        assert_eq!(
            entry.invalid_message.as_deref(),
            Some("No credits remaining")
        );
    }

    #[test]
    fn novita_balance_is_converted_from_ten_thousandths() {
        let result = parse_novita(&json!({ "availableBalance": "123456", "cashBalance": "1" }));
        let entry = only_entry(&result);
        assert!((entry.remaining.unwrap() - 12.3456).abs() < 1e-9);
        assert_eq!(entry.unit.as_deref(), Some("USD"));
        assert_eq!(entry.is_valid, Some(true));

        let result = parse_novita(&json!({ "availableBalance": 0 }));
        let entry = only_entry(&result);
        assert_eq!(entry.remaining, Some(0.0));
        assert_eq!(entry.is_valid, Some(false));
        assert_eq!(
            entry.invalid_message.as_deref(),
            Some("No balance remaining")
        );

        assert_missing(&parse_novita(&json!({})), "availableBalance");
        assert_missing(
            &parse_novita(&json!({ "cashBalance": "1" })),
            "availableBalance",
        );
    }

    #[tokio::test]
    async fn empty_key_and_unknown_vendor_fail_without_network() {
        let result = get_balance("https://api.deepseek.com", "  ").await.unwrap();
        assert_eq!(result.error.as_deref(), Some("API key is empty"));
        assert_eq!(result.error_kind, Some(UsageErrorKind::NotConfigured));
        let result = get_balance("https://example.com", "k").await.unwrap();
        assert_eq!(result.error.as_deref(), Some("Unknown balance provider"));
        assert_eq!(result.error_kind, Some(UsageErrorKind::NotConfigured));
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn balance_transport_contract() {
        let _no_proxy = ensure_no_proxy_for_loopback();
        let provider = BalanceProvider::OpenRouter;

        assert!(query_balance_at(&provider, &refused_base_url(), "k")
            .await
            .is_err());

        let (url, handle) = spawn_once_server(Some(http_response("401 Unauthorized", "{}")));
        let result = query_balance_at(&provider, &url, "k")
            .await
            .expect("401 is Ok");
        handle.join().unwrap();
        assert!(!result.success);
        assert_eq!(only_entry(&result).is_valid, Some(false));
        assert_eq!(result.error_kind, Some(UsageErrorKind::Auth));
        assert_eq!(result.http_status, Some(401));
        assert!(result.error.unwrap().contains("401"));

        let (url, handle) =
            spawn_once_server(Some(http_response("500 Internal Server Error", "boom")));
        let result = query_balance_at(&provider, &url, "k")
            .await
            .expect("5xx is Ok");
        handle.join().unwrap();
        assert!(!result.success);
        assert_eq!(result.error_kind, Some(UsageErrorKind::Transient));
        assert_eq!(result.http_status, Some(500));
        let error = result.error.unwrap();
        assert!(error.contains("500") && error.contains("boom"), "{error}");

        let (url, handle) = spawn_once_server(Some(http_response("200 OK", "not-json")));
        let result = query_balance_at(&provider, &url, "k")
            .await
            .expect("bad JSON is Ok");
        handle.join().unwrap();
        assert!(!result.success);
        assert_eq!(result.error_kind, Some(UsageErrorKind::Parse));

        let (url, handle) = spawn_once_server(Some(http_response("429 Too Many Requests", "")));
        let result = query_balance_at(&provider, &url, "k")
            .await
            .expect("429 is Ok");
        handle.join().unwrap();
        assert_eq!(result.error_kind, Some(UsageErrorKind::RateLimited));
        assert_eq!(result.http_status, Some(429));

        let (url, handle) = spawn_once_server(Some(http_response("404 Not Found", "")));
        let result = query_balance_at(&provider, &url, "k")
            .await
            .expect("404 is Ok");
        handle.join().unwrap();
        assert_eq!(result.error_kind, Some(UsageErrorKind::Upstream));
        assert_eq!(result.http_status, Some(404));

        let (url, handle) = spawn_once_server(Some(http_response(
            "200 OK",
            r#"{"data":{"total_credits":2,"total_usage":0.5}}"#,
        )));
        let result = query_balance_at(&provider, &url, "k")
            .await
            .expect("200 is Ok");
        handle.join().unwrap();
        assert_eq!(only_entry(&result).remaining, Some(1.5));
    }
}
