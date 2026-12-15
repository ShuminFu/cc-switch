//! Transport stage: send one finished upstream request over the right HTTP stack
//! under the request's [`TimeoutPolicy`], and read bodies with bounded memory.
//!
//! Two stacks exist: the pooled reqwest client (default) and the hyper raw-write
//! path that reproduces the client's exact header casing for native Anthropic
//! upstreams. Both get the same connect, response-header and body deadlines.

use super::timeout::{phase_timeout, remaining, TimeoutPolicy};
use crate::provider::Provider;
use crate::proxy::content_encoding::{decompress_body_with_limit, get_content_encoding};
use crate::proxy::hyper_client::{ProxyResponse, MAX_RESPONSE_BODY_BYTES};
use crate::proxy::ProxyError;
use bytes::{Bytes, BytesMut};
use futures::StreamExt;
use std::time::Duration;
use tokio::time::Instant;

/// Largest non-streaming body buffered inside the retry loop (PROXY-45). One
/// limit for every buffered upstream body: the raw read and its decompressed
/// output (response-side decompression bombs) share upstream's 128 MiB cap.
pub const MAX_BUFFERED_RESPONSE_BYTES: usize = MAX_RESPONSE_BODY_BYTES;
/// Upstream error bodies are only needed for diagnostics and rectifier matching.
pub const MAX_ERROR_BODY_BYTES: usize = 1024 * 1024;

/// A fully prepared upstream request.
#[derive(Debug)]
pub struct UpstreamRequest {
    pub url: String,
    /// Redacted form of `url` for logs and error messages (never the raw URL:
    /// gateways may carry keys in the path or query).
    pub log_target: String,
    pub method: http::Method,
    pub headers: http::HeaderMap,
    pub extensions: http::Extensions,
    /// Shared bytes: the client's own body on the passthrough path (PROXY-17).
    pub body: bytes::Bytes,
    /// The client asked for a stream (governs which deadlines apply).
    pub streaming: bool,
    /// Native Anthropic upstream: keep the client's exact header casing.
    pub preserve_exact_header_case: bool,
}

/// Which HTTP stack carries an attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportKind {
    /// Pooled reqwest client (OpenAI-style backends, SOCKS5 upstream proxies).
    PooledReqwest,
    /// Raw HTTP/1.1 write with exact header casing, CONNECT tunnel through HTTP proxies.
    HyperRaw,
}

pub fn select_transport(
    preserve_exact_header_case: bool,
    upstream_proxy_url: Option<&str>,
) -> TransportKind {
    // Only HTTP(S) proxies can carry the raw CONNECT tunnel; SOCKS proxies
    // (socks4/socks5, explicit or from the environment) go through reqwest.
    let is_socks_proxy = upstream_proxy_url.is_some_and(|u| {
        let u = u.to_ascii_lowercase();
        !(u.starts_with("http://") || u.starts_with("https://"))
    });
    if is_socks_proxy || !preserve_exact_header_case {
        TransportKind::PooledReqwest
    } else {
        TransportKind::HyperRaw
    }
}

/// Only native Anthropic upstreams fingerprint header casing; everything else
/// goes through the pooled client and avoids a TCP+TLS handshake per request.
pub(crate) fn should_preserve_exact_header_case(
    adapter_name: &str,
    provider: &Provider,
    resolved_claude_api_format: Option<&str>,
    is_copilot: bool,
) -> bool {
    if matches!(adapter_name, "Codex" | "Gemini") {
        return false;
    }

    if is_copilot || provider.is_codex_oauth() || provider.is_xai_oauth() {
        return false;
    }

    matches!(resolved_claude_api_format, None | Some("anthropic"))
}

/// Upstream send errors never carry the URL (it may hold credentials).
pub(crate) fn map_reqwest_send_error(error: reqwest::Error) -> ProxyError {
    if error.is_timeout() {
        ProxyError::Timeout(format!(
            "upstream request timed out: {}",
            error.without_url()
        ))
    } else if error.is_connect() {
        ProxyError::ForwardFailed(format!("upstream connect failed: {}", error.without_url()))
    } else {
        ProxyError::ForwardFailed(format!(
            "upstream request send failed: {}",
            error.without_url()
        ))
    }
}

