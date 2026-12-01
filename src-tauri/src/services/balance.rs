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

use crate::provider::{usage_error_code, UsageData, UsageResult};
use std::time::Duration;

// ── 供应商检测 ──────────────────────────────────────────────

enum BalanceProvider {
    DeepSeek,
    StepFun,
    SiliconFlow,
    SiliconFlowEn,
    OpenRouter,
    NovitaAI,
}

fn detect_provider(base_url: &str) -> Option<BalanceProvider> {
    let url = base_url.to_lowercase();
    if url.contains("api.deepseek.com") {
        Some(BalanceProvider::DeepSeek)
    } else if url.contains("api.stepfun.ai") || url.contains("api.stepfun.com") {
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

fn make_error(msg: String, code: &str) -> UsageResult {
    UsageResult::failure(msg, code)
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
            invalid_message: Some(crate::tr!("usage.authFailed", status)),
            extra: None,
        }]),
        error: Some(crate::tr!("usage.authFailed", status)),
        error_code: Some(usage_error_code::AUTH.to_string()),
    }
}

// ── 传输 ────────────────────────────────────────────────────

/// GET a balance endpoint with a bearer key.
///
/// `Err` = transient transport failure; `Ok(Err(result))` = deterministic
/// failure already rendered as a `UsageResult` (auth / non-2xx / invalid JSON);
/// `Ok(Ok(body))` = parsed JSON body.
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
        Err(e) => return Err(crate::tr!("usage.networkError", e)),
    };

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Ok(Err(make_auth_error(status)));
    }
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Ok(Err(make_error(
            crate::tr!("usage.apiError", status, body),
            usage_error_code::for_status(status.as_u16()),
        )));
    }

    // 先 bytes() 再解析：读体失败（超时/连接中断）是瞬时 → Err；拿到完整响应体
    // 后解析失败才是确定性。reqwest 的 json() 把读体错误也包成 decode，无法区分。
    let raw = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => return Err(crate::tr!("usage.readResponseFailed", e)),
    };
    Ok(parse_balance_body(&raw))
}

/// Parse a complete response body; invalid JSON is a deterministic failure.
fn parse_balance_body(raw: &[u8]) -> Result<serde_json::Value, UsageResult> {
    serde_json::from_slice(raw).map_err(|e| {
        make_error(
            crate::tr!("usage.parseResponseFailed", e),
            usage_error_code::INVALID_RESPONSE,
        )
    })
}

async fn query(
    url: &str,
    api_key: &str,
    parse: impl FnOnce(&serde_json::Value) -> UsageResult,
) -> Result<UsageResult, String> {
    Ok(match fetch_balance_json(url, api_key).await? {
        Ok(body) => parse(&body),
        Err(failure) => failure,
    })
}

// ── DeepSeek ────────────────────────────────────────────────
// GET https://api.deepseek.com/user/balance
// Response: { balance_infos: [{ currency, total_balance, granted_balance, topped_up_balance }], is_available }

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
                    Some(crate::tr!("usage.insufficientBalance"))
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
        error_code: None,
    }
}

// ── StepFun ─────────────────────────────────────────────────
// GET https://api.stepfun.com/v1/accounts
// Response: { object, type, balance, total_cash_balance, total_voucher_balance }

fn parse_stepfun(body: &serde_json::Value) -> UsageResult {
    let balance = parse_f64_field(body, "balance").unwrap_or(0.0);

    UsageResult {
        success: true,
        data: Some(vec![UsageData {
            plan_name: Some("StepFun".to_string()),
            remaining: Some(balance),
            total: None,
            used: None,
            unit: Some("CNY".to_string()),
            is_valid: Some(true),
            invalid_message: None,
            extra: None,
        }]),
        error: None,
        error_code: None,
    }
}

// ── SiliconFlow ─────────────────────────────────────────────
// GET https://api.siliconflow.cn/v1/user/info (or .com for EN)
// Response: { code, data: { balance, chargeBalance, totalBalance, status } }

