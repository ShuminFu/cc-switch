//! Upstream send + response classification for `forward()` (REF-03).

use super::*;

/// Inputs of [`RequestForwarder::send_upstream`].
pub(super) struct UpstreamSend<'a> {
    pub(super) method: &'a http::Method,
    pub(super) url: &'a str,
    pub(super) headers: http::HeaderMap,
    pub(super) extensions: &'a Extensions,
    pub(super) body_bytes: Vec<u8>,
    pub(super) request_is_streaming: bool,
    pub(super) preserve_exact_header_case: bool,
}

/// FIX-32: the upstream proxy for `url` — the one configured in CC Switch, or
/// else the environment's (`HTTPS_PROXY` / `HTTP_PROXY` / `ALL_PROXY` with
/// `NO_PROXY`), which reqwest already follows and the raw path now does too.
pub(super) fn upstream_proxy_for(url: &str) -> Option<String> {
    crate::proxy::http_client::get_current_proxy_url()
        .or_else(|| crate::proxy::http_client::env_proxy_for(url))
}

impl RequestForwarder {
    /// Send the request through the pooled reqwest client (SOCKS5 proxy, or
    /// upstreams that do not care about header case) or the raw hyper path
    /// that preserves the client's exact header case.
    ///
    /// FIX-31: both transports apply the same [`TimeoutPolicy`]: response
    /// headers within `first_byte` (streaming) or `total` (non-streaming),
    /// then `first_byte` / `idle` between body chunks of a stream, or the
    /// rest of `total` for a non-streaming body (which is buffered here).
    pub(super) async fn send_upstream(
        &self,
        req: UpstreamSend<'_>,
    ) -> Result<ProxyResponse, ProxyError> {
        let UpstreamSend {
            method,
            url,
            headers: ordered_headers,
            extensions,
            body_bytes,
            request_is_streaming,
            preserve_exact_header_case,
        } = req;

        let started = std::time::Instant::now();
        let header_timeout = self.timeouts.header_timeout(request_is_streaming);
        let header_timeout_error = || {
            ProxyError::Timeout(if request_is_streaming {
                crate::tr!(
                    "proxy.firstChunkTimeoutNoHeaders",
                    secs = header_timeout.as_secs()
                )
            } else {
                crate::tr!("proxy.timeoutSecs", secs = header_timeout.as_secs())
            })
        };

        let upstream_proxy_url = upstream_proxy_for(url);

        // SOCKS5 代理不支持 CONNECT 隧道，需要用 reqwest
        let is_socks_proxy = upstream_proxy_url
            .as_deref()
            .map(|u| u.starts_with("socks"))
            .unwrap_or(false);

        let response = if is_socks_proxy || !preserve_exact_header_case {
            // OpenAI / Copilot / Codex 类后端不依赖原始 header 大小写；走 reqwest
            // 连接池。SOCKS5 也只能走 reqwest。
            log::debug!(
                "[Forwarder] Using pooled reqwest client (preserve_exact_header_case={preserve_exact_header_case}, socks_proxy={is_socks_proxy})"
            );
            let client = crate::proxy::http_client::get();
            // The policy below bounds the exchange; override the client-wide
            // default so it does not cut long bodies short.
            let mut request = client
                .request(method.clone(), url)
                .timeout(std::time::Duration::from_secs(24 * 60 * 60));
            for (key, value) in &ordered_headers {
                request = request.header(key, value);
            }
            let send = request.body(body_bytes).send();
            let response = tokio::time::timeout(header_timeout, send)
                .await
                .map_err(|_| header_timeout_error())?
                .map_err(map_reqwest_send_error)?;
            ProxyResponse::Reqwest(response)
        } else {
            // HTTP 代理或直连：走 hyper raw write（保持 header 大小写）
            // 如果有 HTTP 代理，hyper_client 会用 CONNECT 隧道穿过代理
            let uri: http::Uri = url
                .parse()
                .map_err(|e| ProxyError::ForwardFailed(format!("Invalid URL '{url}': {e}")))?;
            let send = crate::proxy::hyper_client::send_request(
                uri,
                method.clone(),
                ordered_headers,
                extensions.clone(),
                body_bytes,
                upstream_proxy_url.as_deref(),
            );
            tokio::time::timeout(header_timeout, send)
                .await
                .map_err(|_| header_timeout_error())??
        };

        self.apply_body_timeouts(response, request_is_streaming, started)
            .await
    }