/// Send `request` and wait for the response headers.
///
/// Returns the response and the instant the attempt started, from which the
/// first-byte / total deadlines are measured.
pub async fn send(
    request: UpstreamRequest,
    policy: &TimeoutPolicy,
    upstream_proxy_url: Option<&str>,
) -> Result<(ProxyResponse, Instant), ProxyError> {
    let started = Instant::now();
    let header_timeout = policy.response_headers(request.streaming);
    let kind = select_transport(request.preserve_exact_header_case, upstream_proxy_url);
    let response = match kind {
        TransportKind::PooledReqwest => {
            log::debug!(
                "[Forwarder] Using pooled reqwest client (preserve_exact_header_case={}, proxy={})",
                request.preserve_exact_header_case,
                upstream_proxy_url.is_some()
            );
            let client = crate::proxy::http_client::get();
            let mut builder = client
                .request(request.method, &request.url)
                .timeout(policy.reqwest_request_timeout(request.streaming));
            for (key, value) in &request.headers {
                builder = builder.header(key, value);
            }
            let send = builder.body(request.body).send();
            let response = tokio::time::timeout(header_timeout, send)
                .await
                .map_err(|_| phase_timeout("upstream response headers", header_timeout))?
                .map_err(map_reqwest_send_error)?;
            ProxyResponse::Reqwest(response)
        }
        TransportKind::HyperRaw => {
            let uri: http::Uri = request.url.parse().map_err(|e| {
                ProxyError::ForwardFailed(format!(
                    "Invalid upstream URL ({}): {e}",
                    request.log_target
                ))
            })?;
            // The hyper client applies its own connect timeout (CONNECT_TIMEOUT,
            // bounded by this deadline) and fails fast on unreachable hosts.
            crate::proxy::hyper_client::send_request(
                uri,
                &request.log_target,
                request.method,
                request.headers,
                request.extensions,
                request.body,
                header_timeout,
                upstream_proxy_url,
            )
            .await?
        }
    };
    Ok((response, started))
}

/// Collect a body, failing when it exceeds `limit` bytes or `deadline` passes.
pub async fn collect_body(
    response: ProxyResponse,
    limit: usize,
    deadline: Option<(Instant, Duration)>,
) -> Result<Bytes, ProxyError> {
    if let ProxyResponse::Buffered { body, .. } = response {
        if body.len() > limit {
            return Err(ProxyError::ResponseBodyTooLarge(body.len()));
        }
        return Ok(body);
    }
    let mut stream = Box::pin(response.bytes_stream());
    let mut body = BytesMut::new();
    loop {
        let next = match deadline {
            Some((at, limit_dur)) => {
                let left = remaining(at, "upstream response body", limit_dur)?;
                tokio::time::timeout(left, stream.next())
                    .await
                    .map_err(|_| phase_timeout("upstream response body", limit_dur))?
            }
            None => stream.next().await,
        };
        let Some(chunk) = next else {
            return Ok(body.freeze());
        };
        let chunk = chunk
            .map_err(|e| ProxyError::ForwardFailed(format!("Failed to read response body: {e}")))?;
        if body.len() + chunk.len() > limit {
            return Err(ProxyError::ResponseBodyTooLarge(body.len() + chunk.len()));
        }
        body.extend_from_slice(&chunk);
    }
}

/// Collect at most `limit` bytes of a body and drop the rest unread (error
/// bodies are only diagnostics, CCS-040): peak memory stays at `limit` plus
/// one chunk however large the upstream body is.
async fn collect_body_prefix(
    response: ProxyResponse,
    limit: usize,
    deadline: Option<(Instant, Duration)>,
) -> Result<Bytes, ProxyError> {
    if let ProxyResponse::Buffered { body, .. } = response {
        return Ok(body.slice(..body.len().min(limit)));
    }
    let mut stream = Box::pin(response.bytes_stream());
    let mut body = BytesMut::new();
    loop {
        let next = match deadline {
            Some((at, limit_dur)) => {
                let left = remaining(at, "upstream response body", limit_dur)?;
                tokio::time::timeout(left, stream.next())
                    .await
                    .map_err(|_| phase_timeout("upstream response body", limit_dur))?
            }
            None => stream.next().await,
        };
        let Some(chunk) = next else {
            return Ok(body.freeze());
        };
        let chunk = chunk
            .map_err(|e| ProxyError::ForwardFailed(format!("Failed to read response body: {e}")))?;
        let room = limit - body.len();
        if chunk.len() >= room {
            body.extend_from_slice(&chunk[..room]);
            return Ok(body.freeze());
        }
        body.extend_from_slice(&chunk);
    }
}

