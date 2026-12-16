//! 代理服务业务逻辑层
//!
//! 提供代理服务器的启动、停止和配置管理

use crate::app_config::AppType;
use crate::config::{get_claude_settings_path, read_json_file};
use crate::database::Database;
use crate::provider::Provider;
use crate::proxy::pipeline::auth::AuthManagers;
use crate::proxy::providers::codex_oauth_auth::CodexOAuthManager;
use crate::proxy::server::ProxyServer;
use crate::proxy::switch_lock::SwitchLockManager;
use crate::proxy::types::*;
use crate::services::provider::{
    build_effective_provider_for_live_with_codex_oauth_manager,
    build_effective_settings_with_common_config,
    write_live_with_common_config_for_codex_oauth_manager,
};
use serde_json::{json, Map, Value};
use std::str::FromStr;
use std::sync::Arc;
use tauri::Emitter;
use tokio::sync::RwLock;

mod claude_fields;
mod error;
mod hot_switch;
mod live_edits;
mod live_io;
mod restore;
mod takeover;

pub use error::{TakeoverError, TakeoverErrorKind};

/// 用于接管 Live 配置时的占位符（避免客户端提示缺少 key，同时不泄露真实 Token）
const PROXY_TOKEN_PLACEHOLDER: &str = "PROXY_MANAGED";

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
const CLAUDE_TAKEOVER_SONNET_MODEL: &str = "claude-sonnet-5";
const CLAUDE_TAKEOVER_OPUS_MODEL: &str = "claude-opus-5";
const CLAUDE_TAKEOVER_FABLE_MODEL: &str = "claude-fable-5";
// 写给 Claude Code 时沿用文档示例的大写形式；解析侧大小写不敏感。
const CLAUDE_ONE_M_MARKER_FOR_CLIENT: &str = "[1M]";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClaudeTakeoverAuthPolicy {
    PreserveExistingOrAuthToken,
    ManagedAccount { keep_auth_token: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CodexAuthFileSnapshot {
    contents: Option<Vec<u8>>,
}

impl CodexAuthFileSnapshot {
    fn capture() -> Result<Self, String> {
        let path = crate::codex_config::get_codex_auth_path();
        match std::fs::read(&path) {
            Ok(contents) => Ok(Self {
                contents: Some(contents),
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(Self { contents: None })
            }
            Err(error) => Err(format!(
                "读取 Codex auth 失败 ({}): {error}",
                path.display()
            )),
        }
    }

    fn value(&self) -> Result<Option<Value>, String> {
        self.contents
            .as_deref()
            .map(serde_json::from_slice)
            .transpose()
            .map_err(|error| format!("读取 Codex auth 失败: {error}"))
    }
}

/// Owns the exact auth.json generation observed at restore start.
///
/// A plain compare-then-write is unsafe because Codex can replace auth.json
/// between those two operations. We instead atomically move the current path
/// aside, compare the moved bytes, and only install a replacement if the path
/// is still vacant. A newer Codex login therefore always wins.
struct CodexAuthFileTransaction {
    path: std::path::PathBuf,
    quarantined: Option<std::path::PathBuf>,
    installed: Option<Vec<u8>>,
    finished: bool,
}

impl CodexAuthFileTransaction {
    fn begin(expected: &CodexAuthFileSnapshot) -> Result<Self, String> {
        let path = crate::codex_config::get_codex_auth_path();
        let mut transaction = Self {
            path: path.clone(),
            quarantined: None,
            installed: None,
            finished: false,
        };

        let Some(expected_contents) = expected.contents.as_deref() else {
            return match std::fs::read(&path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(transaction),
                Ok(_) => Err(Self::changed_error()),
                Err(error) => Err(format!(
                    "读取 Codex auth 失败 ({}): {error}",
                    path.display()
                )),
            };
        };

        // The no-clobber install/rollback protocol below requires hard links.
        // Probe before moving the live credentials so unsupported custom Codex
        // directories fail closed with auth.json still in place.
        let probe = Self::unique_sibling_path(&path, "restore-probe")?;
        match std::fs::hard_link(&path, &probe) {
            Ok(()) => {
                std::fs::remove_file(&probe).map_err(|error| {
                    format!(
                        "清理 Codex auth 事务能力探针失败 ({}): {error}",
                        probe.display()
                    )
                })?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Self::changed_error());
            }
            Err(error) => {
                return Err(format!(
                    "Codex auth 所在文件系统不支持安全恢复，原凭据未修改 ({}): {error}",
                    path.display()
                ));
            }
        }

        let quarantine = Self::unique_sibling_path(&path, "restore-backup")?;
        match std::fs::rename(&path, &quarantine) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Self::changed_error());
            }
            Err(error) => {
                return Err(format!(
                    "认领 Codex auth 失败 ({}): {error}",
                    path.display()
                ));
            }
        }
        transaction.quarantined = Some(quarantine.clone());

        let actual = std::fs::read(&quarantine).map_err(|error| {
            format!(
                "读取已认领的 Codex auth 失败 ({}): {error}",
                quarantine.display()
            )
        })?;
        if actual != expected_contents {
            let restore_result = transaction.restore_quarantined_if_vacant();
            transaction.finished = true;
            return match restore_result {
                Ok(()) => Err(Self::changed_error()),
                Err(restore_error) => Err(format!(
                    "{}; 恢复较新的 Codex auth 失败: {restore_error}",
                    Self::changed_error()
                )),
            };
        }

        Ok(transaction)
    }

    fn install(&mut self, replacement: Option<Vec<u8>>) -> Result<(), String> {
        let Some(contents) = replacement else {
            return Ok(());
        };

        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                format!("创建 Codex auth 目录失败 ({}): {error}", parent.display())
            })?;
        }
        let temporary = Self::unique_sibling_path(&self.path, "restore-new")?;
        let write_result = (|| -> Result<(), String> {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temporary).map_err(|error| {
                format!(
                    "创建 Codex auth 临时文件失败 ({}): {error}",
                    temporary.display()
                )
            })?;
            use std::io::Write;
            file.write_all(&contents)
                .and_then(|_| file.flush())
                .map_err(|error| {
                    format!(
                        "写入 Codex auth 临时文件失败 ({}): {error}",
                        temporary.display()
                    )
                })?;
            drop(file);

            match std::fs::hard_link(&temporary, &self.path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    Err(Self::changed_error())
                }
                Err(error) => Err(format!(
                    "安装 Codex auth 失败 ({}): {error}",
                    self.path.display()
                )),
            }
        })();
        let _ = std::fs::remove_file(&temporary);

        if let Err(error) = write_result {
            // If Codex created a newer path while the expected generation was
            // quarantined, never put the older generation back over it.
            if self.path.exists() {
                self.discard_quarantined();
                self.finished = true;
            }
            return Err(error);
        }

        self.installed = Some(contents);
        Ok(())
    }

    fn commit(mut self) -> Result<(), String> {
        self.discard_quarantined();
        self.finished = true;
        Ok(())
    }

    fn rollback(mut self) -> Result<(), String> {
        let result = self.rollback_inner();
        self.finished = true;
        result
    }

    fn rollback_inner(&mut self) -> Result<(), String> {
        if let Some(installed) = self.installed.take() {
            let replacement_quarantine = Self::unique_sibling_path(&self.path, "restore-rollback")?;
            match std::fs::rename(&self.path, &replacement_quarantine) {
                Ok(()) => {
                    let current = std::fs::read(&replacement_quarantine).map_err(|error| {
                        format!(
                            "读取待回滚 Codex auth 失败 ({}): {error}",
                            replacement_quarantine.display()
                        )
                    })?;
                    if current == installed {
                        std::fs::remove_file(&replacement_quarantine).map_err(|error| {
                            format!(
                                "删除待回滚 Codex auth 失败 ({}): {error}",
                                replacement_quarantine.display()
                            )
                        })?;
                    } else {
                        // Codex replaced our installed generation. Restore that
                        // newer file if the path is still vacant and discard the
                        // old expected generation.
                        Self::restore_file_if_vacant(&replacement_quarantine, &self.path)?;
                        self.discard_quarantined();
                        return Ok(());
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    // A concurrent logout removed our generation. Missing auth
                    // is newer state too; do not resurrect the old credentials.
                    self.discard_quarantined();
                    return Ok(());
                }
                Err(error) => {
                    return Err(format!(
                        "回滚 Codex auth 失败 ({}): {error}",
                        self.path.display()
                    ));
                }
            }
        }

        self.restore_quarantined_if_vacant()
    }

    fn restore_quarantined_if_vacant(&mut self) -> Result<(), String> {
        let Some(quarantined) = self.quarantined.take() else {
            return Ok(());
        };
        Self::restore_file_if_vacant(&quarantined, &self.path)
    }

    fn restore_file_if_vacant(
        source: &std::path::Path,
        destination: &std::path::Path,
    ) -> Result<(), String> {
        match std::fs::hard_link(source, destination) {
            Ok(()) => {
                std::fs::remove_file(source).map_err(|error| {
                    format!(
                        "清理 Codex auth 事务文件失败 ({}): {error}",
                        source.display()
                    )
                })?;
                Ok(())
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                // The destination was recreated by Codex and is newer than the
                // quarantined generation.
                std::fs::remove_file(source).map_err(|remove_error| {
                    format!(
                        "清理旧 Codex auth 事务文件失败 ({}): {remove_error}",
                        source.display()
                    )
                })?;
                Ok(())
            }
            Err(error) => Err(format!(
                "恢复 Codex auth 事务文件失败 ({} -> {}): {error}",
                source.display(),
                destination.display()
            )),
        }
    }

    fn discard_quarantined(&mut self) {
        if let Some(path) = self.quarantined.take() {
            if let Err(error) = std::fs::remove_file(&path) {
                log::warn!(
                    "清理旧 Codex auth 事务文件失败 ({}): {error}",
                    path.display()
                );
            }
        }
    }

    fn unique_sibling_path(
        path: &std::path::Path,
        label: &str,
    ) -> Result<std::path::PathBuf, String> {
        let parent = path
            .parent()
            .ok_or_else(|| format!("无效的 Codex auth 路径: {}", path.display()))?;
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("auth.json");
        Ok(parent.join(format!(
            ".{file_name}.cc-switch-{label}-{}",
            uuid::Uuid::new_v4()
        )))
    }

    fn changed_error() -> String {
        "Codex auth 在恢复期间发生变化；为避免覆盖新凭据，本次恢复已取消，请重试".to_string()
    }
}