fn siliconflow_url(is_cn: bool) -> String {
    let domain = if is_cn {
        "api.siliconflow.cn"
    } else {
        "api.siliconflow.com"
    };
    format!("https://{domain}/v1/user/info")
}

fn parse_siliconflow(body: &serde_json::Value, is_cn: bool) -> UsageResult {
    let data = match body.get("data") {
        Some(d) => d,
        None => {
            return make_error(
                crate::tr!("usage.missingDataField"),
                usage_error_code::INVALID_RESPONSE,
            )
        }
    };

    let total_balance = parse_f64_field(data, "totalBalance").unwrap_or(0.0);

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
        error_code: None,
    }
}

// ── OpenRouter ──────────────────────────────────────────────
// GET https://openrouter.ai/api/v1/credits
// Response: { data: { total_credits, total_usage } }

fn parse_openrouter(body: &serde_json::Value) -> UsageResult {
    let data = body.get("data").unwrap_or(body);
    let total_credits = parse_f64_field(data, "total_credits").unwrap_or(0.0);
    let total_usage = parse_f64_field(data, "total_usage").unwrap_or(0.0);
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
                Some(crate::tr!("usage.noCreditsRemaining"))
            } else {
                None
            },
            extra: None,
        }]),
        error: None,
        error_code: None,
    }
}

// ── Novita AI ───────────────────────────────────────────────
// GET https://api.novita.ai/v3/user/balance
// Response: { availableBalance, cashBalance, creditLimit, outstandingInvoices }
// 金额单位：0.0001 USD

