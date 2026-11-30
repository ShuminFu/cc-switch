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

use super::quota::{detect, QuotaOutput, QuotaRequest, QuotaSource};
use crate::provider::{UsageData, UsageResult};
use reqwest::StatusCode;

mod deepseek;
mod novita;
mod openrouter;
mod siliconflow;
mod stepfun;

/// Balance sources in detection order (first URL match wins). Adding a
/// vendor = one file implementing [`QuotaSource`] + one entry here.
static BALANCE_SOURCES: &[&dyn QuotaSource<Output = UsageResult>] = &[
    &deepseek::DeepSeek,
    &stepfun::StepFun,
    &siliconflow::SILICONFLOW_CN,
    &siliconflow::SILICONFLOW_EN,
    &openrouter::OpenRouter,
    &novita::Novita,
];

fn detect_provider(base_url: &str) -> Option<&'static dyn QuotaSource<Output = UsageResult>> {
    detect(BALANCE_SOURCES, base_url)
}

fn make_error(msg: String) -> UsageResult {
    UsageResult {
        success: false,
        data: None,
        error: Some(msg),
    }
}

fn make_auth_error(status: StatusCode) -> UsageResult {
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
    }
}

impl QuotaOutput for UsageResult {
    fn auth_failed(status: StatusCode) -> Self {
        make_auth_error(status)
    }

    fn failed(message: String) -> Self {
        make_error(message)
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
        return Ok(UsageResult {
            success: false,
            data: None,
            error: Some("API key is empty".to_string()),
        });
    }

    let Some(source) = detect_provider(base_url) else {
        return Ok(UsageResult {
            success: false,
            data: None,
            error: Some("Unknown balance provider".to_string()),
        });
    };

    let req = QuotaRequest {
        base_url,
        api_key,
        ..Default::default()
    };
    source.query(&req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_supported_providers_by_base_url() {
        assert_eq!(
            detect_provider("https://api.deepseek.com/v1").map(|source| source.id()),
            Some("deepseek")
        );
        assert_eq!(
            detect_provider("https://API.STEPFUN.COM").map(|source| source.id()),
            Some("stepfun")
        );
        assert_eq!(
            detect_provider("https://api.siliconflow.cn/v1").map(|source| source.id()),
            Some("siliconflow")
        );
        assert_eq!(
            detect_provider("https://api.siliconflow.com/v1").map(|source| source.id()),
            Some("siliconflow_en")
        );
        assert_eq!(
            detect_provider("https://openrouter.ai/api/v1").map(|source| source.id()),
            Some("openrouter")
        );
        assert_eq!(
            detect_provider("https://api.novita.ai/v3").map(|source| source.id()),
            Some("novita")
        );
        assert!(detect_provider("https://relay.example.com").is_none());
    }

    #[test]
    fn parses_numeric_and_string_fields() {
        let v = serde_json::json!({"a": 1.5, "b": "2.25", "c": "x", "d": null});
        assert_eq!(parse_f64_field(&v, "a"), Some(1.5));
        assert_eq!(parse_f64_field(&v, "b"), Some(2.25));
        assert_eq!(parse_f64_field(&v, "c"), None);
        assert_eq!(parse_f64_field(&v, "d"), None);
        assert_eq!(parse_f64_field(&v, "missing"), None);
    }

    #[tokio::test]
    async fn empty_key_and_unknown_provider_fail_without_network() {
        let r = get_balance("https://api.deepseek.com", "  ").await.unwrap();
        assert!(!r.success);
        assert_eq!(r.error.as_deref(), Some("API key is empty"));

        let r = get_balance("https://relay.example.com", "sk-x")
            .await
            .unwrap();
        assert!(!r.success);
        assert_eq!(r.error.as_deref(), Some("Unknown balance provider"));
    }

    #[test]
    fn auth_errors_are_reported_as_unsuccessful() {
        let r = make_auth_error(reqwest::StatusCode::UNAUTHORIZED);
        assert!(!r.success);
        assert!(r.data.is_some());
        let r = make_error("boom".into());
        assert!(!r.success && r.error.as_deref() == Some("boom"));
    }
}
