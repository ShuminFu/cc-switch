use super::*;
use axum::http::HeaderValue;

fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
    let mut h = HeaderMap::new();
    for (k, v) in pairs {
        h.insert(
            axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
            HeaderValue::from_str(v).unwrap(),
        );
    }
    h
}

#[test]
fn cli_style_request_passes() {
    let h = headers(&[
        ("host", "127.0.0.1:15721"),
        ("content-type", "application/json"),
    ]);
    assert_eq!(check_request("127.0.0.1", &Method::POST, &h), Ok(()));
    let h = headers(&[("host", "localhost:15721")]);
    assert_eq!(check_request("127.0.0.1", &Method::POST, &h), Ok(()));
    let h = headers(&[("host", "[::1]:15721")]);
    assert_eq!(check_request("127.0.0.1", &Method::POST, &h), Ok(()));
}

#[test]
fn dns_rebinding_host_is_rejected() {
    let h = headers(&[("host", "evil.example:15721")]);
    assert_eq!(
        check_request("127.0.0.1", &Method::POST, &h),
        Err(GuardRejection::ForeignHost)
    );
}

#[test]
fn lan_bind_skips_host_check() {
    let h = headers(&[("host", "192.168.1.10:15721")]);
    assert_eq!(check_request("0.0.0.0", &Method::POST, &h), Ok(()));
}

#[test]
fn browser_origin_is_rejected() {
    let h = headers(&[
        ("host", "127.0.0.1:15721"),
        ("origin", "https://evil.example"),
    ]);
    assert_eq!(
        check_request("127.0.0.1", &Method::POST, &h),
        Err(GuardRejection::CrossOrigin)
    );
    let h = headers(&[("host", "127.0.0.1:15721"), ("origin", "null")]);
    assert_eq!(
        check_request("127.0.0.1", &Method::POST, &h),
        Err(GuardRejection::CrossOrigin)
    );
    let h = headers(&[
        ("host", "127.0.0.1:15721"),
        ("sec-fetch-site", "cross-site"),
    ]);
    assert_eq!(
        check_request("127.0.0.1", &Method::GET, &h),
        Err(GuardRejection::CrossOrigin)
    );
}

#[test]
fn loopback_and_non_web_origins_pass() {
    let h = headers(&[
        ("host", "127.0.0.1:15721"),
        ("origin", "http://localhost:5173"),
    ]);
    assert_eq!(check_request("127.0.0.1", &Method::POST, &h), Ok(()));
    let h = headers(&[
        ("host", "127.0.0.1:15721"),
        ("origin", "vscode-webview://abc"),
    ]);
    assert_eq!(check_request("127.0.0.1", &Method::POST, &h), Ok(()));
}

#[test]
fn simple_content_types_are_rejected_on_post() {
    for ct in [
        "text/plain",
        "text/plain;charset=UTF-8",
        "application/x-www-form-urlencoded",
        "multipart/form-data; boundary=x",
    ] {
        let h = headers(&[("host", "127.0.0.1:15721"), ("content-type", ct)]);
        assert_eq!(
            check_request("127.0.0.1", &Method::POST, &h),
            Err(GuardRejection::SimpleContentType),
            "{ct}"
        );
    }
    // GET 不受影响
    let h = headers(&[("host", "127.0.0.1:15721"), ("content-type", "text/plain")]);
    assert_eq!(check_request("127.0.0.1", &Method::GET, &h), Ok(()));
}

#[test]
fn constant_time_eq_works() {
    assert!(constant_time_eq(b"abc", b"abc"));
    assert!(!constant_time_eq(b"abc", b"abd"));
    assert!(!constant_time_eq(b"abc", b"ab"));
}

#[test]
fn loopback_listen_detection() {
    assert!(is_loopback_listen_address("127.0.0.1"));
    assert!(is_loopback_listen_address("localhost"));
    assert!(is_loopback_listen_address("::1"));
    assert!(!is_loopback_listen_address("0.0.0.0"));
    assert!(!is_loopback_listen_address("192.168.1.2"));
}

// ─── SEC-09 ───────────────────────────────────────────────

use crate::database::Database;
use std::sync::Arc;
use tower::Service;

struct GuardHarness {
    db: Arc<Database>,
    state: ProxyState,
    _server: crate::proxy::server::ProxyServer,
}

