//! Zhipu GLM coding plan: personal (`open.bigmodel.cn` / `api.z.ai`) and
//! team plan (explicit `zhipu_team`).

use super::*;
#[cfg(test)]
use crate::services::quota::query_json_at;

/// 智谱 TOKENS_LIMIT 条目按 `unit` 字段的显式窗口分类。
pub(super) enum ZhipuWindow {
    FiveHour,
    Weekly,
}

/// 按 `unit` 字段判定 TOKENS_LIMIT 条目所属窗口。
///
/// 实测形态（bigmodel.cn 与 z.ai 共用同一后端，字段一致）：
/// - `unit: 3, number: 5` → 5 小时滚动窗口（老/新套餐均有）
/// - `unit: 6, number: 7` 与 `unit: 6, number: 1` → 每周窗口（两种取值都被
///   实测过，故只锚定 `unit`、不绑 `number`）
///
/// `unit` 缺失或值不认识时返回 None，由调用方走重置时间启发式兜底。
pub(super) fn classify_zhipu_window(item: &serde_json::Value) -> Option<ZhipuWindow> {
    match item.get("unit").and_then(|v| v.as_i64()) {
        Some(3) => Some(ZhipuWindow::FiveHour),
        Some(6) => Some(ZhipuWindow::Weekly),
        _ => None,
    }
}

/// 把智谱 `data` 里的 `limits[]` 解析成 tier 列表。
///
/// 分类优先级：
/// 1. 显式字段：`unit` 标识窗口类型（见 [`classify_zhipu_window`]）。不能按
///    `nextResetTime` 排序代替——周期末尾每周窗口会比 5 小时窗口更早重置
///    （issue #3036），时间排序在该场景必然把两桶标反。
/// 2. 兜底启发式（`unit` 缺失或不识别）：无 `nextResetTime` 的条目优先归
///    five_hour（5 小时桶在 0% 等状态下可能没有 reset），其余按 reset 升序
///    依次填入仍空缺的槽位。
///
/// 老套餐（2026-02-12 前订阅）只回 1 条
/// `TOKENS_LIMIT`，自然降级为仅展示 `five_hour`；新套餐回 2 条。
pub(super) fn parse_zhipu_token_tiers(data: &serde_json::Value) -> Vec<QuotaTier> {
    type Entry = (Option<i64>, f64, Option<String>);
    let mut five_hour: Option<Entry> = None;
    let mut weekly: Option<Entry> = None;
    let mut unclassified: Vec<Entry> = Vec::new();

    if let Some(limits) = data.get("limits").and_then(|v| v.as_array()) {
        for limit_item in limits {
            let limit_type = limit_item
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            // 大小写不敏感比较：上游若把 "TOKENS_LIMIT" 改成小写或驼峰，依然能识别
            if !limit_type.eq_ignore_ascii_case("TOKENS_LIMIT") {
                continue;
            }
            let percentage = limit_item
                .get("percentage")
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0);
            let reset_ms = limit_item.get("nextResetTime").and_then(|v| v.as_i64());
            let reset_iso = reset_ms.and_then(millis_to_iso8601);
            let entry = (reset_ms, percentage, reset_iso);
            match classify_zhipu_window(limit_item) {
                Some(ZhipuWindow::FiveHour) if five_hour.is_none() => five_hour = Some(entry),
                Some(ZhipuWindow::Weekly) if weekly.is_none() => weekly = Some(entry),
                _ => unclassified.push(entry),
            }
        }
    }

    unclassified.sort_by_key(|(reset, _, _)| (reset.is_some(), reset.unwrap_or(i64::MIN)));
    for entry in unclassified {
        if five_hour.is_none() {
            five_hour = Some(entry);
        } else if weekly.is_none() {
            weekly = Some(entry);
        }
        // 智谱当前最多两条 TOKENS_LIMIT，多余的忽略
    }

    let mut tiers = Vec::new();
    for (name, slot) in [(TIER_FIVE_HOUR, five_hour), (TIER_WEEKLY_LIMIT, weekly)] {
        if let Some((_, percentage, resets_at)) = slot {
            tiers.push(QuotaTier {
                name: name.to_string(),
                utilization: percentage,
                resets_at,
                used_value_usd: None,
                max_value_usd: None,
            });
        }
    }
    tiers
}

/// Resolve the Zhipu quota endpoint from the user's configured `base_url`.
///
/// Zhipu ships as two distinct presets (Zhipu GLM = `open.bigmodel.cn`,
/// Zhipu GLM en = `api.z.ai`) that share the same quota path and JSON shape.
/// The quota endpoint lives on the same host as the user's coding endpoint,
/// so we route by `base_url` and let the caller's existing reachability
/// (they're already using this host to run coding) determine success — no
/// cross-host fallback, no auth-error heuristics.
pub(super) fn zhipu_quota_base(base_url: &str) -> &'static str {
    if base_url.to_lowercase().contains("bigmodel.cn") {
        "https://open.bigmodel.cn"
    } else {
        "https://api.z.ai"
    }
}

