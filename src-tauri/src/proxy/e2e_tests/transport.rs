//! Request transport: frame-wise parsing of many short messages (CA-15),
//! 307/308 redirects of streamed bodies (CA-16) and per-provider outbound
//! proxies and CA bundles (RT-07).

use super::harness::*;
use super::*;

use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

// ---------------------------------------------------------------------------
// CA-15
// ---------------------------------------------------------------------------

/// A Claude request made of `count` short user/assistant messages.
fn many_messages_request(count: usize, text: usize) -> Value {
    let messages: Vec<Value> = (0..count)
        .map(|i| {
            json!({
                "role": if i % 2 == 0 { "user" } else { "assistant" },
                "content": [{"type": "text", "text": format!("{i} {}", "é \"x\"\n".repeat(text / 7))}],
            })
        })
        .collect();
    json!({"model": "claude-test", "max_tokens": 16, "messages": messages, "stream": false})
}

/// CA-15 acceptance: a 50 MB request of 10,000 short messages (no string
/// long enough for the NX-01 long-string path) peaks below 1.5x the body in
/// proxy heap (it was ~2x).
#[tokio::test]
#[serial]
async fn many_short_messages_do_not_double_the_request_body() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    const BODY: usize = 50 * 1024 * 1024;
    let text = "x".repeat(BODY / 10_000 - 48);
    let messages: Vec<String> = (0..10_000)
        .map(|i| format!(r#"{{"role":"user","content":"{i} {text}"}}"#))
        .collect();
    let request = format!(
        r#"{{"model":"claude-test","max_tokens":16,"messages":[{}]}}"#,
        messages.join(",")
    );
    drop(messages);
    let len = request.len();
    let ok = plain_upstream_with(200, anthropic_message("ok"));
    let h = Harness::claude(&[("p1", &ok)], true).await;
    let (peak, status) = peak_for(&h, &request).await;
    assert_eq!(status, 200);
    h.shutdown().await;
    eprintln!(
        "CA-15 proxy peak heap: {:.1} MB for a {:.1} MB body of 10,000 messages",
        peak as f64 / 1048576.0,
        len as f64 / 1048576.0
    );
    assert!(peak < len + len / 2, "peak {peak} >= 1.5x the body {len}");
}

/// CA-15: the element-wise parse changes nothing on the wire, across
/// failover, for a multi-megabyte body of short messages.
#[tokio::test]
#[serial]
async fn many_short_messages_bytes_on_the_wire_are_unchanged() {
    let failing = MockUpstream::default();
    failing.always(MockResponse::Json(
        503,
        json!({"error": {"message": "down"}}),
    ));
    let good = MockUpstream::default();
    good.always(MockResponse::Json(200, anthropic_message("ok")));
    let failing_url = failing.clone().serve().await;
    let good_url = good.clone().serve().await;
    let h = Harness::claude(&[("p1", &failing_url), ("p2", &good_url)], true).await;

    let request = many_messages_request(3_000, 700);
    let client_bytes = serde_json::to_string(&request).unwrap();
    assert!(client_bytes.len() > 2 * 1024 * 1024);
    let expected = buffered_wire_bytes(&request);
    let resp = h.post_messages(&client_bytes).await;
    assert_eq!(resp.status(), 200);
    for upstream in [&failing, &good] {
        let bodies = upstream.raw_bodies.lock().unwrap();
        assert_eq!(bodies.len(), 1);
        assert!(
            bodies[0].as_ref() == expected.as_slice(),
            "wire bytes differ"
        );
    }
    h.shutdown().await;
}

// ---------------------------------------------------------------------------
// CA-16
// ---------------------------------------------------------------------------

/// An upstream that answers `status` with `Location: /moved<path>` for every
/// path outside `/moved`, and serves `/moved/...` normally.
async fn redirecting_upstream(status: u16) -> (String, Arc<Mutex<Vec<(String, usize)>>>) {
    let seen: Arc<Mutex<Vec<(String, usize)>>> = Arc::default();
    let log = seen.clone();
    let app = axum::Router::new()
        .fallback(
            move |method: axum::http::Method, uri: axum::http::Uri, body: Bytes| {
                let log = log.clone();
                async move {
                    if method == axum::http::Method::HEAD {
                        // Connection pre-warming (PX-13).
                        return Response::builder().status(200).body(Body::empty()).unwrap();
                    }
                    let path = uri.path().to_string();
                    log.lock().unwrap().push((path.clone(), body.len()));
                    if let Some(rest) = path.strip_prefix("/moved") {
                        let reply = if rest.contains("responses") {
                            responses_reply("redirected")
                        } else {
                            anthropic_message("redirected")
                        };
                        return Response::builder()
                            .status(200)
                            .header("content-type", "application/json")
                            .body(Body::from(reply.to_string()))
                            .unwrap();
                    }
                    Response::builder()
                        .status(status)
                        .header("location", format!("/moved{path}"))
                        .body(Body::empty())
                        .unwrap()
                }
            },
        )
        .layer(axum::extract::DefaultBodyLimit::disable());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), seen)
}

