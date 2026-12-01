//! Context-window overflow errors (RT-04).
//!
//! When the prompt does not fit, upstreams answer 400 (Anthropic "prompt is
//! too long", OpenAI `context_length_exceeded`), 413 or 422. That is not a
//! provider failure: the forwarder retries the next provider with a larger
//! window and never counts the overflow against the breaker.

use super::ProxyError;

/// Lower-cased fragments that identify an overflow error body.
const MARKERS: &[&str] = &[
    "context_length_exceeded",
    "prompt is too long",
    "maximum context length",
    "context window",
    "context length",
    "input is too long",
    "too many tokens",
    "input token count",
    "exceeds the context",
    "request too large for model",
];

/// Whether an upstream error says the prompt does not fit the model.
pub fn is_context_overflow(error: &ProxyError) -> bool {
    let ProxyError::UpstreamError { status, body } = error else {
        return false;
    };
    if !matches!(status, 400 | 413 | 422) {
        return false;
    }
    let Some(body) = body else {
        return false;
    };
    // Error bodies are small; only look at the start of a huge one.
    let end = body.char_indices().nth(8192).map_or(body.len(), |(i, _)| i);
    let text = body[..end].to_ascii_lowercase();
    MARKERS.iter().any(|m| text.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(status: u16, body: &str) -> ProxyError {
        ProxyError::UpstreamError {
            status,
            body: Some(body.to_string()),
        }
    }

    #[test]
    fn recognizes_vendor_overflow_errors() {
        assert!(is_context_overflow(&err(
            400,
            r#"{"type":"error","error":{"type":"invalid_request_error","message":"prompt is too long: 210000 tokens > 200000 maximum"}}"#
        )));
        assert!(is_context_overflow(&err(
            400,
            r#"{"error":{"message":"This model's maximum context length is 128000 tokens.","code":"context_length_exceeded"}}"#
        )));
        assert!(is_context_overflow(&err(
            400,
            r#"{"error":{"code":400,"message":"The input token count (1200000) exceeds the maximum number of tokens allowed (1048576).","status":"INVALID_ARGUMENT"}}"#
        )));
        assert!(is_context_overflow(&err(
            413,
            "Request too large for model"
        )));
    }

    #[test]
    fn other_errors_are_not_overflows() {
        assert!(!is_context_overflow(&err(
            400,
            r#"{"error":{"message":"invalid tool schema"}}"#
        )));
        assert!(!is_context_overflow(&err(500, "context length exceeded")));
        assert!(!is_context_overflow(&ProxyError::Timeout("t".into())));
        assert!(!is_context_overflow(&ProxyError::UpstreamError {
            status: 400,
            body: None
        }));
    }
}
