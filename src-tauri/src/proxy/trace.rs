//! Per-request trace IDs (CCS-308).
//!
//! Every proxied request gets a short ID that is
//! * returned to the client as `x-cc-switch-request-id`,
//! * appended to every log line written while the request (or its response
//!   body stream) is being processed,
//! * stored on the usage row (`proxy_request_logs.trace_id`),
//!
//! so a user report, a log excerpt and a dashboard row can be tied together.

use bytes::Bytes;
use futures::Stream;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

pub const TRACE_HEADER: &str = "x-cc-switch-request-id";

tokio::task_local! {
    static TRACE_ID: String;
}

/// A new 12-hex-character trace ID.
pub fn generate() -> String {
    let id = uuid::Uuid::new_v4().simple().to_string();
    id[..12].to_string()
}

/// The trace ID of the request being processed on this task, if any.
pub fn current() -> Option<String> {
    TRACE_ID.try_with(|id| id.clone()).ok()
}

/// Runs `fut` with `id` as the current trace ID.
pub async fn scope<F: Future>(id: String, fut: F) -> F::Output {
    TRACE_ID.scope(id, fut).await
}

/// Runs a synchronous closure (e.g. inside `spawn_blocking`) with `id` as the
/// current trace ID.
pub fn sync_scope<R>(id: Option<String>, f: impl FnOnce() -> R) -> R {
    match id {
        Some(id) => TRACE_ID.sync_scope(id, f),
        None => f(),
    }
}

/// `tokio::spawn` that carries the current trace ID into the new task.
pub fn spawn<F>(fut: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    match current() {
        Some(id) => tokio::spawn(TRACE_ID.scope(id, fut)),
        None => tokio::spawn(fut),
    }
}

/// Wraps a body stream so every poll runs with the trace ID set: response
/// bodies are polled by the connection task, outside the handler's scope.
pub struct TracedStream<S> {
    // Field order matters: `inner` (and the usage collector it owns) drops
    // before `span`, so the exported span carries the recorded usage.
    inner: Pin<Box<S>>,
    id: String,
    /// Ends the OpenTelemetry request span with the stream (CCS-708).
    span: Option<super::otel::RequestSpanGuard>,
}

impl<S> TracedStream<S> {
    pub fn new(inner: S, id: String) -> Self {
        Self {
            inner: Box::pin(inner),
            id,
            span: None,
        }
    }

    fn with_span(mut self, span: Option<super::otel::RequestSpanGuard>) -> Self {
        self.span = span;
        self
    }
}

impl<S, E> Stream for TracedStream<S>
where
    S: Stream<Item = Result<Bytes, E>>,
{
    type Item = Result<Bytes, E>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let id = self.id.clone();
        let inner = self.inner.as_mut();
        TRACE_ID.sync_scope(id, || inner.poll_next(cx))
    }
}

/// Axum middleware: assigns the trace ID, scopes the handler and the
/// response body, and echoes the ID in a response header.
/// The trace ID chosen for a request before [`middleware`] runs, so an
/// outer layer (the ingress key limits, CCS-1308) charges under the same id
/// the usage row will carry.
#[derive(Clone)]
struct AssignedTraceId(String);

/// The trace ID of `request`: one assigned earlier, else the client's valid
/// `x-cc-switch-request-id`, else a new one. It is remembered on the request.
pub fn ensure_id(request: &mut axum::extract::Request) -> String {
    if let Some(AssignedTraceId(id)) = request.extensions().get::<AssignedTraceId>() {
        return id.clone();
    }
    let id = request
        .headers()
        .get(TRACE_HEADER)
        .and_then(|v| v.to_str().ok())
        .filter(|v| {
            !v.is_empty()
                && v.len() <= 64
                && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        .map(str::to_string)
        .unwrap_or_else(generate);
    request.extensions_mut().insert(AssignedTraceId(id.clone()));
    id
}

pub async fn middleware(
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let id = ensure_id(&mut request);
    super::metrics::global().request_started();
    let mut span = super::otel::begin_request(
        &id,
        request.method().as_str(),
        request.uri().path(),
        request.headers(),
    );
    let inspect = super::inspector::is_enabled();
    let request = if inspect {
        // Tee the body while the handler reads it (CCS-509): nothing is
        // buffered here, the handler's own size limit applies, and the
        // inspector keeps at most its per-body cap within its byte budget.
        let (parts, body) = request.into_parts();
        super::inspector::record_client_request_head(
            &id,
            parts.method.as_str(),
            &parts.uri.to_string(),
            &parts.headers,
        );
        let body = axum::body::Body::from_stream(super::inspector::TeeStream::new(
            body.into_data_stream(),
            id.clone(),
            super::inspector::Side::ClientRequest,
        ));
        axum::extract::Request::from_parts(parts, body)
    } else {
        request
    };
    let response = scope(id.clone(), next.run(request)).await;
    let (mut parts, body) = response.into_parts();
    if let Some(span) = span.as_mut() {
        span.set_status(parts.status.as_u16());
    }
    if let Ok(value) = http::HeaderValue::from_str(&id) {
        parts.headers.insert(TRACE_HEADER, value);
    }
    let data = body.into_data_stream();
    let body = if inspect {
        super::inspector::record_client_response_head(&id, parts.status.as_u16(), &parts.headers);
        axum::body::Body::from_stream(
            TracedStream::new(
                super::inspector::TeeStream::new(
                    data,
                    id.clone(),
                    super::inspector::Side::ClientResponse,
                ),
                id,
            )
            .with_span(span),
        )
    } else {
        axum::body::Body::from_stream(TracedStream::new(data, id).with_span(span))
    };
    axum::response::Response::from_parts(parts, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn scope_and_spawn_propagate_the_id() {
        assert_eq!(current(), None);
        let seen = scope("abc".to_string(), async {
            let inner = current();
            let spawned = spawn(async { current() }).await.unwrap();
            (inner, spawned)
        })
        .await;
        assert_eq!(seen, (Some("abc".to_string()), Some("abc".to_string())));
    }

    #[test]
    fn ids_are_short_and_unique() {
        let a = generate();
        let b = generate();
        assert_eq!(a.len(), 12);
        assert_ne!(a, b);
    }
}
