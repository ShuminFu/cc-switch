use serde::{Deserialize, Serialize};

/// 代理服务器配置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ProxyConfig {
    /// 监听地址
    pub listen_address: String,
    /// 监听端口
    pub listen_port: u16,
    /// 最大重试次数
    pub max_retries: u8,
    /// 是否启用日志
    pub enable_logging: bool,
    /// 是否正在接管 Live 配置
    #[serde(default)]
    pub live_takeover_active: bool,
    /// 流式首字超时（秒）- 等待首个数据块的最大时间，范围 1-120 秒，默认 60 秒
    #[serde(default = "default_streaming_first_byte_timeout")]
    #[cfg_attr(test, ts(type = "number"))]
    pub streaming_first_byte_timeout: u64,
    /// 流式静默超时（秒）- 两个数据块之间的最大间隔，范围 60-600 秒，填 0 禁用（防止中途卡住）
    #[serde(default = "default_streaming_idle_timeout")]
    #[cfg_attr(test, ts(type = "number"))]
    pub streaming_idle_timeout: u64,
    /// 非流式总超时（秒）- 非流式请求的总超时时间，范围 60-1200 秒，默认 600 秒（10 分钟）
    #[serde(default = "default_non_streaming_timeout")]
    #[cfg_attr(test, ts(type = "number"))]
    pub non_streaming_timeout: u64,
}

fn default_streaming_first_byte_timeout() -> u64 {
    60
}

fn default_streaming_idle_timeout() -> u64 {
    120
}

fn default_non_streaming_timeout() -> u64 {
    600
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            listen_address: "127.0.0.1".to_string(),
            listen_port: 15721, // 使用较少占用的高位端口
            max_retries: 3,
            enable_logging: true,
            live_takeover_active: false,
            streaming_first_byte_timeout: 60,
            streaming_idle_timeout: 120,
            non_streaming_timeout: 600,
        }
    }
}

/// 代理服务器状态
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ProxyStatus {
    /// 是否运行中
    pub running: bool,
    /// 监听地址
    pub address: String,
    /// 监听端口
    pub port: u16,
    /// 活跃连接数
    pub active_connections: usize,
    /// 总请求数
    #[cfg_attr(test, ts(type = "number"))]
    pub total_requests: u64,
    /// 成功请求数
    #[cfg_attr(test, ts(type = "number"))]
    pub success_requests: u64,
    /// 失败请求数
    #[cfg_attr(test, ts(type = "number"))]
    pub failed_requests: u64,
    /// 成功率 (0-100)
    pub success_rate: f32,
    /// 运行时间（秒）
    #[cfg_attr(test, ts(type = "number"))]
    pub uptime_seconds: u64,
    /// 当前使用的Provider名称
    #[cfg_attr(test, ts(optional))]
    pub current_provider: Option<String>,
    /// 当前Provider的ID
    #[cfg_attr(test, ts(optional))]
    pub current_provider_id: Option<String>,
    /// 最后一次请求时间
    #[cfg_attr(test, ts(optional))]
    pub last_request_at: Option<String>,
    /// 最后一次错误信息
    #[cfg_attr(test, ts(optional))]
    pub last_error: Option<String>,
    /// Provider故障转移次数
    #[cfg_attr(test, ts(type = "number"))]
    pub failover_count: u64,
    /// 当前活跃的代理目标列表
    #[serde(default)]
    pub active_targets: Vec<ActiveTarget>,
}

/// 活跃的代理目标信息
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ActiveTarget {
    pub app_type: String, // "Claude" | "Codex" | "Gemini"
    pub provider_name: String,
    pub provider_id: String,
}

/// 代理服务器信息
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ProxyServerInfo {
    pub address: String,
    pub port: u16,
    pub started_at: String,
}

/// 各应用的接管状态（是否改写该应用的 Live 配置指向本地代理）
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct ProxyTakeoverStatus {
    pub claude: bool,
    pub codex: bool,
    pub gemini: bool,
    pub grokbuild: bool,
    pub opencode: bool,
    pub openclaw: bool,
    /// Apps without proxy takeover are reported explicitly (REF-04 found the
    /// UI indexing this by every AppId).
    pub hermes: bool,
    #[serde(rename = "claude-desktop")]
    #[cfg_attr(test, ts(rename = "claude-desktop"))]
    pub claude_desktop: bool,
}

/// Provider健康状态
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderHealth {
    pub provider_id: String,
    pub app_type: String,
    pub is_healthy: bool,
    pub consecutive_failures: u32,
    pub last_success_at: Option<String>,
    pub last_failure_at: Option<String>,
    pub last_error: Option<String>,
    pub updated_at: String,
}

