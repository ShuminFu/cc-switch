use futures::future::join_all;
use reqwest::{Client, Url};
use serde::Serialize;
use std::time::Instant;

use crate::error::AppError;

const DEFAULT_TIMEOUT_SECS: u64 = 8;
const MAX_TIMEOUT_SECS: u64 = 30;
const MIN_TIMEOUT_SECS: u64 = 2;

/// 端点测速结果
#[derive(Debug, Clone, Serialize)]
pub struct EndpointLatency {
    pub url: String,
    pub latency: Option<u128>,
    pub status: Option<u16>,
    pub error: Option<String>,
}

/// 网络测速相关业务
pub struct SpeedtestService;

impl SpeedtestService {
    /// 测试一组端点的响应延迟。
    pub async fn test_endpoints(
        urls: Vec<String>,
        timeout_secs: Option<u64>,
    ) -> Result<Vec<EndpointLatency>, AppError> {
        if urls.is_empty() {
            return Ok(vec![]);
        }

        let mut results: Vec<Option<EndpointLatency>> = vec![None; urls.len()];
        let mut valid_targets = Vec::new();

        for (idx, raw_url) in urls.into_iter().enumerate() {
            let trimmed = raw_url.trim().to_string();

            if trimmed.is_empty() {
                results[idx] = Some(EndpointLatency {
                    url: raw_url,
                    latency: None,
                    status: None,
                    error: Some("URL 不能为空".to_string()),
                });
                continue;
            }

            match Url::parse(&trimmed) {
                Ok(parsed_url) => valid_targets.push((idx, trimmed, parsed_url)),
                Err(err) => {
                    results[idx] = Some(EndpointLatency {
                        url: trimmed,
                        latency: None,
                        status: None,
                        error: Some(format!("URL 无效: {err}")),
                    });
                }
            }
        }

        if valid_targets.is_empty() {
            return Ok(results.into_iter().flatten().collect::<Vec<_>>());
        }

        let timeout = Self::sanitize_timeout(timeout_secs);
        let (client, request_timeout) = Self::build_client(timeout)?;

        let tasks = valid_targets.into_iter().map(|(idx, trimmed, parsed_url)| {
            let client = client.clone();
            async move {
                // 先进行一次热身请求，仅用于复用连接/绕过首包惩罚。
                // A failed warm-up is the result: an endpoint that never
                // answers reports after one timeout, not two (CCS-239).
                if let Err(err) = client
                    .get(parsed_url.clone())
                    .timeout(request_timeout)
                    .send()
                    .await
                {
                    return (idx, Self::failed(trimmed, err));
                }

                // 第二次请求开始计时，并将其作为结果返回。
                // It gets a full timeout, so a slow warm-up cannot cut it short.
                let start = Instant::now();
                let latency = match client.get(parsed_url).timeout(request_timeout).send().await {
                    Ok(resp) => EndpointLatency {
                        url: trimmed,
                        latency: Some(start.elapsed().as_millis()),
                        status: Some(resp.status().as_u16()),
                        error: None,
                    },
                    Err(err) => Self::failed(trimmed, err),
                };

                (idx, latency)
            }
        });

        for (idx, latency) in join_all(tasks).await {
            results[idx] = Some(latency);
        }

        Ok(results.into_iter().flatten().collect::<Vec<_>>())
    }

    fn failed(url: String, err: reqwest::Error) -> EndpointLatency {
        let error_message = if err.is_timeout() {
            "请求超时".to_string()
        } else if err.is_connect() {
            "连接失败".to_string()
        } else {
            err.to_string()
        };
        EndpointLatency {
            url,
            latency: None,
            status: err.status().map(|s| s.as_u16()),
            error: Some(error_message),
        }
    }

    fn build_client(timeout_secs: u64) -> Result<(Client, std::time::Duration), AppError> {
        // 使用全局 HTTP 客户端（已包含代理配置）
        // 返回 timeout Duration 供请求级别使用
        let timeout = std::time::Duration::from_secs(timeout_secs);
        Ok((crate::proxy::http_client::get(), timeout))
    }

