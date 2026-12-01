//! Router-level tests of the dashboard (MO-03 / MO-04). The full HTTP path
//! (access check, cookies, 401/403) is covered by `e2e_tests/remote.rs`.

use std::sync::Arc;

use axum::body::Body;
use http::Request;
use serde_json::{json, Value};

/// `tower::ServiceExt::oneshot` without tower's `util` feature.
trait Oneshot {
    async fn oneshot(
        self,
        req: Request<Body>,
    ) -> Result<axum::response::Response, std::convert::Infallible>;
}

impl Oneshot for axum::Router {
    async fn oneshot(
        mut self,
        req: Request<Body>,
    ) -> Result<axum::response::Response, std::convert::Infallible> {
        tower::Service::call(&mut self, req).await
    }
}

use super::*;
use crate::database::Database;
use crate::provider::Provider;
use crate::proxy::client_keys::{self, AuthSource, Presented};
use crate::proxy::server::{build_router, ProxyServer, ProxySharedState};

const SECRET: &str = "sk-ant-SECRET-never-leak-1234567890";

fn state_with(db: Arc<Database>) -> ProxyState {
    let server = ProxyServer::with_shared_state(
        crate::proxy::types::ProxyConfig::default(),
        db.clone(),
        None,
        ProxySharedState::new(db),
    );
    server.state().clone()
}

/// A database full of secrets in every place a careless endpoint could
/// copy from: provider settings, request bodies, error texts, activity
/// payloads, client keys.
fn seeded_db() -> (Arc<Database>, String) {
    let db = Arc::new(Database::memory().unwrap());
    let provider = Provider::with_id(
        "p1".into(),
        "Main".into(),
        json!({"env": {"ANTHROPIC_AUTH_TOKEN": SECRET, "ANTHROPIC_BASE_URL": "https://up.example"}}),
        None,
    );
    db.save_provider("claude", &provider).unwrap();
    db.set_current_provider("claude", "p1").unwrap();
    {
        let conn = db.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO proxy_request_logs (request_id, provider_id, app_type, model,
                latency_ms, status_code, error_message, created_at, client_key_name, capture_id)
             VALUES ('r1', 'p1', 'claude', 'claude-x', 12, 401, ?1, strftime('%s','now'), 'laptop', 'c1')",
            [format!("upstream said: invalid x-api-key {SECRET}")],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO proxy_request_bodies (capture_id, app_type, endpoint, request_body,
                response_body, created_at)
             VALUES ('c1', 'claude', '/v1/messages', ?1, ?1, strftime('%s','now'))",
            [format!("{{\"authorization\":\"Bearer {SECRET}\"}}")],
        )
        .unwrap();
    }
    db.insert_activity(
        "sync_failed",
        Some("claude"),
        &json!({"providerName": "Main", "error": format!("token {SECRET} rejected")}),
        1,
    )
    .unwrap();
    let key = client_keys::create_key(&db, "laptop", &["read".into(), "control".into()])
        .unwrap()
        .key;
    set_dashboard_enabled(&db, true).unwrap();
    (db, key)
}

fn identity_for(db: &Database, key: &str, source: AuthSource) -> ClientIdentity {
    client_keys::authenticate(
        db,
        &[Presented {
            value: key.into(),
            source,
        }],
        None,
    )
    .unwrap()
}

