//! 供应商连通性检查命令
//!
//! 注意：本检查只探测 base_url 是否可达，不发真实大模型请求，也不触碰故障转移
//! 熔断器（熔断器由真实转发流量驱动）。详见 `services::stream_check`。

use crate::app_config::AppType;
use crate::commands::copilot::CopilotAuthState;
use crate::error::AppError;
use crate::services::stream_check::{
    HealthStatus, StreamCheckConfig, StreamCheckLogEntry, StreamCheckResult, StreamCheckService,
};
use crate::store::AppState;
use futures::StreamExt;
use std::collections::HashSet;
use std::future::Future;
use tauri::State;

/// "全部检查"的最大并发探测数：并发能把 N 个超时端点的总耗时从 N 倍降下来，
/// 但并发过高可能触发中转站的限流，故封顶为 4。
const STREAM_CHECK_CONCURRENCY: usize = 4;

/// 以最多 `limit` 个并发执行 `f(item)`，结果按输入顺序返回。
///
/// 用 `buffer_unordered` 调度：任一项完成即释放槽位、启动下一项，慢端点只占住自己的
/// 槽位。（`buffered` 会让已完成但排在慢项之后的结果继续占槽，导致队头阻塞。）
/// 完成顺序不定，因此先带上输入下标，最后按下标重排。futures 由调用方直接轮询
/// （不 spawn），因此可以借用命令的 `State<'_, …>`。
async fn run_bounded<T, R, F, Fut>(items: Vec<T>, limit: usize, mut f: F) -> Vec<R>
where
    F: FnMut(T) -> Fut,
    Fut: Future<Output = R>,
{
    let mut indexed: Vec<(usize, R)> = futures::stream::iter(items.into_iter().enumerate())
        .map(|(idx, item)| {
            let fut = f(item);
            async move { (idx, fut.await) }
        })
        .buffer_unordered(limit.max(1))
        .collect()
        .await;
    indexed.sort_unstable_by_key(|(idx, _)| *idx);
    indexed.into_iter().map(|(_, result)| result).collect()
}

/// 连通性检查（单个供应商）
#[tauri::command]
pub async fn stream_check_provider(
    state: State<'_, AppState>,
    copilot_state: State<'_, CopilotAuthState>,
    app_type: AppType,
    provider_id: String,
) -> Result<StreamCheckResult, AppError> {
    let config = state.db.get_stream_check_config()?;

    let providers = state.db.get_all_providers(app_type.as_str())?;
    let provider = providers
        .get(&provider_id)
        .ok_or_else(|| AppError::Message(format!("供应商 {provider_id} 不存在")))?;

    // Copilot 端点是动态的（随 OAuth token 解析），需预先取出 host 再探测；
    // 其余供应商传 None，由服务层从 settings_config 提取 base_url。无需鉴权。
    let base_url_override = resolve_copilot_base_url_override(provider, &copilot_state).await;
    let result =
        StreamCheckService::check_with_retry(&app_type, provider, &config, base_url_override)
            .await?;

    // 记录日志
    let _ =
        state
            .db
            .save_stream_check_log(&provider_id, &provider.name, app_type.as_str(), &result);

    Ok(result)
}

/// 批量连通性检查
#[tauri::command]
pub async fn stream_check_all_providers(
    state: State<'_, AppState>,
    copilot_state: State<'_, CopilotAuthState>,
    app_type: AppType,
    proxy_targets_only: bool,
) -> Result<Vec<(String, StreamCheckResult)>, AppError> {
    let config = state.db.get_stream_check_config()?;
    let providers = state.db.get_all_providers(app_type.as_str())?;

    let allowed_ids: Option<HashSet<String>> = if proxy_targets_only {
        let mut ids = HashSet::new();
        if let Ok(Some(current_id)) = state.db.get_current_provider(app_type.as_str()) {
            ids.insert(current_id);
        }
        if let Ok(queue) = state.db.get_failover_queue(app_type.as_str()) {
            for item in queue {
                ids.insert(item.provider_id);
            }
        }
        Some(ids)
    } else {
        None
    };

    // 先按现有规则筛出候选（保持 get_all_providers 的顺序），再有界并发探测。
    let candidates: Vec<(String, crate::provider::Provider)> = providers
        .into_iter()
        .filter(|(id, provider)| {
            // Official OAuth providers intentionally have no user-configured probe
            // target. Never turn their runtime adapter defaults into unauthenticated
            // network probes against first-party endpoints.
            provider.category.as_deref() != Some("official")
                && allowed_ids.as_ref().is_none_or(|ids| ids.contains(id))
        })
        .collect();

    // 注意：与单个检查一样，批量检查不重置熔断器、不触碰故障转移队列。
    let state = &state;
    let copilot_state = &copilot_state;
    let config = &config;
    let app_type = &app_type;
    let results = run_bounded(
        candidates,
        STREAM_CHECK_CONCURRENCY,
        |(id, provider)| async move {
            let base_url_override =
                resolve_copilot_base_url_override(&provider, copilot_state).await;
            let result = StreamCheckService::check_with_retry(
                app_type,
                &provider,
                config,
                base_url_override,
            )
            .await
            .unwrap_or_else(|e| StreamCheckResult {
                status: HealthStatus::Failed,
                success: false,
                message: e.to_string(),
                response_time_ms: None,
                http_status: None,
                model_used: String::new(),
                tested_at: chrono::Utc::now().timestamp(),
                retry_count: 0,
                error_category: None,
            });

            let _ = state
                .db
                .save_stream_check_log(&id, &provider.name, app_type.as_str(), &result);

            (id, result)
        },
    )
    .await;

    Ok(results)
}

