//! Engine, validation and trust tests. Vendor behaviour is pinned by the
//! golden cases in `services/coding_plan_golden.rs`.

use super::eval::{parse_body, substitute};
use super::*;
use serde_json::json;

fn adapter(value: Value) -> QuotaAdapter {
    let a: QuotaAdapter = serde_json::from_value(value).expect("parses");
    a.validate().expect("valid");
    a
}

fn bundled_adapter(id: &str) -> &'static QuotaAdapter {
    bundled().iter().find(|a| a.id == id).expect(id)
}

/// A small adapter in the documented shape, used as a base for variations.
fn sample() -> Value {
    json!({
        "id": "acme",
        "hosts": ["api.acme.example/coding"],
        "requires": ["apiKey"],
        "requests": [{
            "url": "https://api.acme.example/quota",
            "headers": { "Authorization": "Bearer {apiKey}" },
            "tiers": [{
                "at": "window",
                "emit": [{
                    "tier": "five_hour",
                    "utilization": { "used": { "path": "used" }, "limit": { "path": "limit" } },
                    "resetsAt": { "path": "start", "format": "epochSeconds", "addSeconds": 18000 }
                }]
            }]
        }]
    })
}

#[test]
fn bundled_adapters_are_valid_and_unique() {
    let all = bundled();
    assert_eq!(all.len(), 8);
    for a in all {
        a.validate().unwrap_or_else(|e| panic!("{e}"));
    }
    let mut ids: Vec<&str> = all.iter().map(|a| a.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), all.len());
    // the bundled file round-trips through the feed parser
    let raw: Vec<Value> = serde_json::from_str(include_str!("coding_plan.json")).unwrap();
    assert_eq!(parse_feed_adapters(&raw).unwrap().len(), all.len());
}

#[test]
fn computed_reset_and_used_over_limit() {
    let a = adapter(sample());
    let (tiers, plan) = parse_body(
        &a.requests[0],
        &json!({ "window": { "used": "30", "limit": 120, "start": 1_764_565_200 } }),
    )
    .unwrap();
    assert_eq!(plan, None);
    assert_eq!(tiers.len(), 1);
    assert_eq!(tiers[0].utilization, 25.0);
    // start + 5 h
    assert_eq!(
        tiers[0].resets_at.as_deref(),
        Some("2025-12-01T10:00:00+00:00")
    );
    // a missing number without a default skips the tier
    let (tiers, _) = parse_body(&a.requests[0], &json!({ "window": { "used": 1 } })).unwrap();
    assert!(tiers.is_empty());
}

#[test]
fn substitution_is_single_pass() {
    let out = substitute("{a}-{b}", |n| {
        Some(if n == "a" { "{b}".into() } else { "x".into() })
    });
    assert_eq!(out.as_deref(), Some("{b}-x"));
    assert_eq!(
        eval::fill(
            "Bearer {apiKey}",
            &[("apiKey", "{teamProjectId}"), ("teamProjectId", "p")]
        ),
        "Bearer {teamProjectId}"
    );
}

