//! SiliconFlow account balance (`.cn` CNY / `.com` USD).

use super::*;

// ── SiliconFlow ─────────────────────────────────────────────
// GET https://api.siliconflow.cn/v1/user/info (or .com for EN)
// Response: { code, data: { balance, chargeBalance, totalBalance, status } }

pub(super) struct SiliconFlow {
    is_cn: bool,
}

pub(super) static SILICONFLOW_CN: SiliconFlow = SiliconFlow { is_cn: true };
pub(super) static SILICONFLOW_EN: SiliconFlow = SiliconFlow { is_cn: false };

/// Registry entry (picked up by build.rs; see `services::quota`).
pub(super) static VENDOR: Vendor<UsageResult> = Vendor {
    priority: 30,
    sources: &[&SILICONFLOW_CN, &SILICONFLOW_EN],
};

impl QuotaSource for SiliconFlow {
    type Output = UsageResult;

    fn id(&self) -> &'static str {
        if self.is_cn {
            "siliconflow"
        } else {
            "siliconflow_en"
        }
    }

    fn matches(&self, base_url: &str) -> bool {
        base_url.contains(if self.is_cn {
            "api.siliconflow.cn"
        } else {
            "api.siliconflow.com"
        })
    }

    fn url(&self, _req: &QuotaRequest<'_>) -> String {
        let domain = if self.is_cn {
            "api.siliconflow.cn"
        } else {
            "api.siliconflow.com"
        };
        format!("https://{domain}/v1/user/info")
    }

    fn parse(&self, _req: &QuotaRequest<'_>, body: &serde_json::Value) -> UsageResult {
        let data = match body.get("data") {
            Some(d) => d,
            None => return make_error("Missing 'data' field in response".to_string()),
        };

        let total_balance = parse_f64_field(data, "totalBalance").unwrap_or(0.0);

        let unit = if self.is_cn { "CNY" } else { "USD" };
        let plan_name = if self.is_cn {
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

    const RECORDED: &str = r#"{"code": 20000, "message": "OK", "status": true,
        "data": {"id": "u1", "name": "n", "balance": "0.88", "chargeBalance": "88.00",
                 "totalBalance": "88.88", "status": "normal"}}"#;

    #[tokio::test]
    async fn siliconflow_recorded_user_info_cn_and_en() {
        let server = serve("200 OK", RECORDED, "/v1/user/info");
        let cn = query_json_at(&SILICONFLOW_CN, &server.url, &req())
            .await
            .unwrap();
        let data = cn.data.unwrap();
        assert_eq!(data[0].remaining, Some(88.88));
        assert_eq!(data[0].unit.as_deref(), Some("CNY"));
        assert_eq!(data[0].plan_name.as_deref(), Some("SiliconFlow"));

        let server = serve("200 OK", RECORDED, "/v1/user/info");
        let en = query_json_at(&SILICONFLOW_EN, &server.url, &req())
            .await
            .unwrap();
        let data = en.data.unwrap();
        assert_eq!(data[0].unit.as_deref(), Some("USD"));
        assert_eq!(data[0].plan_name.as_deref(), Some("SiliconFlow (EN)"));
    }

    #[tokio::test]
    async fn siliconflow_recorded_missing_data() {
        let server = serve("200 OK", r#"{"code": 50000, "message": "err"}"#, "/");
        let result = query_json_at(&SILICONFLOW_CN, &server.url, &req())
            .await
            .unwrap();
        assert!(!result.success);
        assert_eq!(
            result.error.as_deref(),
            Some("Missing 'data' field in response")
        );
    }
}
