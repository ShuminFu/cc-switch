//! EX-04: a fake OAuth-protected MCP server goes from "needs sign-in" to
//! healthy after the browser sign-in.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use serde_json::json;

use super::*;
use crate::app_config::{McpApps, McpServer};
use crate::services::mcp_health::{self, McpHealthStatus};

#[derive(Default)]
struct Fake {
    base: String,
    challenge: Option<String>,
    redirect_uri: Option<String>,
    issued: Vec<String>,
    registrations: usize,
}

type Shared = Arc<Mutex<Fake>>;

fn valid(shared: &Shared, headers: &HeaderMap) -> bool {
    let token = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    shared.lock().unwrap().issued.iter().any(|t| t == token)
}

async fn mcp(State(s): State<Shared>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if !valid(&s, &headers) {
        let base = s.lock().unwrap().base.clone();
        return (
            StatusCode::UNAUTHORIZED,
            [(
                "WWW-Authenticate",
                format!(
                    "Bearer realm=\"fake\", resource_metadata=\"{base}/.well-known/oauth-protected-resource/mcp\", scope=\"mcp:tools\""
                ),
            )],
        )
            .into_response();
    }
    let id = body.get("id").cloned().unwrap_or(Value::Null);
    match body.get("method").and_then(Value::as_str) {
        Some("initialize") => Json(json!({"jsonrpc": "2.0", "id": id, "result": {
            "protocolVersion": "2025-06-18", "capabilities": {"tools": {}},
            "serverInfo": {"name": "fake-oauth", "version": "1"}}}))
        .into_response(),
        Some("tools/list") => Json(json!({"jsonrpc": "2.0", "id": id,
            "result": {"tools": [{"name": "search"}, {"name": "fetch"}]}}))
        .into_response(),
        _ => StatusCode::ACCEPTED.into_response(),
    }
}

async fn resource_metadata(State(s): State<Shared>) -> Json<Value> {
    let base = s.lock().unwrap().base.clone();
    Json(json!({"resource": format!("{base}/mcp"), "authorization_servers": [base]}))
}

async fn as_metadata(State(s): State<Shared>) -> Json<Value> {
    let base = s.lock().unwrap().base.clone();
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/authorize"),
        "token_endpoint": format!("{base}/token"),
        "registration_endpoint": format!("{base}/register"),
        "code_challenge_methods_supported": ["S256"],
    }))
}

async fn register(State(s): State<Shared>, Json(body): Json<Value>) -> Json<Value> {
    let mut f = s.lock().unwrap();
    f.registrations += 1;
    f.redirect_uri = body["redirect_uris"][0].as_str().map(str::to_string);
    Json(json!({"client_id": "client-1"}))
}

async fn authorize(State(s): State<Shared>, Query(q): Query<HashMap<String, String>>) -> Response {
    let mut f = s.lock().unwrap();
    assert_eq!(q.get("client_id").map(String::as_str), Some("client-1"));
    assert_eq!(
        q.get("code_challenge_method").map(String::as_str),
        Some("S256")
    );
    assert_eq!(q.get("scope").map(String::as_str), Some("mcp:tools"));
    assert_eq!(q.get("resource"), Some(&format!("{}/mcp", f.base)));
    assert_eq!(q.get("redirect_uri"), f.redirect_uri.as_ref());
    f.challenge = q.get("code_challenge").cloned();
    let target = format!(
        "{}?code=the-code&state={}",
        q["redirect_uri"],
        q.get("state").cloned().unwrap_or_default()
    );
    Redirect::to(&target).into_response()
}

async fn token(State(s): State<Shared>, Form(form): Form<HashMap<String, String>>) -> Response {
    let mut f = s.lock().unwrap();
    let grant = form.get("grant_type").map(String::as_str);
    let ok = match grant {
        Some("authorization_code") => {
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            let expected = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(sha2::Sha256::digest(verifier.as_bytes()));
            form.get("code").map(String::as_str) == Some("the-code")
                && f.challenge.as_deref() == Some(expected.as_str())
        }
        Some("refresh_token") => form.get("refresh_token").map(String::as_str) == Some("refresh-1"),
        _ => false,
    };
    if !ok {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_grant"})),
        )
            .into_response();
    }
    let access = format!("access-{}", f.issued.len() + 1);
    f.issued.push(access.clone());
    // The first token expires at once, so the next check has to refresh.
    let expires_in = if grant == Some("authorization_code") {
        0
    } else {
        3600
    };
    Json(json!({"access_token": access, "token_type": "Bearer",
                "expires_in": expires_in, "refresh_token": "refresh-1"}))
    .into_response()
}