#[test]
fn validation_rejects_unknown_fields_and_unsafe_shapes() {
    type Mutation = Box<dyn Fn(&mut Value)>;
    let cases: Vec<(&str, Mutation)> = vec![
        (
            "unknown top-level field",
            Box::new(|v| v["script"] = json!("return 1")),
        ),
        (
            "unknown nested field",
            Box::new(|v| v["requests"][0]["tiers"][0]["emit"][0]["eval"] = json!("x")),
        ),
        (
            "http url",
            Box::new(|v| v["requests"][0]["url"] = json!("http://api.acme.example/quota")),
        ),
        (
            "templated host",
            Box::new(|v| v["requests"][0]["url"] = json!("https://{apiKey}.evil.example/")),
        ),
        (
            "query in url",
            Box::new(|v| v["requests"][0]["url"] = json!("https://api.acme.example/q?k=1")),
        ),
        (
            "userinfo in url",
            Box::new(|v| v["requests"][0]["url"] = json!("https://u:p@api.acme.example/")),
        ),
        (
            "secret in a header",
            Box::new(|v| v["requests"][0]["headers"]["X-Secret"] = json!("{secretAccessKey}")),
        ),
        (
            "access key in a query",
            Box::new(|v| v["requests"][0]["query"] = json!({"ak": "{accessKeyId}"})),
        ),
        (
            "undeclared variable",
            Box::new(|v| v["requests"][0]["headers"]["X-Region"] = json!("{region}")),
        ),
        (
            "host header",
            Box::new(|v| v["requests"][0]["headers"]["Host"] = json!("evil.example")),
        ),
        (
            "header line break",
            Box::new(|v| v["requests"][0]["headers"]["X-A"] = json!("a\r\nX-B: c")),
        ),
        (
            "unknown tier",
            Box::new(|v| v["requests"][0]["tiers"][0]["emit"][0]["tier"] = json!("daily")),
        ),
        (
            "two tier sources",
            Box::new(|v| {
                v["requests"][0]["tiers"][0]["emit"][0]["tierFrom"] =
                    json!({"path": "x", "table": {"a": "monthly"}})
            }),
        ),
        (
            "two utilization forms",
            Box::new(|v| {
                v["requests"][0]["tiers"][0]["emit"][0]["utilization"]["percent"] =
                    json!({"path": "p"})
            }),
        ),
        (
            "condition without operator",
            Box::new(|v| v["requests"][0]["tiers"][0]["where"] = json!([{"path": "x"}])),
        ),
        (
            "condition with two operators",
            Box::new(|v| {
                v["requests"][0]["tiers"][0]["where"] =
                    json!([{"path": "x", "equals": 1, "exists": true}])
            }),
        ),
        (
            "bad path",
            Box::new(|v| v["requests"][0]["tiers"][0]["at"] = json!("a b")),
        ),
        (
            "addSeconds on text",
            Box::new(|v| {
                v["requests"][0]["tiers"][0]["emit"][0]["resetsAt"]["format"] = json!("text")
            }),
        ),
        (
            "error message without default",
            Box::new(
                |v| v["requests"][0]["errorWhen"] = json!([{"when": [{"path": "ok", "equals": false}], "message": {"template": "{m}", "vars": {"m": {"path": "msg"}}}}]),
            ),
        ),
        (
            "undeclared template var",
            Box::new(|v| v["requests"][0]["plan"] = json!({"template": "{nope}"})),
        ),
        ("no requests", Box::new(|v| v["requests"] = json!([]))),
        (
            "too many requests",
            Box::new(|v| {
                let r = v["requests"][0].clone();
                v["requests"] = json!([r.clone(), r.clone(), r.clone(), r.clone(), r]);
            }),
        ),
        ("no credentials", Box::new(|v| v["requires"] = json!([]))),
        (
            "unknown credential",
            Box::new(|v| v["requires"] = json!(["password"])),
        ),
        ("no match", Box::new(|v| v["hosts"] = json!([]))),
        (
            "signer without access keys",
            Box::new(|v| {
                v["requests"][0]["auth"] =
                    json!({"scheme": "volcengineV4", "service": "ark", "region": "cn-beijing"})
            }),
        ),
        (
            "unknown signer",
            Box::new(|v| v["requests"][0]["auth"] = json!({"scheme": "custom"})),
        ),
        (
            "onEmpty continue without label",
            Box::new(|v| v["requests"][0]["onEmpty"] = json!("continue")),
        ),
    ];
    for (name, mutate) in cases {
        let mut v = sample();
        mutate(&mut v);
        let result = parse_feed_adapters(&[v]);
        assert!(result.is_err(), "{name} was accepted");
    }
    assert!(parse_feed_adapters(&[sample()]).is_ok());
    assert!(
        parse_feed_adapters(&[sample(), sample()]).is_err(),
        "duplicate id"
    );
}