fn zhipu_headers(rb: RequestBuilder, api_key: &str) -> RequestBuilder {
    rb.header("Authorization", api_key) // 注意：智谱不加 Bearer 前缀
        .header("Content-Type", "application/json")
        .header("Accept-Language", "en-US,en")
}

/// Personal plan on either Zhipu host.
pub(super) struct Zhipu;

impl QuotaSource for Zhipu {
    type Output = SubscriptionQuota;

    fn id(&self) -> &'static str {
        "zhipu"
    }

    fn matches(&self, base_url: &str) -> bool {
        base_url.contains("open.bigmodel.cn")
            || base_url.contains("bigmodel.cn")
            || base_url.contains("api.z.ai")
    }

    fn url(&self, req: &QuotaRequest<'_>) -> String {
        format!(
            "{}/api/monitor/usage/quota/limit",
            zhipu_quota_base(req.base_url)
        )
    }

    fn headers(&self, rb: RequestBuilder, req: &QuotaRequest<'_>) -> RequestBuilder {
        zhipu_headers(rb, req.api_key)
    }

    fn parse(&self, _req: &QuotaRequest<'_>, body: &serde_json::Value) -> SubscriptionQuota {
        zhipu_quota_from_body(body)
    }
}

/// 解析智谱额度响应体（个人版与团队版共用同一 shape）。
/// 仅在 HTTP 成功、body 已完整读取并解析为 JSON 后调用——本函数不做任何网络 IO，
/// 故无瞬时失败通道，确定性失败直接落进 `Ok(success:false)`。
pub(super) fn zhipu_quota_from_body(body: &serde_json::Value) -> SubscriptionQuota {
    // 检查业务级别错误
    if body.get("success").and_then(|v| v.as_bool()) == Some(false) {
        let msg = body
            .get("msg")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown error");
        return make_error(format!("API error: {msg}"));
    }

    let data = match body.get("data") {
        Some(d) => d,
        None => return make_error("Missing 'data' field in response".to_string()),
    };

    let tiers = parse_zhipu_token_tiers(data);

    // 套餐等级存入 credential_message
    let level = data
        .get("level")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    SubscriptionQuota {
        tool: "coding_plan".to_string(),
        credential_status: CredentialStatus::Valid,
        credential_message: level,
        success: true,
        tiers,
        extra_usage: None,
        error: None,
        queried_at: Some(now_millis()),
    }
}

// ── 智谱团队套餐（Team Plan）──────────────────────────────────
//
// 与个人版的差异仅在请求构造（参考 token-monitor/src/shared/zaiTeamLimits.js）：
// - 固定走国内站 open.bigmodel.cn（团队版仅存在于国内站，z.ai 国际站无 team 档）
// - 同一 quota 路径加 `?type=2`
// - 额外请求头 bigmodel-organization / bigmodel-project（两者 + api_key 缺一不可）
// 响应 shape 与个人版完全一致 → 复用 zhipu_quota_from_body / parse_zhipu_token_tiers。
const ZHIPU_TEAM_QUOTA_URL: &str = "https://open.bigmodel.cn/api/monitor/usage/quota/limit";

/// Team plan: same host and path as the personal plan, `?type=2` plus the
/// organization / project headers. Only selected explicitly (`zhipu_team`),
/// because its base URL is identical to the personal plan's.
pub(super) struct ZhipuTeam;

/// Registry entry (picked up by build.rs; see `services::quota`).
pub(super) static VENDOR: Vendor<SubscriptionQuota> = Vendor {
    priority: 20,
    sources: &[&Zhipu, &ZhipuTeam],
};

impl ZhipuTeam {
    fn organization<'a>(req: &QuotaRequest<'a>) -> &'a str {
        req.team_organization_id.unwrap_or("").trim()
    }

    fn project<'a>(req: &QuotaRequest<'a>) -> &'a str {
        req.team_project_id.unwrap_or("").trim()
    }
}

impl QuotaSource for ZhipuTeam {
    type Output = SubscriptionQuota;