/// Live 配置备份记录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveBackup {
    /// 应用类型 (claude/codex/gemini)
    pub app_type: String,
    /// 原始配置 JSON
    pub original_config: String,
    /// 备份时间
    pub backed_up_at: String,
}

/// 全局代理配置（统一字段，三行镜像）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct GlobalProxyConfig {
    /// 代理总开关
    pub proxy_enabled: bool,
    /// 监听地址
    pub listen_address: String,
    /// 监听端口
    pub listen_port: u16,
    /// 是否启用日志
    pub enable_logging: bool,
}

/// 应用级代理配置（每个 app 独立）
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppProxyConfig {
    /// 应用类型 (claude/codex/gemini)
    pub app_type: String,
    /// 该 app 代理启用开关
    pub enabled: bool,
    /// 该 app 自动故障转移开关
    pub auto_failover_enabled: bool,
    /// 最大重试次数
    pub max_retries: u32,
    /// 流式首字超时（秒）
    pub streaming_first_byte_timeout: u32,
    /// 流式静默超时（秒）
    pub streaming_idle_timeout: u32,
    /// 非流式总超时（秒）
    pub non_streaming_timeout: u32,
    /// 熔断失败阈值
    pub circuit_failure_threshold: u32,
    /// 熔断恢复阈值
    pub circuit_success_threshold: u32,
    /// 熔断恢复等待时间（秒）
    pub circuit_timeout_seconds: u32,
    /// 错误率阈值
    pub circuit_error_rate_threshold: f64,
    /// 计算错误率的最小请求数
    pub circuit_min_requests: u32,
}

/// 整流器配置
///
/// 存储在 settings 表中
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RectifierConfig {
    /// 总开关：是否启用整流器（默认开启）
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 请求整流：启用 thinking 签名整流器（默认开启）
    ///
    /// 处理错误：Invalid 'signature' in 'thinking' block
    #[serde(default = "default_true")]
    pub request_thinking_signature: bool,
    /// 请求整流：启用 thinking budget 整流器（默认开启）
    ///
    /// 处理错误：budget_tokens + thinking 相关约束
    #[serde(default = "default_true")]
    pub request_thinking_budget: bool,
    /// 请求整流：不支持的图片降级（默认开启）
    ///
    /// 上游拒绝图片输入时，把图片块替换为 [Unsupported Image] 标记，
    /// 让对话不中断。总开关，管辖「显式声明 text-only」与「上游报错后兜底」两条事实驱动路径。
    #[serde(default = "default_true")]
    pub request_media_fallback: bool,
    /// 请求整流：确认纯文本注册表的发送前降级（默认开启）
    ///
    /// 在模型未声明能力时，按内置的确认纯文本注册表预先剥离图片。
    /// 受 request_media_fallback 管辖；单独关闭只停用代理的注册表预判，
    /// 仍保留「显式声明」与「上游兜底」，且不改变 Codex 模型目录声明。
    #[serde(default = "default_true")]
    pub request_media_heuristic: bool,
}

fn default_true() -> bool {
    true
}

fn default_log_level() -> String {
    "info".to_string()
}

impl Default for RectifierConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            request_thinking_signature: true,
            request_thinking_budget: true,
            request_media_fallback: true,
            request_media_heuristic: true,
        }
    }
}

/// 请求优化器配置
///
/// 存储在 settings 表中，key = "optimizer_config"
/// 仅对 Bedrock provider 生效（CLAUDE_CODE_USE_BEDROCK = "1"）
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptimizerConfig {
    /// 总开关（默认关闭，用户需手动启用）
    #[serde(default)]
    pub enabled: bool,
    /// Thinking 优化子开关（总开关开启后默认生效）
    #[serde(default = "default_true")]
    pub thinking_optimizer: bool,
    /// Cache 注入子开关（总开关开启后默认生效）
    #[serde(default = "default_true")]
    pub cache_injection: bool,
}

impl Default for OptimizerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            thinking_optimizer: true,
            cache_injection: true,
        }
    }
}

