//! Shared plumbing for quota / balance sources (CCS-605).
//!
//! Coding-plan quotas (`services::coding_plan`), account balances
//! (`services::balance`) and official subscriptions (`services::subscription`)
//! all query one vendor endpoint, classify the HTTP outcome the same way and
//! parse a JSON body. Each vendor lives in its own file and implements
//! [`QuotaSource`]; the family module only holds a registry slice.
//!
//! Error-channel contract (unchanged from before the refactor):
//! * `Err(String)` — transient transport failure (send failed, timeout, body
//!   read interrupted). The frontend rejects, retries and keeps the last good
//!   value.
//! * `Ok(output)` with `success: false` — deterministic failure (auth, non-2xx,
//!   invalid JSON, business error), shown immediately.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use reqwest::{RequestBuilder, StatusCode};

/// Timeout of every quota / balance request.
pub(crate) const QUOTA_TIMEOUT: Duration = Duration::from_secs(15);

/// Boxed future returned by [`QuotaSource::query`].
pub(crate) type QuotaFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// Everything a source may need to query its endpoint.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct QuotaRequest<'a> {
    /// Provider base URL as configured by the user.
    pub base_url: &'a str,
    /// Data-plane API key.
    pub api_key: &'a str,
    /// Control-plane AccessKey ID (Volcengine).
    pub access_key_id: Option<&'a str>,
    /// Control-plane AccessKey secret (Volcengine).
    pub secret_access_key: Option<&'a str>,
    /// Team-plan organization ID (Zhipu team plan).
    pub team_organization_id: Option<&'a str>,
    /// Team-plan project ID (Zhipu team plan).
    pub team_project_id: Option<&'a str>,
}

/// Result type of a source family: how HTTP-level failures are reported.
pub(crate) trait QuotaOutput: Sized + Send {
    /// HTTP 401/403.
    fn auth_failed(status: StatusCode) -> Self;
    /// Any other deterministic failure.
    fn failed(message: String) -> Self;
}

/// A vendor endpoint that reports a quota or balance.
///
/// The default [`query`](QuotaSource::query) issues `GET url()` with
/// [`headers`](QuotaSource::headers), classifies the response with [`send`]
/// and hands a JSON body to [`parse`](QuotaSource::parse). Vendors with a
/// different protocol (signed requests, credential files) override `query`.
pub(crate) trait QuotaSource: Sync {
    type Output: QuotaOutput;

    /// Stable identifier (also accepted as an explicit provider selection).
    fn id(&self) -> &'static str;

    /// Whether this source serves `base_url` (already lowercased).
    fn matches(&self, base_url: &str) -> bool;

    /// Selected only by explicit id, never by URL detection.
    fn explicit_only(&self) -> bool {
        false
    }

    /// `Some(message)` when required credentials are missing.
    fn missing_credentials(&self, req: &QuotaRequest<'_>) -> Option<&'static str> {
        req.api_key.trim().is_empty().then_some("API key is empty")
    }

    /// Endpoint to query.
    fn url(&self, _req: &QuotaRequest<'_>) -> String {
        unreachable!("sources using the default query must override `url`")
    }

    /// Adds auth and other headers to the request.
    fn headers(&self, rb: RequestBuilder, req: &QuotaRequest<'_>) -> RequestBuilder {
        rb.header("Authorization", format!("Bearer {}", req.api_key))
            .header("Accept", "application/json")
    }

    /// Turns a successfully fetched JSON body into the result.
    fn parse(&self, _req: &QuotaRequest<'_>, _body: &serde_json::Value) -> Self::Output {
        unreachable!("sources using the default query must override `parse`")
    }

    fn query<'a>(&'a self, req: &'a QuotaRequest<'a>) -> QuotaFuture<'a, Self::Output> {
        Box::pin(async move { query_json_at(self, &self.url(req), req).await })
    }
}

/// First source in `registry` serving `base_url`.
pub(crate) fn detect<T: QuotaOutput>(
    registry: &'static [&'static dyn QuotaSource<Output = T>],
    base_url: &str,
) -> Option<&'static dyn QuotaSource<Output = T>> {
    let url = base_url.to_lowercase();
    registry
        .iter()
        .copied()
        .find(|source| !source.explicit_only() && source.matches(&url))
}

/// Source in `registry` selected explicitly by `id` (case-insensitive);
/// only sources that cannot be detected by URL are selectable this way.
pub(crate) fn by_explicit_id<T: QuotaOutput>(
    registry: &'static [&'static dyn QuotaSource<Output = T>],
    id: &str,
) -> Option<&'static dyn QuotaSource<Output = T>> {
    registry
        .iter()
        .copied()
        .find(|source| source.explicit_only() && source.id().eq_ignore_ascii_case(id))
}