/// With failover, success cannot be judged from the response headers alone:
///
/// - non-streaming: buffer the whole body (bounded by the total deadline), so a
///   body that never arrives or breaks off still fails over;
/// - streaming: wait for the first chunk (bounded by the first-byte deadline), so a
///   200 that never emits data is not scored as success.
///
/// Phases without a configured limit pass the response through untouched.
pub async fn prepare_success_response(
    response: ProxyResponse,
    streaming: bool,
    policy: &TimeoutPolicy,
    started: Instant,
) -> Result<ProxyResponse, ProxyError> {
    if streaming {
        let Some(first_byte) = policy.first_byte else {
            return Ok(response);
        };
        return prime_first_chunk(response, started + first_byte, first_byte).await;
    }

    let Some(total) = policy.total else {
        return Ok(response);
    };
    let status = response.status();
    let headers = response.headers().clone();
    let body = collect_body(
        response,
        MAX_BUFFERED_RESPONSE_BYTES,
        Some((started + total, total)),
    )
    .await?;
    Ok(ProxyResponse::buffered(status, headers, body))
}

async fn prime_first_chunk(
    response: ProxyResponse,
    deadline: Instant,
    limit: Duration,
) -> Result<ProxyResponse, ProxyError> {
    let status = response.status();
    let headers = response.headers().clone();
    let mut stream = Box::pin(response.bytes_stream());
    let left = remaining(deadline, "stream first byte", limit)?;
    let first = tokio::time::timeout(left, stream.next())
        .await
        .map_err(|_| phase_timeout("stream first byte", limit))?;
    let Some(first) = first else {
        return Err(ProxyError::ForwardFailed(
            "stream ended before the first chunk".to_string(),
        ));
    };
    let first = first.map_err(|e| {
        ProxyError::ForwardFailed(format!("Failed to read first stream chunk: {e}"))
    })?;
    let replay = futures::stream::once(async move { Ok(first) }).chain(stream);
    Ok(ProxyResponse::streamed(status, headers, replay))
}

/// Read a (possibly compressed) body and decode it; undecodable bodies fall back
/// to the raw bytes so diagnostics are kept.
pub async fn read_decoded(
    response: ProxyResponse,
    limit: usize,
    deadline: Option<(Instant, Duration)>,
) -> Result<(http::StatusCode, http::HeaderMap, Bytes, Vec<u8>), ProxyError> {
    let status = response.status();
    let headers = response.headers().clone();
    let encoding = get_content_encoding(&headers);
    let raw = collect_body(response, limit, deadline).await?;
    let decoded = match encoding {
        // Unsupported encoding, decode failure or output over the limit: fall
        // back to the (already bounded) raw bytes to keep diagnostics readable.
        Some(encoding) => match decompress_body_with_limit(&encoding, &raw, limit) {
            Ok(Some(decompressed)) => decompressed,
            _ => raw.to_vec(),
        },
        None => raw.to_vec(),
    };
    Ok((status, headers, raw, decoded))
}

