//! Sending one prepared request upstream: the pooled reqwest client or the
//! raw hyper path, through the provider's outbound route (RT-07), following
//! at most one 307/308 redirect (CA-16).

#[allow(unused_imports)]
use super::*;
use crate::proxy::outbound_body::OutboundBody;
use crate::proxy::outbound_route::OutboundRoute;

/// Everything about one upstream request except its URL and headers.
pub(super) struct SendPlan<'a> {
    pub method: &'a http::Method,
    pub extensions: &'a Extensions,
    /// The outbound body and whether keys are sorted while writing; `None`
    /// for GET/HEAD.
    pub body: Option<(&'a Value, bool)>,
    pub request_is_streaming: bool,
    pub preserve_exact_header_case: bool,
    pub route: &'a OutboundRoute,
    /// Whole-request timeout of the raw path / non-streaming default.
    pub timeout: std::time::Duration,
}

impl SendPlan<'_> {
    fn outbound_body(&self) -> OutboundBody<'_> {
        match self.body {
            Some((value, sort_keys)) => OutboundBody::json(value, sort_keys),
            None => OutboundBody::Empty,
        }
    }
}

/// CA-16: where a 307/308 answer sends the request, if we may follow it:
/// same origin, or any `https` target. Other redirects are returned as is.
pub(super) fn redirect_target(url: &str, response: &ProxyResponse) -> Option<String> {
    let status = response.status().as_u16();
    if status != 307 && status != 308 {
        return None;
    }
    let location = response
        .headers()
        .get(http::header::LOCATION)?
        .to_str()
        .ok()?;
    let base = url::Url::parse(url).ok()?;
    let target = base.join(location).ok()?;
    let same_origin = target.origin() == base.origin();
    (same_origin || target.scheme() == "https").then(|| target.to_string())
}

/// Headers for the redirected request: the same ones for the same origin;
/// for another origin, a new `Host` and no credentials (as reqwest does).
pub(super) fn redirect_headers(
    url: &str,
    target: &str,
    headers: &http::HeaderMap,
) -> http::HeaderMap {
    let mut headers = headers.clone();
    let (Ok(from), Ok(to)) = (url::Url::parse(url), url::Url::parse(target)) else {
        return headers;
    };
    if from.origin() == to.origin() {
        return headers;
    }
    for name in [
        http::header::AUTHORIZATION,
        http::header::COOKIE,
        http::header::PROXY_AUTHORIZATION,
        http::header::WWW_AUTHENTICATE,
    ] {
        headers.remove(name);
    }
    if headers.contains_key(http::header::HOST) {
        let host = match (to.host_str(), to.port()) {
            (Some(host), Some(port)) => format!("{host}:{port}"),
            (Some(host), None) => host.to_string(),
            _ => String::new(),
        };
        if let Ok(value) = http::HeaderValue::from_str(&host) {
            headers.insert(http::header::HOST, value);
        }
    }
    headers
}

impl RequestForwarder {
    /// Send the request and follow one same-origin or HTTPS 307/308 redirect
    /// by re-running the body serializer against the new location (CA-16).
    pub(super) async fn send_upstream(
        &self,
        url: &str,
        headers: http::HeaderMap,
        plan: &SendPlan<'_>,
    ) -> Result<ProxyResponse, ProxyError> {
        let response = self.send_once(url, headers.clone(), plan).await?;
        let Some(target) = redirect_target(url, &response) else {
            return Ok(response);
        };
        log::info!(
            "[Forwarder] [CA-16] following {} redirect to {}",
            response.status().as_u16(),
            crate::proxy::redact::redact_url(&target)
        );
        drop(response);
        let headers = redirect_headers(url, &target, &headers);
        self.send_once(&target, headers, plan).await
    }

