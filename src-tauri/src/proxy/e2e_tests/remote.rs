//! MO-01 / MO-03 / MO-04 / MO-05 / MO-06: client keys, the web dashboard and
//! remote actions through the real accept loop.
//!
//! The test client connects from loopback, so these scenarios turn on
//! "require a key from loopback clients too" (`proxy serve --require-key`):
//! loopback peers then go through exactly the checks a LAN client does.

use std::sync::atomic::Ordering;

use super::*;
use crate::local_api::{ApiContext, EventSink};
use crate::proxy::client_keys;

#[derive(Default)]
struct Sink {
    events: Mutex<Vec<String>>,
}

impl EventSink for Sink {
    fn emit(&self, event: &str, _payload: Value) {
        self.events.lock().unwrap().push(event.to_string());
    }
    fn refresh_tray(&self) {}
}

impl Sink {
    fn has(&self, event: &str) -> bool {
        self.events.lock().unwrap().iter().any(|e| e == event)
    }
}

async fn remote_harness(url: &str) -> Harness {
    let h = Harness::claude(&[("p1", url), ("p2", url)], false).await;
    h.service
        .remote_access()
        .require_key_on_loopback
        .store(true, Ordering::SeqCst);
    h
}

fn key(h: &Harness, name: &str, scopes: &[&str]) -> client_keys::CreatedClientKey {
    let scopes: Vec<String> = scopes.iter().map(|s| s.to_string()).collect();
    client_keys::create_key(&h.db, name, &scopes).unwrap()
}

async fn get(h: &Harness, path: &str, headers: &[(&str, &str)]) -> reqwest::Response {
    let mut req = h.client.get(format!("{}{path}", h.base));
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    req.send().await.unwrap()
}

