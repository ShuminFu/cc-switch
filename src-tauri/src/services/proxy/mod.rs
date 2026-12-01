//! 代理服务业务逻辑层
//!
//! 提供代理服务器的启动、停止和配置管理

use crate::app_config::AppType;
use crate::config::{get_claude_settings_path, read_json_file, write_json_file};
use crate::database::Database;
use crate::provider::Provider;
use crate::proxy::server::ProxyServer;
use crate::proxy::switch_lock::SwitchLockManager;
use crate::proxy::types::*;
use crate::services::provider::{
    build_effective_settings_with_common_config, write_live_with_common_config,
};
use serde_json::{json, Map, Value};
use std::str::FromStr;
use std::sync::Arc;
use tauri::Emitter;
use tokio::sync::RwLock;

/// 用于接管 Live 配置时的占位符（避免客户端提示缺少 key，同时不泄露真实 Token）
/// FEAT-03: the per-install proxy access token takeover writes as each
/// client's API key (replaces the old fixed `PROXY_MANAGED` placeholder).
fn proxy_token() -> String {
    crate::proxy::access_token::install_token()
}

/// Whether a live-config value is a CC Switch proxy token (current or legacy).
fn is_proxy_token(value: &str) -> bool {
    crate::proxy::access_token::is_proxy_token(value)
}

/// 代理接管模式下需要从 Claude Live 配置中移除的"模型覆盖"字段。
///
/// 原因：接管模式下 `*_MODEL` 必须由 CC Switch 写成稳定的 Claude 角色别名，
/// 再由本地代理映射到当前供应商真实模型；`*_MODEL_NAME` 也需要同步接管，
/// 否则 Claude Code 模型菜单会残留上一个供应商的显示名称。
const CLAUDE_MODEL_OVERRIDE_ENV_KEYS: [&str; 12] = [
    "ANTHROPIC_MODEL",
    "ANTHROPIC_REASONING_MODEL", // legacy: 已废弃，但旧配置可能残留
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME",
    "ANTHROPIC_SMALL_FAST_MODEL", // Legacy key (已废弃)：历史版本使用该字段区分 small/fast 模型
    "CLAUDE_CODE_SUBAGENT_MODEL",
];

const CLAUDE_TAKEOVER_HAIKU_MODEL: &str = "claude-haiku-4-5";
const CLAUDE_TAKEOVER_SONNET_MODEL: &str = "claude-sonnet-4-6";
const CLAUDE_TAKEOVER_OPUS_MODEL: &str = "claude-opus-4-8";
const CLAUDE_TAKEOVER_FABLE_MODEL: &str = "claude-fable-5";
// 写给 Claude Code 时沿用文档示例的大写形式；解析侧大小写不敏感。
const CLAUDE_ONE_M_MARKER_FOR_CLIENT: &str = "[1M]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClaudeTakeoverAuthPolicy {
    PreserveExistingOrAuthToken,
    ManagedAccount { keep_auth_token: bool },
}

pub(crate) mod app_live;
pub mod error;
pub use error::ProxyServiceError;
pub(crate) mod apps;
mod backup;
mod hot_switch;
mod lifecycle;
mod recovery;
mod release_merge;
mod takeover;

#[derive(Clone)]
pub struct ProxyService {
    db: Arc<Database>,
    server: Arc<RwLock<Option<ProxyServer>>>,
    /// AppHandle，用于传递给 ProxyServer 以支持故障转移时的 UI 更新
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
    switch_locks: SwitchLockManager,
    /// FIX-06：串行化 start / stop，避免并发启动（UI、托盘、故障转移、项目切换）
    /// 在「检查是否运行」与「保存服务器实例」之间竞争，导致创建两个服务器
    lifecycle_lock: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HotSwitchOutcome {
    pub logical_target_changed: bool,
}

impl ProxyService {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            server: Arc::new(RwLock::new(None)),
            app_handle: Arc::new(RwLock::new(None)),
            switch_locks: SwitchLockManager::new(),
            lifecycle_lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// 设置 AppHandle（在应用初始化时调用）
    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        block_on_runtime(async {
            *self.app_handle.write().await = Some(handle);
        });
    }

    /// The running server's provider router, if the proxy is running.
    pub(crate) async fn current_router(
        &self,
    ) -> Option<Arc<crate::proxy::provider_router::ProviderRouter>> {
        self.server
            .read()
            .await
            .as_ref()
            .map(ProxyServer::provider_router)
    }

    /// PERF-07: reset provider health in the database and, when the proxy is
    /// (or was just) running, in its router's memory and breakers, so a
    /// pending health flush cannot bring stale rows back.
    pub(crate) async fn clear_provider_health(
        &self,
        router: Option<Arc<crate::proxy::provider_router::ProviderRouter>>,
        app_type: Option<&str>,
    ) -> Result<(), crate::error::AppError> {
        if let Some(router) = router {
            return router.clear_health(app_type).await;
        }
        let app = app_type.map(str::to_string);
        self.db
            .run_blocking(move |db| match app {
                Some(app) => db.clear_provider_health_for_app(&app),
                None => db.clear_all_provider_health(),
            })
            .await
    }

    pub(crate) async fn lock_switch_for_app(
        &self,
        app_type: &str,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        self.switch_locks.lock_for_app(app_type).await
    }
}

/// FIX-05: drive `fut` to completion from synchronous code.
///
/// Replaces the futures-crate executor `block_on`, which parks the calling thread
/// without a Tokio context (Tokio-only primitives inside panic) and, on a
/// runtime worker, stalls every task scheduled on it.
///
/// - No runtime on this thread (Tauri main thread, plain `#[test]`): run on
///   Tauri's shared runtime.
/// - Multi-thread runtime (a worker or a `spawn_blocking` thread): hand the
///   worker's other tasks off with `block_in_place`, then block on the
///   current handle.
/// - Current-thread runtime: this thread drives the runtime, so blocking it
///   here would deadlock; run the future on Tauri's runtime from a scoped
///   helper thread instead.
pub(crate) fn block_on_runtime<F>(fut: F) -> F::Output
where
    F: std::future::Future + Send,
    F::Output: Send,
{
    match tokio::runtime::Handle::try_current() {
        Err(_) => tauri::async_runtime::block_on(fut),
        Ok(handle) => match handle.runtime_flavor() {
            tokio::runtime::RuntimeFlavor::CurrentThread => std::thread::scope(|scope| {
                scope
                    .spawn(|| tauri::async_runtime::block_on(fut))
                    .join()
                    .expect("block_on_runtime helper thread panicked")
            }),
            _ => tokio::task::block_in_place(|| handle.block_on(fut)),
        },
    }
}

#[cfg(test)]
mod tests;
