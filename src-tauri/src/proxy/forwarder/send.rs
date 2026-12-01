//! `forward` 的发送与响应阶段（REF-12：自 `forward` 拆出，代码原样搬移）

use super::helpers::*;
use super::*;

/// 输出出站请求日志（URL 脱敏，正文受 body_log 开关与脱敏规则管辖）
pub(super) fn log_outbound_request(tag: &str, url: &str, body: &Value) {
    let request_model = body
        .get("model")
        .and_then(|v| v.as_str())
        .unwrap_or("<none>");
    log::info!(
        "[{tag}] >>> 请求 URL: {} (model={request_model})",
        redact_url_for_log(url)
    );
    if super::super::body_log::should_log_bodies() {
        if let Ok(body_str) = serde_json::to_string(body) {
            log::debug!(
                "[{tag}] >>> 请求体内容 ({}字节): {}",
                body_str.len(),
                super::super::body_log::redact_for_log(&body_str)
            );
        }
    }
}

/// 一次上游发送的定稿参数
pub(super) struct UpstreamSend<'a> {
    pub method: &'a http::Method,
    pub url: &'a str,
    pub headers: http::HeaderMap,
    pub extensions: &'a Extensions,
    pub body_bytes: Vec<u8>,
    pub request_is_streaming: bool,
    /// 走 hyper raw write 保持 header 大小写（否则用 reqwest 连接池）
    pub preserve_exact_header_case: bool,
}

impl RequestForwarder {
    /// 发送请求：SOCKS5 代理或不需要保持 header 大小写时走 reqwest 连接池，
    /// 否则走 hyper raw write（HTTP 代理用 CONNECT 隧道）。
    pub(super) async fn send_upstream(
        &self,
        send: UpstreamSend<'_>,
    ) -> Result<ProxyResponse, ProxyError> {
        let UpstreamSend {
            method,
            url,
            headers: ordered_headers,
            extensions,
            body_bytes,
            request_is_streaming,
            preserve_exact_header_case,
        } = send;

        // 确定超时
        let timeout = if self.non_streaming_timeout.is_zero() {
            std::time::Duration::from_secs(600) // 默认 600 秒
        } else {
            self.non_streaming_timeout
        };

        // 流式请求等待响应头的超时：两条发送路径共用（PRX-10，hyper 路径此前误用非流式超时）
        let streaming_header_timeout = if self.streaming_first_byte_timeout.is_zero() {
            timeout
        } else {
            self.streaming_first_byte_timeout
        };

        // 获取全局代理 URL
        let upstream_proxy_url: Option<String> = super::super::http_client::get_current_proxy_url();

        // SOCKS5 代理不支持 CONNECT 隧道，需要用 reqwest
        let is_socks_proxy = upstream_proxy_url
            .as_deref()
            .map(|u| u.starts_with("socks5"))
            .unwrap_or(false);

        if is_socks_proxy || !preserve_exact_header_case {
            // OpenAI / Copilot / Codex 类后端不依赖原始 header 大小写；走 reqwest
            // 连接池，避免 raw TCP/TLS path 每次请求都重新握手。SOCKS5 也只能走 reqwest。
            log::debug!(
                "[Forwarder] Using pooled reqwest client (preserve_exact_header_case={preserve_exact_header_case}, socks_proxy={is_socks_proxy})"
            );
            let client = super::super::http_client::get();
            let mut request = client.request(method.clone(), url);
            if request_is_streaming {
                // reqwest 的 timeout 是整请求超时；流式请求交给 response_processor
                // 的首包/静默期超时控制，避免长流被总时长误杀。
                request = request.timeout(std::time::Duration::from_secs(24 * 60 * 60));
            } else if !self.non_streaming_timeout.is_zero() {
                request = request.timeout(self.non_streaming_timeout);
            }
            for (key, value) in &ordered_headers {
                request = request.header(key, value);
            }
            let send = request.body(body_bytes).send();
            let send_result = if request_is_streaming {
                let header_timeout = streaming_header_timeout;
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
            super::super::hyper_client::send_request(
                uri,
                method.clone(),
                ordered_headers,
                extensions.clone(),
                body_bytes,
                if request_is_streaming {
                    streaming_header_timeout
                } else {
                    timeout
                },
                upstream_proxy_url.as_deref(),
            )
            .await
        }
    }

    /// 检查响应状态：2xx 在 retry loop 内完成首包 / 语义校验；其余读出（并解压）
    /// 错误体，转为 `UpstreamError`。两种情况都会结束请求检查器记录。
    pub(super) async fn finish_upstream_response(
        &self,
        response: ProxyResponse,
        inspect_guard: Option<super::super::inspector::InspectGuard>,
        request_is_streaming: bool,
        codex_responses_to_anthropic: bool,
        resolved_claude_api_format: Option<&str>,
    ) -> Result<ProxyResponse, ProxyError> {
        let status = response.status();

        if status.is_success() {
            if let Some(guard) = inspect_guard {
                guard.finish(status.as_u16(), response.headers(), None);
            }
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
            let forwarded_headers = forwardable_error_headers(response.headers());
            let inspect_headers = if inspect_guard.is_some() {
                response.headers().clone()
            } else {
                http::HeaderMap::new()
            };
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
            if let Some(guard) = inspect_guard {
                guard.finish(status_code, &inspect_headers, body_text.as_deref());
            }

            Err(ProxyError::UpstreamError {
                status: status_code,
                body: body_text,
                headers: forwarded_headers,
            })
        }
    }
}
