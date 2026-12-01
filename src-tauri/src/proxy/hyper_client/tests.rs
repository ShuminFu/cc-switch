use super::*;

fn buffered_with_content_type(content_type: Option<&str>) -> ProxyResponse {
    let mut headers = http::HeaderMap::new();
    if let Some(content_type) = content_type {
        headers.insert(
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_str(content_type).unwrap(),
        );
    }
    ProxyResponse::buffered(http::StatusCode::OK, headers, Bytes::new())
}

#[test]
fn json_content_type_detection_accepts_json_suffixes() {
    assert!(buffered_with_content_type(Some("application/json; charset=utf-8")).is_json());
    assert!(buffered_with_content_type(Some("application/problem+json")).is_json());
    assert!(!buffered_with_content_type(Some("text/event-stream")).is_json());
    assert!(!buffered_with_content_type(None).is_json());
}

fn cases(names: &[&str]) -> OriginalHeaderCases {
    OriginalHeaderCases {
        cases: names
            .iter()
            .map(|n| (n.to_ascii_lowercase(), n.as_bytes().to_vec()))
            .collect(),
    }
}

fn header_map(pairs: &[(&str, &str)]) -> http::HeaderMap {
    let mut headers = http::HeaderMap::new();
    for (k, v) in pairs {
        headers.append(
            http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
            http::HeaderValue::from_str(v).unwrap(),
        );
    }
    headers
}

// QA-10: extra values of a header the client sent once used to be dropped.
#[test]
fn raw_head_keeps_every_value_of_a_repeated_header() {
    let headers = header_map(&[
        ("host", "up"),
        ("x-dup", "one"),
        ("x-dup", "two"),
        ("x-dup", "three"),
        ("x-added", "a"),
    ]);
    let head = build_raw_head(
        &http::Method::POST,
        "/v1/messages",
        &headers,
        &cases(&["Host", "X-Dup"]),
        2,
    );
    let text = String::from_utf8(head).unwrap();
    assert_eq!(
        text,
        "POST /v1/messages HTTP/1.1\r\nHost: up\r\nX-Dup: one\r\nX-Dup: two\r\nX-Dup: three\r\n\
             x-added: a\r\nContent-Length: 2\r\n\r\n"
    );
}

#[test]
fn raw_head_skips_headers_the_proxy_removed_and_keeps_client_order() {
    let headers = header_map(&[("b-second", "2"), ("a-first", "1")]);
    let head = build_raw_head(
        &http::Method::GET,
        "/",
        &headers,
        &cases(&["A-First", "Removed", "B-Second"]),
        0,
    );
    let text = String::from_utf8(head).unwrap();
    assert_eq!(
        text,
        "GET / HTTP/1.1\r\nA-First: 1\r\nB-Second: 2\r\nContent-Length: 0\r\n\r\n"
    );
}

