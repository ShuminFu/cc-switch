//! StepFun account balance.

use super::*;

// ── StepFun ─────────────────────────────────────────────────
// GET https://api.stepfun.com/v1/accounts
// Response: { object, type, balance, total_cash_balance, total_voucher_balance }

pub(super) struct StepFun;

/// Registry entry (picked up by build.rs; see `services::quota`).
pub(super) static VENDOR: Vendor<UsageResult> = Vendor {
    priority: 20,
    sources: &[&StepFun],
};

impl QuotaSource for StepFun {
    type Output = UsageResult;

    fn id(&self) -> &'static str {
        "stepfun"
    }

    fn matches(&self, base_url: &str) -> bool {
        base_url.contains("api.stepfun.ai") || base_url.contains("api.stepfun.com")
    }

    fn url(&self, _req: &QuotaRequest<'_>) -> String {
        "https://api.stepfun.com/v1/accounts".to_string()
    }

    fn parse(&self, _req: &QuotaRequest<'_>, body: &serde_json::Value) -> UsageResult {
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
        }
    }
}

#[cfg(test)]
mod tests {
    //! Recorded-response tests (CCS-605).

    use super::*;
    use crate::services::quota::query_json_at;
    use crate::services::quota::testing::serve;

    fn req() -> QuotaRequest<'static> {
        QuotaRequest {
            api_key: "sk-test",
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn stepfun_recorded_accounts_response() {
        let body = r#"{"object": "account", "type": "prepaid", "balance": "42.5",
                       "total_cash_balance": "40", "total_voucher_balance": "2.5"}"#;
        let server = serve("200 OK", body, "/v1/accounts");
        let result = query_json_at(&StepFun, &server.url, &req()).await.unwrap();
        assert!(result.success);
        let data = result.data.unwrap();
        assert_eq!(data[0].plan_name.as_deref(), Some("StepFun"));
        assert_eq!(data[0].remaining, Some(42.5));
        assert_eq!(data[0].unit.as_deref(), Some("CNY"));
    }

    #[tokio::test]
    async fn stepfun_recorded_non_json_body() {
        let server = serve("200 OK", "<html>maintenance</html>", "/");
        let result = query_json_at(&StepFun, &server.url, &req()).await.unwrap();
        assert!(!result.success);
        assert!(result
            .error
            .unwrap()
            .starts_with("Failed to parse response"));
    }
}