    fn sanitize_timeout(timeout_secs: Option<u64>) -> u64 {
        let secs = timeout_secs.unwrap_or(DEFAULT_TIMEOUT_SECS);
        secs.clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_timeout_clamps_values() {
        assert_eq!(
            SpeedtestService::sanitize_timeout(Some(1)),
            MIN_TIMEOUT_SECS
        );
        assert_eq!(
            SpeedtestService::sanitize_timeout(Some(999)),
            MAX_TIMEOUT_SECS
        );
        assert_eq!(
            SpeedtestService::sanitize_timeout(Some(10)),
            10.clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS)
        );
        assert_eq!(
            SpeedtestService::sanitize_timeout(None),
            DEFAULT_TIMEOUT_SECS
        );
    }

    #[test]
    fn test_endpoints_handles_empty_list() {
        let result =
            tauri::async_runtime::block_on(SpeedtestService::test_endpoints(Vec::new(), Some(5)))
                .expect("empty list should succeed");
        assert!(result.is_empty());
    }

    #[test]
    fn test_endpoints_reports_invalid_url() {
        let result = tauri::async_runtime::block_on(SpeedtestService::test_endpoints(
            vec!["not a url".into(), "".into()],
            None,
        ))
        .expect("invalid inputs should still succeed");

        assert_eq!(result.len(), 2);
        assert!(
            result[0]
                .error
                .as_deref()
                .unwrap_or_default()
                .starts_with("URL 无效"),
            "invalid url should yield parse error"
        );
        assert_eq!(
            result[1].error.as_deref(),
            Some("URL 不能为空"),
            "empty url should report validation error"
        );
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn an_endpoint_that_never_answers_reports_after_one_timeout() {
        let _no_proxy = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        // Connections complete in the backlog but no response ever comes.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}/", listener.local_addr().expect("addr"));

        let started = std::time::Instant::now();
        let result = SpeedtestService::test_endpoints(vec![url], Some(5))
            .await
            .expect("speed test runs");
        let elapsed = started.elapsed();
        drop(listener);

        assert_eq!(result[0].error.as_deref(), Some("请求超时"));
        assert!(result[0].latency.is_none());
        assert!(
            elapsed < std::time::Duration::from_secs(6),
            "took {elapsed:?}"
        );
    }

    /// CCS-239 follow-up: a slow warm-up must not eat the measured request's
    /// timeout. Each answer takes 1.3s; with a 2s timeout the measurement
    /// used to get only the 0.7s left over and time out.
    #[tokio::test]
    #[serial_test::serial]
    async fn a_slow_warm_up_leaves_the_measured_request_a_full_timeout() {
        use std::io::{Read, Write};
        let _no_proxy = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}/", listener.local_addr().expect("addr"));
        std::thread::spawn(move || {
            for mut stream in listener.incoming().take(2).flatten() {
                let mut request = Vec::new();
                let mut buf = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(1300));
                let _ = stream.write_all(
                    b"HTTP/1.1 204 No Content\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                );
            }
        });

        let result = SpeedtestService::test_endpoints(vec![url], Some(2))
            .await
            .expect("speed test runs");

        assert_eq!(result[0].error, None, "{:?}", result[0]);
        assert_eq!(result[0].status, Some(204));
        assert!(
            result[0].latency.is_some_and(|ms| ms >= 1000),
            "{:?}",
            result[0]
        );
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn a_refused_warm_up_is_reported_as_a_connection_failure() {
        let _no_proxy = crate::test_support::loopback::ensure_no_proxy_for_loopback();
        let url = crate::test_support::loopback::refused_base_url();
        let result = SpeedtestService::test_endpoints(vec![url], Some(2))
            .await
            .expect("speed test runs");
        assert_eq!(result[0].error.as_deref(), Some("连接失败"));
        assert!(result[0].latency.is_none());
    }
}