/// 每个供应商最近一次的连通性检查结果（供卡片状态点展示，重启后依然可见）
#[tauri::command]
pub async fn get_latest_stream_checks(
    state: State<'_, AppState>,
    app_type: AppType,
) -> Result<Vec<StreamCheckLogEntry>, AppError> {
    // 读库放到阻塞线程池，避免占用 async worker（与 commands/usage.rs 的 run_db 同理）
    let db = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || db.get_latest_stream_checks(app_type.as_str()))
        .await
        .map_err(|e| AppError::Message(format!("数据库任务执行失败: {e}")))?
}

/// 获取连通性检查配置
#[tauri::command]
pub fn get_stream_check_config(state: State<'_, AppState>) -> Result<StreamCheckConfig, AppError> {
    state.db.get_stream_check_config()
}

/// 保存连通性检查配置
#[tauri::command]
pub fn save_stream_check_config(
    state: State<'_, AppState>,
    config: StreamCheckConfig,
) -> Result<(), AppError> {
    state.db.save_stream_check_config(&config)
}

/// Copilot 供应商的 base_url 需要从 OAuth 管理器动态解析（按账号或默认端点）。
/// `is_full_url` 的供应商已是完整地址，无需解析。
///
/// 不会失败：端点解析在拿不到账号信息时回退到默认端点（两者都返回 `String`）。
async fn resolve_copilot_base_url_override(
    provider: &crate::provider::Provider,
    copilot_state: &State<'_, CopilotAuthState>,
) -> Option<String> {
    let is_copilot = is_copilot_provider(provider);
    let is_full_url = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.is_full_url)
        .unwrap_or(false);

    if !is_copilot || is_full_url {
        return None;
    }

    let auth_manager = copilot_state.0.read().await;
    let account_id = provider
        .meta
        .as_ref()
        .and_then(|meta| meta.managed_account_id_for("github_copilot"));

    let endpoint = match account_id.as_deref() {
        Some(id) => auth_manager.get_api_endpoint(id).await,
        None => auth_manager.get_default_api_endpoint().await,
    };

    Some(endpoint)
}