async fn post_json(
    h: &Harness,
    path: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> reqwest::Response {
    let mut req = h
        .client
        .post(format!("{}{path}", h.base))
        .header("content-type", "application/json");
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    req.body(body.to_string()).send().await.unwrap()
}

#[tokio::test]
#[serial]
async fn revoked_key_gets_401_on_the_next_request_and_usage_rows_carry_the_key_name() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, anthropic_message("hi")));
    let url = upstream.clone().serve().await;
    let h = remote_harness(&url).await;
    let laptop = key(&h, "laptop", &["proxy"]);
    let bearer = format!("Bearer {}", laptop.key);

    // No key, a wrong key: 401 and the upstream is never called.
    assert_eq!(h.post_messages(SIMPLE_REQUEST).await.status(), 401);
    let resp = h
        .post_messages_with_headers(SIMPLE_REQUEST, &[("authorization", "Bearer ccsk_nope")])
        .await;
    assert_eq!(resp.status(), 401);
    assert_eq!(upstream.hits(), 0);

    let resp = h
        .post_messages_with_headers(SIMPLE_REQUEST, &[("authorization", &bearer)])
        .await;
    assert_eq!(resp.status(), 200);
    let name = wait_for(|| {
        let conn = h.db.conn.lock().unwrap();
        conn.query_row(
            "SELECT client_key_name FROM proxy_request_logs WHERE client_key_name IS NOT NULL",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
    })
    .await;
    assert_eq!(name, "laptop");
    // The provider key, not the client key, goes upstream.
    let headers = upstream.last_headers.lock().unwrap().clone().unwrap();
    let sent = format!("{headers:?}");
    assert!(
        sent.contains("key-p1") && !sent.contains(&laptop.key),
        "{sent}"
    );

    client_keys::revoke_key(&h.db, &laptop.record.id).unwrap();
    let resp = h
        .post_messages_with_headers(SIMPLE_REQUEST, &[("authorization", &bearer)])
        .await;
    assert_eq!(resp.status(), 401);
    assert_eq!(upstream.hits(), 1);

    // A key without the `proxy` scope cannot spend credit.
    let reader = key(&h, "reader", &["read"]);
    let resp = h
        .post_messages_with_headers(SIMPLE_REQUEST, &[("x-api-key", &reader.key)])
        .await;
    assert_eq!(resp.status(), 403);

    // /health stays open for liveness probes.
    assert_eq!(get(&h, "/health", &[]).await.status(), 200);
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn repeated_auth_failures_are_answered_with_429() {
    let upstream = MockUpstream::default();
    let url = upstream.clone().serve().await;
    let h = remote_harness(&url).await;
    for _ in 0..crate::proxy::access::MAX_AUTH_FAILURES {
        assert_eq!(h.post_messages(SIMPLE_REQUEST).await.status(), 401);
    }
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 429);
    assert!(resp.headers().contains_key("retry-after"));
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn dashboard_is_404_when_off_and_401_without_a_valid_key() {
    let upstream = MockUpstream::default();
    let url = upstream.clone().serve().await;
    let h = remote_harness(&url).await;
    let phone = key(&h, "phone", &["read"]);

    // Off by default: 404 even with a valid key.
    assert_eq!(get(&h, "/ui/", &[]).await.status(), 404);
    assert_eq!(
        get(&h, "/ui/", &[("x-api-key", &phone.key)]).await.status(),
        404
    );
    crate::proxy::remote::set_dashboard_enabled(&h.db, true).unwrap();
    // (Each failure counts toward the per-address limit of 10.)
    for path in ["/ui/", "/ui/api/summary"] {
        assert_eq!(get(&h, path, &[]).await.status(), 401, "{path}");
        assert_eq!(
            get(&h, path, &[("x-api-key", "ccsk_wrong")]).await.status(),
            401,
            "{path}"
        );
    }
    // The login page holds no data.
    let login = get(&h, "/ui/login", &[]).await;
    assert_eq!(login.status(), 200);
    let csp = login.headers()["content-security-policy"].to_str().unwrap();
    assert!(csp.contains("default-src 'none'") && csp.contains("script-src 'self'"));

    // Browser sign-in: the key goes into an HttpOnly, SameSite=Strict cookie.
    let resp = post_json(&h, "/ui/api/session", &[], json!({"key": "ccsk_bad"})).await;
    assert_eq!(resp.status(), 401);
    let resp = post_json(&h, "/ui/api/session", &[], json!({"key": phone.key})).await;
    assert_eq!(resp.status(), 200);
    let cookie = resp.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    let pair = cookie.split(';').next().unwrap().to_string();
    let summary = get(&h, "/ui/api/summary", &[("cookie", &pair)]).await;
    assert_eq!(summary.status(), 200);
    let body: Value = summary.json().await.unwrap();
    assert_eq!(body["client"]["name"], "phone");
    assert_eq!(get(&h, "/ui/", &[("cookie", &pair)]).await.status(), 200);
    // A cookie does not open the model APIs.
    let resp = h
        .post_messages_with_headers(SIMPLE_REQUEST, &[("cookie", &pair)])
        .await;
    assert_eq!(resp.status(), 401);

    // Revoked: the cookie stops working on the next request.
    client_keys::revoke_key(&h.db, &phone.record.id).unwrap();
    assert_eq!(
        get(&h, "/ui/api/summary", &[("cookie", &pair)])
            .await
            .status(),
        401
    );
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn read_keys_get_403_on_every_action_and_actions_emit_ui_events() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, anthropic_message("hi")));
    let url = upstream.clone().serve().await;
    let h = remote_harness(&url).await;
    crate::proxy::remote::set_dashboard_enabled(&h.db, true).unwrap();
    let sink = Arc::new(Sink::default());
    crate::proxy::remote::set_action_context(ApiContext {
        state: crate::store::AppState::new(h.db.clone()),
        events: sink.clone(),
    });
    let reader = key(&h, "reader", &["read"]);
    let admin = key(&h, "admin", &["read", "control", "proxy"]);
    let actions = [
        (
            "/ui/api/actions/switch-provider",
            json!({"app": "claude", "provider": "p2"}),
        ),
        ("/ui/api/actions/pause", json!({})),
        ("/ui/api/actions/resume", json!({})),
        ("/ui/api/actions/ack-alerts", json!({})),
    ];
    for (path, body) in &actions {
        let resp = post_json(&h, path, &[("x-api-key", &reader.key)], body.clone()).await;
        assert_eq!(resp.status(), 403, "{path}");
    }
    assert!(sink.events.lock().unwrap().is_empty());
    assert!(!h.service.remote_access().is_paused());

    // Cross-site requests are refused even with a control key.
    let resp = post_json(
        &h,
        "/ui/api/actions/pause",
        &[("x-api-key", &admin.key), ("origin", "http://evil.example")],
        json!({}),
    )
    .await;
    assert_eq!(resp.status(), 403);

    let auth = [("x-api-key", admin.key.as_str())];
    let resp = post_json(&h, actions[0].0, &auth, actions[0].1.clone()).await;
    assert_eq!(resp.status(), 200, "{}", resp.text().await.unwrap());
    assert!(sink.has("provider-switched"), "same event as a UI switch");
    assert_eq!(
        crate::settings::get_effective_current_provider(&h.db, &AppType::Claude)
            .unwrap()
            .as_deref(),
        Some("p2")
    );

    let resp = post_json(&h, actions[1].0, &auth, json!({})).await;
    assert_eq!(resp.status(), 200);
    assert!(sink.has("proxy-state-changed"));
    // Paused: model calls get 503, the dashboard keeps working.
    let bearer = format!("Bearer {}", admin.key);
    let resp = h
        .post_messages_with_headers(SIMPLE_REQUEST, &[("authorization", &bearer)])
        .await;
    assert_eq!(resp.status(), 503);
    assert_eq!(get(&h, "/ui/api/summary", &auth).await.status(), 200);
    let resp = post_json(&h, actions[2].0, &auth, json!({})).await;
    assert_eq!(resp.status(), 200);
    let resp = h
        .post_messages_with_headers(SIMPLE_REQUEST, &[("authorization", &bearer)])
        .await;
    assert_eq!(resp.status(), 200);

    let resp = post_json(&h, actions[3].0, &auth, json!({})).await;
    assert_eq!(resp.status(), 200);
    assert!(sink.has("activity-recorded"));

    // One activity event per action, naming the key.
    let recorded: Vec<_> =
        h.db.list_activity(50)
            .unwrap()
            .into_iter()
            .filter(|e| e.kind == "remote_action")
            .collect();
    assert_eq!(recorded.len(), 4);
    assert!(recorded.iter().all(|e| e.payload["client"] == "admin"));
    crate::proxy::remote::clear_action_context();
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn the_legacy_token_keeps_working_as_a_key_named_legacy() {
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, anthropic_message("hi")));
    let url = upstream.clone().serve().await;
    let h = remote_harness(&url).await;
    let token = crate::proxy::access::get_or_create_remote_access_token(&h.db).unwrap();
    let resp = h
        .post_messages_with_headers(SIMPLE_REQUEST, &[("x-api-key", &token)])
        .await;
    assert_eq!(resp.status(), 200);
    let name = wait_for(|| {
        let conn = h.db.conn.lock().unwrap();
        conn.query_row("SELECT client_key_name FROM proxy_request_logs", [], |r| {
            r.get::<_, Option<String>>(0)
        })
        .ok()
        .flatten()
    })
    .await;
    assert_eq!(name, "legacy");
    client_keys::revoke_key(&h.db, client_keys::LEGACY_NAME).unwrap();
    let resp = h
        .post_messages_with_headers(SIMPLE_REQUEST, &[("x-api-key", &token)])
        .await;
    assert_eq!(resp.status(), 401);
    h.shutdown().await;
}

#[tokio::test]
#[serial]
async fn loopback_clients_without_require_key_are_unchanged() {
    let upstream = MockUpstream::default();
    upstream.push(MockResponse::Json(200, anthropic_message("hi")));
    let url = upstream.clone().serve().await;
    let h = Harness::claude(&[("p1", &url)], false).await;
    assert_eq!(h.post_messages(SIMPLE_REQUEST).await.status(), 200);
    // Local usage rows have no key name.
    wait_for(|| (count_rows(&h.db, "SELECT COUNT(*) FROM proxy_request_logs") > 0).then_some(()))
        .await;
    assert_eq!(
        count_rows(
            &h.db,
            "SELECT COUNT(*) FROM proxy_request_logs WHERE client_key_name IS NOT NULL"
        ),
        0
    );
    // This process holds the database's proxy lock; it is not "elsewhere".
    assert!(crate::proxy::instance_lock::running_elsewhere().is_none());
    h.shutdown().await;
}