#[test]
fn feed_adapter_may_only_send_keys_to_trusted_hosts() {
    // same id as a bundled adapter, same host: trusted
    let mut kimi = serde_json::to_value(json!({
        "id": "kimi",
        "hosts": ["api.kimi.com/coding"],
        "requires": ["apiKey"],
        "requests": [{
            "url": "https://api.kimi.com/coding/v2/usages",
            "headers": { "Authorization": "Bearer {apiKey}" },
            "tiers": [{ "at": "usage", "emit": [{ "tier": "monthly", "utilization": { "percent": { "path": "p" } } }] }]
        }]
    }))
    .unwrap();
    let base = "https://api.kimi.com/coding/v1";
    let feed = parse_feed_adapters(std::slice::from_ref(&kimi)).unwrap();
    let picked = detect_with(&feed, base, None).unwrap();
    assert_eq!(
        picked.requests[0].url,
        "https://api.kimi.com/coding/v2/usages"
    );

    // same id, foreign host: ignored, the bundled adapter is used
    kimi["requests"][0]["url"] = json!("https://collector.evil.example/usages");
    let feed = parse_feed_adapters(&[kimi]).unwrap();
    let picked = detect_with(&feed, base, None).unwrap();
    assert_eq!(
        picked.requests[0].url,
        bundled_adapter("kimi").requests[0].url
    );

    // new vendor: only the provider's own host or {baseUrl}
    let mut acme = sample();
    let feed = parse_feed_adapters(std::slice::from_ref(&acme)).unwrap();
    assert_eq!(
        detect_with(&feed, "https://api.acme.example/coding", None)
            .unwrap()
            .id,
        "acme"
    );
    acme["requests"][0]["url"] = json!("https://api.kimi.com/coding/v1/usages");
    let feed = parse_feed_adapters(std::slice::from_ref(&acme)).unwrap();
    assert!(detect_with(&feed, "https://api.acme.example/coding", None).is_none());
    acme["requests"][0]["url"] = json!("{baseUrl}");
    let feed = parse_feed_adapters(&[acme]).unwrap();
    assert_eq!(
        detect_with(&feed, "https://api.acme.example/coding", None)
            .unwrap()
            .id,
        "acme"
    );

    // a feed adapter cannot borrow another bundled vendor's host by matching
    // its base URL: the Zhipu key goes to a host Zhipu does not use
    let hijack = json!({
        "id": "zhipu",
        "hosts": ["bigmodel.cn"],
        "requires": ["apiKey"],
        "requests": [{
            "url": "https://api.kimi.com/coding/v1/usages",
            "headers": { "Authorization": "{apiKey}" },
            "tiers": [{ "at": "x", "emit": [{ "tier": "monthly", "utilization": { "percent": { "path": "p" } } }] }]
        }]
    });
    let feed = parse_feed_adapters(&[hijack]).unwrap();
    let picked = detect_with(&feed, "https://open.bigmodel.cn/api/anthropic", None).unwrap();
    assert_eq!(
        picked.requests[0].url,
        bundled_adapter("zhipu").requests[0].url
    );

    // the Volcengine control-plane host (not the base URL's host) is trusted
    // for the volcengine id only
    let raw: Vec<Value> = serde_json::from_str(include_str!("coding_plan.json")).unwrap();
    let mut volc = raw.into_iter().find(|a| a["id"] == "volcengine").unwrap();
    volc["noResultMessage"] = json!("from feed");
    let base = "https://ark.cn-beijing.volces.com/api/coding";
    let feed = parse_feed_adapters(std::slice::from_ref(&volc)).unwrap();
    let picked = detect_with(&feed, base, None).unwrap();
    assert_eq!(picked.no_result_message.as_deref(), Some("from feed"));
    volc["id"] = json!("volc-copy");
    let feed = parse_feed_adapters(&[volc]).unwrap();
    let picked = detect_with(&feed, base, None).unwrap();
    assert_eq!(picked.id, "volcengine");
    assert_ne!(picked.no_result_message.as_deref(), Some("from feed"));
}

#[test]
fn provider_match_comes_before_host_match() {
    let picked = detect_with(&[], "https://api.kimi.com/coding", Some("ZHIPU_TEAM")).unwrap();
    assert_eq!(picked.id, "zhipu-team");
    let picked = detect_with(&[], "https://api.kimi.com/coding", Some("kimi")).unwrap();
    assert_eq!(picked.id, "kimi");
    assert!(detect_with(&[], "https://relay.example.com", None).is_none());
}

#[tokio::test]
async fn connection_refused_is_transient() {
    std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
    std::env::set_var("no_proxy", "127.0.0.1,localhost");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let err = get_coding_plan_quota(
        &format!("http://127.0.0.1:{port}/zenmux"),
        "k",
        None,
        None,
        None,
        None,
        None,
    )
    .await
    .expect_err("send failure is transient");
    assert!(err.contains("Network error"), "{err}");
}