fn one_megabyte_request() -> String {
    big_request(1024 * 1024)
}

/// CA-16 acceptance: a 1 MB request (streamed in chunks, > 256 KB) to an
/// upstream that answers 307 succeeds at the target, on the raw path
/// (Anthropic provider) and on the pooled reqwest path (Responses provider),
/// and the target receives the whole body.
#[tokio::test]
#[serial]
async fn streamed_request_follows_307_and_308_redirects() {
    for status in [307, 308] {
        let (url, seen) = redirecting_upstream(status).await;
        let h = Harness::claude(&[("p1", &url)], false).await;
        let request = one_megabyte_request();
        let resp = h.post_messages(&request).await;
        assert_eq!(resp.status(), 200, "{status}");
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["content"][0]["text"], "redirected");
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(seen[1].0.starts_with("/moved/"));
        assert_eq!(seen[0].1, seen[1].1, "the body is re-sent in full");
        assert!(seen[1].1 > 1024 * 1024);
        h.shutdown().await;
    }

    let (url, seen) = redirecting_upstream(307).await;
    let h = Harness::claude_custom(&[("p1", &url)], false, responses_provider).await;
    let request = large_wire_request();
    let resp = h.post_messages(&request.to_string()).await;
    let status = resp.status();
    let text = resp.text().await.unwrap();
    assert_eq!(status, 200, "{text}");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "{seen:?}");
    assert_eq!(seen[0].1, seen[1].1);
    h.shutdown().await;
}

/// CA-16: a redirect to another origin over plain HTTP is not followed; the
/// 307 comes back as an upstream error.
#[tokio::test]
#[serial]
async fn cross_origin_http_redirect_is_not_followed() {
    let elsewhere = MockUpstream::default();
    elsewhere.always(MockResponse::Json(200, anthropic_message("wrong")));
    let elsewhere_url = elsewhere.clone().serve().await;
    let target = format!("{elsewhere_url}/v1/messages");
    let app = axum::Router::new().fallback(move || {
        let target = target.clone();
        async move {
            Response::builder()
                .status(307)
                .header("location", target)
                .body(Body::empty())
                .unwrap()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let h = Harness::claude(&[("p1", &format!("http://{addr}"))], false).await;
    let resp = h.post_messages(&one_megabyte_request()).await;
    assert_ne!(resp.status(), 200);
    assert_eq!(elsewhere.hits(), 0);
    h.shutdown().await;
}

// ---------------------------------------------------------------------------
// RT-07
// ---------------------------------------------------------------------------

/// A minimal HTTP proxy (CONNECT tunnels and plain forwarding) that records
/// each target.
async fn connect_proxy() -> (String, Arc<Mutex<Vec<String>>>) {
    let targets: Arc<Mutex<Vec<String>>> = Arc::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let log = targets.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut client, _)) = listener.accept().await else {
                return;
            };
            let log = log.clone();
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if client.read(&mut byte).await.unwrap_or(0) == 0 {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_string();
                let mut words = head.split_whitespace();
                let (Some(method), Some(target)) = (words.next(), words.next()) else {
                    return;
                };
                if method == "CONNECT" {
                    log.lock().unwrap().push(target.to_string());
                    let Ok(mut upstream) = tokio::net::TcpStream::connect(target).await else {
                        let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                        return;
                    };
                    let _ = client
                        .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                        .await;
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
                    return;
                }
                // Plain-HTTP forward proxying (absolute-form request line), as
                // reqwest does for `http://` targets.
                let Some(rest) = target.strip_prefix("http://") else {
                    return;
                };
                let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
                log.lock().unwrap().push(authority.to_string());
                let Ok(mut upstream) = tokio::net::TcpStream::connect(authority).await else {
                    return;
                };
                let rewritten = head.replacen(target, &format!("/{path}"), 1);
                if upstream.write_all(rewritten.as_bytes()).await.is_err() {
                    return;
                }
                let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
            });
        }
    });
    (format!("http://{addr}"), targets)
}