    async fn send_once(
        &self,
        url: &str,
        headers: http::HeaderMap,
        plan: &SendPlan<'_>,
    ) -> Result<ProxyResponse, ProxyError> {
        let route = plan.route;
        let upstream_proxy_url = route.proxy_url();
        // SOCKS5 代理不支持 CONNECT 隧道，需要用 reqwest
        let is_socks_proxy = route.is_socks();
        let outbound_body = plan.outbound_body();
        let timeout = plan.timeout;

        if is_socks_proxy || !plan.preserve_exact_header_case {
            // OpenAI / Copilot / Codex 类后端不依赖原始 header 大小写；走 reqwest
            // 连接池，避免 raw TCP/TLS path 每次请求都重新握手。SOCKS5 也只能走 reqwest。
            log::debug!(
                "[Forwarder] Using pooled reqwest client (preserve_exact_header_case={}, socks_proxy={is_socks_proxy})",
                plan.preserve_exact_header_case
            );
            let client = crate::proxy::http_client::client_for(route)?;
            let mut request = client.request(plan.method.clone(), url);
            if plan.request_is_streaming {
                // reqwest 的 timeout 是整请求超时；流式请求交给 response_processor
                // 的首包/静默期超时控制，避免长流被总时长误杀。
                request = request.timeout(std::time::Duration::from_secs(24 * 60 * 60));
            } else if !self.non_streaming_timeout.is_zero() {
                request = request.timeout(self.non_streaming_timeout);
            }
            for (key, value) in &headers {
                request = request.header(key, value);
            }
            // NX-01: large bodies stream through a bounded channel; small ones
            // stay a buffered (replayable) body as before.
            let (request, feed) = if outbound_body.is_small() {
                (request.body(outbound_body.to_vec()), None)
            } else {
                let (streamed, feed) = outbound_body.channel();
                (request.body(reqwest::Body::wrap(streamed)), Some(feed))
            };
            let send = request.send();
            let send = async move {
                match feed {
                    Some(feed) => crate::proxy::outbound_body::drive(send, feed).await,
                    None => send.await,
                }
            };
            let send_result = if plan.request_is_streaming {
                let header_timeout = if self.streaming_first_byte_timeout.is_zero() {
                    timeout
                } else {
                    self.streaming_first_byte_timeout
                };
                tokio::time::timeout(header_timeout, send)
                    .await
                    .map_err(|_| {
                        ProxyError::Timeout(format!(
                            "流式响应首包超时: {}s（上游未返回响应头）",
                            header_timeout.as_secs()
                        ))
                    })?
            } else {
                send.await
            };
            let reqwest_resp = send_result.map_err(map_reqwest_send_error)?;
            Ok(ProxyResponse::Reqwest(reqwest_resp))
        } else {
            // HTTP 代理或直连：走 hyper raw write（保持 header 大小写）
            // 如果有 HTTP 代理，hyper_client 会用 CONNECT 隧道穿过代理
            let uri: http::Uri = url
                .parse()
                .map_err(|e| ProxyError::ForwardFailed(format!("Invalid URL '{url}': {e}")))?;
            // PRX-03: for streaming requests the hyper call returns once the
            // response headers arrive, so apply the first-byte timeout here
            // exactly like the reqwest path does.
            let header_timeout =
                if plan.request_is_streaming && !self.streaming_first_byte_timeout.is_zero() {
                    self.streaming_first_byte_timeout
                } else {
                    timeout
                };
            crate::proxy::hyper_client::send_request_with_ca(
                uri,
                plan.method.clone(),
                headers,
                plan.extensions.clone(),
                outbound_body,
                header_timeout,
                upstream_proxy_url.as_deref(),
                route.ca_bundle.as_deref(),
            )
            .await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redirect(status: u16, location: &str) -> ProxyResponse {
        let mut headers = http::HeaderMap::new();
        headers.insert(http::header::LOCATION, location.parse().unwrap());
        ProxyResponse::buffered(
            http::StatusCode::from_u16(status).unwrap(),
            headers,
            bytes::Bytes::new(),
        )
    }

    #[test]
    fn only_safe_307_and_308_redirects_are_followed() {
        let url = "http://up.local:8080/v1/messages?beta=true";
        assert_eq!(
            redirect_target(url, &redirect(307, "/v2/messages")).as_deref(),
            Some("http://up.local:8080/v2/messages")
        );
        assert!(redirect_target(url, &redirect(308, "https://other.example/x")).is_some());
        assert!(redirect_target(url, &redirect(307, "http://other.example/x")).is_none());
        assert!(redirect_target(url, &redirect(307, "http://up.local:9090/x")).is_none());
        assert!(redirect_target(url, &redirect(302, "/v2/messages")).is_none());
        assert!(redirect_target(url, &redirect(301, "/v2/messages")).is_none());
    }

    #[test]
    fn cross_origin_redirects_drop_credentials_and_fix_host() {
        let mut headers = http::HeaderMap::new();
        headers.insert(http::header::HOST, "up.local:8080".parse().unwrap());
        headers.insert(http::header::AUTHORIZATION, "Bearer k".parse().unwrap());
        headers.insert("x-api-key", "k".parse().unwrap());
        let same = redirect_headers("http://up.local:8080/a", "http://up.local:8080/b", &headers);
        assert_eq!(same, headers);
        let other = redirect_headers(
            "http://up.local:8080/a",
            "https://other.example/b",
            &headers,
        );
        assert!(other.get(http::header::AUTHORIZATION).is_none());
        assert_eq!(other[http::header::HOST], "other.example");
        assert_eq!(other["x-api-key"], "k");
    }
}