async fn harness() -> GuardHarness {
    let db = Arc::new(Database::memory().unwrap());
    access_token::set_lan_clients_enabled(&db, true).unwrap();
    let config = db.get_proxy_config().unwrap();
    let server = crate::proxy::server::ProxyServer::new(config, db.clone(), None);
    let state = server.state().clone();
    GuardHarness {
        db,
        state,
        _server: server,
    }
}

fn router(state: &ProxyState) -> axum::Router {
    axum::Router::new()
        .route("/v1/messages", axum::routing::post(|| async { "ok" }))
        // Stands in for the Desktop gateway handlers: same token check.
        .route(
            "/claude-desktop/v1/messages",
            axum::routing::post(
                |State(state): State<ProxyState>, headers: HeaderMap| async move {
                    match crate::proxy::handlers::validate_claude_desktop_gateway_auth(
                        &state, &headers,
                    ) {
                        Ok(()) => StatusCode::OK,
                        Err(_) => StatusCode::UNAUTHORIZED,
                    }
                },
            ),
        )
        .layer(axum::middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state.clone())
}

async fn call(
    state: &ProxyState,
    peer: &str,
    token: &str,
    content_length: Option<u64>,
) -> StatusCode {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri("/v1/messages")
        .header(header::HOST, "127.0.0.1:15721")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-api-key", token);
    if let Some(len) = content_length {
        builder = builder.header(header::CONTENT_LENGTH, len);
    }
    let mut req = builder.body(Body::from("{}")).unwrap();
    req.extensions_mut().insert(PeerAddr(peer.parse().unwrap()));
    let mut router = router(state);
    router.call(req).await.unwrap().status()
}

