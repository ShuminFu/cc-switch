//! Novita AI account balance.

use super::*;

// ── Novita AI ───────────────────────────────────────────────
// GET https://api.novita.ai/v3/user/balance
// Response: { availableBalance, cashBalance, creditLimit, outstandingInvoices }
// 金额单位：0.0001 USD

pub(super) struct Novita;

/// Registry entry (picked up by build.rs; see `services::quota`).
pub(super) static VENDOR: Vendor<UsageResult> = Vendor {
    priority: 50,
    sources: &[&Novita],
};

impl QuotaSource for Novita {
    type Output = UsageResult;

    fn id(&self) -> &'static str {
        "novita"
    }

    fn matches(&self, base_url: &str) -> bool {
        base_url.contains("api.novita.ai")
    }

    fn url(&self, _req: &QuotaRequest<'_>) -> String {
        "https://api.novita.ai/v3/user/balance".to_string()
    }

    fn parse(&self, _req: &QuotaRequest<'_>, body: &serde_json::Value) -> UsageResult {
        // Novita 金额单位为 0.0001 USD，需除以 10000 转为 USD
        let available = parse_f64_field(body, "availableBalance").unwrap_or(0.0) / 10000.0;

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
    async fn novita_recorded_balance_response() {
        let server = serve(
            "200 OK",
            r#"{"availableBalance": "123400", "cashBalance": "123400", "creditLimit": "0", "outstandingInvoices": 0}"#,
            "/v3/user/balance",
        );
        let result = query_json_at(&Novita, &server.url, &req()).await.unwrap();
        let data = result.data.unwrap();
        // 金额单位 0.0001 USD
        assert_eq!(data[0].remaining, Some(12.34));
        assert_eq!(data[0].unit.as_deref(), Some("USD"));
        assert_eq!(data[0].is_valid, Some(true));
    }
}