/// An HTTPS upstream with the test CA's `127.0.0.1` certificate that
/// answers every request with an Anthropic message.
async fn tls_upstream() -> (String, Arc<AtomicUsize>) {
    use rustls::pki_types::pem::PemObject;
    let _ = rustls::crypto::ring::default_provider().install_default();
    let certs =
        rustls::pki_types::CertificateDer::pem_slice_iter(super::tls_fixture::LEAF_PEM.as_bytes())
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
    let key = rustls::pki_types::PrivateKeyDer::from_pem_slice(
        super::tls_fixture::LEAF_KEY_PEM.as_bytes(),
    )
    .unwrap();
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let acceptor = acceptor.clone();
            let counter = counter.clone();
            tokio::spawn(async move {
                let Ok(tls) = acceptor.accept(tcp).await else {
                    return;
                };
                let service = hyper::service::service_fn(
                    move |req: hyper::Request<hyper::body::Incoming>| {
                        let counter = counter.clone();
                        async move {
                            use http_body_util::BodyExt;
                            let _ = req.into_body().collect().await;
                            counter.fetch_add(1, Ordering::SeqCst);
                            Ok::<_, std::convert::Infallible>(
                                hyper::Response::builder()
                                    .status(200)
                                    .header("content-type", "application/json")
                                    .body(http_body_util::Full::new(Bytes::from(
                                        anthropic_message("tls ok").to_string(),
                                    )))
                                    .unwrap(),
                            )
                        }
                    },
                );
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(hyper_util::rt::TokioIo::new(tls), service)
                    .await;
            });
        }
    });
    (format!("https://127.0.0.1:{}", addr.port()), hits)
}

fn with_route(proxy: Option<String>, ca: Option<String>) -> impl Fn(&str, &mut Provider) {
    move |id, provider| {
        if id == "p1" {
            provider.meta = Some(crate::provider::ProviderMeta {
                outbound_proxy: proxy.clone(),
                ca_bundle: ca.clone(),
                ..Default::default()
            });
        }
    }
}

/// RT-07 acceptance: with two fake upstreams, the provider that names an
/// outbound proxy reaches its upstream through a CONNECT tunnel, and the
/// other one connects directly; on the pooled reqwest path as well.
#[tokio::test]
#[serial]
async fn provider_outbound_proxy_applies_to_that_provider_only() {
    let (proxy_url, tunnels) = connect_proxy().await;
    let proxied = MockUpstream::default();
    proxied.always(MockResponse::Json(
        503,
        json!({"error": {"message": "down"}}),
    ));
    let direct = MockUpstream::default();
    direct.always(MockResponse::Json(200, anthropic_message("direct ok")));
    let proxied_url = proxied.clone().serve().await;
    let direct_url = direct.clone().serve().await;
    let h = Harness::claude_custom(
        &[("p1", &proxied_url), ("p2", &direct_url)],
        true,
        with_route(Some(proxy_url.clone()), None),
    )
    .await;
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(proxied.hits(), 1);
    assert_eq!(direct.hits(), 1);
    let host = |url: &str| url.trim_start_matches("http://").to_string();
    // Pre-warming may open the tunnel ahead of the request; either way only
    // the proxied provider's upstream is ever tunneled.
    let seen = tunnels.lock().unwrap().clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|t| *t == host(&proxied_url)), "{seen:?}");
    h.shutdown().await;
    let before = seen.len();

    // Pooled reqwest path (Responses provider): the per-provider reqwest
    // client goes through the proxy too.
    let responses = MockUpstream::default();
    responses.always(MockResponse::Json(200, responses_reply("via proxy")));
    let responses_url = responses.clone().serve().await;
    let h = Harness::claude_custom(&[("p1", &responses_url)], false, |id, provider| {
        responses_provider(id, provider);
        let meta = provider.meta.get_or_insert_with(Default::default);
        meta.outbound_proxy = Some(proxy_url.clone());
    })
    .await;
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(responses.hits(), 1);
    let seen = tunnels.lock().unwrap().clone();
    assert!(
        seen[before..].contains(&host(&responses_url)),
        "reqwest tunnels through the provider's proxy: {seen:?}"
    );
    h.shutdown().await;
    let before = seen.len();

    // `direct` bypasses any proxy.
    let h = Harness::claude_custom(
        &[("p1", &direct_url)],
        false,
        with_route(Some("direct".into()), None),
    )
    .await;
    assert_eq!(h.post_messages(SIMPLE_REQUEST).await.status(), 200);
    assert_eq!(tunnels.lock().unwrap().len(), before);
    assert!(!tunnels.lock().unwrap().contains(&host(&direct_url)));
    h.shutdown().await;
}

/// RT-07: a provider's CA bundle makes its TLS upstream trusted; without it
/// the same upstream fails certificate verification.
#[tokio::test]
#[serial]
async fn provider_ca_bundle_trusts_a_private_tls_upstream() {
    let (url, hits) = tls_upstream().await;
    let dir = tempfile::tempdir().unwrap();
    let ca = dir.path().join("corp-ca.pem");
    std::fs::write(&ca, super::tls_fixture::CERT_PEM).unwrap();
    let ca = ca.to_string_lossy().to_string();

    let h =
        Harness::claude_custom(&[("p1", &url)], false, with_route(None, Some(ca.clone()))).await;
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_eq!(resp.status(), 200);
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["content"][0]["text"], "tls ok");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    h.shutdown().await;

    let h = Harness::claude_custom(&[("p1", &url)], false, |_, _| {}).await;
    let resp = h.post_messages(SIMPLE_REQUEST).await;
    assert_ne!(resp.status(), 200, "untrusted without the CA bundle");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    h.shutdown().await;
}
