//! Request-tools middleware (PX-03/05): wraps every proxied API call.
//!
//! * attaches a [`RequestMeta`] to the request extensions (handlers, the
//!   forwarder and the logger annotate it);
//! * when body capture is on (PX-03), tees the request and response bodies
//!   into `proxy_request_bodies` (redacted, capped, 24 h expiry) after the
//!   response has been delivered;
//! * when the app has a shadow provider (PX-05), queues a sampled duplicate
//!   without waiting for it.

use super::request_meta::{from_extensions, RequestMeta};
use super::server::ProxyState;
use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

/// Requests bodies larger than this are neither captured nor shadowed.
const TOOLS_BODY_LIMIT: usize = 200 * 1024 * 1024;

/// The app a proxied API route belongs to (POST model calls only).
pub(crate) fn app_for_path(method: &http::Method, path: &str) -> Option<&'static str> {
    if method != http::Method::POST || path.ends_with("/compact") {
        return None;
    }
    if path.starts_with("/claude-desktop/") {
        return path.ends_with("/messages").then_some("claude-desktop");
    }
    if path == "/v1/messages" || path == "/claude/v1/messages" {
        return Some("claude");
    }
    if path.starts_with("/grokbuild/") {
        return path.ends_with("/responses").then_some("grokbuild");
    }
    if path.ends_with("/chat/completions") || path.ends_with("/responses") {
        return Some("codex");
    }
    if path.starts_with("/v1beta/") || path.starts_with("/gemini/") {
        return Some("gemini");
    }
    None
}

pub(crate) async fn request_tools_layer(
    State(state): State<ProxyState>,
    request: Request,
    next: Next,
) -> Response {
    let Some(app_type) = app_for_path(request.method(), request.uri().path()) else {
        return next.run(request).await;
    };
    let (mut parts, body) = request.into_parts();
    let meta = match from_extensions(&parts.extensions) {
        Some(meta) => meta,
        None => {
            let meta = RequestMeta::shared(None);
            parts.extensions.insert(meta.clone());
            meta
        }
    };
    // Side requests (replay / shadow) are never captured or shadowed again.
    let is_side = meta.side.is_some();
    let capture = (!is_side)
        .then(|| super::inspector::load_capture_settings(&state.db))
        .filter(|s| s.enabled);
    let shadow = if is_side {
        None
    } else {
        let settings = super::side_request::load_shadow_settings(&state.db, app_type);
        super::side_request::sampled(&settings, super::side_request::random_roll())
            .then_some(settings.provider_id)
            .flatten()
    };
    if capture.is_none() && shadow.is_none() {
        return next.run(Request::from_parts(parts, body)).await;
    }

    let bytes = match axum::body::to_bytes(body, TOOLS_BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(e) => {
            return super::ProxyError::InvalidRequest(format!("Failed to read request body: {e}"))
                .into_response()
        }
    };
    let path_and_query = parts
        .uri
        .path_and_query()
        .map(|pq| pq.as_str().to_string())
        .unwrap_or_else(|| parts.uri.path().to_string());

    if let Some(provider_id) = shadow {
        // Compressed client bodies cannot be rewritten to non-streaming.
        if !parts.headers.contains_key(http::header::CONTENT_ENCODING) {
            let queued = super::side_request::enqueue_shadow(super::side_request::ShadowJob {
                state: state.clone(),
                app_type,
                path_and_query: path_and_query.clone(),
                headers: parts.headers.clone(),
                body: bytes.clone(),
                provider_id,
            });
            if !queued {
                log::debug!("[{app_type}] [PX-05] shadow queue full, duplicate dropped");
            }
        }
    }

    let Some(capture) = capture else {
        return next
            .run(Request::from_parts(parts, axum::body::Body::from(bytes)))
            .await;
    };
    meta.mark_captured();
    let response = next
        .run(Request::from_parts(
            parts,
            axum::body::Body::from(bytes.clone()),
        ))
        .await;

    let cap = capture.max_bytes();
    // Collect more than the cap so a JSON body can still be parsed (and
    // redacted) before it is cut; beyond that only SSE text is kept.
    let collect_limit = cap.saturating_mul(4).min(16 * 1024 * 1024);
    let db = state.db.clone();
    let capture_id = meta.capture_id.clone();
    let encoded = response
        .headers()
        .contains_key(http::header::CONTENT_ENCODING);
    let tee = super::inspector::BodyTee::new(collect_limit, move |response_bytes, truncated| {
        let job = move || {
            let request = super::inspector::redact_body(&bytes, cap);
            let response = if encoded {
                ("(compressed response body not captured)".to_string(), true)
            } else {
                super::inspector::redact_captured_response(&response_bytes, truncated, cap)
            };
            let record = super::inspector::CaptureRecord {
                capture_id,
                app_type: app_type.to_string(),
                endpoint: path_and_query,
                request: Some(request),
                response: Some(response),
            };
            if let Err(e) =
                super::inspector::store_capture(&db, &record, chrono::Utc::now().timestamp())
            {
                log::warn!("[{app_type}] [PX-03] failed to store captured bodies: {e}");
            }
        };
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn_blocking(job);
            }
            Err(_) => job(),
        }
    });
    let (parts, body) = response.into_parts();
    Response::from_parts(parts, super::inspector::tee_body(body, tee))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_map_to_apps() {
        let post = http::Method::POST;
        assert_eq!(app_for_path(&post, "/v1/messages"), Some("claude"));
        assert_eq!(app_for_path(&post, "/claude/v1/messages"), Some("claude"));
        assert_eq!(
            app_for_path(&post, "/claude-desktop/v1/messages"),
            Some("claude-desktop")
        );
        assert_eq!(app_for_path(&post, "/v1/chat/completions"), Some("codex"));
        assert_eq!(app_for_path(&post, "/codex/v1/responses"), Some("codex"));
        assert_eq!(app_for_path(&post, "/v1/responses/compact"), None);
        assert_eq!(
            app_for_path(&post, "/grokbuild/v1/responses"),
            Some("grokbuild")
        );
        assert_eq!(
            app_for_path(&post, "/v1beta/models/g:generateContent"),
            Some("gemini")
        );
        assert_eq!(app_for_path(&http::Method::GET, "/v1beta/models"), None);
        assert_eq!(app_for_path(&post, "/metrics"), None);
    }
}