    fn id(&self) -> &'static str {
        "zhipu_team"
    }

    fn matches(&self, _base_url: &str) -> bool {
        false
    }

    fn explicit_only(&self) -> bool {
        true
    }

    fn missing_credentials(&self, req: &QuotaRequest<'_>) -> Option<&'static str> {
        (req.api_key.trim().is_empty()
            || Self::organization(req).is_empty()
            || Self::project(req).is_empty())
        .then_some("Zhipu team plan needs the API key + organization ID + project ID")
    }

    fn url(&self, _req: &QuotaRequest<'_>) -> String {
        format!("{ZHIPU_TEAM_QUOTA_URL}?type=2")
    }

    fn headers(&self, rb: RequestBuilder, req: &QuotaRequest<'_>) -> RequestBuilder {
        // 与个人版一致：智谱不加 Bearer 前缀
        zhipu_headers(
            rb.header("bigmodel-organization", Self::organization(req))
                .header("bigmodel-project", Self::project(req)),
            req.api_key,
        )
    }

    fn parse(&self, _req: &QuotaRequest<'_>, body: &serde_json::Value) -> SubscriptionQuota {
        zhipu_quota_from_body(body)
    }
}

/// 团队版额度查询。`quota_url_base` 为不含 query 的 quota 端点；团队版与个人版同路径，
/// 靠 `?type=2` 区分（在此拼上）。拆出 url 参数便于用本地 server 测试请求形状。
#[cfg(test)]
pub(super) async fn query_zhipu_team_at(
    quota_url_base: &str,
    api_key: &str,
    organization_id: &str,
    project_id: &str,
) -> Result<SubscriptionQuota, String> {
    let req = QuotaRequest {
        api_key,
        team_organization_id: Some(organization_id),
        team_project_id: Some(project_id),
        ..Default::default()
    };
    query_json_at(&ZhipuTeam, &format!("{quota_url_base}?type=2"), &req).await
}

#[cfg(test)]
mod tests {
    //! Recorded-response tests (CCS-605): canned vendor bodies served from a
    //! loopback port through the real request / classify / parse path.

    use super::*;
    use crate::services::quota::query_json_at;
    use crate::services::quota::testing::serve;

    const RECORDED: &str = r#"{
        "code": 200, "msg": "Operation successful", "success": true,
        "data": {
            "level": "pro",
            "limits": [
                {"type": "TIME_LIMIT", "unit": 5, "number": 1, "usage": 1000, "currentValue": 12, "percentage": 1},
                {"type": "TOKENS_LIMIT", "unit": 3, "number": 5, "percentage": 42, "nextResetTime": 1764565200000},
                {"type": "TOKENS_LIMIT", "unit": 6, "number": 7, "percentage": 8, "nextResetTime": 1765000000000}
            ]
        }
    }"#;

    #[tokio::test]
    async fn zhipu_recorded_quota_response() {
        let mut server = serve("200 OK", RECORDED, "/api/monitor/usage/quota/limit");
        let req = QuotaRequest {
            base_url: "https://open.bigmodel.cn/api/anthropic",
            api_key: "zhipu-key",
            ..Default::default()
        };
        let quota = query_json_at(&Zhipu, &server.url, &req).await.unwrap();
        assert!(quota.success);
        assert_eq!(quota.credential_message.as_deref(), Some("pro"));
        assert_eq!(quota.tiers.len(), 2);
        assert_eq!(quota.tiers[0].name, TIER_FIVE_HOUR);
        assert_eq!(quota.tiers[0].utilization, 42.0);
        assert_eq!(quota.tiers[1].name, TIER_WEEKLY_LIMIT);
        assert_eq!(quota.tiers[1].utilization, 8.0);
        let request = server.request_lowercase();
        // 智谱不加 Bearer 前缀
        assert!(request.contains("authorization: zhipu-key"), "{request}");
        assert!(request.contains("accept-language: en-us,en"), "{request}");
    }

    #[tokio::test]
    async fn zhipu_recorded_business_error() {
        let server = serve(
            "200 OK",
            r#"{"code": 1001, "msg": "Token expired", "success": false}"#,
            "/",
        );
        let req = QuotaRequest {
            api_key: "zhipu-key",
            ..Default::default()
        };
        let quota = query_json_at(&Zhipu, &server.url, &req).await.unwrap();
        assert!(!quota.success);
        assert_eq!(quota.error.as_deref(), Some("API error: Token expired"));
    }

    #[test]
    fn zhipu_endpoints_follow_base_url() {
        let cn = QuotaRequest {
            base_url: "https://open.bigmodel.cn/api/anthropic",
            ..Default::default()
        };
        let en = QuotaRequest {
            base_url: "https://api.z.ai/api/anthropic",
            ..Default::default()
        };
        assert_eq!(
            Zhipu.url(&cn),
            "https://open.bigmodel.cn/api/monitor/usage/quota/limit"
        );
        assert_eq!(
            Zhipu.url(&en),
            "https://api.z.ai/api/monitor/usage/quota/limit"
        );
        assert!(Zhipu.matches("https://api.z.ai/api/anthropic"));
        assert!(!ZhipuTeam.matches("https://open.bigmodel.cn/api/anthropic"));
        assert!(ZhipuTeam.explicit_only());
    }
}