#[tokio::test]
async fn bad_tokens_from_one_peer_are_throttled_and_logged_once() {
    let h = harness().await;
    let peer = "192.168.1.50:50000";
    let mut statuses = Vec::new();
    for i in 0..100 {
        statuses.push(call(&h.state, peer, &format!("ccs-client-guess-{i}"), None).await);
    }
    let unauthorized = statuses
        .iter()
        .filter(|s| **s == StatusCode::UNAUTHORIZED)
        .count();
    let throttled = statuses
        .iter()
        .filter(|s| **s == StatusCode::TOO_MANY_REQUESTS)
        .count();
    assert_eq!(unauthorized, FAILURES_BEFORE_BACKOFF as usize);
    assert_eq!(throttled, 100 - FAILURES_BEFORE_BACKOFF as usize);
    assert_eq!(
        h.state.guard.logged_rejections(),
        1,
        "one warning per window"
    );
    // Throttled requests never reach the token check (no extra DB reads).
    assert_eq!(h.state.guard.token_loads(), 1);
    // Other devices are not affected.
    assert_eq!(
        call(&h.state, "192.168.1.51:50000", "wrong", None).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn accepted_tokens_follow_changes_without_a_restart() {
    let h = harness().await;
    let peer = "192.168.1.60:40000";
    let client = access_token::create_client_token(&h.db, "Laptop").unwrap();
    assert_eq!(
        call(&h.state, peer, &client.token, None).await,
        StatusCode::OK
    );
    let loads = h.state.guard.token_loads();
    for _ in 0..10 {
        assert_eq!(
            call(&h.state, peer, &client.token, None).await,
            StatusCode::OK
        );
    }
    assert_eq!(h.state.guard.token_loads(), loads, "served from the cache");

    access_token::revoke_client_token(&h.db, &client.id).unwrap();
    assert_eq!(
        call(&h.state, peer, &client.token, None).await,
        StatusCode::UNAUTHORIZED
    );
    let second = access_token::create_client_token(&h.db, "Phone").unwrap();
    assert_eq!(
        call(&h.state, peer, &second.token, None).await,
        StatusCode::OK
    );
    access_token::set_lan_clients_enabled(&h.db, false).unwrap();
    assert_eq!(
        call(&h.state, peer, &second.token, None).await,
        StatusCode::FORBIDDEN
    );

    // The device's last use is reported for the UI.
    let listed = access_token::list_client_tokens_with_usage(&h.db).unwrap();
    let phone = listed.iter().find(|t| t.id == second.id).unwrap();
    assert_eq!(phone.last_peer.as_deref(), Some("192.168.1.60"));
    assert!(phone.last_used_at.is_some());
}

/// SEC-09: while the HTTPS listener runs, other devices are refused on
/// plain HTTP and accepted over TLS; this machine is not affected.
#[tokio::test]
async fn remote_peers_must_use_tls_while_the_https_listener_runs() {
    let h = harness().await;
    let client = access_token::create_client_token(&h.db, "Laptop").unwrap();
    let peer = "192.168.1.80:1";
    assert_eq!(
        call(&h.state, peer, &client.token, None).await,
        StatusCode::OK
    );
    h.state
        .lan_tls_port
        .store(15722, std::sync::atomic::Ordering::Release);
    assert_eq!(
        call(&h.state, peer, &client.token, None).await,
        StatusCode::FORBIDDEN
    );
    let mut req = Request::builder()
        .method(Method::POST)
        .uri("/v1/messages")
        .header(header::HOST, "127.0.0.1:15721")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-api-key", &client.token)
        .body(Body::from("{}"))
        .unwrap();
    req.extensions_mut().insert(PeerAddr(peer.parse().unwrap()));
    req.extensions_mut().insert(crate::proxy::server::ViaTls);
    assert_eq!(
        router(&h.state).call(req).await.unwrap().status(),
        StatusCode::OK
    );
    let install = access_token::get_or_create_install_token(&h.db).unwrap();
    assert_eq!(
        call(&h.state, "127.0.0.1:1", &install, None).await,
        StatusCode::OK
    );
}

#[tokio::test]
async fn remote_peers_get_a_smaller_body_limit() {
    let h = harness().await;
    let client = access_token::create_client_token(&h.db, "Laptop").unwrap();
    let too_big = Some(REMOTE_BODY_LIMIT as u64 + 1);
    assert_eq!(
        call(&h.state, "192.168.1.70:1", &client.token, too_big).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    // The declared length is not enforced for this machine.
    let install = access_token::get_or_create_install_token(&h.db).unwrap();
    assert_ne!(
        call(&h.state, "127.0.0.1:1", &install, too_big).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

/// A Claude Desktop gateway request (Bearer gateway token) from `peer`.
async fn call_desktop(
    state: &ProxyState,
    peer: &str,
    bearer: &str,
    content_length: Option<u64>,
    via_tls: bool,
) -> StatusCode {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri("/claude-desktop/v1/messages")
        .header(header::HOST, "192.168.1.2:15721")
        .header(header::CONTENT_TYPE, "application/json")
        // Electron renderers send an Origin: still allowed on these routes.
        .header(header::ORIGIN, "https://claude.ai")
        .header(header::AUTHORIZATION, format!("Bearer {bearer}"));
    if let Some(len) = content_length {
        builder = builder.header(header::CONTENT_LENGTH, len);
    }
    let mut req = builder.body(Body::from("{}")).unwrap();
    req.extensions_mut().insert(PeerAddr(peer.parse().unwrap()));
    if via_tls {
        req.extensions_mut().insert(crate::proxy::server::ViaTls);
    }
    router(state).call(req).await.unwrap().status()
}

/// SEC-09: the `/claude-desktop/*` routes keep their own token check (and
/// accept a browser Origin), but remote peers get the same LAN rules as
/// every other route: bad-token backoff, the body limit and HTTPS only.
#[tokio::test]
async fn desktop_gateway_routes_follow_the_remote_peer_rules() {
    let h = harness().await;
    let gateway = crate::claude_desktop_config::get_or_create_gateway_token(&h.db).unwrap();
    let peer = "192.168.1.90:1";
    assert_eq!(
        call_desktop(&h.state, peer, &gateway, None, false).await,
        StatusCode::OK
    );

    // Body limit.
    let too_big = Some(REMOTE_BODY_LIMIT as u64 + 1);
    assert_eq!(
        call_desktop(&h.state, peer, &gateway, too_big, false).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );

    // Bad gateway tokens back the peer off.
    let mut statuses = Vec::new();
    for i in 0..20 {
        statuses.push(call_desktop(&h.state, peer, &format!("ccs-guess-{i}"), None, false).await);
    }
    let unauthorized = statuses
        .iter()
        .filter(|s| **s == StatusCode::UNAUTHORIZED)
        .count();
    assert_eq!(
        unauthorized, FAILURES_BEFORE_BACKOFF as usize,
        "{statuses:?}"
    );
    assert_eq!(
        call_desktop(&h.state, peer, &gateway, None, false).await,
        StatusCode::TOO_MANY_REQUESTS,
        "even the right token waits out the backoff"
    );

    // HTTPS only while the TLS listener runs (another device, not throttled).
    let other = "192.168.1.91:1";
    h.state
        .lan_tls_port
        .store(15722, std::sync::atomic::Ordering::Release);
    assert_eq!(
        call_desktop(&h.state, other, &gateway, None, false).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call_desktop(&h.state, other, &gateway, None, true).await,
        StatusCode::OK
    );

    // This machine is not affected by any of it.
    for i in 0..20 {
        assert_eq!(
            call_desktop(&h.state, "127.0.0.1:1", &format!("bad-{i}"), None, false).await,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        call_desktop(&h.state, "127.0.0.1:1", &gateway, too_big, false).await,
        StatusCode::OK
    );
}

/// SEC-09: with "Allow other devices" off, other devices cannot use the
/// Desktop gateway either, even with its token; this machine still can.
#[tokio::test]
async fn desktop_gateway_refuses_remote_peers_while_lan_clients_are_disabled() {
    let h = harness().await;
    let gateway = crate::claude_desktop_config::get_or_create_gateway_token(&h.db).unwrap();
    let peer = "192.168.1.95:1";
    assert_eq!(
        call_desktop(&h.state, peer, &gateway, None, false).await,
        StatusCode::OK
    );
    access_token::set_lan_clients_enabled(&h.db, false).unwrap();
    assert_eq!(
        call_desktop(&h.state, peer, &gateway, None, false).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call_desktop(&h.state, "127.0.0.1:1", &gateway, None, false).await,
        StatusCode::OK
    );
    access_token::set_lan_clients_enabled(&h.db, true).unwrap();
    assert_eq!(
        call_desktop(&h.state, peer, &gateway, None, false).await,
        StatusCode::OK
    );
}

/// SEC-09: an IPv6 host can use any address of its /64, so failures are
/// counted per /64 (IPv4-mapped addresses count as their IPv4 address).
#[tokio::test]
async fn ipv6_peers_are_throttled_per_slash_64() {
    let h = harness().await;
    for i in 0..FAILURES_BEFORE_BACKOFF {
        let peer = format!("[2001:db8:1:2::{:x}]:1", 0x10 + i);
        assert_eq!(
            call(&h.state, &peer, "wrong", None).await,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        call(&h.state, "[2001:db8:1:2:ffff::1]:1", "wrong", None).await,
        StatusCode::TOO_MANY_REQUESTS,
        "same /64, new address"
    );
    assert_eq!(
        call(&h.state, "[2001:db8:1:3::10]:1", "wrong", None).await,
        StatusCode::UNAUTHORIZED,
        "another /64 is not affected"
    );
    assert_eq!(h.state.guard.tracked_peers(), 2);

    assert_eq!(
        peer_key("::ffff:192.168.1.5".parse().unwrap()),
        "192.168.1.5".parse::<std::net::IpAddr>().unwrap()
    );
    assert_eq!(
        peer_key("2001:db8:1:2:aaaa:bbbb:cccc:dddd".parse().unwrap()),
        "2001:db8:1:2::".parse::<std::net::IpAddr>().unwrap()
    );
}

/// SEC-09: the per-peer failure map is bounded; evicting entries for a
/// flood of new addresses never lifts a throttled peer's backoff.
#[test]
fn per_peer_failures_are_bounded() {
    let guard = GuardState::default();
    let now = std::time::Instant::now();
    let throttled: std::net::IpAddr = "10.0.0.1".parse().unwrap();
    for _ in 0..FAILURES_BEFORE_BACKOFF {
        guard.record_failure(throttled, now);
    }
    assert!(guard.is_throttled(throttled, now));
    for i in 0..(MAX_TRACKED_PEERS as u32 + 1000) {
        let ip = std::net::IpAddr::V4(std::net::Ipv4Addr::from(0x0b00_0000 + i));
        guard.record_failure(ip, now);
        assert!(guard.tracked_peers() <= MAX_TRACKED_PEERS);
    }
    assert_eq!(guard.tracked_peers(), MAX_TRACKED_PEERS);
    assert!(guard.is_throttled(throttled, now), "backoff kept");

    // Expired entries are the first to go.
    let later = now + FAILURE_WINDOW + std::time::Duration::from_secs(1);
    guard.record_failure("12.0.0.1".parse().unwrap(), later);
    assert!(guard.tracked_peers() < MAX_TRACKED_PEERS);
}
