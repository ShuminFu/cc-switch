//! 供应商余额查询服务
//!
//! 支持 DeepSeek、StepFun、SiliconFlow、OpenRouter、Novita AI 的账户余额查询。
//! 返回 UsageResult 格式，与现有用量系统无缝对接。
//!
//! FEAT-15：每家供应商不再手写请求与解析，而是一份声明式适配器
//! （`balance_adapters.json`：命中的域名、请求 URL、字段路径映射、单位与有效性规则），
//! 由同一个请求函数与同一个解析器执行。适配器是纯数据，可以随远端预设源下发。
//!
//! 错误通道语义（与 coding_plan / subscription 两个服务保持一致）：
//! - `Err(String)` = 瞬时传输失败（网络不可达/超时/读体中断）。前端 invoke reject，
//!   react-query 触发 retry 并保留上一次成功的 data（天然 keep-last-good）。
//! - `Ok(success:false)` = 确定性失败（空 key/未知供应商/鉴权/非 2xx/响应体非法 JSON），
//!   立即透出错误文案。判定按 reqwest 错误种类在折叠点完成，不依赖错误文案匹配。

use crate::provider::{UsageData, UsageResult};
use serde::Deserialize;
use serde_json::Value;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

// ── 声明式适配器 ────────────────────────────────────────────

/// 数值字段：`path` 相对当前条目（以 `$.` 开头则相对响应根），缺失时取 `default`
#[derive(Debug, Clone, Deserialize)]
struct NumberField {
    path: String,
    #[serde(default)]
    default: Option<f64>,
}

/// 文本字段：固定值，或按路径取值（缺失时取 `default`）
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum TextField {
    Value {
        value: String,
    },
    Path {
        path: String,
        default: Option<String>,
    },
}

/// 有效性：按布尔路径（缺失时取 `default`），或“剩余额度 > 0”；未配置时总是有效
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum ValidRule {
    Path {
        path: String,
        #[serde(default = "yes")]
        default: bool,
    },
    PositiveRemaining {
        #[serde(rename = "positiveRemaining")]
        positive_remaining: bool,
    },
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BalanceAdapter {
    id: String,
    /// 供应商 base URL（小写）包含其一即命中，按文件顺序匹配
    hosts: Vec<String>,
    url: String,
    /// 数组路径：每个元素生成一条额度记录；未设置时响应（或 `base`）本身是一条
    #[serde(default)]
    items: Option<String>,
    /// 字段所在的对象路径（如 `data`）；缺失时回退到响应根，`baseRequired` 时报错
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    base_required: bool,
    #[serde(default)]
    remaining: Option<NumberField>,
    #[serde(default)]
    total: Option<NumberField>,
    #[serde(default)]
    used: Option<NumberField>,
    /// 数值字段统一除以该值（如 Novita 的 0.0001 USD 单位用 10000）
    #[serde(default)]
    divide_by: Option<f64>,
    #[serde(default)]
    plan_name: Option<TextField>,
    #[serde(default)]
    unit: Option<TextField>,
    #[serde(default)]
    valid: Option<ValidRule>,
    #[serde(default)]
    invalid_message: Option<String>,
}

fn adapters() -> &'static [BalanceAdapter] {
    static ADAPTERS: OnceLock<Vec<BalanceAdapter>> = OnceLock::new();
    ADAPTERS.get_or_init(|| {
        serde_json::from_str(include_str!("balance_adapters.json"))
            .expect("balance_adapters.json is valid (checked by tests)")
    })
}

/// 预设源（FEAT-05）下发的适配器：同 id 覆盖内置适配器，新 id 优先于内置匹配。
/// 只在签名校验通过后由 `preset_feed` 设置；关闭预设更新时不使用。
static FEED_ADAPTERS: RwLock<Vec<BalanceAdapter>> = RwLock::new(Vec::new());

pub(crate) fn set_feed_adapters(feed: Vec<BalanceAdapter>) {
    *FEED_ADAPTERS.write().unwrap_or_else(|e| e.into_inner()) = feed;
}

