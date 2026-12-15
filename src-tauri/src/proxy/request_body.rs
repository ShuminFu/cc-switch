//! Bounded reading of inbound proxy request bodies.
//!
//! The proxy handlers take the raw `axum::extract::Request`, so axum's
//! `DefaultBodyLimit` (which only applies to body extractors) never kicks in.
//! Every handler must read its body through [`read_body_limited`] so a single
//! huge (or endless chunked) upload cannot exhaust memory.

use super::ProxyError;
use axum::body::Body;
use bytes::Bytes;
use http_body_util::{BodyExt, Limited};

/// Maximum accepted request body size for proxied LLM requests (200 MiB).
///
/// Large enough for long contexts with inline images/documents, small enough
/// that a hostile or buggy client cannot make the app run out of memory.
pub(crate) const MAX_PROXY_BODY_BYTES: usize = 200 * 1024 * 1024;

/// Read the whole request body, failing with 413 once it exceeds
/// [`MAX_PROXY_BODY_BYTES`].
pub(crate) async fn read_body_limited(body: Body) -> Result<Bytes, ProxyError> {
    read_body_with_limit(body, MAX_PROXY_BODY_BYTES).await
}

pub(crate) async fn read_body_with_limit(body: Body, limit: usize) -> Result<Bytes, ProxyError> {
    use axum::body::HttpBody as _;

    // A declared Content-Length above the limit is rejected before reading anything.
    if body.size_hint().lower() > limit as u64 {
        return Err(too_large(limit));
    }

    match Limited::new(body, limit).collect().await {
        Ok(collected) => Ok(collected.to_bytes()),
        Err(e) if e.is::<http_body_util::LengthLimitError>() => Err(too_large(limit)),
        Err(e) => Err(ProxyError::InvalidRequest(format!(
            "Failed to read request body: {e}"
        ))),
    }
}

fn too_large(limit: usize) -> ProxyError {
    ProxyError::PayloadTooLarge(format!("request body exceeds {limit} bytes"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A chunked body that would produce `total_chunks` chunks; counts how many
    /// chunks were actually pulled so we can assert the read stops early.
    fn counting_stream(chunk: usize, total_chunks: usize, pulled: Arc<AtomicUsize>) -> Body {
        let data = Bytes::from(vec![b'x'; chunk]);
        let stream = futures::stream::iter((0..total_chunks).map(move |_| {
            pulled.fetch_add(1, Ordering::SeqCst);
            Ok::<_, std::io::Error>(data.clone())
        }));
        Body::from_stream(stream)
    }

    #[tokio::test]
    async fn body_within_limit_is_returned() {
        let bytes = read_body_with_limit(Body::from("hello"), 16).await.unwrap();
        assert_eq!(&bytes[..], b"hello");
    }

    #[tokio::test]
    async fn chunked_body_over_limit_is_413_and_stops_reading() {
        let pulled = Arc::new(AtomicUsize::new(0));
        // 1 KiB limit, would stream 10_000 x 1 KiB = ~10 MiB.
        let body = counting_stream(1024, 10_000, pulled.clone());
        let err = read_body_with_limit(body, 1024).await.unwrap_err();
        assert!(matches!(err, ProxyError::PayloadTooLarge(_)));
        assert_eq!(err.into_response().status(), 413);
        // Memory stays bounded: reading stopped right after the limit was crossed.
        assert!(pulled.load(Ordering::SeqCst) <= 2);
    }

    #[tokio::test]
    async fn declared_length_over_limit_is_rejected_without_reading() {
        let body = Body::from(vec![0u8; 64]);
        let err = read_body_with_limit(body, 16).await.unwrap_err();
        assert!(matches!(err, ProxyError::PayloadTooLarge(_)));
    }
}
