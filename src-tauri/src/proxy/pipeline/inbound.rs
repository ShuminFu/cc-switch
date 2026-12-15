//! Parse stage: turn the client's HTTP request into an [`InboundRequest`]
//! (decoded JSON body plus the parts the forwarder needs).

use crate::proxy::content_encoding::{
    decompress_body_with_limit, get_content_encoding, is_supported_content_encoding,
};
use crate::proxy::server::MAX_REQUEST_BODY_BYTES;
use crate::proxy::ProxyError;
use axum::http::{HeaderMap, Method, Uri};
use bytes::Bytes;
use http_body_util::BodyExt;
use serde_json::Value;

/// How a route reads its request body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyPolicy {
    /// Decompress `content-encoding` bodies (the Codex desktop client zstd-compresses).
    pub decode_content_encoding: bool,
    /// An empty body is `null` (Gemini GET endpoints) instead of a JSON error.
    pub allow_empty: bool,
}

impl BodyPolicy {
    pub const JSON: Self = Self {
        decode_content_encoding: false,
        allow_empty: false,
    };
    pub const CODEX: Self = Self {
        decode_content_encoding: true,
        allow_empty: false,
    };
    pub const GEMINI: Self = Self {
        decode_content_encoding: false,
        allow_empty: true,
    };
}

/// The client's (decoded) request body bytes, kept in the request extensions
/// so an unchanged body is forwarded verbatim (PROXY-17). `Bytes` is
/// reference-counted: every attempt shares the one buffer.
#[derive(Debug, Clone)]
pub struct ClientBodyBytes(pub Bytes);

/// A parsed client request.
pub struct InboundRequest {
    pub method: Method,
    pub uri: Uri,
    pub headers: HeaderMap,
    pub extensions: http::Extensions,
    pub body: Value,
}

impl InboundRequest {
    /// `stream: true` in the body.
    pub fn is_stream(&self) -> bool {
        self.body
            .get("stream")
            .and_then(|s| s.as_bool())
            .unwrap_or(false)
    }

    /// Path and query as received, minus a route prefix such as `/claude`
    /// (PROXY-38: prefixed aliases must reach the upstream unprefixed).
    pub fn endpoint_without_prefix(&self, prefix: Option<&str>) -> String {
        strip_route_prefix(&self.uri, prefix)
    }
}

/// Read, decode and parse the request body.
pub async fn read_inbound(
    request: axum::extract::Request,
    policy: BodyPolicy,
) -> Result<InboundRequest, ProxyError> {
    let (parts, body) = request.into_parts();
    let mut headers = parts.headers;
    let bytes = body
        .collect()
        .await
        .map_err(|e| body_read_error(&e))?
        .to_bytes();
    let bytes = if policy.decode_content_encoding {
        decode_request_body(&mut headers, bytes)?
    } else {
        bytes
    };
    let body = parse_body(&bytes, policy.allow_empty)?;
    let mut extensions = parts.extensions;
    extensions.insert(ClientBodyBytes(bytes));
    Ok(InboundRequest {
        method: parts.method,
        uri: parts.uri,
        headers,
        extensions,
        body,
    })
}

/// A request body that could not be read is the client's problem: 413 when
/// it exceeds the proxy limit (the access guard wraps bodies of unknown size
/// in `Limited`), 400 otherwise, never 500 (CCS-078 / P2-20, B2-20).
fn body_read_error(error: &(dyn std::error::Error + 'static)) -> ProxyError {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(err) = source {
        if err.is::<http_body_util::LengthLimitError>() {
            return ProxyError::RequestBodyTooLarge;
        }
        source = err.source();
    }
    ProxyError::InvalidRequest(format!("Failed to read request body: {error}"))
}

fn parse_body(bytes: &[u8], allow_empty: bool) -> Result<Value, ProxyError> {
    if allow_empty && bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(bytes).map_err(|e| ProxyError::invalid_request_json(&e))
}

/// Decompress a compressed request body and drop the entity headers that no
/// longer describe it (the forwarder re-derives them from the plain JSON).
pub fn decode_request_body(
    headers: &mut HeaderMap,
    body_bytes: Bytes,
) -> Result<Bytes, ProxyError> {
    decode_request_body_with_limit(headers, body_bytes, MAX_REQUEST_BODY_BYTES)
}

fn decode_request_body_with_limit(
    headers: &mut HeaderMap,
    body_bytes: Bytes,
    max_decoded_bytes: usize,
) -> Result<Bytes, ProxyError> {
    let Some(encoding) = get_content_encoding(headers) else {
        return Ok(body_bytes);
    };

    if !is_supported_content_encoding(&encoding) {
        return Err(ProxyError::InvalidRequest(format!(
            "Unsupported request content-encoding: {encoding}"
        )));
    }

    log::debug!("[Codex] decoding request body: content-encoding={encoding}");
    // The decoded body gets the same cap as a plain request body, so a small
    // compressed payload cannot expand past it (request-side decompression bomb).
    let decompressed = match decompress_body_with_limit(&encoding, &body_bytes, max_decoded_bytes) {
        Ok(Some(decompressed)) => decompressed,
        // Supported encodings never return None; never forward compressed bytes as JSON.
        Ok(None) => {
            return Err(ProxyError::InvalidRequest(format!(
                "Unsupported request content-encoding: {encoding}"
            )));
        }
        Err(e) => {
            log::warn!("[Codex] request body decode failed ({encoding}): {e}");
            return Err(ProxyError::InvalidRequest(format!(
                "Failed to decompress request body ({encoding}): {e}"
            )));
        }
    };

    headers.remove(axum::http::header::CONTENT_ENCODING);
    headers.remove(axum::http::header::CONTENT_LENGTH);
    headers.remove(axum::http::header::TRANSFER_ENCODING);

    Ok(Bytes::from(decompressed))
}