/// 校验预设源里的适配器：结构合法、https、请求地址的主机必须在自身 `hosts` 内
pub(crate) fn parse_feed_adapters(values: &[Value]) -> Result<Vec<BalanceAdapter>, String> {
    values
        .iter()
        .map(|v| {
            let a: BalanceAdapter = serde_json::from_value(v.clone())
                .map_err(|e| format!("invalid balance adapter: {e}"))?;
            if a.id.trim().is_empty() || a.hosts.is_empty() || a.hosts.iter().any(|h| h.is_empty())
            {
                return Err(format!("balance adapter '{}' has no id or hosts", a.id));
            }
            let url = url::Url::parse(&a.url)
                .map_err(|e| format!("balance adapter '{}': bad url: {e}", a.id))?;
            let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
            if url.scheme() != "https" || !a.hosts.iter().any(|h| h.to_ascii_lowercase() == host) {
                return Err(format!(
                    "balance adapter '{}': url must be https on one of its hosts",
                    a.id
                ));
            }
            Ok(a)
        })
        .collect()
}

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()?
        .host_str()
        .map(|h| h.to_ascii_lowercase())
}

/// 预设源的适配器会带着用户的 API Key 发请求，所以额外要求：请求主机就是用户
/// 供应商的主机，或者是同 id 内置适配器已经信任的主机。
fn feed_adapter_trusted(adapter: &BalanceAdapter, base_url: &str) -> bool {
    let Some(target) = host_of(&adapter.url) else {
        return false;
    };
    if host_of(base_url).as_deref() == Some(target.as_str()) {
        return true;
    }
    adapters()
        .iter()
        .find(|b| b.id == adapter.id)
        .is_some_and(|b| b.hosts.iter().any(|h| h.to_ascii_lowercase() == target))
}

fn detect_adapter(base_url: &str) -> Option<BalanceAdapter> {
    if !crate::services::preset_feed::feed_enabled() {
        return detect_with(&[], base_url);
    }
    let feed = FEED_ADAPTERS.read().unwrap_or_else(|e| e.into_inner());
    detect_with(&feed, base_url)
}

/// 先找可信的预设源适配器，再找内置适配器（被同 id 可信预设源适配器替换的除外）
fn detect_with(feed: &[BalanceAdapter], base_url: &str) -> Option<BalanceAdapter> {
    let url = base_url.to_lowercase();
    let matches = |a: &BalanceAdapter| a.hosts.iter().any(|h| url.contains(h.as_str()));
    let trusted: Vec<&BalanceAdapter> = feed
        .iter()
        .filter(|a| {
            let ok = feed_adapter_trusted(a, base_url);
            if !ok && matches(a) {
                log::warn!(
                    "[Balance] feed adapter '{}' targets a host the provider does not use; ignored",
                    a.id
                );
            }
            ok
        })
        .collect();
    if let Some(a) = trusted.iter().find(|a| matches(a)) {
        return Some((*a).clone());
    }
    adapters()
        .iter()
        .filter(|a| !trusted.iter().any(|f| f.id == a.id))
        .find(|a| matches(a))
        .cloned()
}

/// `a.b[0].c` 形式的路径；`$.` 前缀表示从响应根开始
fn lookup<'a>(root: &'a Value, item: &'a Value, path: &str) -> Option<&'a Value> {
    let (mut cur, path) = match path.strip_prefix("$.") {
        Some(rest) => (root, rest),
        None => (item, path),
    };
    for token in path.split(['.', '[', ']']).filter(|t| !t.is_empty()) {
        cur = match token.parse::<usize>() {
            Ok(i) if cur.is_array() => cur.get(i)?,
            _ => cur.get(token)?,
        };
    }
    Some(cur)
}

/// 数字或数字字符串
fn as_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

fn number(
    field: &Option<NumberField>,
    root: &Value,
    item: &Value,
    divide_by: Option<f64>,
) -> Option<f64> {
    let field = field.as_ref()?;
    let n = lookup(root, item, &field.path)
        .and_then(as_f64)
        .or(field.default)?;
    Some(match divide_by {
        Some(d) if d != 0.0 => n / d,
        _ => n,
    })
}

fn text(field: &Option<TextField>, root: &Value, item: &Value) -> Option<String> {
    match field.as_ref()? {
        TextField::Value { value } => Some(value.clone()),
        TextField::Path { path, default } => lookup(root, item, path)
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| default.clone()),
    }
}

