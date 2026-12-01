//! End-to-end tests of inbound API key enforcement through a real proxy
//! server: the model allowlist checks the effective model (CCS-917), and
//! per-key rate limits, expiry and app scoping (CCS-1308).

use super::*;
use crate::proxy::inbound_keys::{self, InboundKeyInput};

fn upstream_body() -> Canned {
    Canned {
        status: StatusCode::OK,
        content_type: "application/json",
        body: json!({
            "id": "",
            "type": "message",
            "role": "assistant",
            "model": "model-a",
            "content": [{"type": "text", "text": "ok"}],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 2, "output_tokens": 1}
        })
        .to_string(),
    }
}

impl Harness {
    /// POST /v1/messages for `model` with inbound key `key`.
    async fn post_with_key(&self, key: &str, model: &str) -> (StatusCode, String) {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let resp = client
            .post(format!("{}/v1/messages", self.base))
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .json(&json!({
                "model": model,
                "max_tokens": 16,
                "messages": [{"role": "user", "content": "hi"}]
            }))
            .send()
            .await
            .expect("request to proxy");
        let status = StatusCode::from_u16(resp.status().as_u16()).unwrap();
        (status, resp.text().await.unwrap_or_default())
    }
}

fn create_key(harness: &Harness, input: InboundKeyInput) -> inbound_keys::CreatedInboundKey {
    inbound_keys::create(&harness.db, &input).unwrap()
}

/// CCS-917 AC: with alias `cheap-x → expensive-1`, a key allowed only
/// `cheap-*` gets 403 and the upstream is never called.
#[tokio::test]
#[serial_test::serial]
async fn allowlist_checks_the_aliased_model() {
    let upstream = spawn_upstream(upstream_body()).await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    let mut policy = crate::proxy::routing::policy::RoutingPolicy::default();
    policy.apps.insert(
        "claude".into(),
        crate::proxy::routing::policy::AppPolicy {
            aliases: vec![crate::proxy::routing::rules::ModelAlias {
                alias: "cheap-x".into(),
                model: "expensive-1".into(),
            }],
            ..Default::default()
        },
    );
    policy.save(&harness.db).unwrap();
    let key = create_key(
        &harness,
        InboundKeyInput {
            name: "cheap only".into(),
            allowed_models: vec!["cheap-*".into()],
            ..Default::default()
        },
    );

    let (status, body) = harness.post_with_key(&key.secret, "cheap-x").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(body.contains("expensive-1"), "{body}");
    assert!(upstream.requests.lock().unwrap().is_empty());

    // A model the alias does not touch still works.
    let (status, body) = harness.post_with_key(&key.secret, "cheap-y").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    inbound_keys::delete(&harness.db, &key.key.id).unwrap();
    harness.stop().await;
}

/// CCS-1308 AC: a key with `rpm = 2` gets 429 on the third request in a
/// minute; an expired key gets 401; a key scoped to Codex cannot call the
/// Claude route.
#[tokio::test]
#[serial_test::serial]
async fn key_rate_limit_expiry_and_app_scope() {
    let upstream = spawn_upstream(upstream_body()).await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;

    let limited = create_key(
        &harness,
        InboundKeyInput {
            name: "two per minute".into(),
            rpm: Some(2),
            ..Default::default()
        },
    );
    for _ in 0..2 {
        let (status, body) = harness.post_with_key(&limited.secret, "model-a").await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (status, body) = harness.post_with_key(&limited.secret, "model-a").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(body.contains("rpm"), "{body}");
    // Another key is not affected by this key's limit.
    let other = create_key(
        &harness,
        InboundKeyInput {
            name: "other".into(),
            ..Default::default()
        },
    );
    let (status, body) = harness.post_with_key(&other.secret, "model-a").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let expired = create_key(
        &harness,
        InboundKeyInput {
            name: "expired".into(),
            expires_at: Some(chrono::Utc::now().timestamp() - 10),
            ..Default::default()
        },
    );
    let (status, body) = harness.post_with_key(&expired.secret, "model-a").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert!(
        body.contains(crate::proxy::ingress::INVALID_KEY_MESSAGE),
        "{body}"
    );

    let codex_only = create_key(
        &harness,
        InboundKeyInput {
            name: "codex only".into(),
            allowed_apps: vec!["codex".into()],
            ..Default::default()
        },
    );
    let (status, body) = harness.post_with_key(&codex_only.secret, "model-a").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    for key in [&limited, &other, &expired, &codex_only] {
        inbound_keys::delete(&harness.db, &key.key.id).unwrap();
    }
    harness.stop().await;
}

/// CCS-917: provider-level model mapping is checked too. The provider maps
/// every haiku model to `expensive-1`; a key allowed only `cheap-*` sends
/// `cheap-haiku`, which passes the handler's check but would reach the
/// upstream as `expensive-1`: 403, and the upstream is never called.
#[tokio::test]
#[serial_test::serial]
async fn allowlist_checks_the_provider_mapped_model() {
    let upstream = spawn_upstream(upstream_body()).await;
    let mut provider = claude_provider(&upstream.url, None);
    provider.settings_config["env"]["ANTHROPIC_DEFAULT_HAIKU_MODEL"] = json!("expensive-1");
    let harness = Harness::start(provider).await;
    let key = create_key(
        &harness,
        InboundKeyInput {
            name: "cheap only".into(),
            allowed_models: vec!["cheap-*".into()],
            ..Default::default()
        },
    );

    let (status, body) = harness.post_with_key(&key.secret, "cheap-haiku").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(body.contains("expensive-1"), "{body}");
    assert!(upstream.requests.lock().unwrap().is_empty());

    // A model the provider does not map is sent as is.
    let (status, body) = harness.post_with_key(&key.secret, "cheap-y").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(upstream.requests.lock().unwrap().len(), 1);

    inbound_keys::delete(&harness.db, &key.key.id).unwrap();
    harness.stop().await;
}

/// CCS-1308: the key's TPM is charged with the body size / 4 at ingress and
/// replaced by the reported usage once the usage row is written.
#[tokio::test]
#[serial_test::serial]
async fn key_tpm_charge_is_corrected_from_usage() {
    let upstream = spawn_upstream(upstream_body()).await;
    let harness = Harness::start(claude_provider(&upstream.url, None)).await;
    let key = create_key(
        &harness,
        InboundKeyInput {
            name: "tpm".into(),
            tpm: Some(1_000_000),
            ..Default::default()
        },
    );
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let resp = client
        .post(format!("{}/v1/messages", harness.base))
        .header("x-api-key", &key.secret)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "model-a",
            "max_tokens": 16,
            "messages": [{"role": "user", "content": "x".repeat(40_000)}]
        }))
        .send()
        .await
        .expect("request to proxy");
    assert_eq!(resp.status().as_u16(), 200);
    let _ = resp.text().await;

    let registry = harness.server.provider_router().limits().clone();
    let tokens = || {
        registry
            .usage("key")
            .into_iter()
            .find(|u| u.provider_id == key.key.id)
            .map(|u| u.tokens_last_minute)
    };
    // The usage row is written asynchronously.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while tokens() != Some(3) && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    // Upstream usage: 2 input + 1 output, instead of ~10,000 estimated.
    assert_eq!(tokens(), Some(3));

    inbound_keys::delete(&harness.db, &key.key.id).unwrap();
    harness.stop().await;
}