    /// FIX-31: the body half of the timeout policy (same for both transports).
    pub(super) async fn apply_body_timeouts(
        &self,
        response: ProxyResponse,
        request_is_streaming: bool,
        started: std::time::Instant,
    ) -> Result<ProxyResponse, ProxyError> {
        let status = response.status();
        if request_is_streaming {
            let policy = self.timeouts;
            if policy.first_byte.is_none() && policy.idle.is_none() {
                return Ok(response);
            }
            let headers = response.headers().clone();
            let stream = crate::proxy::timeout_policy::with_stream_timeouts(
                response.bytes_stream(),
                policy.first_byte,
                policy.idle,
            );
            return Ok(ProxyResponse::streamed(status, headers, stream));
        }

        let Some(total) = self.timeouts.total else {
            return Ok(response);
        };
        let remaining = total.saturating_sub(started.elapsed());
        let headers = response.headers().clone();
        let body = tokio::time::timeout(remaining, response.bytes())
            .await
            .map_err(|_| {
                ProxyError::Timeout(crate::tr!("proxy.bodyReadTimeout", secs = total.as_secs()))
            })??;
        Ok(ProxyResponse::buffered(status, headers, body))
    }

    /// 2xx: validate inside the retry loop so semantic failures can still fail
    /// over. Non-2xx: decode the (possibly compressed) error body into
    /// `ProxyError::UpstreamError`.
    pub(super) async fn classify_upstream_response(
        &self,
        response: ProxyResponse,
        request_is_streaming: bool,
        codex_responses_to_anthropic: bool,
        resolved_claude_api_format: Option<&str>,
    ) -> Result<ProxyResponse, ProxyError> {
        let status = response.status();

        if status.is_success() {
            let mut response = self
                .prepare_success_response_for_failover(response, request_is_streaming)
                .await?;
            // Streaming requests normally return SSE. If a compatible gateway
            // explicitly returns JSON instead, buffer and validate it inside the retry
            // loop as well so a 2xx Anthropic error envelope can still fail over. Do
            // not buffer unknown content types: some gateways omit the SSE header.
            if codex_responses_to_anthropic && (!request_is_streaming || response.is_json()) {
                response = self
                    .validate_codex_anthropic_success_response(response)
                    .await?;
            } else if matches!(resolved_claude_api_format, Some("openai_responses")) {
                if !request_is_streaming || response.is_json() {
                    // Claude→Responses gateways can also return a semantic failure in an
                    // HTTP 2xx Response object. Validate buffered/JSON bodies inside the
                    // retry loop so an early failure can still select another provider.
                    response = self.validate_responses_success_response(response).await?;
                } else {
                    // Delay committing the downstream stream until the upstream emits
                    // either productive output or a valid non-failure terminal event.
                    // A response.failed/error before output remains failover-safe.
                    response = self.validate_responses_stream_start(response).await?;
                }
            }
            Ok(response)
        } else {
            let status_code = status.as_u16();
            // 错误响应同样可能被上游压缩（content-encoding）。reqwest 未启用任何
            // 自动解压 feature，这里拿到的是原始字节；不解压的话，压缩过的错误体会
            // 在 from_utf8 处变成非 UTF-8 而被丢弃，隐藏掉上游的限流/鉴权等详情。
            let encoding = get_content_encoding(response.headers());
            let raw = response.bytes().await?;
            let decoded = match encoding {
                Some(encoding) => match decompress_body(&encoding, &raw) {
                    Ok(Some(decompressed)) => decompressed,
                    // 不支持的编码 / 解压失败：退回原始字节，尽量保留可读信息
                    _ => raw.to_vec(),
                },
                None => raw.to_vec(),
            };
            let body_text = String::from_utf8(decoded).ok();

            Err(ProxyError::UpstreamError {
                status: status_code,
                body: body_text,
            })
        }
    }
}
