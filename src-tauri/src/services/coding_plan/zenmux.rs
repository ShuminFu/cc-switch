//! ZenMux subscription quota (the configured base URL is the quota endpoint).

use super::*;

pub(super) struct ZenMux;

/// Registry entry (picked up by build.rs; see `services::quota`).
pub(super) static VENDOR: Vendor<SubscriptionQuota> = Vendor {
    priority: 40,
    sources: &[&ZenMux],
};

impl QuotaSource for ZenMux {
    type Output = SubscriptionQuota;

    fn id(&self) -> &'static str {
        "zenmux"
    }

    fn matches(&self, base_url: &str) -> bool {
        base_url.contains("zenmux")
    }

    fn url(&self, req: &QuotaRequest<'_>) -> String {
        req.base_url.to_string()
    }

    fn parse(&self, _req: &QuotaRequest<'_>, body: &serde_json::Value) -> SubscriptionQuota {
        // 检查业务级别错误
        if body.get("success").and_then(|v| v.as_bool()) != Some(true) {
            let msg = body
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown error");
            return make_error(format!("API error: {msg}"));
        }

        let data = match body.get("data") {
            Some(d) => d,
            None => return make_error("Missing 'data' field in response".to_string()),
        };

        let mut tiers = Vec::new();

        // 5 小时窗口限额
        if let Some(q5h) = data.get("quota_5_hour") {
            let usage_pct = q5h
                .get("usage_percentage")
                .and_then(parse_f64)
                .unwrap_or(0.0);
            let resets_at = q5h
                .get("resets_at")
                .and_then(|v| v.as_str())
                .map(String::from);
            let used_usd = q5h.get("used_value_usd").and_then(parse_f64);
            let max_usd = q5h.get("max_value_usd").and_then(parse_f64);
            tiers.push(QuotaTier {
                name: "five_hour".to_string(),
                utilization: usage_pct * 100.0,
                resets_at,
                used_value_usd: used_usd,
                max_value_usd: max_usd,
            });
        }

        // 7 天窗口限额
        if let Some(q7d) = data.get("quota_7_day") {
            let usage_pct = q7d
                .get("usage_percentage")
                .and_then(parse_f64)
                .unwrap_or(0.0);
            let resets_at = q7d
                .get("resets_at")
                .and_then(|v| v.as_str())
                .map(String::from);
            let used_usd = q7d.get("used_value_usd").and_then(parse_f64);
            let max_usd = q7d.get("max_value_usd").and_then(parse_f64);
            tiers.push(QuotaTier {
                name: "weekly_limit".to_string(),
                utilization: usage_pct * 100.0,
                resets_at,
                used_value_usd: used_usd,
                max_value_usd: max_usd,
            });
        }

        // 套餐等级和账户状态存入 credential_message
        let plan_tier = data
            .get("plan")
            .and_then(|p| p.get("tier"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let account_status = data
            .get("account_status")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let plan_info = if !plan_tier.is_empty() {
            format!("{plan_tier} ({account_status})")
        } else {
            String::new()
        };

        SubscriptionQuota {
            tool: "coding_plan".to_string(),
            credential_status: CredentialStatus::Valid,
            credential_message: if plan_info.is_empty() {
                None
            } else {
                Some(plan_info)
            },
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
        "success": true,
        "data": {
            "plan": {"tier": "pro"},
            "account_status": "active",
            "quota_5_hour": {"usage_percentage": 0.25, "resets_at": "2026-12-01T05:00:00Z",
                             "used_value_usd": 1.5, "max_value_usd": 6.0},
            "quota_7_day": {"usage_percentage": "0.1", "resets_at": "2026-12-07T00:00:00Z",
                            "used_value_usd": 4.0, "max_value_usd": 40.0}
        }
    }"#;

    #[tokio::test]
    async fn zenmux_recorded_quota_response() {
        let mut server = serve("200 OK", RECORDED, "/api/v1/subscription/quota");
        let url = server.url.clone();
        let req = QuotaRequest {
            base_url: &url,
            api_key: "zm-key",
            ..Default::default()
        };
        let quota = query_json_at(&ZenMux, &ZenMux.url(&req), &req)
            .await
            .unwrap();
        assert!(quota.success);
        assert_eq!(quota.credential_message.as_deref(), Some("pro (active)"));
        assert_eq!(quota.tiers.len(), 2);
        assert_eq!(quota.tiers[0].name, "five_hour");
        assert_eq!(quota.tiers[0].utilization, 25.0);
        assert_eq!(quota.tiers[0].used_value_usd, Some(1.5));
        assert_eq!(quota.tiers[0].max_value_usd, Some(6.0));
        assert_eq!(quota.tiers[1].name, "weekly_limit");
        assert_eq!(quota.tiers[1].utilization, 10.0);
        let request = server.request_lowercase();
        assert!(
            request.contains("authorization: bearer zm-key"),
            "{request}"
        );
    }

    #[tokio::test]
    async fn zenmux_recorded_business_error() {
        let server = serve("200 OK", r#"{"success": false, "message": "no plan"}"#, "/");
        let req = QuotaRequest {
            api_key: "zm-key",
            ..Default::default()
        };
        let quota = query_json_at(&ZenMux, &server.url, &req).await.unwrap();
        assert!(!quota.success);
        assert_eq!(quota.error.as_deref(), Some("API error: no plan"));
    }
}
