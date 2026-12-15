//! 代理服务业务逻辑层
//!
//! 提供代理服务器的启动、停止和配置管理

use crate::app_config::AppType;
use crate::config::{get_claude_settings_path, read_json_file};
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

/// 用于接管 Live 配置时的占位符（避免客户端提示缺少 key，同时不泄露真实 Token）。
/// 写入 live 时会被替换成每安装唯一的调用方 token（见 `proxy::caller_auth`）；
/// 检测时旧的裸占位符和新 token 都要识别，统一用 `is_proxy_token`。
use crate::proxy::caller_auth::{is_proxy_token, PROXY_TOKEN_PLACEHOLDER};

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

/// 接管时会被改写成占位符的 Claude 认证 env 键。
const CLAUDE_TAKEOVER_TOKEN_ENV_KEYS: [&str; 4] = [
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_API_KEY",
    "OPENROUTER_API_KEY",
    "OPENAI_API_KEY",
];

/// 接管写入 Codex config.toml 时由 CC Switch 管理的顶层键（端点、鉴权、模型路由）。
/// 其余内容（`[projects]` 信任、偏好、MCP 等）归 Codex 自己 / 用户所有。
const CODEX_TAKEOVER_MANAGED_TOML_KEYS: [&str; 7] = [
    "model_provider",
    "model",
    "model_providers",
    "model_catalog_json",
    "base_url",
    "wire_api",
    "experimental_bearer_token",
];

fn is_claude_takeover_managed_env_key(key: &str) -> bool {
    key == "ANTHROPIC_BASE_URL"
        || CLAUDE_TAKEOVER_TOKEN_ENV_KEYS.contains(&key)
        || CLAUDE_MODEL_OVERRIDE_ENV_KEYS.contains(&key)
}

/// 把接管期间 Claude Code 写进 live settings.json 的改动（插件、hook、权限……）
/// 合并进恢复快照：除接管管理的 env 键取快照值外，其余一律以 live 为准
/// （包括用户删除的键）。
fn merge_claude_live_edits(snapshot: &Value, live: &Value) -> Value {
    let (Some(snapshot_obj), Some(live_obj)) = (snapshot.as_object(), live.as_object()) else {
        return snapshot.clone();
    };

    let mut merged = live_obj.clone();
    let mut env = live_obj
        .get("env")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    env.retain(|key, _| !is_claude_takeover_managed_env_key(key));
    if let Some(snapshot_env) = snapshot_obj.get("env").and_then(Value::as_object) {
        for (key, value) in snapshot_env {
            if is_claude_takeover_managed_env_key(key) {
                env.insert(key.clone(), value.clone());
            }
        }
    }
    if env.is_empty() && !snapshot_obj.contains_key("env") {
        merged.remove("env");
    } else {
        merged.insert("env".to_string(), Value::Object(env));
    }
    Value::Object(merged)
}

/// Codex 版：config.toml 以 live 为底，接管管理的顶层键取快照值；auth 与其它
/// 快照字段（如 modelCatalog）保持快照原样。
fn merge_codex_live_edits(snapshot: &Value, live: &Value) -> Result<Value, String> {
    let Some(snapshot_obj) = snapshot.as_object() else {
        return Ok(snapshot.clone());
    };
    let Some(live_config) = live.get("config").and_then(Value::as_str) else {
        return Ok(snapshot.clone());
    };
    let snapshot_config = snapshot_obj
        .get("config")
        .and_then(Value::as_str)
        .unwrap_or("");

    let mut doc = live_config
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| format!("解析 Codex live config.toml 失败: {e}"))?;
    let snapshot_doc = snapshot_config
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| format!("解析 Codex 备份 config.toml 失败: {e}"))?;

    for key in CODEX_TAKEOVER_MANAGED_TOML_KEYS {
        doc.as_table_mut().remove(key);
        if let Some(item) = snapshot_doc.get(key) {
            doc.as_table_mut().insert(key, item.clone());
        }
    }

    let mut merged = snapshot_obj.clone();
    merged.insert("config".to_string(), json!(doc.to_string()));
    Ok(Value::Object(merged))
}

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