fn is_copilot_provider(provider: &crate::provider::Provider) -> bool {
    provider
        .meta
        .as_ref()
        .and_then(|meta| meta.provider_type.as_deref())
        == Some("github_copilot")
        || provider
            .settings_config
            .pointer("/env/ANTHROPIC_BASE_URL")
            .and_then(|value| value.as_str())
            .map(|url| url.contains("githubcopilot.com"))
            .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::{is_copilot_provider, run_bounded};
    use crate::provider::{Provider, ProviderMeta};
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::time::Duration;

    #[tokio::test]
    async fn run_bounded_preserves_input_order() {
        // Earlier items sleep longer, so they finish last; the output must
        // still follow the input order.
        let items: Vec<u64> = (0..6).collect();
        let results = run_bounded(items, 4, |i| async move {
            tokio::time::sleep(Duration::from_millis((6 - i) * 15)).await;
            i * 10
        })
        .await;
        assert_eq!(results, vec![0, 10, 20, 30, 40, 50]);
    }

    #[tokio::test]
    async fn run_bounded_never_exceeds_limit() {
        let in_flight = AtomicUsize::new(0);
        let max_seen = AtomicUsize::new(0);
        let items: Vec<usize> = (0..12).collect();

        let results = run_bounded(items, 4, |i| {
            let in_flight = &in_flight;
            let max_seen = &max_seen;
            async move {
                let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                max_seen.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(10)).await;
                in_flight.fetch_sub(1, Ordering::SeqCst);
                i
            }
        })
        .await;

        assert_eq!(results, (0..12).collect::<Vec<_>>());
        let max = max_seen.load(Ordering::SeqCst);
        assert!(max <= 4, "at most 4 in flight, saw {max}");
        assert!(
            max > 1,
            "checks should actually run concurrently, saw {max}"
        );
        assert_eq!(in_flight.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn run_bounded_slow_item_does_not_block_later_items() {
        // Items 0, 4 and 8 are slow (a black-holed endpoint), the rest are fast.
        // A slow item must only hold its own slot: items 4 and 8 have to start
        // while item 0 is still running, instead of queueing behind it.
        const SLOW_MS: u64 = 400;
        let slow_head_done = AtomicBool::new(false);
        let in_flight = AtomicUsize::new(0);
        let max_seen = AtomicUsize::new(0);
        let started_while_head_running = Mutex::new(vec![None::<bool>; 12]);
        let items: Vec<usize> = (0..12).collect();

        let results = run_bounded(items, 4, |i| {
            let slow_head_done = &slow_head_done;
            let in_flight = &in_flight;
            let max_seen = &max_seen;
            let started = &started_while_head_running;
            async move {
                started.lock().unwrap()[i] = Some(!slow_head_done.load(Ordering::SeqCst));
                let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                max_seen.fetch_max(now, Ordering::SeqCst);
                let ms = if i % 4 == 0 { SLOW_MS } else { 10 };
                tokio::time::sleep(Duration::from_millis(ms)).await;
                in_flight.fetch_sub(1, Ordering::SeqCst);
                if i == 0 {
                    slow_head_done.store(true, Ordering::SeqCst);
                }
                i
            }
        })
        .await;

        assert_eq!(results, (0..12).collect::<Vec<_>>());
        let started = started_while_head_running.into_inner().unwrap();
        assert_eq!(
            started[4],
            Some(true),
            "item 4 must start while slow item 0 is still running: {started:?}"
        );
        assert_eq!(
            started[8],
            Some(true),
            "item 8 must start while slow item 0 is still running: {started:?}"
        );
        let max = max_seen.load(Ordering::SeqCst);
        assert!(max <= 4, "at most 4 in flight, saw {max}");
        assert_eq!(in_flight.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn run_bounded_handles_empty_input() {
        let results: Vec<u32> = run_bounded(Vec::<u32>::new(), 4, |i| async move { i }).await;
        assert!(results.is_empty());
    }

    #[test]
    fn copilot_provider_detection_accepts_provider_type_or_base_url() {
        let typed_provider = Provider {
            id: "p1".to_string(),
            name: "typed".to_string(),
            settings_config: json!({}),
            website_url: None,
            category: None,
            created_at: None,
            sort_index: None,
            notes: None,
            meta: Some(ProviderMeta {
                provider_type: Some("github_copilot".to_string()),
                ..Default::default()
            }),
            icon: None,
            icon_color: None,
            in_failover_queue: false,
        };
        assert!(is_copilot_provider(&typed_provider));

        let url_provider = Provider {
            id: "p2".to_string(),
            name: "url".to_string(),
            settings_config: json!({
                "env": {
                    "ANTHROPIC_BASE_URL": "https://api.githubcopilot.com"
                }
            }),
            website_url: None,
            category: None,
            created_at: None,
            sort_index: None,
            notes: None,
            meta: None,
            icon: None,
            icon_color: None,
            in_failover_queue: false,
        };
        assert!(is_copilot_provider(&url_provider));
    }

    #[test]
    fn copilot_full_url_metadata_is_available_for_override_guard() {
        let provider = Provider {
            id: "p3".to_string(),
            name: "relay".to_string(),
            settings_config: json!({}),
            website_url: None,
            category: None,
            created_at: None,
            sort_index: None,
            notes: None,
            meta: Some(ProviderMeta {
                provider_type: Some("github_copilot".to_string()),
                is_full_url: Some(true),
                ..Default::default()
            }),
            icon: None,
            icon_color: None,
            in_failover_queue: false,
        };

        assert!(is_copilot_provider(&provider));
        assert_eq!(
            provider.meta.as_ref().and_then(|meta| meta.is_full_url),
            Some(true)
        );
    }
}