/// Default query: `GET url` → classify → parse JSON.
pub(crate) async fn query_json_at<S>(
    source: &S,
    url: &str,
    req: &QuotaRequest<'_>,
) -> Result<S::Output, String>
where
    S: QuotaSource + ?Sized,
{
    let rb = source.headers(crate::proxy::http_client::get().get(url), req);
    match send(rb).await {
        Ok(Reply::Body(raw)) => match serde_json::from_slice::<serde_json::Value>(&raw) {
            Ok(body) => Ok(source.parse(req, &body)),
            Err(e) => Ok(S::Output::failed(format!("Failed to parse response: {e}"))),
        },
        Ok(Reply::AuthFailed(status)) => Ok(S::Output::auth_failed(status)),
        Ok(Reply::Status(status, body)) => Ok(S::Output::failed(format!(
            "API error (HTTP {status}): {body}"
        ))),
        Err(Transient::Send(e)) => Err(format!("Network error: {e}")),
        Err(Transient::Read(e)) => Err(format!("Failed to read response: {e}")),
    }
}

/// Classified response of a quota request.
#[derive(Debug)]
pub(crate) enum Reply {
    /// 2xx with the complete body.
    Body(Vec<u8>),
    /// 401 / 403.
    AuthFailed(StatusCode),
    /// Any other non-2xx status with its (best-effort) body text.
    Status(StatusCode, String),
}

/// Transient transport failure.
#[derive(Debug)]
pub(crate) enum Transient {
    /// The request could not be sent / no response arrived.
    Send(reqwest::Error),
    /// The response body could not be read completely.
    Read(reqwest::Error),
}

/// Send `rb` with [`QUOTA_TIMEOUT`] and classify the outcome.
///
/// The body is read with `bytes()` before parsing so an interrupted read is
/// reported as [`Transient::Read`] — reqwest's `json()` would fold read
/// errors into decode errors, which are deterministic.
pub(crate) async fn send(rb: RequestBuilder) -> Result<Reply, Transient> {
    let resp = rb
        .timeout(QUOTA_TIMEOUT)
        .send()
        .await
        .map_err(Transient::Send)?;
    let status = resp.status();
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return Ok(Reply::AuthFailed(status));
    }
    if !status.is_success() {
        return Ok(Reply::Status(status, resp.text().await.unwrap_or_default()));
    }
    resp.bytes()
        .await
        .map(|b| Reply::Body(b.to_vec()))
        .map_err(Transient::Read)
}

#[cfg(test)]
pub(crate) mod testing {
    //! Recorded-response harness: serves one canned HTTP response on a
    //! loopback port and captures the raw request.

    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    pub(crate) struct Recorded {
        pub url: String,
        pub request: Arc<Mutex<Option<String>>>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl Recorded {
        /// Raw request text (request line + headers), lowercased.
        pub(crate) fn request_lowercase(&mut self) -> String {
            if let Some(handle) = self.handle.take() {
                handle.join().expect("recording server");
            }
            self.request
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_default()
                .to_lowercase()
        }
    }

    fn ensure_no_proxy_for_loopback() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            std::env::set_var("NO_PROXY", "127.0.0.1,localhost");
            std::env::set_var("no_proxy", "127.0.0.1,localhost");
        });
    }

    /// Serve `status_line` + JSON `body` once at `http://127.0.0.1:<port><path>`.
    pub(crate) fn serve(status_line: &str, body: &str, path: &str) -> Recorded {
        serve_all(&[(status_line, body)], path)
    }

    /// Serve one canned response per incoming connection, in order. The
    /// first request is captured.
    pub(crate) fn serve_all(responses: &[(&str, &str)], path: &str) -> Recorded {
        ensure_no_proxy_for_loopback();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let responses: Vec<String> = responses
            .iter()
            .map(|(status_line, body)| {
                format!(
                    "HTTP/1.1 {status_line}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                )
            })
            .collect();
        let request = Arc::new(Mutex::new(None));
        let captured = request.clone();
        let handle = std::thread::spawn(move || {
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                // Read headers plus any declared body so the client sees a clean close.
                loop {
                    if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..end]).to_lowercase();
                        let length = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if buf.len() >= end + 4 + length {
                            break;
                        }
                    }
                    match stream.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                }
                let mut captured = captured.lock().unwrap();
                if captured.is_none() {
                    *captured = Some(String::from_utf8_lossy(&buf).into_owned());
                }
                drop(captured);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        Recorded {
            url: format!("http://127.0.0.1:{port}{path}"),
            request,
            handle: Some(handle),
        }
    }
}