#[derive(Clone)]
pub struct ProxyService {
    db: Arc<Database>,
    server: Arc<RwLock<Option<ProxyServer>>>,
    /// AppHandle，用于传递给 ProxyServer 以支持故障转移时的 UI 更新
    app_handle: Arc<RwLock<Option<tauri::AppHandle>>>,
    switch_locks: SwitchLockManager,
    /// Held while the server is started or stopped and across a takeover change
    /// that may start or stop it, so a "running?" check and the start or stop
    /// that follows never interleave with another caller's. Taken before any
    /// app switch lock.
    lifecycle: Arc<tokio::sync::Mutex<()>>,
    /// Events sent through [`ProxyService::emit_event`], kept for assertions.
    #[cfg(test)]
    emitted_events: Arc<std::sync::Mutex<Vec<(String, Value)>>>,
    /// Server starts that failed, so tests can act inside the launch retry.
    #[cfg(test)]
    failed_starts: Arc<std::sync::atomic::AtomicUsize>,
    /// Launch restore failures the UI has not taken yet. The launch event can
    /// come before the UI listens, so the UI takes them on mount as well.
    restore_failures: Arc<std::sync::Mutex<Vec<TakeoverRestoreFailure>>>,
}

/// Apps whose live config can be taken over by the proxy.
const TAKEOVER_APPS: [AppType; 4] = [
    AppType::Claude,
    AppType::Codex,
    AppType::Gemini,
    AppType::GrokBuild,
];

/// Whether tearing down an app's takeover also clears its `enabled` flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TeardownMode {
    /// User turned the proxy off: do not take the app over again on next launch.
    ClearEnabled,
    /// App exit / crash recovery: keep the flag so the next launch restores takeover.
    KeepEnabled,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HotSwitchOutcome {
    pub logical_target_changed: bool,
}

/// Event sent when launch could not take an app over again (CCS-223).
pub const EVENT_TAKEOVER_RESTORE_FAILED: &str = "proxy-takeover-restore-failed";

/// How long launch waits before it tries once more to start a server that did
/// not start, e.g. while the instance being replaced still holds the port.
const STARTUP_START_RETRY_DELAY: std::time::Duration = std::time::Duration::from_secs(2);

/// [`TakeoverRestoreFailure::code`]: the server did not start.
pub const RESTORE_FAILED_SERVER_START: &str = "server_start_failed";
/// [`TakeoverRestoreFailure::code`]: the app's live config is missing or
/// does not parse.
pub const RESTORE_FAILED_LIVE_CONFIG: &str = "live_config_invalid";
/// [`TakeoverRestoreFailure::code`]: the takeover failed otherwise (an IO
/// error writing the live config, say).
pub const RESTORE_FAILED_TAKEOVER: &str = "takeover_failed";

/// An app whose takeover launch could not restore.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeoverRestoreFailure {
    pub app_type: String,
    /// Why, as a stable code the UI translates (one of the `RESTORE_FAILED_*`
    /// constants); `error` is the backend's own text, shown only as detail.
    pub code: &'static str,
    pub error: String,
    /// The app's takeover flag is still set, so the next launch tries again.
    pub enabled_kept: bool,
}

mod claude_takeover;
mod hot_switch;
mod lifecycle;
mod live_io;
mod restore;
mod takeover;

impl ProxyService {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            server: Arc::new(RwLock::new(None)),
            app_handle: Arc::new(RwLock::new(None)),
            switch_locks: SwitchLockManager::new(),
            lifecycle: Arc::new(tokio::sync::Mutex::new(())),
            #[cfg(test)]
            emitted_events: Arc::default(),
            #[cfg(test)]
            failed_starts: Arc::default(),
            restore_failures: Arc::default(),
        }
    }
}

#[cfg(test)]
mod tests;