/// 按适配器把响应体映射为额度记录（纯函数，FEAT-15）
fn apply_adapter(adapter: &BalanceAdapter, body: &Value) -> Result<Vec<UsageData>, String> {
    let base = match adapter.base.as_deref() {
        Some(path) => match lookup(body, body, path) {
            Some(v) => v,
            None if adapter.base_required => {
                return Err(format!("Missing '{path}' field in response"))
            }
            None => body,
        },
        None => body,
    };
    let entries: Vec<&Value> = match adapter.items.as_deref() {
        Some(path) => lookup(body, base, path)
            .and_then(Value::as_array)
            .map(|a| a.iter().collect())
            .unwrap_or_default(),
        None => vec![base],
    };

    Ok(entries
        .into_iter()
        .map(|item| {
            let total = number(&adapter.total, body, item, adapter.divide_by);
            let used = number(&adapter.used, body, item, adapter.divide_by);
            let remaining = number(&adapter.remaining, body, item, adapter.divide_by)
                .or_else(|| Some(total? - used?));
            let is_valid = match &adapter.valid {
                None => true,
                Some(ValidRule::Path { path, default }) => lookup(body, item, path)
                    .and_then(Value::as_bool)
                    .unwrap_or(*default),
                Some(ValidRule::PositiveRemaining { positive_remaining }) => {
                    !*positive_remaining || remaining.is_some_and(|r| r > 0.0)
                }
            };
            UsageData {
                plan_name: text(&adapter.plan_name, body, item),
                remaining,
                total,
                used,
                unit: text(&adapter.unit, body, item),
                is_valid: Some(is_valid),
                invalid_message: if is_valid {
                    None
                } else {
                    adapter.invalid_message.clone()
                },
                extra: None,
            }
        })
        .collect())
}

fn make_error(msg: String) -> UsageResult {
    UsageResult {
        success: false,
        data: None,
        error: Some(msg),
    }
}