/// `endpoint` plus the request's query string.
pub fn endpoint_with_query(uri: &Uri, endpoint: &str) -> String {
    match uri.query() {
        Some(query) => format!("{endpoint}?{query}"),
        None => endpoint.to_string(),
    }
}

/// Path and query of `uri` with `prefix` removed from the front of the path.
pub fn strip_route_prefix(uri: &Uri, prefix: Option<&str>) -> String {
    let raw = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or(uri.path());
    match prefix.and_then(|prefix| raw.strip_prefix(prefix)) {
        Some(rest) if rest.starts_with('/') => rest.to_string(),
        _ => raw.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(body: &'static [u8], headers: &[(&str, &str)]) -> axum::extract::Request {
        let mut builder = http::Request::builder()
            .method("POST")
            .uri("/v1/messages?beta=true");
        for (k, v) in headers {
            builder = builder.header(*k, *v);
        }
        builder.body(axum::body::Body::from(body)).unwrap()
    }

    /// CCS-078: a body past the proxy limit is the client's 413, not a 500.
    #[tokio::test]
    async fn oversized_body_is_request_too_large() {
        let limited = http_body_util::Limited::new(axum::body::Body::from(vec![b'x'; 64]), 16);
        let request = http::Request::builder()
            .method("POST")
            .uri("/v1/messages")
            .body(axum::body::Body::new(limited))
            .unwrap();
        let err = read_inbound(request, BodyPolicy::JSON).await.err().unwrap();
        assert!(matches!(err, ProxyError::RequestBodyTooLarge), "{err:?}");
        assert_eq!(
            crate::proxy::error_mapper::map_proxy_error_to_status(&err),
            413
        );
    }

    /// CCS-078: a body that breaks off mid-read is a 400, not a 500.
    #[tokio::test]
    async fn broken_body_is_invalid_request() {
        let stream = futures::stream::iter(vec![
            Ok::<_, std::io::Error>(bytes::Bytes::from_static(b"{")),
            Err(std::io::Error::other("client went away")),
        ]);
        let request = http::Request::builder()
            .method("POST")
            .uri("/v1/messages")
            .body(axum::body::Body::from_stream(stream))
            .unwrap();
        let err = read_inbound(request, BodyPolicy::JSON).await.err().unwrap();
        assert!(matches!(err, ProxyError::InvalidRequest(_)), "{err:?}");
    }

    #[tokio::test]
    async fn parses_json_and_keeps_request_parts() {
        let inbound = read_inbound(request(br#"{"stream":true}"#, &[]), BodyPolicy::JSON)
            .await
            .unwrap();
        assert!(inbound.is_stream());
        assert_eq!(inbound.method, Method::POST);
        assert_eq!(
            inbound.endpoint_without_prefix(None),
            "/v1/messages?beta=true"
        );
    }

    #[tokio::test]
    async fn malformed_json_is_a_400_invalid_request() {
        let err = read_inbound(request(b"{", &[]), BodyPolicy::JSON)
            .await
            .err()
            .unwrap();
        assert!(matches!(err, ProxyError::InvalidRequest(_)));
    }

    #[tokio::test]
    async fn empty_body_is_null_only_where_allowed() {
        let inbound = read_inbound(request(b"", &[]), BodyPolicy::GEMINI)
            .await
            .unwrap();
        assert!(inbound.body.is_null());
        assert!(read_inbound(request(b"", &[]), BodyPolicy::JSON)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn codex_bodies_are_decompressed_and_entity_headers_dropped() {
        let compressed = zstd::encode_all(&br#"{"model":"m"}"#[..], 0).unwrap();
        let leaked: &'static [u8] = Box::leak(compressed.into_boxed_slice());
        let inbound = read_inbound(
            request(
                leaked,
                &[("content-encoding", "zstd"), ("content-length", "5")],
            ),
            BodyPolicy::CODEX,
        )
        .await
        .unwrap();
        assert_eq!(inbound.body["model"], "m");
        assert!(inbound.headers.get("content-encoding").is_none());
        assert!(inbound.headers.get("content-length").is_none());
    }

    #[test]
    fn route_prefixes_are_stripped_only_on_a_segment_boundary() {
        let uri: Uri = "/gemini/v1beta/models/g:generateContent?alt=sse"
            .parse()
            .unwrap();
        assert_eq!(
            strip_route_prefix(&uri, Some("/gemini")),
            "/v1beta/models/g:generateContent?alt=sse"
        );
        let uri: Uri = "/claude/v1/messages".parse().unwrap();
        assert_eq!(strip_route_prefix(&uri, Some("/claude")), "/v1/messages");
        let uri: Uri = "/claudex/v1/messages".parse().unwrap();
        assert_eq!(
            strip_route_prefix(&uri, Some("/claude")),
            "/claudex/v1/messages"
        );
        let uri: Uri = "/v1/messages".parse().unwrap();
        assert_eq!(strip_route_prefix(&uri, Some("/claude")), "/v1/messages");
        let uri: Uri = "/v1/responses".parse().unwrap();
        assert_eq!(endpoint_with_query(&uri, "/responses"), "/responses");
    }

    #[test]
    fn decoded_request_bodies_are_capped() {
        let plain = vec![b'a'; 4096];
        let compressed = zstd::encode_all(std::io::Cursor::new(&plain), 3).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("content-encoding", "zstd".parse().unwrap());
        let err = decode_request_body_with_limit(&mut headers, Bytes::from(compressed), 1024)
            .unwrap_err();
        assert!(matches!(err, ProxyError::InvalidRequest(_)), "{err}");
    }
}