/// Turn a non-2xx response into `UpstreamError`, keeping a bounded, decoded body.
///
/// Error bodies may be compressed (reqwest has no automatic decompression), so
/// they are decoded before the UTF-8 check that would otherwise hide rate-limit
/// or auth details.
pub async fn upstream_error(response: ProxyResponse, read_timeout: Duration) -> ProxyError {
    let status = response.status().as_u16();
    // CCS-078: retry-after, rate-limit state and request ids reach the client.
    let headers = crate::proxy::error::forwardable_upstream_headers(response.headers());
    let deadline = Some((Instant::now() + read_timeout, read_timeout));
    let encoding = get_content_encoding(response.headers());
    let raw = collect_body_prefix(response, MAX_ERROR_BODY_BYTES, deadline).await;
    let body = match raw {
        Ok(raw) => {
            // A compressed error body is decoded up to the cap; a body cut
            // by the read cap still yields its decoded prefix. Compressed
            // bytes are never passed on as text (review B06).
            let mut decoded = match encoding {
                Some(encoding) => crate::proxy::content_encoding::decompress_prefix(
                    &encoding,
                    &raw,
                    MAX_ERROR_BODY_BYTES,
                )
                .unwrap_or_default(),
                None => raw.to_vec(),
            };
            if decoded.len() > MAX_ERROR_BODY_BYTES {
                decoded.truncate(MAX_ERROR_BODY_BYTES);
            }
            match String::from_utf8(decoded) {
                Ok(text) => Some(text).filter(|t| !t.is_empty()),
                Err(e) => {
                    // Truncation may split a code point; keep the valid prefix.
                    let valid = e.utf8_error().valid_up_to();
                    let mut bytes = e.into_bytes();
                    bytes.truncate(valid);
                    String::from_utf8(bytes).ok().filter(|s| !s.is_empty())
                }
            }
        }
        Err(e) => {
            log::debug!("[Forwarder] failed to read upstream error body: {e}");
            None
        }
    };
    ProxyError::UpstreamError {
        status,
        body,
        headers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::{HeaderMap, StatusCode};

    fn streamed(chunks: Vec<Result<Bytes, std::io::Error>>, delay: Duration) -> ProxyResponse {
        let stream = futures::stream::iter(chunks).then(move |c| async move {
            tokio::time::sleep(delay).await;
            c
        });
        ProxyResponse::streamed(StatusCode::OK, HeaderMap::new(), stream)
    }

    #[test]
    fn transport_selection() {
        assert_eq!(select_transport(true, None), TransportKind::HyperRaw);
        assert_eq!(
            select_transport(true, Some("http://127.0.0.1:7890")),
            TransportKind::HyperRaw
        );
        assert_eq!(
            select_transport(true, Some("socks5://127.0.0.1:1080")),
            TransportKind::PooledReqwest
        );
        assert_eq!(
            select_transport(true, Some("socks4://127.0.0.1:1080")),
            TransportKind::PooledReqwest
        );
        assert_eq!(
            select_transport(true, Some("HTTP://127.0.0.1:7890")),
            TransportKind::HyperRaw
        );
        assert_eq!(select_transport(false, None), TransportKind::PooledReqwest);
    }

    #[tokio::test]
    async fn non_streaming_body_shares_the_total_deadline() {
        // Headers "took" 900ms of a 1s budget: a body arriving 300ms later fails.
        let policy = TimeoutPolicy::from_secs(1, 0, 0);
        let started = Instant::now() - Duration::from_millis(900);
        let response = streamed(
            vec![Ok(Bytes::from_static(b"{}"))],
            Duration::from_millis(300),
        );
        let err = prepare_success_response(response, false, &policy, started)
            .await
            .err()
            .expect("must time out");
        assert!(matches!(err, ProxyError::Timeout(_)), "{err}");
    }

    #[tokio::test]
    async fn non_streaming_without_total_is_not_buffered() {
        let policy = TimeoutPolicy::default();
        let response = streamed(vec![Ok(Bytes::from_static(b"{}"))], Duration::ZERO);
        let prepared = prepare_success_response(response, false, &policy, Instant::now())
            .await
            .unwrap();
        assert!(matches!(prepared, ProxyResponse::Streamed { .. }));
    }

    #[tokio::test]
    async fn streaming_first_chunk_is_primed_and_replayed() {
        let policy = TimeoutPolicy::from_secs(0, 1, 0);
        let response = streamed(
            vec![Ok(Bytes::from_static(b"a")), Ok(Bytes::from_static(b"b"))],
            Duration::ZERO,
        );
        let prepared = prepare_success_response(response, true, &policy, Instant::now())
            .await
            .unwrap();
        assert_eq!(
            prepared
                .bytes_with_limit(MAX_RESPONSE_BODY_BYTES)
                .await
                .unwrap(),
            Bytes::from_static(b"ab")
        );
    }

    #[tokio::test]
    async fn streaming_first_chunk_timeout_is_a_timeout_error() {
        let policy = TimeoutPolicy::from_secs(0, 1, 0);
        let response = ProxyResponse::streamed(
            StatusCode::OK,
            HeaderMap::new(),
            futures::stream::pending::<Result<Bytes, std::io::Error>>(),
        );
        let err = prepare_success_response(response, true, &policy, Instant::now())
            .await
            .err()
            .unwrap();
        assert!(err.to_string().contains("stream first byte timed out"));
    }

    #[tokio::test]
    async fn oversized_bodies_are_rejected() {
        let response = streamed(
            vec![
                Ok(Bytes::from(vec![b'x'; 10])),
                Ok(Bytes::from(vec![b'y'; 10])),
            ],
            Duration::ZERO,
        );
        let err = collect_body(response, 15, None).await.unwrap_err();
        assert!(matches!(err, ProxyError::ResponseBodyTooLarge(20)));
    }

    #[tokio::test]
    async fn huge_error_bodies_are_read_only_up_to_the_cap() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        const CHUNK: usize = 64 * 1024;
        const TOTAL: usize = 100 * 1024 * 1024;
        let pulled = Arc::new(AtomicUsize::new(0));
        let counter = pulled.clone();
        let stream = futures::stream::iter(0..TOTAL / CHUNK).map(move |_| {
            counter.fetch_add(CHUNK, Ordering::SeqCst);
            Ok::<_, std::io::Error>(Bytes::from(vec![b'e'; CHUNK]))
        });
        let response =
            ProxyResponse::streamed(StatusCode::SERVICE_UNAVAILABLE, HeaderMap::new(), stream);
        match upstream_error(response, Duration::from_secs(5)).await {
            ProxyError::UpstreamError { status, body, .. } => {
                assert_eq!(status, 503);
                assert_eq!(body.unwrap().len(), MAX_ERROR_BODY_BYTES);
            }
            other => panic!("unexpected {other:?}"),
        }
        let pulled = pulled.load(Ordering::SeqCst);
        assert!(
            pulled <= MAX_ERROR_BODY_BYTES + CHUNK,
            "read {pulled} bytes of a {TOTAL}-byte error body"
        );
    }

    fn gzip(data: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(data).unwrap();
        enc.finish().unwrap()
    }

    fn gzip_headers() -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(http::header::CONTENT_ENCODING, "gzip".parse().unwrap());
        h
    }

    /// Review B06: a gzip error body that decodes to more than the cap keeps
    /// its decoded prefix instead of the compressed bytes.
    #[tokio::test]
    async fn compressed_error_body_larger_than_the_cap_keeps_its_prefix() {
        let mut text = String::from("{\"error\":\"rate limited\"}");
        text.push_str(&"x".repeat(MAX_ERROR_BODY_BYTES * 2));
        let response = ProxyResponse::buffered(
            StatusCode::TOO_MANY_REQUESTS,
            gzip_headers(),
            Bytes::from(gzip(text.as_bytes())),
        );
        match upstream_error(response, Duration::from_secs(5)).await {
            ProxyError::UpstreamError { body, .. } => {
                let body = body.unwrap();
                assert!(body.starts_with("{\"error\":\"rate limited\"}"));
                assert_eq!(body.len(), MAX_ERROR_BODY_BYTES);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    /// Review B06: a gzip error body whose compressed size exceeds the read
    /// cap is cut mid-stream; the decoded prefix is still returned.
    #[tokio::test]
    async fn compressed_error_body_cut_by_the_read_cap_keeps_its_prefix() {
        // Incompressible payload so the gzip stream is over 1 MiB.
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let noise: String = (0..MAX_ERROR_BODY_BYTES * 2)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                char::from(b'a' + (seed % 26) as u8)
            })
            .collect();
        let text = format!("upstream says: quota exceeded {noise}");
        let compressed = gzip(text.as_bytes());
        assert!(compressed.len() > MAX_ERROR_BODY_BYTES);
        let response = ProxyResponse::buffered(
            StatusCode::FORBIDDEN,
            gzip_headers(),
            Bytes::from(compressed),
        );
        match upstream_error(response, Duration::from_secs(5)).await {
            ProxyError::UpstreamError { body, .. } => {
                let body = body.unwrap();
                assert!(body.starts_with("upstream says: quota exceeded"));
                assert!(!body.contains('\u{1f}'));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn undecodable_compressed_error_body_is_dropped() {
        let response = ProxyResponse::buffered(
            StatusCode::BAD_GATEWAY,
            gzip_headers(),
            Bytes::from_static(b"\x1f\x8b garbage"),
        );
        match upstream_error(response, Duration::from_secs(1)).await {
            ProxyError::UpstreamError { body, .. } => assert_eq!(body, None),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn error_bodies_are_truncated_on_a_char_boundary() {
        let mut big = "错".repeat(MAX_ERROR_BODY_BYTES / 3 + 10);
        big.push('!');
        let response = ProxyResponse::buffered(
            StatusCode::TOO_MANY_REQUESTS,
            HeaderMap::new(),
            Bytes::from(big),
        );
        match upstream_error(response, Duration::from_secs(1)).await {
            ProxyError::UpstreamError { status, body, .. } => {
                assert_eq!(status, 429);
                let body = body.unwrap();
                assert!(body.len() <= MAX_ERROR_BODY_BYTES);
                assert!(body.starts_with('错'));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