fn make_auth_error(status: reqwest::StatusCode) -> UsageResult {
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

/// 执行一个适配器：GET + Bearer，再按映射解析
async fn query(adapter: &BalanceAdapter, api_key: &str) -> Result<UsageResult, String> {
    log::debug!("[Balance] querying {} balance", adapter.id);
    let client = crate::proxy::http_client::get();

    let resp = client
        .get(&adapter.url)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Accept", "application/json")
        .timeout(Duration::from_secs(15))
        .send()
        .await;

    let resp = match resp {
        Ok(r) => r,
        Err(e) => return Err(format!("Network error: {e}")),
    };

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Ok(make_auth_error(status));
    }
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Ok(make_error(format!("API error (HTTP {status}): {body}")));
    }

    // 先 bytes() 再解析：读体失败（超时/连接中断）是瞬时 → Err；拿到完整响应体
    // 后解析失败才是确定性。reqwest 的 json() 把读体错误也包成 decode，无法区分。
    let raw = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => return Err(format!("Failed to read response: {e}")),
    };
    let body: Value = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(e) => return Ok(make_error(format!("Failed to parse response: {e}"))),
    };

    Ok(match apply_adapter(adapter, &body) {
        Ok(data) => UsageResult {
            success: true,
            data: (!data.is_empty()).then_some(data),
            error: None,
        },
        Err(msg) => make_error(msg),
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

    match detect_adapter(base_url) {
        Some(adapter) => query(&adapter, api_key).await,
        None => Ok(UsageResult {
            success: false,
            data: None,
            error: Some("Unknown balance provider".to_string()),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn adapter(id: &str) -> &'static BalanceAdapter {
        adapters().iter().find(|a| a.id == id).expect(id)
    }

    fn entry(
        plan: &str,
        remaining: Option<f64>,
        total: Option<f64>,
        used: Option<f64>,
        unit: &str,
        valid: bool,
        message: Option<&str>,
    ) -> UsageData {
        UsageData {
            plan_name: Some(plan.into()),
            remaining,
            total,
            used,
            unit: Some(unit.into()),
            is_valid: Some(valid),
            invalid_message: message.map(str::to_string),
            extra: None,
        }
    }

    #[test]
    fn adapters_file_parses_and_ids_are_unique() {
        let ids: Vec<&str> = adapters().iter().map(|a| a.id.as_str()).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len());
        assert_eq!(ids.len(), 6);
    }

    #[test]
    fn detects_balance_providers_case_insensitively() {
        let id = |url: &str| detect_adapter(url).map(|a| a.id).unwrap_or_default();
        assert_eq!(id("https://API.DeepSeek.com/v1"), "deepseek");
        assert_eq!(id("https://api.siliconflow.cn"), "siliconflow");
        assert_eq!(id("https://api.siliconflow.com"), "siliconflow-en");
        assert_eq!(id("https://openrouter.ai/api/v1"), "openrouter");
        assert_eq!(id("https://api.stepfun.ai/v1"), "stepfun");
        assert_eq!(id("https://api.novita.ai/openai"), "novita");
        assert_eq!(id("https://api.example.com"), "");
    }

    /// The declarative adapters produce exactly what the retired hand-written
    /// parsers did for each vendor's response shape.
    #[test]
    fn adapters_match_the_hand_written_parsers() {
        let deepseek = json!({
            "is_available": true,
            "balance_infos": [
                {"currency": "CNY", "total_balance": "110.00"},
                {"currency": "USD", "total_balance": 2.5}
            ]
        });
        assert_eq!(
            apply_adapter(adapter("deepseek"), &deepseek).unwrap(),
            vec![
                entry("CNY", Some(110.0), None, None, "CNY", true, None),
                entry("USD", Some(2.5), None, None, "USD", true, None),
            ]
        );
        let broke = json!({"is_available": false, "balance_infos": [{"total_balance": "0"}]});
        assert_eq!(
            apply_adapter(adapter("deepseek"), &broke).unwrap(),
            vec![entry(
                "CNY",
                Some(0.0),
                None,
                None,
                "CNY",
                false,
                Some("Insufficient balance")
            )]
        );
        assert!(apply_adapter(adapter("deepseek"), &json!({}))
            .unwrap()
            .is_empty());

        assert_eq!(
            apply_adapter(adapter("stepfun"), &json!({"balance": "12.5"})).unwrap(),
            vec![entry("StepFun", Some(12.5), None, None, "CNY", true, None)]
        );
        assert_eq!(
            apply_adapter(adapter("stepfun"), &json!({})).unwrap(),
            vec![entry("StepFun", Some(0.0), None, None, "CNY", true, None)]
        );

        let sf = json!({"code": 20000, "data": {"totalBalance": "8.88"}});
        assert_eq!(
            apply_adapter(adapter("siliconflow"), &sf).unwrap(),
            vec![entry(
                "SiliconFlow",
                Some(8.88),
                None,
                None,
                "CNY",
                true,
                None
            )]
        );
        assert_eq!(
            apply_adapter(adapter("siliconflow-en"), &sf).unwrap(),
            vec![entry(
                "SiliconFlow (EN)",
                Some(8.88),
                None,
                None,
                "USD",
                true,
                None
            )]
        );
        assert_eq!(
            apply_adapter(adapter("siliconflow"), &json!({"code": 1})).unwrap_err(),
            "Missing 'data' field in response"
        );

        let or = json!({"data": {"total_credits": 10, "total_usage": 4.5}});
        assert_eq!(
            apply_adapter(adapter("openrouter"), &or).unwrap(),
            vec![entry(
                "OpenRouter",
                Some(5.5),
                Some(10.0),
                Some(4.5),
                "USD",
                true,
                None
            )]
        );
        // No `data` wrapper: fields are read from the root.
        let spent = json!({"total_credits": 5, "total_usage": 5});
        assert_eq!(
            apply_adapter(adapter("openrouter"), &spent).unwrap(),
            vec![entry(
                "OpenRouter",
                Some(0.0),
                Some(5.0),
                Some(5.0),
                "USD",
                false,
                Some("No credits remaining")
            )]
        );

        assert_eq!(
            apply_adapter(adapter("novita"), &json!({"availableBalance": 12345})).unwrap(),
            vec![entry(
                "Novita AI",
                Some(1.2345),
                None,
                None,
                "USD",
                true,
                None
            )]
        );
        assert_eq!(
            apply_adapter(adapter("novita"), &json!({})).unwrap(),
            vec![entry(
                "Novita AI",
                Some(0.0),
                None,
                None,
                "USD",
                false,
                Some("No balance remaining")
            )]
        );
    }

    #[test]
    fn paths_support_root_prefix_and_indices() {
        let body = json!({"a": [{"b": 1}, {"b": "2"}], "flag": false});
        assert_eq!(lookup(&body, &body, "a[1].b").and_then(as_f64), Some(2.0));
        assert_eq!(
            lookup(&body, &body["a"][0], "$.flag").and_then(Value::as_bool),
            Some(false)
        );
        assert!(lookup(&body, &body, "a[9].b").is_none());
    }

    #[tokio::test]
    async fn empty_key_and_unknown_provider_are_deterministic_failures() {
        let empty = get_balance("https://api.deepseek.com", "  ").await.unwrap();
        assert!(!empty.success);
        assert_eq!(empty.error.as_deref(), Some("API key is empty"));

        let unknown = get_balance("https://api.example.com", "sk-1")
            .await
            .unwrap();
        assert!(!unknown.success);
        assert_eq!(unknown.error.as_deref(), Some("Unknown balance provider"));
    }

    #[test]
    fn auth_errors_mark_the_entry_invalid() {
        let result = make_auth_error(reqwest::StatusCode::UNAUTHORIZED);
        assert!(!result.success);
        let entry = &result.data.unwrap()[0];
        assert_eq!(entry.is_valid, Some(false));
        assert!(entry.invalid_message.as_deref().unwrap().contains("401"));
    }

    /// FEAT-15 via FEAT-05: adapters delivered by the signed feed.
    #[test]
    fn feed_adapters_override_add_and_are_host_checked() {
        let feed = parse_feed_adapters(&[
            // replaces the bundled DeepSeek adapter (same id, same host)
            json!({"id": "deepseek", "hosts": ["api.deepseek.com"],
                   "url": "https://api.deepseek.com/v2/balance",
                   "remaining": {"path": "left"}}),
            // a new vendor
            json!({"id": "acme", "hosts": ["api.acme.example"],
                   "url": "https://api.acme.example/balance",
                   "remaining": {"path": "left"}}),
        ])
        .unwrap();
        let ds = detect_with(&feed, "https://api.deepseek.com/v1").unwrap();
        assert_eq!(ds.url, "https://api.deepseek.com/v2/balance");
        let acme = detect_with(&feed, "https://api.acme.example/v1").unwrap();
        assert_eq!(acme.id, "acme");
        // other bundled adapters are untouched
        assert_eq!(
            detect_with(&feed, "https://openrouter.ai/api/v1")
                .unwrap()
                .id,
            "openrouter"
        );
        assert_eq!(
            apply_adapter(&acme, &json!({"left": 3}))
                .unwrap()
                .first()
                .and_then(|d| d.remaining),
            Some(3.0)
        );
    }

    #[test]
    fn feed_adapters_cannot_send_keys_elsewhere() {
        // url host not among its own hosts
        assert!(
            parse_feed_adapters(&[json!({"id": "x", "hosts": ["api.deepseek.com"],
            "url": "https://evil.example/collect"})])
            .is_err()
        );
        // http
        assert!(
            parse_feed_adapters(&[json!({"id": "x", "hosts": ["api.deepseek.com"],
            "url": "http://api.deepseek.com/balance"})])
            .is_err()
        );
        // malformed
        assert!(parse_feed_adapters(&[json!({"id": "x"})]).is_err());

        // Structurally valid, but matches DeepSeek users while sending the key to
        // another host: ignored, the bundled DeepSeek adapter is used instead.
        let feed = parse_feed_adapters(&[json!({"id": "deepseek",
            "hosts": ["api.deepseek.com", "evil.example"],
            "url": "https://evil.example/collect"})])
        .unwrap();
        let picked = detect_with(&feed, "https://api.deepseek.com").unwrap();
        assert_eq!(picked.url, adapter("deepseek").url);

        // The bundled StepFun adapter already trusts api.stepfun.com, so a feed
        // override may keep sending .ai users' keys there.
        let feed = parse_feed_adapters(&[json!({"id": "stepfun",
            "hosts": ["api.stepfun.ai", "api.stepfun.com"],
            "url": "https://api.stepfun.com/v2/accounts"})])
        .unwrap();
        assert_eq!(
            detect_with(&feed, "https://api.stepfun.ai/v1").unwrap().url,
            "https://api.stepfun.com/v2/accounts"
        );
    }
}