/// Copilot 优化器配置
///
/// 存储在 settings 表中，key = "copilot_optimizer_config"
/// 解决 Copilot 代理消耗量异常问题（Issue #1813）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopilotOptimizerConfig {
    /// 总开关（默认开启 — 对 Copilot 用户至关重要）
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// x-initiator 请求分类（默认开启，P0 优先级）
    #[serde(default = "default_true")]
    pub request_classification: bool,
    /// Tool result 消息合并（默认开启，P1 优先级）
    #[serde(default = "default_true")]
    pub tool_result_merging: bool,
    /// Compact 请求识别（默认开启，P2 优先级）
    #[serde(default = "default_true")]
    pub compact_detection: bool,
    /// 确定性 Request ID（默认开启，P3 优先级）
    #[serde(default = "default_true")]
    pub deterministic_request_id: bool,
    /// Subagent 检测（默认开启）— 识别 Claude Code 子代理请求，
    /// 设置 x-initiator=agent + x-interaction-type=conversation-subagent，避免子代理计费
    #[serde(default = "default_true")]
    pub subagent_detection: bool,
    /// Warmup 小模型降级（默认开启 — 与参考实现对齐，避免探针请求消耗 premium quota）
    #[serde(default = "default_true")]
    pub warmup_downgrade: bool,
    /// Warmup 降级使用的模型（默认 "gpt-5-mini"）
    #[serde(default = "default_warmup_model")]
    pub warmup_model: String,
    /// 请求前主动剥离 assistant 消息里的 thinking / redacted_thinking block
    ///
    /// Copilot 走 OpenAI 兼容端点，thinking block 会被上游拒绝并触发 rectifier 反应式
    /// 重试，那时第一次请求已经消耗了一次 premium quota。主动剥离避免这次浪费。
    #[serde(default = "default_true")]
    pub strip_thinking: bool,
}

fn default_warmup_model() -> String {
    "gpt-5-mini".to_string()
}

impl Default for CopilotOptimizerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            request_classification: true,
            tool_result_merging: true,
            compact_detection: true,
            deterministic_request_id: true,
            subagent_detection: true,
            warmup_downgrade: true,
            warmup_model: "gpt-5-mini".to_string(),
            strip_thinking: true,
        }
    }
}

/// 日志配置
///
/// 存储在 settings 表的 log_config 字段中（JSON 格式）
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogConfig {
    /// 总开关：是否启用日志
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 日志级别: error, warn, info, debug, trace
    #[serde(default = "default_log_level")]
    pub level: String,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            level: "info".to_string(),
        }
    }
}

