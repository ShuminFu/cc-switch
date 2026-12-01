//! MiniMax coding plan (`api.minimaxi.com` CN / `api.minimax.io` global).

use super::*;

pub(super) struct MiniMax {
    is_cn: bool,
}

pub(super) static MINIMAX_CN: MiniMax = MiniMax { is_cn: true };
pub(super) static MINIMAX_EN: MiniMax = MiniMax { is_cn: false };

/// Registry entry (picked up by build.rs; see `services::quota`).
pub(super) static VENDOR: Vendor<SubscriptionQuota> = Vendor {
    priority: 30,
    sources: &[&MINIMAX_CN, &MINIMAX_EN],
};

impl QuotaSource for MiniMax {
    type Output = SubscriptionQuota;

    fn id(&self) -> &'static str {
        if self.is_cn {
            "minimax_cn"
        } else {
            "minimax_en"
        }
    }

    fn matches(&self, base_url: &str) -> bool {
        base_url.contains(if self.is_cn {
            "api.minimaxi.com"
        } else {
            "api.minimax.io"
        })
    }

    fn url(&self, _req: &QuotaRequest<'_>) -> String {
        let api_domain = if self.is_cn {
            "api.minimaxi.com"
        } else {
            "api.minimax.io"
        };
        format!("https://{api_domain}/v1/api/openplatform/coding_plan/remains")
    }

    fn headers(&self, rb: RequestBuilder, req: &QuotaRequest<'_>) -> RequestBuilder {
        rb.header("Authorization", format!("Bearer {}", req.api_key))
            .header("Content-Type", "application/json")
    }

    fn parse(&self, _req: &QuotaRequest<'_>, body: &serde_json::Value) -> SubscriptionQuota {
        // 检查业务级别错误
        if let Some(base_resp) = body.get("base_resp") {
            let status_code = base_resp
                .get("status_code")
                .and_then(|v| v.as_i64())
                .unwrap_or(-1);
            if status_code != 0 {
                let msg = base_resp
                    .get("status_msg")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown error");
                return make_error(format!("API error (code {status_code}): {msg}"));
            }
        }

        // 提取纯函数便于无 mock 单元测试;新接口直接给"剩余百分比",反转为已用百分比
        let tiers = parse_minimax_tiers(body);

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

/// 从 `/coding_plan/remains` 响应中解析 MiniMax 编程套餐的额度 tier。
///
/// 新接口语义:`current_*_remaining_percent` 是"剩余百分比"(0-100),
/// `model_remains` 数组里有 `general`(编程套餐)和 `video` 等其他模型,
/// 这里只取 `general`,跳过 video。
///
/// 5h 桶始终存在;周桶并非所有套餐都有,靠 `current_weekly_status == 1`
/// 判定激活(无周限额套餐该字段为 3,`remaining_percent` 恒为 100,不应展示)。
pub(super) fn parse_minimax_tiers(body: &serde_json::Value) -> Vec<QuotaTier> {
    let mut tiers = Vec::new();

    let Some(model_remains) = body.get("model_remains").and_then(|v| v.as_array()) else {
        return tiers;
    };

    // 只取 model_name == "general" 的条目,跳过 video 等非编程模型
    let Some(item) = model_remains.iter().find(|item| {
        item.get("model_name")
            .and_then(|v| v.as_str())
            .map(|s| s == "general")
            .unwrap_or(false)
    }) else {
        return tiers;
    };

    // 5h 桶:剩余百分比 → 已用百分比
    if let Some(remain_pct) = item
        .get("current_interval_remaining_percent")
        .and_then(|v| v.as_f64())
    {
        let resets_at = item
            .get("end_time")
            .and_then(|v| v.as_i64())
            .and_then(millis_to_iso8601);
        tiers.push(QuotaTier {
            name: TIER_FIVE_HOUR.to_string(),
            utilization: 100.0 - remain_pct,
            resets_at,
            used_value_usd: None,
            max_value_usd: None,
        });
    }

    // 周桶:仅当 status=1 时激活;status=3 等表示该套餐无周限额,跳过
    if item.get("current_weekly_status").and_then(|v| v.as_i64()) == Some(1) {
        if let Some(remain_pct) = item
            .get("current_weekly_remaining_percent")
            .and_then(|v| v.as_f64())
        {
            let resets_at = item
                .get("weekly_end_time")
                .and_then(|v| v.as_i64())
                .and_then(millis_to_iso8601);
            tiers.push(QuotaTier {
                name: TIER_WEEKLY_LIMIT.to_string(),
                utilization: 100.0 - remain_pct,
                resets_at,
                used_value_usd: None,
                max_value_usd: None,
            });
        }
    }

    tiers
}

#[cfg(test)]
mod tests {
    //! Recorded-response tests (CCS-605): canned vendor bodies served from a
    //! loopback port through the real request / classify / parse path.

    use super::*;
    use crate::services::quota::query_json_at;
    use crate::services::quota::testing::serve;

    const RECORDED: &str = r#"{
        "model_remains": [
            {"model_name": "video", "current_interval_remaining_percent": 100},
            {"model_name": "general",
             "current_interval_remaining_percent": 75, "end_time": 1764565200000,
             "current_weekly_status": 1, "current_weekly_remaining_percent": 90,
             "weekly_end_time": 1765000000000}
        ],
        "base_resp": {"status_code": 0, "status_msg": "success"}
    }"#;

    #[tokio::test]
    async fn minimax_recorded_remains_response() {
        let mut server = serve(
            "200 OK",
            RECORDED,
            "/v1/api/openplatform/coding_plan/remains",
        );
        let req = QuotaRequest {
            api_key: "mm-key",
            ..Default::default()
        };
        let quota = query_json_at(&MINIMAX_CN, &server.url, &req).await.unwrap();
        assert!(quota.success);
        assert_eq!(quota.tiers.len(), 2);
        assert_eq!(quota.tiers[0].name, TIER_FIVE_HOUR);
        assert_eq!(quota.tiers[0].utilization, 25.0);
        assert!(quota.tiers[0].resets_at.is_some());
        assert_eq!(quota.tiers[1].name, TIER_WEEKLY_LIMIT);
        assert_eq!(quota.tiers[1].utilization, 10.0);
        let request = server.request_lowercase();
        assert!(
            request.contains("authorization: bearer mm-key"),
            "{request}"
        );
    }

    #[tokio::test]
    async fn minimax_recorded_business_error() {
        let server = serve(
            "200 OK",
            r#"{"base_resp": {"status_code": 1004, "status_msg": "login fail"}}"#,
            "/",
        );
        let req = QuotaRequest {
            api_key: "mm-key",
            ..Default::default()
        };
        let quota = query_json_at(&MINIMAX_EN, &server.url, &req).await.unwrap();
        assert!(!quota.success);
        assert_eq!(
            quota.error.as_deref(),
            Some("API error (code 1004): login fail")
        );
    }

    #[test]
    fn minimax_regions() {
        let req = QuotaRequest::default();
        assert!(MINIMAX_CN.matches("https://api.minimaxi.com/anthropic"));
        assert!(MINIMAX_EN.matches("https://api.minimax.io/anthropic"));
        assert!(!MINIMAX_CN.matches("https://api.minimax.io/anthropic"));
        assert_eq!(
            MINIMAX_CN.url(&req),
            "https://api.minimaxi.com/v1/api/openplatform/coding_plan/remains"
        );
        assert_eq!(
            MINIMAX_EN.url(&req),
            "https://api.minimax.io/v1/api/openplatform/coding_plan/remains"
        );
    }
}
