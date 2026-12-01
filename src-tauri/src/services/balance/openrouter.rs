//! OpenRouter credits.

use super::*;

// ── OpenRouter ──────────────────────────────────────────────
// GET https://openrouter.ai/api/v1/credits
// Response: { data: { total_credits, total_usage } }

pub(super) struct OpenRouter;

/// Registry entry (picked up by build.rs; see `services::quota`).
pub(super) static VENDOR: Vendor<UsageResult> = Vendor {
    priority: 40,
    sources: &[&OpenRouter],
};

impl QuotaSource for OpenRouter {
    type Output = UsageResult;

    fn id(&self) -> &'static str {
        "openrouter"
    }

    fn matches(&self, base_url: &str) -> bool {
        base_url.contains("openrouter.ai")
    }

    fn url(&self, _req: &QuotaRequest<'_>) -> String {
        "https://openrouter.ai/api/v1/credits".to_string()
    }

    fn parse(&self, _req: &QuotaRequest<'_>, body: &serde_json::Value) -> UsageResult {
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
                    Some("No credits remaining".to_string())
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
    async fn openrouter_recorded_credits_response() {
        let server = serve(
            "200 OK",
            r#"{"data": {"total_credits": 25.0, "total_usage": 7.5}}"#,
            "/api/v1/credits",
        );
        let result = query_json_at(&OpenRouter, &server.url, &req())
            .await
            .unwrap();
        let data = result.data.unwrap();
        assert_eq!(data[0].remaining, Some(17.5));
        assert_eq!(data[0].total, Some(25.0));
        assert_eq!(data[0].used, Some(7.5));
        assert_eq!(data[0].is_valid, Some(true));
    }

    #[tokio::test]
    async fn openrouter_recorded_exhausted_credits() {
        let server = serve(
            "200 OK",
            r#"{"data": {"total_credits": 10, "total_usage": 10}}"#,
            "/",
        );
        let result = query_json_at(&OpenRouter, &server.url, &req())
            .await
            .unwrap();
        let data = result.data.unwrap();
        assert_eq!(data[0].is_valid, Some(false));
        assert_eq!(
            data[0].invalid_message.as_deref(),
            Some("No credits remaining")
        );
    }

    #[tokio::test]
    async fn openrouter_recorded_server_error_keeps_status() {
        let server = serve("502 Bad Gateway", "upstream down", "/");
        let result = query_json_at(&OpenRouter, &server.url, &req())
            .await
            .unwrap();
        assert_eq!(
            result.error.as_deref(),
            Some("API error (HTTP 502 Bad Gateway): upstream down")
        );
    }
}