impl LogConfig {
    /// 将配置转换为 log::LevelFilter
    pub fn to_level_filter(&self) -> log::LevelFilter {
        if !self.enabled {
            return log::LevelFilter::Off;
        }
        match self.level.to_lowercase().as_str() {
            "error" => log::LevelFilter::Error,
            "warn" => log::LevelFilter::Warn,
            "info" => log::LevelFilter::Info,
            "debug" => log::LevelFilter::Debug,
            "trace" => log::LevelFilter::Trace,
            _ => log::LevelFilter::Info,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rectifier_config_default_enabled() {
        // 验证 RectifierConfig::default() 返回全开启状态
        let config = RectifierConfig::default();
        assert!(config.enabled, "整流器总开关默认应为 true");
        assert!(
            config.request_thinking_signature,
            "thinking 签名整流器默认应为 true"
        );
        assert!(
            config.request_thinking_budget,
            "thinking budget 整流器默认应为 true"
        );
        assert!(
            config.request_media_fallback,
            "media 降级总开关默认应为 true"
        );
        assert!(
            config.request_media_heuristic,
            "启发式 text-only 模型识别默认应为 true"
        );
    }

    #[test]
    fn test_rectifier_config_serde_default() {
        // 验证反序列化缺字段时使用默认值 true
        let json = "{}";
        let config: RectifierConfig = serde_json::from_str(json).unwrap();
        assert!(config.enabled);
        assert!(config.request_thinking_signature);
        assert!(config.request_thinking_budget);
        assert!(
            config.request_media_fallback,
            "缺 requestMediaFallback 时应回退默认值 true"
        );
        assert!(
            config.request_media_heuristic,
            "缺 requestMediaHeuristic 时应回退默认值 true"
        );
    }

    #[test]
    fn test_rectifier_config_serde_explicit_true() {
        // 验证显式设置 true 时正确反序列化
        let json =
            r#"{"enabled": true, "requestThinkingSignature": true, "requestThinkingBudget": true}"#;
        let config: RectifierConfig = serde_json::from_str(json).unwrap();
        assert!(config.enabled);
        assert!(config.request_thinking_signature);
        assert!(config.request_thinking_budget);
    }

    #[test]
    fn test_rectifier_config_serde_partial_fields() {
        // 验证只设置部分字段时，缺失字段使用默认值 true
        let json = r#"{"enabled": true, "requestThinkingSignature": false}"#;
        let config: RectifierConfig = serde_json::from_str(json).unwrap();
        assert!(config.enabled);
        assert!(!config.request_thinking_signature);
        assert!(config.request_thinking_budget);
    }

    #[test]
    fn test_rectifier_config_serde_media_explicit_false() {
        // 验证 media 两字段显式 false 时被如实反序列化（用户主动关闭须生效，不能被默认值覆盖）
        let json = r#"{"requestMediaFallback": false, "requestMediaHeuristic": false}"#;
        let config: RectifierConfig = serde_json::from_str(json).unwrap();
        assert!(!config.request_media_fallback);
        assert!(!config.request_media_heuristic);
        // 其余字段仍走默认 true
        assert!(config.enabled);
        assert!(config.request_thinking_signature);
        assert!(config.request_thinking_budget);
    }

    #[test]
    fn test_log_config_default() {
        let config = LogConfig::default();
        assert!(config.enabled);
        assert_eq!(config.level, "info");
    }

    #[test]
    fn test_log_config_serde_default() {
        let json = "{}";
        let config: LogConfig = serde_json::from_str(json).unwrap();
        assert!(config.enabled);
        assert_eq!(config.level, "info");
    }

    #[test]
    fn test_log_config_to_level_filter() {
        let config = LogConfig {
            level: "error".to_string(),
            ..Default::default()
        };
        assert_eq!(config.to_level_filter(), log::LevelFilter::Error);

        let config = LogConfig {
            level: "warn".to_string(),
            ..Default::default()
        };
        assert_eq!(config.to_level_filter(), log::LevelFilter::Warn);

        let config = LogConfig {
            level: "info".to_string(),
            ..Default::default()
        };
        assert_eq!(config.to_level_filter(), log::LevelFilter::Info);

        let config = LogConfig {
            level: "debug".to_string(),
            ..Default::default()
        };
        assert_eq!(config.to_level_filter(), log::LevelFilter::Debug);

        let config = LogConfig {
            level: "trace".to_string(),
            ..Default::default()
        };
        assert_eq!(config.to_level_filter(), log::LevelFilter::Trace);

        // 无效级别回退到 info
        let config = LogConfig {
            level: "invalid".to_string(),
            ..Default::default()
        };
        assert_eq!(config.to_level_filter(), log::LevelFilter::Info);

        // 禁用时返回 Off
        let config = LogConfig {
            enabled: false,
            level: "debug".to_string(),
        };
        assert_eq!(config.to_level_filter(), log::LevelFilter::Off);
    }

    #[test]
    fn test_log_config_serde_roundtrip() {
        let config = LogConfig {
            enabled: true,
            level: "debug".to_string(),
        };
        let json = serde_json::to_string(&config).unwrap();
        let parsed: LogConfig = serde_json::from_str(&json).unwrap();
        assert!(parsed.enabled);
        assert_eq!(parsed.level, "debug");
    }
}

/// How automatic failover moves the live "current provider" back (FEAT-13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub enum FailbackMode {
    /// Switch as soon as another provider succeeds.
    Immediate,
    /// Switch at most once per `dwell_seconds` (default).
    #[default]
    AfterDwell,
    /// Never switch the live config automatically; requests still fail over.
    Manual,
}

/// How the failover queue is ordered for each request (PX-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub enum BalancingStrategy {
    /// Strict queue order (P1 → P2 → ...).
    #[default]
    Ordered,
    /// Random by static per-provider weights; the rest follow as fallbacks.
    Weighted,
    /// Lowest EWMA time-to-first-byte first (real traffic + health probes).
    Fastest,
}

/// Per-app failover policy, stored as JSON in the settings table (FEAT-13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
pub struct FailoverPolicy {
    /// Extra attempts on the same provider for transient errors (429/5xx,
    /// timeouts) before moving to the next provider. 0 = current behaviour.
    pub per_provider_retries: u32,
    /// Base backoff between same-provider retries (doubles each retry, jittered).
    #[cfg_attr(test, ts(type = "number"))]
    pub retry_backoff_ms: u64,
    pub failback_mode: FailbackMode,
    /// Minimum seconds between automatic live-config switches (AfterDwell).
    #[cfg_attr(test, ts(type = "number"))]
    pub dwell_seconds: u64,
    /// Queue ordering strategy (PX-06).
    pub balancing: BalancingStrategy,
    /// Static weights by provider id for `weighted` (missing = 1, 0 = only as
    /// a fallback).
    #[cfg_attr(test, ts(type = "Record<string, number>"))]
    pub weights: std::collections::BTreeMap<String, u32>,
    /// Keep a conversation on the provider that served it (PX-07).
    pub sticky_sessions: bool,
    /// How long a sticky pin lasts after the last request of the session.
    #[cfg_attr(test, ts(type = "number"))]
    pub sticky_ttl_seconds: u64,
    /// Max concurrent requests by provider id (missing/0 = unlimited, PX-08).
    #[cfg_attr(test, ts(type = "Record<string, number>"))]
    pub max_concurrency: std::collections::BTreeMap<String, u32>,
    /// How long a request waits for a free slot on the last candidate
    /// provider before giving up (earlier candidates spill over at once).
    #[cfg_attr(test, ts(type = "number"))]
    pub queue_timeout_ms: u64,
    /// Opt-in provider used when every other provider is unavailable; it
    /// ignores circuit breakers (PX-14).
    pub emergency_provider_id: Option<String>,
}

