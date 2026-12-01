//! Kimi For Coding (`api.kimi.com/coding`).

use super::*;

pub(super) struct Kimi;

/// Registry entry (picked up by build.rs; see `services::quota`).
pub(super) static VENDOR: Vendor<SubscriptionQuota> = Vendor {
    priority: 10,
    sources: &[&Kimi],
};

impl QuotaSource for Kimi {
    type Output = SubscriptionQuota;

    fn id(&self) -> &'static str {
        "kimi"
    }

    fn matches(&self, base_url: &str) -> bool {
        base_url.contains("api.kimi.com/coding")
    }

    fn url(&self, _req: &QuotaRequest<'_>) -> String {
        "https://api.kimi.com/coding/v1/usages".to_string()
    }

    fn parse(&self, _req: &QuotaRequest<'_>, body: &serde_json::Value) -> SubscriptionQuota {
        let mut tiers = Vec::new();

        // 5 小时窗口限额（优先显示）
        if let Some(limits) = body.get("limits").and_then(|v| v.as_array()) {
            for limit_item in limits {
                if let Some(detail) = limit_item.get("detail") {
                    let limit = detail.get("limit").and_then(parse_f64).unwrap_or(1.0);
                    let remaining = detail.get("remaining").and_then(parse_f64).unwrap_or(0.0);
                    let resets_at = detail.get("resetTime").and_then(extract_reset_time);

                    let used = (limit - remaining).max(0.0);
                    let utilization = if limit > 0.0 {
                        (used / limit) * 100.0
                    } else {
                        0.0
                    };
                    tiers.push(QuotaTier {
                        name: "five_hour".to_string(),
                        utilization,
                        resets_at,
                        used_value_usd: None,
                        max_value_usd: None,
                    });
                }
            }
        }

        // 总体用量（周限额）
        if let Some(usage) = body.get("usage") {
            let limit = usage.get("limit").and_then(parse_f64).unwrap_or(1.0);
            let remaining = usage.get("remaining").and_then(parse_f64).unwrap_or(0.0);
            let resets_at = usage.get("resetTime").and_then(extract_reset_time);

            let used = (limit - remaining).max(0.0);
            let utilization = if limit > 0.0 {
                (used / limit) * 100.0
            } else {
                0.0
            };
            tiers.push(QuotaTier {
                name: "weekly_limit".to_string(),
                utilization,
                resets_at,
                used_value_usd: None,
                max_value_usd: None,
            });
        }

        SubscriptionQuota {
            tool: "coding_plan".to_string(),
            credential_status: CredentialStatus::Valid,
            credential_message: None,
            success: true,
            tiers,
            extra_usage: None,
            error: None,
            queried_at: Some(now_millis()),
        }
    }
}

#[cfg(test)]
mod tests {
    //! Recorded-response tests (CCS-605): canned vendor bodies served from a
    //! loopback port through the real request / classify / parse path.

    use super::*;
    use crate::services::quota::query_json_at;
    use crate::services::quota::testing::serve;

    const RECORDED: &str = r#"{
        "user": {"userId": "u-1", "region": "REGION_CN"},
        "usage": {"limit": "100", "used": "30", "remaining": "70", "resetTime": "2026-12-07T00:00:00Z"},
        "limits": [
            {"window": {"duration": 300, "timeUnit": "TIME_UNIT_MINUTE"},
             "detail": {"limit": "100", "used": "10", "remaining": "90", "resetTime": "2026-12-01T05:00:00Z"}}
        ]
    }"#;

    #[tokio::test]
    async fn kimi_recorded_usages_response() {
        let mut server = serve("200 OK", RECORDED, "/coding/v1/usages");
        let req = QuotaRequest {
            api_key: "sk-kimi",
            ..Default::default()
        };
        let quota = query_json_at(&Kimi, &server.url, &req).await.unwrap();
        assert!(quota.success);
        assert_eq!(quota.tiers.len(), 2);
        assert_eq!(quota.tiers[0].name, "five_hour");
        assert!((quota.tiers[0].utilization - 10.0).abs() < 1e-9);
        assert_eq!(
            quota.tiers[0].resets_at.as_deref(),
            Some("2026-12-01T05:00:00Z")
        );
        assert_eq!(quota.tiers[1].name, "weekly_limit");
        assert!((quota.tiers[1].utilization - 30.0).abs() < 1e-9);
        let request = server.request_lowercase();
        assert!(
            request.contains("authorization: bearer sk-kimi"),
            "{request}"
        );
    }

    #[tokio::test]
    async fn kimi_recorded_401_is_expired_credential() {
        let server = serve("401 Unauthorized", r#"{"error":"invalid key"}"#, "/");
        let req = QuotaRequest {
            api_key: "bad",
            ..Default::default()
        };
        let quota = query_json_at(&Kimi, &server.url, &req).await.unwrap();
        assert!(!quota.success);
        assert!(matches!(quota.credential_status, CredentialStatus::Expired));
        assert_eq!(
            quota.error.as_deref(),
            Some("Authentication failed (HTTP 401 Unauthorized)")
        );
    }

    #[test]
    fn kimi_detection_and_endpoint() {
        assert!(Kimi.matches("https://api.kimi.com/coding/v1"));
        assert!(!Kimi.matches("https://api.moonshot.cn/v1"));
        assert_eq!(
            Kimi.url(&QuotaRequest::default()),
            "https://api.kimi.com/coding/v1/usages"
        );
    }
}