fn parse_novita(body: &serde_json::Value) -> UsageResult {
    // Novita 金额单位为 0.0001 USD，需除以 10000 转为 USD
    let available = parse_f64_field(body, "availableBalance").unwrap_or(0.0) / 10000.0;

    UsageResult {
        success: true,
        data: Some(vec![UsageData {
            plan_name: Some("Novita AI".to_string()), // i18n-allow: brand name
            remaining: Some(available),
            total: None,
            used: None,
            unit: Some("USD".to_string()),
            is_valid: Some(available > 0.0),
            invalid_message: if available <= 0.0 {
                Some(crate::tr!("usage.noBalanceRemaining"))
            } else {
                None
            },
            extra: None,
        }]),
        error: None,
        error_code: None,
    }
}
// ── 工具函数 ────────────────────────────────────────────────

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
        return Ok(UsageResult::failure(
            crate::tr!("usage.apiKeyEmpty"),
            usage_error_code::CONFIG,
        ));
    }

    let provider = match detect_provider(base_url) {
        Some(p) => p,
        None => {
            return Ok(UsageResult::failure(
                crate::tr!("usage.unknownBalanceProvider"),
                usage_error_code::CONFIG,
            ))
        }
    };

    match provider {
        BalanceProvider::DeepSeek => {
            query(
                "https://api.deepseek.com/user/balance",
                api_key,
                parse_deepseek,
            )
            .await
        }
        BalanceProvider::StepFun => {
            query(
                "https://api.stepfun.com/v1/accounts",
                api_key,
                parse_stepfun,
            )
            .await
        }
        BalanceProvider::SiliconFlow => {
            query(&siliconflow_url(true), api_key, |body| {
                parse_siliconflow(body, true)
            })
            .await
        }
        BalanceProvider::SiliconFlowEn => {
            query(&siliconflow_url(false), api_key, |body| {
                parse_siliconflow(body, false)
            })
            .await
        }
        BalanceProvider::OpenRouter => {
            query(
                "https://openrouter.ai/api/v1/credits",
                api_key,
                parse_openrouter,
            )
            .await
        }
        BalanceProvider::NovitaAI => {
            query(
                "https://api.novita.ai/v3/user/balance",
                api_key,
                parse_novita,
            )
            .await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn only(result: &UsageResult) -> &UsageData {
        let data = result.data.as_ref().expect("data");
        assert_eq!(data.len(), 1);
        &data[0]
    }

    #[test]
    fn detect_provider_matches_known_hosts_case_insensitively() {
        let cases = [
            ("https://API.DeepSeek.com/v1", Some("deepseek")),
            ("https://api.stepfun.ai", Some("stepfun")),
            ("https://api.stepfun.com/v1", Some("stepfun")),
            ("https://api.siliconflow.cn/v1", Some("siliconflow")),
            ("https://api.siliconflow.com/v1", Some("siliconflow-en")),
            ("https://openrouter.ai/api/v1", Some("openrouter")),
            ("https://api.novita.ai/openai", Some("novita")),
            ("https://api.anthropic.com", None),
            ("", None),
        ];
        for (url, expected) in cases {
            let got = detect_provider(url).map(|p| match p {
                BalanceProvider::DeepSeek => "deepseek",
                BalanceProvider::StepFun => "stepfun",
                BalanceProvider::SiliconFlow => "siliconflow",
                BalanceProvider::SiliconFlowEn => "siliconflow-en",
                BalanceProvider::OpenRouter => "openrouter",
                BalanceProvider::NovitaAI => "novita",
            });
            assert_eq!(got, expected, "{url}");
        }
    }

    #[test]
    fn parse_f64_field_accepts_numbers_and_numeric_strings() {
        let v = json!({"n": 1.5, "s": "2.25", "bad": "x", "null": null});
        assert_eq!(parse_f64_field(&v, "n"), Some(1.5));
        assert_eq!(parse_f64_field(&v, "s"), Some(2.25));
        assert_eq!(parse_f64_field(&v, "bad"), None);
        assert_eq!(parse_f64_field(&v, "null"), None);
        assert_eq!(parse_f64_field(&v, "missing"), None);
    }

    #[test]
    fn invalid_json_body_is_a_deterministic_failure() {
        let failure = parse_balance_body(b"<html>").unwrap_err();
        assert!(!failure.success);
        assert_eq!(
            failure.error_code.as_deref(),
            Some(usage_error_code::INVALID_RESPONSE)
        );
        assert_eq!(parse_balance_body(b"{\"a\":1}").unwrap(), json!({"a": 1}));
    }

    #[test]
    fn auth_error_marks_key_invalid() {
        let result = make_auth_error(reqwest::StatusCode::UNAUTHORIZED);
        assert!(!result.success);
        assert_eq!(only(&result).is_valid, Some(false));
        assert_eq!(
            result.error.as_deref(),
            Some(
                crate::tr!(
                    "usage.authFailed",
                    status = reqwest::StatusCode::UNAUTHORIZED
                )
                .as_str()
            )
        );
        assert_eq!(result.error_code.as_deref(), Some(usage_error_code::AUTH));
    }

    #[test]
    fn deepseek_lists_each_currency_and_flags_unavailable() {
        let result = parse_deepseek(&json!({
            "is_available": false,
            "balance_infos": [
                {"currency": "CNY", "total_balance": "12.50"},
                {"currency": "USD", "total_balance": 3}
            ]
        }));
        assert!(result.success);
        let data = result.data.unwrap();
        assert_eq!(data.len(), 2);
        assert_eq!(data[0].plan_name.as_deref(), Some("CNY"));
        assert_eq!(data[0].remaining, Some(12.5));
        assert_eq!(data[1].unit.as_deref(), Some("USD"));
        assert_eq!(data[1].is_valid, Some(false));
        assert_eq!(
            data[1].invalid_message.as_deref(),
            Some(crate::tr!("usage.insufficientBalance").as_str())
        );
    }

    #[test]
    fn deepseek_without_balance_infos_has_no_data() {
        let result = parse_deepseek(&json!({}));
        assert!(result.success);
        assert!(result.data.is_none());
        let defaulted = parse_deepseek(&json!({"balance_infos": [{}]}));
        let entry = only(&defaulted);
        assert_eq!(entry.unit.as_deref(), Some("CNY"));
        assert_eq!(entry.remaining, None);
        assert_eq!(entry.is_valid, Some(true));
    }

    #[test]
    fn stepfun_and_novita_amounts() {
        let step = parse_stepfun(&json!({"balance": "8.8"}));
        assert_eq!(only(&step).remaining, Some(8.8));
        assert_eq!(only(&parse_stepfun(&json!({}))).remaining, Some(0.0));

        let novita = parse_novita(&json!({"availableBalance": 125000}));
        assert_eq!(only(&novita).remaining, Some(12.5));
        assert_eq!(only(&novita).is_valid, Some(true));
        let empty = parse_novita(&json!({"availableBalance": 0}));
        assert_eq!(only(&empty).is_valid, Some(false));
        assert_eq!(
            only(&empty).invalid_message.as_deref(),
            Some(crate::tr!("usage.noBalanceRemaining").as_str())
        );
    }

    #[test]
    fn siliconflow_region_and_missing_data() {
        let cn = parse_siliconflow(&json!({"data": {"totalBalance": "5"}}), true);
        assert_eq!(only(&cn).plan_name.as_deref(), Some("SiliconFlow"));
        assert_eq!(only(&cn).unit.as_deref(), Some("CNY"));
        let en = parse_siliconflow(&json!({"data": {"totalBalance": 1.25}}), false);
        assert_eq!(only(&en).plan_name.as_deref(), Some("SiliconFlow (EN)"));
        assert_eq!(only(&en).unit.as_deref(), Some("USD"));
        assert_eq!(
            siliconflow_url(true),
            "https://api.siliconflow.cn/v1/user/info"
        );
        assert_eq!(
            siliconflow_url(false),
            "https://api.siliconflow.com/v1/user/info"
        );

        let missing = parse_siliconflow(&json!({"code": 20000}), true);
        assert!(!missing.success);
        assert_eq!(
            missing.error.as_deref(),
            Some(crate::tr!("usage.missingDataField").as_str())
        );
    }

    #[test]
    fn openrouter_remaining_and_top_level_fallback() {
        let nested = parse_openrouter(&json!({"data": {"total_credits": 10, "total_usage": 2.5}}));
        let entry = only(&nested);
        assert_eq!(entry.remaining, Some(7.5));
        assert_eq!(entry.total, Some(10.0));
        assert_eq!(entry.used, Some(2.5));
        assert_eq!(entry.is_valid, Some(true));

        let flat = parse_openrouter(&json!({"total_credits": 1, "total_usage": 1}));
        assert_eq!(only(&flat).remaining, Some(0.0));
        assert_eq!(
            only(&flat).invalid_message.as_deref(),
            Some(crate::tr!("usage.noCreditsRemaining").as_str())
        );
    }

    #[tokio::test]
    async fn get_balance_rejects_empty_key_and_unknown_provider_without_network() {
        let empty = get_balance("https://api.deepseek.com", "  ").await.unwrap();
        assert!(!empty.success);
        assert_eq!(empty.error, Some(crate::tr!("usage.apiKeyEmpty")));
        assert_eq!(empty.error_code.as_deref(), Some(usage_error_code::CONFIG));

        let unknown = get_balance("https://example.invalid", "sk-test")
            .await
            .unwrap();
        assert!(!unknown.success);
        assert_eq!(
            unknown.error,
            Some(crate::tr!("usage.unknownBalanceProvider"))
        );
        assert_eq!(
            unknown.error_code.as_deref(),
            Some(usage_error_code::CONFIG)
        );
    }

    /// I18N-04: HTTP failures carry an `errorCode` the UI keys transience on.
    #[test]
    fn http_status_maps_to_error_code() {
        assert_eq!(usage_error_code::for_status(500), "http_transient");
        assert_eq!(usage_error_code::for_status(503), "http_transient");
        assert_eq!(usage_error_code::for_status(429), "http_transient");
        assert_eq!(usage_error_code::for_status(404), "http_client");
        assert_eq!(usage_error_code::for_status(401), "auth");
        let json = serde_json::to_value(UsageResult::failure("x".into(), "network")).unwrap();
        assert_eq!(json["errorCode"], "network");
        let ok = serde_json::to_value(parse_stepfun(&json!({"balance": 1}))).unwrap();
        assert!(ok.get("errorCode").is_none());
    }
}