async fn get(state: &ProxyState, path: &str, identity: Option<ClientIdentity>) -> (u16, String) {
    let mut req = Request::get(path).body(Body::empty()).unwrap();
    if let Some(id) = identity {
        req.extensions_mut().insert(Arc::new(id));
    }
    let resp = build_router(state.clone()).oneshot(req).await.unwrap();
    let status = resp.status().as_u16();
    let csp = resp
        .headers()
        .get(http::header::CONTENT_SECURITY_POLICY)
        .map(|v| v.to_str().unwrap().to_string());
    let body = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    if status == 200 {
        assert!(
            csp.unwrap_or_default().contains("default-src 'none'"),
            "{path}"
        );
    }
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn json_endpoints_never_return_bodies_keys_or_headers() {
    let (db, key) = seeded_db();
    let state = state_with(db.clone());
    let id = identity_for(&db, &key, AuthSource::Header);
    let key_hash = client_keys::hash_key(&key);
    for path in [
        "/ui/api/summary",
        "/ui/api/budgets",
        "/ui/api/providers",
        "/ui/api/requests",
        "/ui/api/alerts",
        "/ui/api/session",
    ] {
        let (status, body) = get(&state, path, Some(id.clone())).await;
        assert_eq!(status, 200, "{path}: {body}");
        for forbidden in [
            SECRET,
            key.as_str(),
            key_hash.as_str(),
            "authorization",
            "x-api-key",
            "request_body",
            "requestBody",
            "settingsConfig",
            "ANTHROPIC_AUTH_TOKEN",
            "errorMessage",
        ] {
            assert!(
                !body.contains(forbidden),
                "{path} leaked {forbidden}: {body}"
            );
        }
    }
    // The useful parts are there.
    let (_, requests) = get(&state, "/ui/api/requests", Some(id.clone())).await;
    let rows: Value = serde_json::from_str(&requests).unwrap();
    assert_eq!(rows[0]["client"], "laptop");
    assert_eq!(rows[0]["providerName"], "Main");
    assert_eq!(rows[0]["status"], 401);
    let (_, providers) = get(&state, "/ui/api/providers", Some(id.clone())).await;
    assert!(providers.contains("\"current\":true"), "{providers}");
    let (_, alerts) = get(&state, "/ui/api/alerts", Some(id)).await;
    assert!(
        alerts.contains("Main") && alerts.contains("\"unread\":1"),
        "{alerts}"
    );
}

#[tokio::test]
async fn dashboard_is_404_when_off_and_refuses_unauthenticated_router_calls() {
    let (db, key) = seeded_db();
    let state = state_with(db.clone());
    let id = identity_for(&db, &key, AuthSource::Header);
    assert_eq!(get(&state, "/ui/", Some(id.clone())).await.0, 200);
    assert_eq!(get(&state, "/ui/api/summary", None).await.0, 401);
    set_dashboard_enabled(&db, false).unwrap();
    for path in ["/ui/", "/ui/login", "/ui/app.js", "/ui/api/summary"] {
        assert_eq!(get(&state, path, Some(id.clone())).await.0, 404, "{path}");
    }
}

#[tokio::test]
async fn local_clients_must_use_an_ip_or_localhost_host() {
    let (db, _) = seeded_db();
    let state = state_with(db);
    let mut req = Request::get("/ui/api/summary")
        .header(http::header::HOST, "rebind.attacker.test:15721")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(Arc::new(ClientIdentity::local()));
    let resp = build_router(state).oneshot(req).await.unwrap();
    assert_eq!(resp.status(), 403);
}

#[tokio::test]
async fn cookie_sessions_need_the_csrf_token_for_actions() {
    let (db, key) = seeded_db();
    let state = state_with(db.clone());
    let id = identity_for(&db, &key, AuthSource::Cookie);
    let post = |csrf: Option<String>, origin: Option<&'static str>| {
        let mut b =
            Request::post("/ui/api/actions/pause").header(http::header::HOST, "192.168.1.5:15721");
        if let Some(c) = csrf {
            b = b.header(actions::CSRF_HEADER, c);
        }
        if let Some(o) = origin {
            b = b.header(http::header::ORIGIN, o);
        }
        let mut req = b.body(Body::empty()).unwrap();
        req.extensions_mut().insert(Arc::new(id.clone()));
        req
    };
    let router = build_router(state.clone());
    let resp = router.clone().oneshot(post(None, None)).await.unwrap();
    assert_eq!(resp.status(), 403);
    let resp = router
        .clone()
        .oneshot(post(Some(id.csrf_token()), Some("http://evil.example")))
        .await
        .unwrap();
    assert_eq!(resp.status(), 403);
    assert!(!state.remote.is_paused());
    let resp = router
        .oneshot(post(
            Some(id.csrf_token()),
            Some("http://192.168.1.5:15721"),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert!(state.remote.is_paused());
}
