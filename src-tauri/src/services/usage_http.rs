//! HTTP helpers shared by the usage, balance and model-list queries.
//!
//! Upstream error responses (often Cloudflare/HTML pages of tens of KB) end up
//! in user-facing error strings, so their bodies are read with a byte cap and
//! cut to a short, single-line excerpt.

/// Maximum characters of an upstream response body embedded in an error.
pub(crate) const ERROR_BODY_MAX_CHARS: usize = 512;

/// Bytes of an error response read before the rest is discarded.
const ERROR_BODY_MAX_BYTES: usize = 64 * 1024;

/// Collapses whitespace runs to one space, trims, and cuts the text to
/// `max_chars` characters (on a char boundary), appending `…` when cut.
pub(crate) fn truncate_error_body(body: &str, max_chars: usize) -> String {
    let collapsed = body.split_whitespace().collect::<Vec<_>>().join(" ");
    match collapsed.char_indices().nth(max_chars) {
        Some((cut, _)) => format!("{}…", collapsed[..cut].trim_end()),
        None => collapsed,
    }
}

/// Reads at most [`ERROR_BODY_MAX_BYTES`] of the response body as (lossy)
/// UTF-8. Read errors end the body early instead of failing.
pub(crate) async fn read_body_capped(mut resp: reqwest::Response) -> String {
    let mut buf = Vec::new();
    while buf.len() < ERROR_BODY_MAX_BYTES {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                let room = ERROR_BODY_MAX_BYTES - buf.len();
                buf.extend_from_slice(&chunk[..chunk.len().min(room)]);
            }
            Ok(None) | Err(_) => break,
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// Reads an error response body as a short excerpt suitable for messages.
pub(crate) async fn read_error_body(resp: reqwest::Response) -> String {
    truncate_error_body(&read_body_capped(resp).await, ERROR_BODY_MAX_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::sync_protocol::test_server::RecordingServer;

    #[test]
    fn truncate_error_body_keeps_short_text() {
        assert_eq!(
            truncate_error_body("  quota exceeded  ", ERROR_BODY_MAX_CHARS),
            "quota exceeded"
        );
        assert_eq!(truncate_error_body("", ERROR_BODY_MAX_CHARS), "");
        let exact = "a".repeat(ERROR_BODY_MAX_CHARS);
        assert_eq!(truncate_error_body(&exact, ERROR_BODY_MAX_CHARS), exact);
    }

    #[test]
    fn truncate_error_body_cuts_on_char_boundary() {
        let body = "额度不足".repeat(200);
        let out = truncate_error_body(&body, 10);
        assert_eq!(out, "额度不足额度不足额度…");
        assert_eq!(out.chars().count(), 11);

        let long = "x".repeat(2000);
        let out = truncate_error_body(&long, ERROR_BODY_MAX_CHARS);
        assert_eq!(out.chars().count(), ERROR_BODY_MAX_CHARS + 1);
        assert!(out.ends_with('…'));
    }

    #[test]
    fn truncate_error_body_collapses_whitespace() {
        let html = "<html>\r\n  <head>\n\t<title>502 Bad Gateway</title>\n</head>\n\n<body></body>\n</html>\n";
        assert_eq!(
            truncate_error_body(html, ERROR_BODY_MAX_CHARS),
            "<html> <head> <title>502 Bad Gateway</title> </head> <body></body> </html>"
        );
        assert_eq!(truncate_error_body("ab    cd ef", 4), "ab c…");
        assert_eq!(truncate_error_body("abc    def", 4), "abc…");
    }

    #[tokio::test]
    async fn read_error_body_truncates_large_bodies() {
        let body = format!("<html>{}</html>", "<p>error</p>\n".repeat(8 * 1024));
        assert!(body.len() > 100 * 1024);
        let server = RecordingServer::start("503 Service Unavailable", body.into_bytes());

        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("client");
        let resp = client
            .get(format!("http://127.0.0.1:{}/balance", server.port))
            .send()
            .await
            .expect("loopback request");
        assert_eq!(resp.status().as_u16(), 503);

        let excerpt = read_error_body(resp).await;
        assert_eq!(excerpt.chars().count(), ERROR_BODY_MAX_CHARS + 1);
        assert!(excerpt.starts_with("<html><p>error</p> <p>error</p>"));
        assert!(excerpt.ends_with('…'));
        assert!(!excerpt.contains('\n'));

        server.finish();
    }
}
