//! DeepSeek account balance.

use super::*;

// ── DeepSeek ────────────────────────────────────────────────
// GET https://api.deepseek.com/user/balance
// Response: { balance_infos: [{ currency, total_balance, granted_balance, topped_up_balance }], is_available }

pub(super) struct DeepSeek;

/// Registry entry (picked up by build.rs; see `services::quota`).
pub(super) static VENDOR: Vendor<UsageResult> = Vendor {
    priority: 10,
    sources: &[&DeepSeek],
};

impl QuotaSource for DeepSeek {
    type Output = UsageResult;

    fn id(&self) -> &'static str {
        "deepseek"
    }

    fn matches(&self, base_url: &str) -> bool {
        base_url.contains("api.deepseek.com")
    }

    fn url(&self, _req: &QuotaRequest<'_>) -> String {
        "https://api.deepseek.com/user/balance".to_string()
    }

    fn parse(&self, _req: &QuotaRequest<'_>, body: &serde_json::Value) -> UsageResult {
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
    async fn deepseek_recorded_balance_response() {
        let body = r#"{"is_available": true, "balance_infos": [
            {"currency": "CNY", "total_balance": "110.00", "granted_balance": "10.00", "topped_up_balance": "100.00"},
            {"currency": "USD", "total_balance": "5.5", "granted_balance": "0", "topped_up_balance": "5.5"}
        ]}"#;
        let mut server = serve("200 OK", body, "/user/balance");
        let result = query_json_at(&DeepSeek, &server.url, &req()).await.unwrap();
        assert!(result.success);
        let data = result.data.unwrap();
        assert_eq!(data.len(), 2);
        assert_eq!(data[0].plan_name.as_deref(), Some("CNY"));
        assert_eq!(data[0].remaining, Some(110.0));
        assert_eq!(data[1].unit.as_deref(), Some("USD"));
        assert_eq!(data[1].is_valid, Some(true));
        assert!(server
            .request_lowercase()
            .contains("authorization: bearer sk-test"));
    }

    #[tokio::test]
    async fn deepseek_recorded_unavailable_balance() {
        let body = r#"{"is_available": false, "balance_infos": [{"currency": "CNY", "total_balance": "0.00"}]}"#;
        let server = serve("200 OK", body, "/");
        let result = query_json_at(&DeepSeek, &server.url, &req()).await.unwrap();
        let data = result.data.unwrap();
        assert_eq!(data[0].is_valid, Some(false));
        assert_eq!(
            data[0].invalid_message.as_deref(),
            Some("Insufficient balance")
        );
    }

    #[tokio::test]
    async fn deepseek_recorded_403_is_auth_error() {
        let server = serve("403 Forbidden", "{}", "/");
        let result = query_json_at(&DeepSeek, &server.url, &req()).await.unwrap();
        assert!(!result.success);
        assert_eq!(
            result.error.as_deref(),
            Some("Authentication failed (HTTP 403 Forbidden)")
        );
        assert_eq!(result.data.unwrap()[0].is_valid, Some(false));
    }
}