async fn wait_for_idle_connection(port: u16) {
    for _ in 0..200 {
        if idle_raw_connections_to(port) >= 1 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

// PERF-05: sequential requests to one upstream reuse one connection, and
// every request keeps the client's header order and casing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sequential_raw_requests_reuse_one_connection() {
    use crate::proxy::test_upstream::{RawReply, RawUpstream};
    let upstream = RawUpstream::spawn(RawReply::Json).await;
    let headers = header_map(&[
        ("host", &upstream.addr.to_string()),
        ("anthropic-version", "2023-06-01"),
        ("x-api-key", "k"),
        ("content-type", "application/json"),
    ]);
    let mut extensions = http::Extensions::new();
    extensions.insert(cases(&[
        "Host",
        "Anthropic-Version",
        "X-Api-Key",
        "content-type",
    ]));
    for i in 0..10 {
        let uri: http::Uri = format!("{}/v1/messages", upstream.base_url())
            .parse()
            .unwrap();
        let resp = send_request(
            uri,
            http::Method::POST,
            headers.clone(),
            extensions.clone(),
            format!("{{\"n\":{i}}}").into_bytes(),
            None,
        )
        .await
        .expect("request");
        assert_eq!(resp.status(), http::StatusCode::OK);
        assert!(!resp.bytes().await.unwrap().is_empty());
        // The connection returns to the pool once its response is read.
        wait_for_idle_connection(upstream.addr.port()).await;
    }
    assert_eq!(upstream.connection_count(), 1, "one keep-alive connection");
    let requests = upstream.requests();
    assert_eq!(requests.len(), 10);
    let expected = format!(
            "POST /v1/messages HTTP/1.1\r\nHost: {}\r\nAnthropic-Version: 2023-06-01\r\nX-Api-Key: k\r\n\
             content-type: application/json\r\nContent-Length: 7\r\n\r\n",
            upstream.addr
        );
    for request in &requests {
        assert_eq!(request.conn, 0);
        assert_eq!(request.head, expected);
    }
}

// PERF-05: a request sent right after the previous response was read
// (without waiting for the connection to be checked in) waits for that
// connection instead of opening a second one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn back_to_back_requests_reuse_the_returning_connection() {
    use crate::proxy::test_upstream::{RawReply, RawUpstream};
    let upstream = RawUpstream::spawn(RawReply::Json).await;
    let headers = header_map(&[
        ("host", &upstream.addr.to_string()),
        ("x-api-key", "k"),
        ("content-type", "application/json"),
    ]);
    let mut extensions = http::Extensions::new();
    extensions.insert(cases(&["Host", "X-Api-Key", "content-type"]));
    for i in 0..20 {
        let uri: http::Uri = format!("{}/v1/messages", upstream.base_url())
            .parse()
            .unwrap();
        let resp = send_request(
            uri,
            http::Method::POST,
            headers.clone(),
            extensions.clone(),
            format!("{{\"n\":{i}}}").into_bytes(),
            None,
        )
        .await
        .expect("request");
        assert!(!resp.bytes().await.unwrap().is_empty());
    }
    assert_eq!(upstream.requests().len(), 20);
    assert_eq!(
        upstream.connection_count(),
        1,
        "back-to-back requests share one keep-alive connection"
    );
}

#[tokio::test]
async fn oversized_bodies_are_refused_not_buffered() {
    let body = Bytes::from(vec![b'x'; 2048]);
    let resp = ProxyResponse::streamed(
        http::StatusCode::OK,
        http::HeaderMap::new(),
        futures::stream::iter(vec![Ok(body.clone()), Ok(body)]),
    );
    let err = resp.bytes_limited(3000).await.unwrap_err();
    assert!(matches!(err, ProxyError::ForwardFailed(_)), "{err:?}");

    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::CONTENT_LENGTH,
        "999999999999".parse().unwrap(),
    );
    let resp = ProxyResponse::buffered(http::StatusCode::OK, headers, Bytes::new());
    assert!(resp.bytes().await.is_err(), "declared length over the cap");

    let ok = ProxyResponse::streamed(
        http::StatusCode::OK,
        http::HeaderMap::new(),
        futures::stream::iter(vec![
            Ok(Bytes::from_static(b"ab")),
            Ok(Bytes::from_static(b"cd")),
        ]),
    );
    assert_eq!(
        ok.bytes_limited(4).await.unwrap(),
        Bytes::from_static(b"abcd")
    );
}

#[tokio::test]
async fn connect_proxy_errors_are_reported() {
    // A "proxy" that refuses the tunnel.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for status in ["407 Proxy Authentication Required", "403 Forbidden"] {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf).await;
            let _ = s
                .write_all(format!("HTTP/1.1 {status}\r\n\r\n").as_bytes())
                .await;
        }
    });
    let proxy = format!("http://user:pw@{addr}");
    let err = connect_via_proxy(&proxy, "example.invalid", 443)
        .await
        .err()
        .expect("407");
    assert!(matches!(err, ProxyError::AuthError(_)), "{err:?}");
    let err = connect_via_proxy(&proxy, "example.invalid", 443)
        .await
        .err()
        .expect("403");
    assert!(matches!(err, ProxyError::ForwardFailed(_)), "{err:?}");
    let err = connect_via_proxy("not a url", "h", 1)
        .await
        .err()
        .expect("bad url");
    assert!(matches!(err, ProxyError::ForwardFailed(_)));
}