impl Drop for CodexAuthFileTransaction {
    fn drop(&mut self) {
        if !self.finished {
            if let Err(error) = self.rollback_inner() {
                log::error!("Codex auth 事务自动回滚失败: {error}");
            }
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Failure injection for `write_claude_live` (root ignores file modes, so a
    /// read-only settings file cannot be used to make only the write fail).
    pub(crate) static FAIL_CLAUDE_LIVE_WRITE: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) type BeforeServerStoredHook = Box<dyn Fn(&Database)>;

#[cfg(test)]
thread_local! {
    /// Test hook run by [`ProxyService::start`] after the listener is bound and
    /// before the server is stored (review B10: the access-settings window).
    pub(super) static BEFORE_SERVER_STORED: std::cell::RefCell<Option<BeforeServerStoredHook>> =
        const { std::cell::RefCell::new(None) };
}

#[derive(Clone)]
pub struct ProxyService {
    db: Arc<Database>,
    codex_oauth_manager: Arc<CodexOAuthManager>,
    server: Arc<RwLock<Option<ProxyServer>>>,
    /// AppHandle，用于传递给 ProxyServer 以支持故障转移时的 UI 更新
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
    /// Managed-account auth managers the proxy uses when the AppHandle does
    /// not provide them. Holds the shared Codex manager; the headless proxy
    /// adds Copilot and xAI ([`ProxyService::use_standalone_auth_managers`]).
    fallback_auth: Arc<std::sync::RwLock<AuthManagers>>,
    switch_locks: SwitchLockManager,
    /// CCS-053: serializes the proxy lifecycle (start, stop, stop with
    /// restore, the update_config restart) and whole takeover toggles. Lock
    /// order: lifecycle first, then a per-app switch lock, never the reverse.
    /// Hot switches take only the per-app lock.
    lifecycle: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HotSwitchOutcome {
    pub logical_target_changed: bool,
}

impl ProxyService {
    pub fn new(db: Arc<Database>) -> Self {
        let codex_oauth_manager =
            Arc::new(CodexOAuthManager::new(crate::config::get_app_config_dir()));

        Self::new_with_codex_oauth_manager(db, codex_oauth_manager)
    }

    pub fn new_with_codex_oauth_manager(
        db: Arc<Database>,
        codex_oauth_manager: Arc<CodexOAuthManager>,
    ) -> Self {
        let fallback_auth = AuthManagers {
            codex: Some(codex_oauth_manager.clone()),
            ..Default::default()
        };
        Self {
            db,
            codex_oauth_manager,
            server: Arc::new(RwLock::new(None)),
            app_handle: Arc::new(RwLock::new(None)),
            fallback_auth: Arc::new(std::sync::RwLock::new(fallback_auth)),
            switch_locks: SwitchLockManager::new(),
            lifecycle: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// Headless proxy: there is no AppHandle holding the Copilot and xAI OAuth
    /// managers, so load them from the app config dir (the same storage the GUI
    /// uses). Codex OAuth already shares this service's manager.
    pub fn use_standalone_auth_managers(&self) {
        let managers = AuthManagers::standalone(
            &crate::config::get_app_config_dir(),
            self.codex_oauth_manager.clone(),
        );
        *self
            .fallback_auth
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = managers;
    }

    fn fallback_auth_managers(&self) -> AuthManagers {
        self.fallback_auth
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// 设置 AppHandle（在应用初始化时调用）
    pub fn set_app_handle(&self, handle: tauri::AppHandle) {
        crate::services::provider::block_on_async(async {
            *self.app_handle.write().await = Some(handle);
        });
    }

    pub(crate) async fn lock_switch_for_app(
        &self,
        app_type: &str,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        self.switch_locks.lock_for_app(app_type).await
    }

    /// 该应用是否正有切换 / 接管操作在进行中。见 `SwitchLockManager::is_locked_for_app`。
    pub(crate) async fn is_switch_in_progress_for_app(&self, app_type: &str) -> bool {
        self.switch_locks.is_locked_for_app(app_type).await
    }

    /// 启动代理服务器
    ///
    /// Idempotent under the lifecycle lock (CCS-053): concurrent callers (the
    /// startup restore, tray Auto, a UI toggle) bind one server and all get
    /// its address back instead of an `AddrInUse` error.
    pub async fn start(&self) -> Result<ProxyServerInfo, TakeoverError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.start_locked().await
    }

    /// [`Self::start`] for callers that already hold the lifecycle lock.
    async fn start_locked(&self) -> Result<ProxyServerInfo, TakeoverError> {
        // 1. 启动时自动设置 proxy_enabled = true
        let mut global_config = self
            .db
            .get_global_proxy_config()
            .await
            .map_err(|e| format!("获取全局代理配置失败: {e}"))?;

        if !global_config.proxy_enabled {
            global_config.proxy_enabled = true;
            self.db
                .update_global_proxy_config(global_config.clone())
                .await
                .map_err(|e| format!("更新代理总开关失败: {e}"))?;
        }

        // 2. 获取配置
        let config = self
            .db
            .get_proxy_config()
            .await
            .map_err(|e| format!("获取代理配置失败: {e}"))?;

        // 3. 若已在运行：确保持久化状态（如需要）并返回当前信息
        if let Some(server) = self.server.read().await.as_ref() {
            let status = server.get_status().await;
            return Ok(ProxyServerInfo {
                address: status.address,
                port: status.port,
                // 无法精确取回首次启动时间，返回当前时间用于 UI 展示即可
                started_at: chrono::Utc::now().to_rfc3339(),
            });
        }

        // 4. 创建并启动服务器
        let app_handle = self.app_handle.read().await.clone();
        let server = ProxyServer::new(config.clone(), self.db.clone(), app_handle)
            .with_auth_managers(self.fallback_auth_managers());
        let info = server.start().await.map_err(TakeoverError::with(
            TakeoverErrorKind::StartFailed,
            "启动代理服务器失败",
        ))?;
        if let Err(e) = self
            .persist_ephemeral_listen_port_if_needed(&config, info.port)
            .await
        {
            let _ = server.stop().await;
            return Err(e);
        }

        #[cfg(test)]
        BEFORE_SERVER_STORED.with(|hook| {
            if let Some(hook) = hook.borrow().as_ref() {
                hook(&self.db);
            }
        });

        // 5. 保存服务器实例
        let mut slot = self.server.write().await;
        *slot = Some(server);
        if let Some(server) = slot.as_ref() {
            self.apply_access_settings_from_db(server);
        }
        drop(slot);

        log::info!("代理服务器已启动: {}:{}", info.address, info.port);
        Ok(info)
    }

    /// Review B10 (CCS-048): `ProxyServer::start` reads the access token and
    /// strict mode before the server is stored in `self.server`. A Regenerate
    /// or strict-mode toggle in that window only reaches the DB, so re-apply
    /// both from the DB once the server is visible to those calls.
    fn apply_access_settings_from_db(&self, server: &ProxyServer) {
        match self.db.get_or_create_proxy_access_token() {
            Ok(token) => server.access_guard().set_token(token),
            Err(e) => log::warn!("重新加载代理访问令牌失败: {e}"),
        }
        match self.db.get_proxy_require_local_token() {
            Ok(required) => server.access_guard().set_require_local_token(required),
            Err(e) => log::warn!("重新加载代理严格模式失败: {e}"),
        }
    }

    async fn persist_ephemeral_listen_port_if_needed(
        &self,
        config: &ProxyConfig,
        actual_port: u16,
    ) -> Result<(), TakeoverError> {
        if config.listen_port != 0 {
            return Ok(());
        }

        // 端口是全局字段，不能通过旧接口回写各应用独立的重试和超时配置。
        let mut resolved_config = self
            .db
            .get_global_proxy_config()
            .await
            .map_err(|e| format!("获取全局代理配置失败: {e}"))?;
        resolved_config.listen_port = actual_port;
        self.db
            .update_global_proxy_config(resolved_config)
            .await
            .map_err(TakeoverError::with(
                TakeoverErrorKind::Config,
                "保存动态代理端口失败",
            ))
    }

    /// 停止代理服务器
    pub async fn stop(&self) -> Result<(), TakeoverError> {
        let _lifecycle = self.lifecycle.lock().await;
        self.stop_locked().await
    }

    /// Stop the proxy only if no app is taken over any more (CCS-053). The
    /// check runs under the lifecycle lock, so a takeover enable that started
    /// after the caller decided to stop keeps its server.
    pub async fn stop_if_no_takeover(&self) -> Result<(), TakeoverError> {
        let _lifecycle = self.lifecycle.lock().await;
        let any_enabled = self
            .db
            .is_live_takeover_active()
            .await
            .map_err(|e| format!("检查接管状态失败: {e}"))?;
        if any_enabled || !self.is_running().await {
            return Ok(());
        }
        self.stop_locked().await
    }

    /// [`Self::stop`] for callers that already hold the lifecycle lock.
    async fn stop_locked(&self) -> Result<(), TakeoverError> {
        let mut slot = self.server.write().await;
        let Some(server) = slot.as_ref() else {
            return Err(TakeoverError::new(
                TakeoverErrorKind::NotRunning,
                "代理服务器未运行",
            ));
        };
        // SVC-50: the handle stays in the slot until `ProxyServer::stop` has
        // returned (it aborts the serve task itself after the drain timeout),
        // and `proxy_enabled` is cleared whatever the outcome, so the DB never
        // claims a proxy that the UI shows as stopped.
        let stop_result = server.stop().await.map_err(TakeoverError::with(
            TakeoverErrorKind::StopFailed,
            "停止代理服务器失败",
        ));
        slot.take();
        drop(slot);

        match self.db.get_global_proxy_config().await {
            Ok(mut global_config) if global_config.proxy_enabled => {
                global_config.proxy_enabled = false;
                if let Err(e) = self.db.update_global_proxy_config(global_config).await {
                    log::warn!("更新代理总开关失败: {e}");
                }
            }
            Ok(_) => {}
            Err(e) => log::warn!("获取全局代理配置失败: {e}"),
        }

        stop_result?;
        log::info!("代理服务器已停止");
        Ok(())
    }

    /// 停止代理服务器（恢复 Live 配置，用户手动关闭时使用）
    ///
    /// 会清除 settings 表中的代理状态，下次启动不会自动恢复。
    pub async fn stop_with_restore(&self) -> Result<(), TakeoverError> {
        let _lifecycle = self.lifecycle.lock().await;
        // 1. 停止代理服务器（即使未运行也继续执行恢复逻辑）
        if let Err(e) = self.stop_locked().await {
            log::warn!("停止代理服务器失败（将继续恢复 Live 配置）: {e}");
        }

        // 2. 逐个应用恢复 Live、删除备份、清除 enabled 与健康状态
        self.teardown_all_apps(false).await?;

        // 注意：不清除故障转移队列和开关状态，保留供下次开启代理时使用
        log::info!("代理已停止，Live 配置已恢复");
        Ok(())
    }

    /// 停止代理服务器（恢复 Live 配置，但保留 settings 表中的代理状态）
    ///
    /// 用于程序正常退出时，保留代理状态以便下次启动时自动恢复
    pub async fn stop_with_restore_keep_state(&self) -> Result<(), TakeoverError> {
        let _lifecycle = self.lifecycle.lock().await;
        // 1. 停止代理服务器（即使未运行也继续执行恢复逻辑）
        if let Err(e) = self.stop_locked().await {
            log::warn!("停止代理服务器失败（将继续恢复 Live 配置）: {e}");
        }

        // 2. 逐个应用恢复 Live 并删除备份；保留各应用的 enabled 和故障转移配置，
        // 下次启动时自动恢复。
        self.teardown_all_apps(true).await?;

        log::info!("代理已停止，Live 配置已恢复（保留代理状态，下次启动将自动恢复）");
        Ok(())
    }

    /// Release every takeover app with [`Self::teardown_app`]. Each app
    /// commits on its own: one failing restore no longer keeps the flags and
    /// backups of the apps that were restored (CCS-053 / CCS-072). A failure
    /// is a [`TakeoverErrorKind::PartialRestore`] naming the apps that keep
    /// their backup (and flag).
    pub(super) async fn teardown_all_apps(&self, keep_state: bool) -> Result<(), TakeoverError> {
        let mut failures: Vec<(AppType, TakeoverError)> = Vec::new();
        for adapter in crate::adapters::takeover_adapters() {
            let app_type = adapter.app();
            if let Err(e) = self.teardown_app(&app_type, keep_state).await {
                log::error!("恢复 {} Live 配置失败: {e}", app_type.as_str());
                failures.push((app_type, e));
            }
        }
        if failures.is_empty() {
            return Ok(());
        }
        let apps = failures
            .iter()
            .map(|(app, _)| app.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let details = failures
            .iter()
            .map(|(app, e)| format!("{}: {e}", app.as_str()))
            .collect::<Vec<_>>()
            .join("; ");
        let message = crate::error::AppError::localized(
            "takeover.partial_restore",
            format!("以下应用的 Live 配置未能恢复，仍保持接管: {apps}（{details}）"),
            format!("Could not restore the live config of: {apps}; they stay routed ({details})"),
        )
        .to_string();
        Err(TakeoverError::new(
            TakeoverErrorKind::PartialRestore,
            message,
        ))
    }

    /// Release one app's takeover under its switch lock: restore the live
    /// file, delete the backup, clear `enabled` (unless `keep_state`) and the
    /// app's health. Holding the lock across the whole sequence keeps a hot
    /// switch from rewriting the live file between the restore and the backup
    /// delete (CCS-053). Nothing is committed for the app if its restore fails.
    async fn teardown_app(
        &self,
        app_type: &AppType,
        keep_state: bool,
    ) -> Result<(), TakeoverError> {
        let app_type_str = app_type.as_str();
        let _guard = self.switch_locks.lock_for_app(app_type_str).await;

        self.restore_live_config_for_app_with_fallback_inner(app_type)
            .await?;

        self.db
            .delete_live_backup(app_type_str)
            .await
            .map_err(|e| format!("删除 {app_type_str} Live 备份失败: {e}"))?;

        if !keep_state {
            self.db
                .set_app_takeover_flag(app_type_str, false)
                .await
                .map_err(|e| format!("清除 {app_type_str} enabled 状态失败: {e}"))?;
        }

        self.db
            .clear_provider_health_for_app(app_type_str)
            .await
            .map_err(|e| format!("重置 {app_type_str} 健康状态失败: {e}"))?;
        Ok(())
    }

    /// 获取服务器状态
    pub async fn get_status(&self) -> Result<ProxyStatus, TakeoverError> {
        if let Some(server) = self.server.read().await.as_ref() {
            Ok(server.get_status().await)
        } else {
            // 服务器未运行时返回默认状态
            Ok(ProxyStatus {
                running: false,
                ..Default::default()
            })
        }
    }

    /// 获取代理配置
    pub async fn get_config(&self) -> Result<ProxyConfig, TakeoverError> {
        self.db
            .get_proxy_config()
            .await
            .map_err(TakeoverError::with(
                TakeoverErrorKind::Config,
                "获取代理配置失败",
            ))
    }

    /// 更新代理配置
    pub async fn update_config(&self, config: &ProxyConfig) -> Result<(), TakeoverError> {
        let _lifecycle = self.lifecycle.lock().await;
        // 记录旧配置用于判定是否需要重启
        let previous = self
            .db
            .get_proxy_config()
            .await
            .map_err(|e| format!("获取代理配置失败: {e}"))?;

        // 保存到数据库（保持 live_takeover_active 状态不变）
        let mut new_config = config.clone();
        new_config.live_takeover_active = previous.live_takeover_active;

        self.db
            .update_proxy_config(new_config.clone())
            .await
            .map_err(|e| format!("保存代理配置失败: {e}"))?;

        // 检查服务器当前状态
        let mut server_guard = self.server.write().await;
        if server_guard.is_none() {
            return Ok(());
        }

        // 判断是否需要重启（地址或端口变更）
        let require_restart = new_config.listen_address != previous.listen_address
            || new_config.listen_port != previous.listen_port;

        if require_restart {
            // SVC-43: a port that is already taken must not cost the running
            // server. Probe the new address first (only when the port changes;
            // the same port is still held by the running server) and keep the
            // old server and config on failure.
            if new_config.listen_port != 0 && new_config.listen_port != previous.listen_port {
                if let Err(e) =
                    probe_listen_address(&new_config.listen_address, new_config.listen_port)
                {
                    drop(server_guard);
                    self.revert_proxy_config(&previous).await;
                    return Err(port_unavailable_error(
                        &new_config.listen_address,
                        new_config.listen_port,
                        e.message(),
                    ));
                }
            }

            if let Some(server) = server_guard.take() {
                if let Err(e) = server.stop().await {
                    *server_guard = Some(server);
                    drop(server_guard);
                    self.revert_proxy_config(&previous).await;
                    return Err(TakeoverError::new(
                        TakeoverErrorKind::StopFailed,
                        format!("重启前停止代理服务器失败: {e}"),
                    ));
                }
            }

            let app_handle = self.app_handle.read().await.clone();
            let new_server = ProxyServer::new(new_config.clone(), self.db.clone(), app_handle)
                .with_auth_managers(self.fallback_auth_managers());
            let info = match new_server.start().await {
                Ok(info) => info,
                Err(e) => {
                    // Bring the previous server back; if even that fails, hand
                    // the live files back to the providers so clients do not
                    // point at a dead port.
                    self.revert_proxy_config(&previous).await;
                    let app_handle = self.app_handle.read().await.clone();
                    let old_server =
                        ProxyServer::new(previous.clone(), self.db.clone(), app_handle)
                            .with_auth_managers(self.fallback_auth_managers());
                    match old_server.start().await {
                        Ok(_) => {
                            *server_guard = Some(old_server);
                            log::warn!("重启代理服务器失败，已恢复原端口: {e}");
                        }
                        Err(restart_err) => {
                            drop(server_guard);
                            log::error!("重启代理服务器失败且无法恢复原端口: {e}; {restart_err}");
                            self.release_all_takeovers_after_dead_restart().await;
                        }
                    }
                    return Err(port_unavailable_error(
                        &new_config.listen_address,
                        new_config.listen_port,
                        &e.to_string(),
                    ));
                }
            };
            if let Err(e) = self
                .persist_ephemeral_listen_port_if_needed(&new_config, info.port)
                .await
            {
                let _ = new_server.stop().await;
                return Err(e);
            }

            *server_guard = Some(new_server);
            if let Some(server) = server_guard.as_ref() {
                self.apply_access_settings_from_db(server);
            }
            log::info!("代理配置已更新，服务器已自动重启应用最新配置");

            // 如果当前存在任意 app 的 Live 接管，需要同步更新 Live 中的代理地址（否则客户端仍指向旧端口）。
            // 必须先释放 server 写锁，再逐 app 获取 switch lock：set_takeover_for_app
            // 按 switch lock -> server lock 的顺序执行，反向持锁会造成死锁。
            drop(server_guard);
            let mut updated_any = false;
            // Rewrite every taken-over app even if one fails, then report all
            // failures together instead of claiming success (SVC-06).
            let mut failures: Vec<String> = Vec::new();
            for app_type in [
                AppType::Claude,
                AppType::Codex,
                AppType::Gemini,
                AppType::GrokBuild,
            ] {
                match self
                    .reproject_takeover_live_config_if_enabled(&app_type)
                    .await
                {
                    Ok(updated) => updated_any |= updated,
                    Err(e) => {
                        log::error!("更新 {} Live 配置中的代理地址失败: {e}", app_type.as_str());
                        failures.push(format!("{}: {e}", app_type.as_str()));
                    }
                }
            }

            if updated_any {
                log::info!("已同步更新 Live 配置中的代理地址");
            }
            if !failures.is_empty() {
                return Err(TakeoverError::new(
                    TakeoverErrorKind::LiveWrite,
                    format!(
                        "代理服务器已重启，但更新 Live 配置中的代理地址失败（客户端可能仍指向旧端口）: {}",
                        failures.join("; ")
                    ),
                ));
            }

            return Ok(());
        } else if let Some(server) = server_guard.as_ref() {
            server.apply_runtime_config(&new_config).await;
            log::info!("代理配置已实时应用，无需重启代理服务器");
        }

        Ok(())
    }

    /// Put the previous proxy config back after a failed restart (SVC-43).
    async fn revert_proxy_config(&self, previous: &ProxyConfig) {
        if let Err(e) = self.db.update_proxy_config(previous.clone()).await {
            log::error!("恢复代理配置失败: {e}");
        }
    }

    /// Last resort when neither the new nor the old listener can be bound:
    /// restore every taken-over app's live file and clear its flag, so the UI,
    /// DB and live files agree that takeover is off (SVC-43).
    async fn release_all_takeovers_after_dead_restart(&self) {
        for adapter in crate::adapters::takeover_adapters() {
            let app_type = adapter.app();
            let enabled = self
                .db
                .get_proxy_config_for_app(app_type.as_str())
                .await
                .map(|config| config.enabled)
                .unwrap_or(false);
            let has_backup = matches!(
                self.db.get_live_backup(app_type.as_str()).await,
                Ok(Some(_))
            );
            if !enabled && !has_backup {
                continue;
            }
            if let Err(e) = self.disable_takeover_for_app_sync_async(&app_type).await {
                log::error!("释放 {} 接管失败: {e}", app_type.as_str());
            }
        }
    }

    /// 检查服务器是否正在运行
    pub async fn is_running(&self) -> bool {
        self.server.read().await.is_some()
    }

    /// Replace the proxy access token (P2-03 / CCS-048): persisted first,
    /// then swapped into the running listener, so the old token is refused
    /// from the next request on without a restart. Returns the new token.
    pub async fn regenerate_access_token(&self) -> Result<String, TakeoverError> {
        let token = self
            .db
            .regenerate_proxy_access_token()
            .map_err(|e| format!("重新生成代理访问令牌失败: {e}"))?;
        if let Some(server) = self.server.read().await.as_ref() {
            server.access_guard().set_token(token.clone());
        }
        log::info!("代理访问令牌已重新生成");
        Ok(token)
    }

    /// Turn strict mode on or off (CCS-048): local clients need the access
    /// token too. Persisted, then applied to the running listener.
    pub async fn set_require_local_token(&self, required: bool) -> Result<(), TakeoverError> {
        self.db
            .set_proxy_require_local_token(required)
            .map_err(|e| format!("保存代理严格模式失败: {e}"))?;
        if let Some(server) = self.server.read().await.as_ref() {
            server.access_guard().set_require_local_token(required);
        }
        log::info!("代理严格模式已{}", if required { "开启" } else { "关闭" });
        Ok(())
    }

    /// 热更新熔断器配置
    ///
    /// 如果代理服务器正在运行，将新配置应用到所有已创建的熔断器实例
    pub async fn update_circuit_breaker_configs(
        &self,
        config: crate::proxy::CircuitBreakerConfig,
    ) -> Result<(), TakeoverError> {
        if let Some(server) = self.server.read().await.as_ref() {
            server.update_circuit_breaker_configs(config).await;
            log::info!("已热更新运行中的熔断器配置");
        } else {
            log::debug!("代理服务器未运行，熔断器配置将在下次启动时生效");
        }
        Ok(())
    }

    /// 热更新指定应用的熔断器配置
    pub async fn update_circuit_breaker_config_for_app(
        &self,
        app_type: &str,
        config: crate::proxy::CircuitBreakerConfig,
    ) -> Result<(), TakeoverError> {
        if let Some(server) = self.server.read().await.as_ref() {
            server
                .update_circuit_breaker_config_for_app(app_type, config)
                .await;
            log::info!("已热更新 {app_type} 运行中的熔断器配置");
        } else {
            log::debug!("{app_type} 熔断器配置将在下次代理启动时生效");
        }
        Ok(())
    }

    /// The running server's shared failover switch manager.
    pub async fn failover_manager(
        &self,
    ) -> Option<Arc<crate::proxy::failover_switch::FailoverSwitchManager>> {
        self.server
            .read()
            .await
            .as_ref()
            .map(|server| server.failover_manager())
    }

    /// 重置指定 Provider 的熔断器
    ///
    /// 如果代理服务器正在运行，立即重置内存中的熔断器状态
    pub async fn reset_provider_circuit_breaker(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Result<(), TakeoverError> {
        if let Some(server) = self.server.read().await.as_ref() {
            server
                .reset_provider_circuit_breaker(provider_id, app_type)
                .await;
            log::info!("已重置 Provider {provider_id} (app: {app_type}) 的熔断器");
        }
        Ok(())
    }
}

/// Check that `address:port` can be bound right now (SVC-43). The probe
/// listener is dropped immediately.
fn probe_listen_address(address: &str, port: u16) -> Result<(), TakeoverError> {
    let host = address.trim().trim_start_matches('[').trim_end_matches(']');
    let host = if host.is_empty() { "127.0.0.1" } else { host };
    std::net::TcpListener::bind((host, port))
        .map(drop)
        .map_err(|e| TakeoverError::new(TakeoverErrorKind::PortUnavailable, e.to_string()))
}

/// User-facing error for a restart that could not bind the new address. The
/// key lets the frontend localize it; the message names the port.
fn port_unavailable_error(address: &str, port: u16, detail: &str) -> TakeoverError {
    let message = crate::error::AppError::localized(
        "proxy.port_unavailable",
        format!("无法监听 {address}:{port}（端口可能已被占用），已保留原代理配置: {detail}"),
        format!(
            "Cannot listen on {address}:{port} (the port may be in use); the previous proxy settings were kept: {detail}"
        ),
    )
    .to_string();
    TakeoverError::new(TakeoverErrorKind::PortUnavailable, message)
}

#[cfg(test)]
mod tests;