async fn start_fake() -> (String, Shared) {
    let shared: Shared = Arc::default();
    let app = Router::new()
        .route("/mcp", post(mcp))
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(resource_metadata),
        )
        .route("/.well-known/oauth-authorization-server", get(as_metadata))
        .route("/register", post(register))
        .route("/authorize", get(authorize))
        .route("/token", post(token))
        .with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    shared.lock().unwrap().base = base.clone();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (base, shared)
}

/// The "browser": follows the authorization redirect to the loopback callback.
fn browser(url: String) -> Result<(), String> {
    tokio::spawn(async move {
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let resp = client.get(&url).send().await.expect("browser request");
        assert!(
            resp.status().is_success(),
            "callback page: {}",
            resp.status()
        );
        let page = resp.text().await.unwrap();
        assert!(page.contains("Signed in"));
    });
    Ok(())
}

#[tokio::test]
async fn oauth_server_needs_sign_in_then_is_healthy() {
    crate::secrets::install_memory_for_tests();
    let (base, fake) = start_fake().await;
    let db = Database::memory().unwrap();
    db.save_mcp_server(&McpServer {
        id: "fake".into(),
        name: "Fake".into(),
        server: json!({"type": "http", "url": format!("{base}/mcp")}),
        apps: McpApps::default(),
        description: None,
        homepage: None,
        docs: None,
        tags: Vec::new(),
    })
    .unwrap();

    // 1. Without a token: reachable, but it needs a sign-in (not "failed").
    let r = mcp_health::check_configured(&db, "fake").await.unwrap();
    assert_eq!(r.status, McpHealthStatus::NeedsSignIn, "{r:?}");

    // 2. Browser sign-in: discovery, registration, PKCE, loopback callback.
    sign_in(&db, "fake", browser, Duration::from_secs(20))
        .await
        .unwrap();
    assert_eq!(fake.lock().unwrap().registrations, 1);

    // The tokens are kept in the keychain, not in the database.
    let raw = db.get_setting("mcp_oauth.fake").unwrap().unwrap();
    assert!(
        !raw.contains("access-1") && !raw.contains("refresh-1"),
        "{raw}"
    );
    assert!(raw.contains(crate::secrets::REF_PREFIX));
    // ... and never reach the server spec (live configs).
    let spec = &db.get_all_mcp_servers().unwrap()["fake"].server;
    assert!(spec.get("headers").is_none());

    // 3. Healthy now; the expired first token is refreshed on the way.
    let r = mcp_health::check_configured(&db, "fake").await.unwrap();
    assert_eq!(r.status, McpHealthStatus::Ok, "{r:?}");
    assert_eq!(r.server_name.as_deref(), Some("fake-oauth"));
    assert_eq!(r.tools, ["search", "fetch"]);
    assert_eq!(load(&db, "fake").unwrap().access_token, "access-2");

    // 4. Signing out returns to "needs sign-in".
    sign_out(&db, "fake").unwrap();
    assert!(load(&db, "fake").is_none());
    let r = mcp_health::check_configured(&db, "fake").await.unwrap();
    assert_eq!(r.status, McpHealthStatus::NeedsSignIn);
}

#[tokio::test]
async fn a_plain_401_is_still_a_failure_and_state_is_checked() {
    let app = Router::new().route(
        "/mcp",
        post(|| async { StatusCode::UNAUTHORIZED.into_response() }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let r = mcp_health::check(
        "plain",
        &json!({"type": "http", "url": format!("{base}/mcp")}),
        Duration::from_secs(5),
    )
    .await;
    assert_eq!(r.status, McpHealthStatus::Failed);

    // A callback with the wrong state is refused.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let waiter = tokio::spawn(async move { wait_for_code(listener, "expected").await });
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let _ = client
        .get(format!(
            "http://127.0.0.1:{port}/callback?code=c&state=forged"
        ))
        .send()
        .await;
    assert!(waiter.await.unwrap().is_err());
}

#[test]
fn challenge_parameters_are_parsed() {
    let h = r#"Bearer realm="x", resource_metadata="https://a.example/.well-known/oauth-protected-resource", scope="read write""#;
    assert!(is_bearer_challenge(h));
    assert_eq!(
        challenge_param(h, "resource_metadata").as_deref(),
        Some("https://a.example/.well-known/oauth-protected-resource")
    );
    assert_eq!(challenge_param(h, "scope").as_deref(), Some("read write"));
    assert!(!is_bearer_challenge("Basic realm=\"x\""));
    let u = url::Url::parse("https://mcp.example/v1/mcp").unwrap();
    assert_eq!(
        well_known(&u, "oauth-protected-resource"),
        "https://mcp.example/.well-known/oauth-protected-resource/v1/mcp"
    );
}
