use futures::future::join_all;
use reqwest::{Client, Url};
use serde::Serialize;
use std::time::Instant;

use crate::error::AppError;

const DEFAULT_TIMEOUT_SECS: u64 = 8;
const MAX_TIMEOUT_SECS: u64 = 30;
const MIN_TIMEOUT_SECS: u64 = 2;
/// 单次测速最多处理的 URL 数（PLAT-11）
const MAX_URLS: usize = 20;
/// 计时采样次数；结果取中位数，抖动 = 最大值 - 最小值
const SAMPLES: usize = 3;
/// 热身请求最多读取的响应体字节数（读完才能复用连接）
const WARMUP_BODY_LIMIT: usize = 64 * 1024;

/// 端点测速结果
#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct EndpointLatency {
    pub url: String,
    pub latency: Option<u128>,
    /// 多次采样的抖动（最大 - 最小，毫秒）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jitter: Option<u128>,
    pub status: Option<u16>,
    pub error: Option<String>,
}

/// 读取并丢弃响应体（至多 `limit` 字节），让连接回到连接池以便后续请求复用。
async fn drain_body(mut resp: reqwest::Response, limit: usize) {
    let mut read = 0usize;
    while let Ok(Some(chunk)) = resp.chunk().await {
        read += chunk.len();
        if read >= limit {
            break;
        }
    }
}

fn median(sorted: &[u128]) -> u128 {
    sorted[sorted.len() / 2]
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

            if idx >= MAX_URLS {
                results[idx] = Some(EndpointLatency {
                    url: trimmed,
                    latency: None,
                    jitter: None,
                    status: None,
                    error: Some(format!("一次最多测试 {MAX_URLS} 个地址")),
                });
                continue;
            }

            if trimmed.is_empty() {
                results[idx] = Some(EndpointLatency {
                    url: raw_url,
                    latency: None,
                    jitter: None,
                    status: None,
                    error: Some("URL 不能为空".to_string()),
                });
                continue;
            }

            match Url::parse(&trimmed) {
                Ok(parsed_url) if !matches!(parsed_url.scheme(), "http" | "https") => {
                    results[idx] = Some(EndpointLatency {
                        url: trimmed,
                        latency: None,
                        jitter: None,
                        status: None,
                        error: Some("仅支持 http / https 地址".to_string()),
                    });
                }
                Ok(parsed_url) => valid_targets.push((idx, trimmed, parsed_url)),
                Err(err) => {
                    results[idx] = Some(EndpointLatency {
                        url: trimmed,
                        latency: None,
                        jitter: None,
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
                // 热身：建立连接并读完响应体，后续请求才能复用同一连接（PLAT-11）
                if let Ok(resp) = client
                    .get(parsed_url.clone())
                    .timeout(request_timeout)
                    .send()
                    .await
                {
                    drain_body(resp, WARMUP_BODY_LIMIT).await;
                }

                let mut samples = Vec::with_capacity(SAMPLES);
                let mut last_status = None;
                let mut last_error = None;
                for _ in 0..SAMPLES {
                    let start = Instant::now();
                    match client
                        .get(parsed_url.clone())
                        .timeout(request_timeout)
                        .send()
                        .await
                    {
                        Ok(resp) => {
                            samples.push(start.elapsed().as_millis());
                            last_status = Some(resp.status().as_u16());
                            drain_body(resp, WARMUP_BODY_LIMIT).await;
                        }
                        Err(err) => {
                            last_status = err.status().map(|s| s.as_u16()).or(last_status);
                            last_error = Some(if err.is_timeout() {
                                "请求超时".to_string()
                            } else if err.is_connect() {
                                "连接失败".to_string()
                            } else {
                                err.to_string()
                            });
                            // 超时 / 连接失败不再继续采样，避免把总耗时拉长 3 倍
                            break;
                        }
                    }
                }

                let latency = if samples.is_empty() {
                    EndpointLatency {
                        url: trimmed,
                        latency: None,
                        jitter: None,
                        status: last_status,
                        error: last_error,
                    }
                } else {
                    samples.sort_unstable();
                    EndpointLatency {
                        url: trimmed,
                        latency: Some(median(&samples)),
                        jitter: (samples.len() > 1)
                            .then(|| samples[samples.len() - 1] - samples[0]),
                        status: last_status,
                        error: None,
                    }
                };

                (idx, latency)
            }
        });

        for (idx, latency) in join_all(tasks).await {
            results[idx] = Some(latency);
        }

        Ok(results.into_iter().flatten().collect::<Vec<_>>())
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

    #[tokio::test]
    async fn rejects_non_http_schemes_and_caps_url_count() {
        let mut urls = vec!["file:///etc/passwd".to_string()];
        urls.extend((0..25).map(|i| format!("not a url {i}")));
        let results = SpeedtestService::test_endpoints(urls, Some(2))
            .await
            .unwrap();
        assert_eq!(results.len(), 26);
        assert!(results[0].error.as_deref().unwrap().contains("http"));
        assert!(results[25].error.as_deref().unwrap().contains("20"));
    }

    #[test]
    fn median_of_sorted_samples() {
        assert_eq!(median(&[1, 5, 9]), 5);
        assert_eq!(median(&[7]), 7);
    }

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
}