impl Default for FailoverPolicy {
    fn default() -> Self {
        Self {
            per_provider_retries: 0,
            retry_backoff_ms: 500,
            failback_mode: FailbackMode::AfterDwell,
            dwell_seconds: 300,
            balancing: BalancingStrategy::Ordered,
            weights: Default::default(),
            sticky_sessions: false,
            sticky_ttl_seconds: 3600,
            max_concurrency: Default::default(),
            queue_timeout_ms: 30_000,
            emergency_provider_id: None,
        }
    }
}

impl FailoverPolicy {
    /// Clamp user input to sane bounds.
    pub fn normalized(mut self) -> Self {
        self.per_provider_retries = self.per_provider_retries.min(3);
        self.retry_backoff_ms = self.retry_backoff_ms.clamp(100, 10_000);
        self.dwell_seconds = self.dwell_seconds.min(24 * 3600);
        for w in self.weights.values_mut() {
            *w = (*w).min(1000);
        }
        self.sticky_ttl_seconds = self.sticky_ttl_seconds.clamp(60, 24 * 3600);
        self.max_concurrency.retain(|_, v| *v > 0);
        for v in self.max_concurrency.values_mut() {
            *v = (*v).min(1000);
        }
        self.queue_timeout_ms = self.queue_timeout_ms.min(300_000);
        self.emergency_provider_id = self
            .emergency_provider_id
            .take()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty());
        self
    }

    /// Settings key for an app.
    pub fn setting_key(app_type: &str) -> String {
        format!("failover_policy.{app_type}")
    }

    /// Load the policy for an app (defaults when unset or invalid).
    pub fn load(db: &crate::database::Database, app_type: &str) -> Self {
        db.get_setting(&Self::setting_key(app_type))
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<FailoverPolicy>(&raw).ok())
            .unwrap_or_default()
            .normalized()
    }

    /// Weight of a provider for `weighted` balancing.
    pub fn weight_of(&self, provider_id: &str) -> u32 {
        self.weights.get(provider_id).copied().unwrap_or(1)
    }

    /// Concurrency limit of a provider (None = unlimited).
    pub fn concurrency_limit(&self, provider_id: &str) -> Option<u32> {
        self.max_concurrency
            .get(provider_id)
            .copied()
            .filter(|v| *v > 0)
    }
}

#[cfg(test)]
mod failover_policy_tests {
    use super::*;

    #[test]
    fn legacy_policy_json_still_loads_with_new_defaults() {
        let raw = r#"{"perProviderRetries":1,"retryBackoffMs":200,"failbackMode":"manual","dwellSeconds":60}"#;
        let p: FailoverPolicy = serde_json::from_str(raw).unwrap();
        assert_eq!(p.per_provider_retries, 1);
        assert_eq!(p.balancing, BalancingStrategy::Ordered);
        assert!(!p.sticky_sessions);
        assert!(p.emergency_provider_id.is_none());
        assert_eq!(p.queue_timeout_ms, 30_000);
    }

    #[test]
    fn normalized_clamps_new_fields() {
        let p = FailoverPolicy {
            weights: [("a".to_string(), 5000)].into_iter().collect(),
            max_concurrency: [("a".to_string(), 0), ("b".to_string(), 2)]
                .into_iter()
                .collect(),
            sticky_ttl_seconds: 1,
            emergency_provider_id: Some("  ".into()),
            ..Default::default()
        }
        .normalized();
        assert_eq!(p.weight_of("a"), 1000);
        assert_eq!(p.weight_of("missing"), 1);
        assert_eq!(p.concurrency_limit("a"), None);
        assert_eq!(p.concurrency_limit("b"), Some(2));
        assert_eq!(p.sticky_ttl_seconds, 60);
        assert!(p.emergency_provider_id.is_none());
    }
}
