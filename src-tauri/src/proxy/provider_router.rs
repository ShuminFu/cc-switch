//! 供应商路由器模块
//!
//! 负责选择和管理代理目标供应商，实现智能故障转移

use crate::app_config::AppType;
use crate::database::Database;
use crate::error::AppError;
use crate::provider::Provider;
use crate::proxy::circuit_breaker::{AllowResult, CircuitBreaker, CircuitBreakerConfig};
use std::collections::HashMap;
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::RwLock;

/// 供应商路由器
pub struct ProviderRouter {
    /// 数据库连接
    db: Arc<Database>,
    /// 熔断器管理器 - key 格式: "app_type:provider_id"
    circuit_breakers: Arc<RwLock<HashMap<String, Arc<CircuitBreaker>>>>,
    /// 429 限流冷却（PRX-04）- key 同熔断器，value 为冷却截止时间
    cooldowns: std::sync::Mutex<HashMap<String, std::time::Instant>>,
    /// 路由策略的运行时状态（FEAT-08）
    routing: std::sync::Mutex<RoutingState>,
}

/// 故障转移队列的排序策略（FEAT-08），按应用存于 settings 表 `routing_strategy_<app>`
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum RoutingStrategy {
    /// 按队列顺序（默认，原有行为）
    Priority,
    /// 每次请求轮换队首，分摊负载
    RoundRobin,
    /// 按真实流量的首包延迟 EWMA 由低到高；没有样本的供应商优先试探
    LowestLatency,
    /// 按 `meta.routingWeight` 平滑加权轮询（nginx smooth WRR），权重越大首选越多
    Weighted,
    /// 按供应商成本倍率（`meta.costMultiplier`，缺省 1）由低到高；同价保持队列顺序
    Cheapest,
}

impl RoutingStrategy {
    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "round_robin" => Self::RoundRobin,
            "lowest_latency" => Self::LowestLatency,
            "weighted" => Self::Weighted,
            "cheapest" => Self::Cheapest,
            _ => Self::Priority,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Priority => "priority",
            Self::RoundRobin => "round_robin",
            Self::LowestLatency => "lowest_latency",
            Self::Weighted => "weighted",
            Self::Cheapest => "cheapest",
        }
    }
}

/// 供应商成本倍率（`meta.costMultiplier`）；缺省或无法解析时为 1
fn cost_multiplier(provider: &Provider) -> f64 {
    provider
        .meta
        .as_ref()
        .and_then(|meta| meta.cost_multiplier.as_deref())
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value >= 0.0)
        .unwrap_or(1.0)
}

pub fn routing_strategy_setting_key(app_type: &str) -> String {
    format!("routing_strategy_{app_type}")
}

/// 会话粘滞的保留时间与容量上限
const STICKY_TTL: std::time::Duration = std::time::Duration::from_secs(60 * 60);
const STICKY_MAX_ENTRIES: usize = 10_000;
/// 延迟 EWMA 平滑系数
const LATENCY_EWMA_ALPHA: f64 = 0.3;

#[derive(Default)]
struct RoutingState {
    round_robin: HashMap<String, usize>,
    /// key = "app:provider"，毫秒
    latency_ewma: HashMap<String, f64>,
    /// key = "app:session" → (provider_id, 最近使用时间)
    sticky: HashMap<String, (String, std::time::Instant)>,
    /// 平滑加权轮询的当前权重，key = "app:provider"
    wrr_current: HashMap<String, i64>,
}

/// 供应商路由权重（1–100，缺省 1）
fn routing_weight(provider: &Provider) -> i64 {
    provider
        .meta
        .as_ref()
        .and_then(|m| m.routing_weight)
        .map(|w| w.clamp(1, 100))
        .unwrap_or(1) as i64
}

impl ProviderRouter {
    /// 创建新的供应商路由器
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            circuit_breakers: Arc::new(RwLock::new(HashMap::new())),
            cooldowns: std::sync::Mutex::new(HashMap::new()),
            routing: std::sync::Mutex::new(RoutingState::default()),
        }
    }

    /// 某应用当前处于 429 冷却中的供应商及剩余秒数（PRX-04 / PRX-F4）
    pub fn active_cooldowns(&self, app_type: &str) -> Vec<(String, u64)> {
        let prefix = format!("{app_type}:");
        let now = std::time::Instant::now();
        let Ok(mut map) = self.cooldowns.lock() else {
            return Vec::new();
        };
        map.retain(|_, until| *until > now);
        let mut out: Vec<(String, u64)> = map
            .iter()
            .filter_map(|(key, until)| {
                key.strip_prefix(&prefix)
                    .map(|id| (id.to_string(), until.duration_since(now).as_secs().max(1)))
            })
            .collect();
        out.sort();
        out
    }

    /// 读取应用的路由策略（未配置时为 priority）
    pub fn routing_strategy(&self, app_type: &str) -> RoutingStrategy {
        self.db
            .get_setting(&routing_strategy_setting_key(app_type))
            .ok()
            .flatten()
            .map(|v| RoutingStrategy::parse(&v))
            .unwrap_or(RoutingStrategy::Priority)
    }

    /// 记录一次成功请求的首包延迟（FEAT-08 lowest_latency 策略的样本）
    pub fn record_latency(&self, provider_id: &str, app_type: &str, latency: std::time::Duration) {
        let sample = latency.as_secs_f64() * 1000.0;
        if let Ok(mut state) = self.routing.lock() {
            let entry = state
                .latency_ewma
                .entry(format!("{app_type}:{provider_id}"))
                .or_insert(sample);
            *entry = LATENCY_EWMA_ALPHA * sample + (1.0 - LATENCY_EWMA_ALPHA) * *entry;
        }
    }

    /// 按策略与会话粘滞重排可用供应商（FEAT-08）。
    ///
    /// 粘滞：同一会话（客户端提供的 session id）优先回到上次的供应商，保住
    /// 上游 prompt cache；只有该供应商不在可用列表中（熔断等）时才改派，并更新映射。
    fn apply_routing(
        &self,
        app_type: &str,
        strategy: RoutingStrategy,
        session_key: Option<&str>,
        providers: &mut Vec<Provider>,
    ) {
        if providers.len() < 2 {
            if let (Some(session), Some(first)) = (session_key, providers.first()) {
                self.remember_sticky(app_type, session, &first.id);
            }
            return;
        }
        let Ok(mut state) = self.routing.lock() else {
            return;
        };
        match strategy {
            RoutingStrategy::Priority => {}
            RoutingStrategy::RoundRobin => {
                let counter = state.round_robin.entry(app_type.to_string()).or_insert(0);
                let shift = *counter % providers.len();
                *counter = counter.wrapping_add(1);
                providers.rotate_left(shift);
            }
            RoutingStrategy::Weighted => {
                // smooth WRR：每个供应商 current += weight，选最大者后 current -= total
                let total: i64 = providers.iter().map(routing_weight).sum();
                let mut best: Option<(usize, i64)> = None;
                for (index, provider) in providers.iter().enumerate() {
                    let key = format!("{app_type}:{}", provider.id);
                    let current = state.wrr_current.entry(key).or_insert(0);
                    *current += routing_weight(provider);
                    if best.is_none_or(|(_, value)| *current > value) {
                        best = Some((index, *current));
                    }
                }
                if let Some((index, _)) = best {
                    let key = format!("{app_type}:{}", providers[index].id);
                    if let Some(current) = state.wrr_current.get_mut(&key) {
                        *current -= total;
                    }
                    let chosen = providers.remove(index);
                    providers.insert(0, chosen);
                }
            }
            RoutingStrategy::Cheapest => {
                // 稳定排序：同价供应商保持故障转移队列中的先后
                providers.sort_by(|a, b| {
                    cost_multiplier(a)
                        .partial_cmp(&cost_multiplier(b))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            }
            RoutingStrategy::LowestLatency => {
                let latency = |p: &Provider| {
                    state
                        .latency_ewma
                        .get(&format!("{app_type}:{}", p.id))
                        .copied()
                        .unwrap_or(0.0)
                };
                providers.sort_by(|a, b| {
                    latency(a)
                        .partial_cmp(&latency(b))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            }
        }

        if let Some(session) = session_key {
            let key = format!("{app_type}:{session}");
            let now = std::time::Instant::now();
            let sticky_id = state
                .sticky
                .get(&key)
                .filter(|(_, at)| now.duration_since(*at) < STICKY_TTL)
                .map(|(id, _)| id.clone());
            if let Some(id) = sticky_id {
                if let Some(pos) = providers.iter().position(|p| p.id == id) {
                    let provider = providers.remove(pos);
                    providers.insert(0, provider);
                }
            }
            let chosen = providers[0].id.clone();
            if state.sticky.len() >= STICKY_MAX_ENTRIES {
                state
                    .sticky
                    .retain(|_, (_, at)| now.duration_since(*at) < STICKY_TTL);
                if state.sticky.len() >= STICKY_MAX_ENTRIES {
                    state.sticky.clear();
                }
            }
            state.sticky.insert(key, (chosen, now));
        }
    }

    fn remember_sticky(&self, app_type: &str, session: &str, provider_id: &str) {
        if let Ok(mut state) = self.routing.lock() {
            state.sticky.insert(
                format!("{app_type}:{session}"),
                (provider_id.to_string(), std::time::Instant::now()),
            );
        }
    }

    /// 带会话粘滞的供应商选择（FEAT-08）；`session_key` 只应传客户端提供的会话 id
    pub async fn select_providers_for_session(
        &self,
        app_type: &str,
        session_key: Option<&str>,
    ) -> Result<Vec<Provider>, AppError> {
        let mut providers = self.select_providers(app_type).await?;
        let failover_enabled = providers.len() > 1;
        if failover_enabled {
            let strategy = self.routing_strategy(app_type);
            // 冷却中的供应商已被排到队尾：只在未冷却的部分内应用策略
            let split = providers
                .iter()
                .position(|p| {
                    self.rate_limit_cooldown_remaining(&p.id, app_type)
                        .is_some()
                })
                .unwrap_or(providers.len());
            let mut cooling = providers.split_off(split);
            // priority 保持原有语义（主供应商恢复后立即回切），不做会话粘滞
            let session_key = session_key.filter(|_| strategy != RoutingStrategy::Priority);
            self.apply_routing(app_type, strategy, session_key, &mut providers);
            providers.append(&mut cooling);
        }
        Ok(providers)
    }

    /// 上游 429 带 `Retry-After` 时让该供应商进入冷却（PRX-04）。
    /// 冷却不计入熔断器，只影响故障转移队列的排序。
    pub fn set_rate_limit_cooldown(
        &self,
        provider_id: &str,
        app_type: &str,
        duration: std::time::Duration,
    ) {
        let until = std::time::Instant::now() + duration;
        if let Ok(mut map) = self.cooldowns.lock() {
            map.insert(format!("{app_type}:{provider_id}"), until);
        }
    }

    /// 剩余冷却时间；未在冷却中返回 None。
    pub fn rate_limit_cooldown_remaining(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<std::time::Duration> {
        let key = format!("{app_type}:{provider_id}");
        let mut map = self.cooldowns.lock().ok()?;
        let until = *map.get(&key)?;
        let now = std::time::Instant::now();
        if until <= now {
            map.remove(&key);
            return None;
        }
        Some(until - now)
    }

    /// 选择可用的供应商（支持故障转移）
    ///
    /// 返回按优先级排序的可用供应商列表：
    /// - 故障转移关闭时：仅返回当前供应商
    /// - 故障转移开启时：仅使用故障转移队列，按队列顺序依次尝试（P1 → P2 → ...）
    pub async fn select_providers(&self, app_type: &str) -> Result<Vec<Provider>, AppError> {
        let mut result = Vec::new();
        let mut total_providers = 0usize;
        let mut circuit_open_count = 0usize;

        // 检查该应用的自动故障转移开关是否开启（从 proxy_config 表读取）
        let auto_failover_enabled = match self.db.get_proxy_config_for_app(app_type) {
            Ok(config) => config.auto_failover_enabled,
            Err(e) => {
                log::error!("[{app_type}] 读取 proxy_config 失败: {e}，默认禁用故障转移");
                false
            }
        };

        if auto_failover_enabled {
            // 故障转移开启：仅按队列顺序依次尝试（P1 → P2 → ...）
            let all_providers = self.db.get_all_providers(app_type)?;

            // 使用 DAO 返回的排序结果，确保和前端展示一致
            let ordered_ids: Vec<String> = self
                .db
                .get_failover_queue(app_type)?
                .into_iter()
                .map(|item| item.provider_id)
                .collect();

            total_providers = ordered_ids.len();

            for provider_id in ordered_ids {
                let Some(provider) = all_providers.get(&provider_id).cloned() else {
                    continue;
                };

                let circuit_key = format!("{app_type}:{}", provider.id);
                let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;

                if breaker.is_available().await {
                    result.push(provider);
                } else {
                    circuit_open_count += 1;
                }
            }
        } else {
            // 故障转移关闭：仅使用当前供应商，跳过熔断器检查
            let current_id = AppType::from_str(app_type)
                .ok()
                .and_then(|app_enum| {
                    crate::settings::get_effective_current_provider(&self.db, &app_enum)
                        .ok()
                        .flatten()
                })
                .or_else(|| self.db.get_current_provider(app_type).ok().flatten());

            if let Some(current_id) = current_id {
                if let Some(current) = self.db.get_provider_by_id(&current_id, app_type)? {
                    total_providers = 1;
                    result.push(current);
                }
            }
        }

        // 冷却中的供应商排到队尾：下一次请求优先尝试其他供应商，
        // 但若其余都不可用仍会回退到它们，而不是直接报错（PRX-04）。
        if auto_failover_enabled && result.len() > 1 {
            let (ready, cooling): (Vec<_>, Vec<_>) = result.into_iter().partition(|p| {
                self.rate_limit_cooldown_remaining(&p.id, app_type)
                    .is_none()
            });
            result = ready;
            result.extend(cooling);
        }

        if result.is_empty() {
            if total_providers > 0 && circuit_open_count == total_providers {
                log::warn!("[{app_type}] [FO-004] 所有供应商均已熔断");
                return Err(AppError::AllProvidersCircuitOpen);
            } else {
                log::warn!("[{app_type}] [FO-005] 未配置供应商");
                return Err(AppError::NoProvidersConfigured);
            }
        }

        Ok(result)
    }

    /// 请求执行前获取熔断器“放行许可”
    ///
    /// - Closed：直接放行
    /// - Open：超时到达后切到 HalfOpen 并放行一次探测
    /// - HalfOpen：按限流规则放行探测
    ///
    /// 注意：调用方必须在请求结束后通过 `record_result()` 释放 HalfOpen 名额，
    /// 否则会导致该 Provider 长时间无法进入探测状态。
    pub async fn allow_provider_request(&self, provider_id: &str, app_type: &str) -> AllowResult {
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;
        breaker.allow_request().await
    }

    /// 消费上限检查（FEAT-01）：仅当供应商配置了上限且策略不是 warn 时才查询数据库
    pub fn budget_decision(
        &self,
        provider: &crate::provider::Provider,
        app_type: &str,
    ) -> BudgetDecision {
        let Some(meta) = provider.meta.as_ref() else {
            return BudgetDecision::Allow;
        };
        let has_limit = meta
            .limit_daily_usd
            .as_deref()
            .is_some_and(|v| !v.trim().is_empty())
            || meta
                .limit_monthly_usd
                .as_deref()
                .is_some_and(|v| !v.trim().is_empty());
        let policy = meta.limit_policy.as_deref().unwrap_or("warn");
        if !has_limit || policy == "warn" {
            return BudgetDecision::Allow;
        }
        match self.db.check_provider_limits(&provider.id, app_type) {
            Ok(status) if status.daily_exceeded || status.monthly_exceeded => {
                let which = if status.daily_exceeded {
                    "daily"
                } else {
                    "monthly"
                };
                let message = format!(
                    "Provider '{}' reached its {which} spending limit",
                    provider.name
                );
                if policy == "block" {
                    BudgetDecision::Block(message)
                } else {
                    BudgetDecision::Skip(message)
                }
            }
            Ok(_) => BudgetDecision::Allow,
            Err(e) => {
                // 统计失败时不阻断请求
                log::warn!("[Budget] 检查消费上限失败，放行: {e}");
                BudgetDecision::Allow
            }
        }
    }

    /// 获取指定供应商的熔断器（用于 HalfOpen 许可的 RAII 守卫）
    pub async fn circuit_breaker_for(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Arc<CircuitBreaker> {
        let circuit_key = format!("{app_type}:{provider_id}");
        self.get_or_create_circuit_breaker(&circuit_key).await
    }

    /// 记录供应商请求结果
    pub async fn record_result(
        &self,
        provider_id: &str,
        app_type: &str,
        used_half_open_permit: bool,
        success: bool,
        error_msg: Option<String>,
    ) -> Result<(), AppError> {
        // 1. 按应用独立获取熔断器配置
        let failure_threshold = match self.db.get_proxy_config_for_app(app_type) {
            Ok(app_config) => app_config.circuit_failure_threshold,
            Err(_) => 5, // 默认值
        };

        // 2. 更新熔断器状态
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;

        if success {
            breaker.record_success(used_half_open_permit).await;
        } else {
            breaker.record_failure(used_half_open_permit).await;
        }

        // 3. 更新数据库健康状态（使用配置的阈值）
        self.db.update_provider_health_with_threshold(
            provider_id,
            app_type,
            success,
            error_msg.clone(),
            failure_threshold,
        )?;

        Ok(())
    }

    /// 重置熔断器（手动恢复）
    pub async fn reset_circuit_breaker(&self, circuit_key: &str) {
        let breakers = self.circuit_breakers.read().await;
        if let Some(breaker) = breakers.get(circuit_key) {
            breaker.reset().await;
        }
    }

    /// 重置指定供应商的熔断器
    pub async fn reset_provider_breaker(&self, provider_id: &str, app_type: &str) {
        let circuit_key = format!("{app_type}:{provider_id}");
        self.reset_circuit_breaker(&circuit_key).await;
    }

    /// 仅释放 HalfOpen permit，不影响健康统计（neutral 接口）
    ///
    /// 用于整流器等场景：请求结果不应计入 Provider 健康度，
    /// 但仍需释放占用的探测名额，避免 HalfOpen 状态卡死
    pub async fn release_permit_neutral(
        &self,
        provider_id: &str,
        app_type: &str,
        used_half_open_permit: bool,
    ) {
        if !used_half_open_permit {
            return;
        }
        let circuit_key = format!("{app_type}:{provider_id}");
        let breaker = self.get_or_create_circuit_breaker(&circuit_key).await;
        breaker.release_half_open_permit();
    }

    /// 更新所有熔断器的配置（热更新）
    pub async fn update_all_configs(&self, config: CircuitBreakerConfig) {
        let breakers = self.circuit_breakers.read().await;
        for breaker in breakers.values() {
            breaker.update_config(config.clone()).await;
        }
    }

    /// 更新指定应用已创建熔断器的配置（热更新）
    pub async fn update_app_configs(&self, app_type: &str, config: CircuitBreakerConfig) {
        let prefix = format!("{app_type}:");
        let breakers = self.circuit_breakers.read().await;
        for (key, breaker) in breakers.iter() {
            if key.starts_with(&prefix) {
                breaker.update_config(config.clone()).await;
            }
        }
    }

    /// 某应用已创建熔断器的实时快照（PRX-F4）：provider id → 快照
    pub async fn breaker_snapshots(
        &self,
        app_type: &str,
    ) -> Vec<(String, crate::proxy::circuit_breaker::BreakerSnapshot)> {
        let prefix = format!("{app_type}:");
        let breakers: Vec<(String, Arc<CircuitBreaker>)> = {
            let map = self.circuit_breakers.read().await;
            map.iter()
                .filter_map(|(k, b)| {
                    k.strip_prefix(&prefix)
                        .map(|id| (id.to_string(), b.clone()))
                })
                .collect()
        };
        let mut out = Vec::with_capacity(breakers.len());
        for (id, breaker) in breakers {
            out.push((id, breaker.snapshot().await));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// 已存在的熔断器（不创建新实例；PRX-F2 健康探测只关心已跳闸的供应商）
    pub async fn existing_breaker(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<Arc<CircuitBreaker>> {
        let key = format!("{app_type}:{provider_id}");
        self.circuit_breakers.read().await.get(&key).cloned()
    }

    /// 真实流量首包延迟 EWMA（毫秒），provider id → 值（UX-F3 / PRX-F4）
    pub fn latency_ewma_ms(&self, app_type: &str) -> HashMap<String, f64> {
        let prefix = format!("{app_type}:");
        self.routing
            .lock()
            .map(|state| {
                state
                    .latency_ewma
                    .iter()
                    .filter_map(|(k, v)| k.strip_prefix(&prefix).map(|id| (id.to_string(), *v)))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 手动清除 429 冷却（PRX-F4）
    pub fn clear_cooldown(&self, provider_id: &str, app_type: &str) {
        if let Ok(mut map) = self.cooldowns.lock() {
            map.remove(&format!("{app_type}:{provider_id}"));
        }
    }

    /// 获取熔断器状态
    pub async fn get_circuit_breaker_stats(
        &self,
        provider_id: &str,
        app_type: &str,
    ) -> Option<crate::proxy::circuit_breaker::CircuitBreakerStats> {
        let circuit_key = format!("{app_type}:{provider_id}");
        let breakers = self.circuit_breakers.read().await;

        if let Some(breaker) = breakers.get(&circuit_key) {
            Some(breaker.get_stats().await)
        } else {
            None
        }
    }

    /// 获取或创建熔断器
    async fn get_or_create_circuit_breaker(&self, key: &str) -> Arc<CircuitBreaker> {
        // 先尝试读锁获取
        {
            let breakers = self.circuit_breakers.read().await;
            if let Some(breaker) = breakers.get(key) {
                return breaker.clone();
            }
        }

        // 如果不存在，获取写锁创建
        let mut breakers = self.circuit_breakers.write().await;

        // 双重检查，防止竞争条件
        if let Some(breaker) = breakers.get(key) {
            return breaker.clone();
        }

        // 从 key 中提取 app_type (格式: "app_type:provider_id")
        let app_type = key.split(':').next().unwrap_or("claude");

        // 按应用独立读取熔断器配置
        let config = match self.db.get_proxy_config_for_app(app_type) {
            Ok(app_config) => crate::proxy::circuit_breaker::CircuitBreakerConfig {
                failure_threshold: app_config.circuit_failure_threshold,
                success_threshold: app_config.circuit_success_threshold,
                timeout_seconds: app_config.circuit_timeout_seconds as u64,
                error_rate_threshold: app_config.circuit_error_rate_threshold,
                min_requests: app_config.circuit_min_requests,
            },
            Err(_) => crate::proxy::circuit_breaker::CircuitBreakerConfig::default(),
        };

        let breaker = Arc::new(CircuitBreaker::new(config));
        breakers.insert(key.to_string(), breaker.clone());

        breaker
    }
}

/// 消费上限判定结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BudgetDecision {
    Allow,
    /// 跳过该供应商（故障转移到下一个）
    Skip(String),
    /// 直接拒绝请求
    Block(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing_strategy_serializes_like_as_str() {
        for s in [
            RoutingStrategy::Priority,
            RoutingStrategy::RoundRobin,
            RoutingStrategy::LowestLatency,
            RoutingStrategy::Weighted,
            RoutingStrategy::Cheapest,
        ] {
            assert_eq!(serde_json::to_value(s).unwrap(), s.as_str());
        }
    }
    use crate::database::Database;
    use serde_json::json;
    use serial_test::serial;
    use std::env;
    use tempfile::TempDir;

    struct TempHome {
        #[allow(dead_code)]
        dir: TempDir,
        original_home: Option<String>,
        original_userprofile: Option<String>,
        original_test_home: Option<String>,
    }

    impl TempHome {
        fn new() -> Self {
            let dir = TempDir::new().expect("failed to create temp home");
            let original_home = env::var("HOME").ok();
            let original_userprofile = env::var("USERPROFILE").ok();
            let original_test_home = env::var("CC_SWITCH_TEST_HOME").ok();

            env::set_var("HOME", dir.path());
            env::set_var("USERPROFILE", dir.path());
            env::set_var("CC_SWITCH_TEST_HOME", dir.path());
            crate::settings::reload_settings().expect("reload settings");

            Self {
                dir,
                original_home,
                original_userprofile,
                original_test_home,
            }
        }
    }

    impl Drop for TempHome {
        fn drop(&mut self) {
            match &self.original_home {
                Some(value) => env::set_var("HOME", value),
                None => env::remove_var("HOME"),
            }

            match &self.original_userprofile {
                Some(value) => env::set_var("USERPROFILE", value),
                None => env::remove_var("USERPROFILE"),
            }

            match &self.original_test_home {
                Some(value) => env::set_var("CC_SWITCH_TEST_HOME", value),
                None => env::remove_var("CC_SWITCH_TEST_HOME"),
            }
        }
    }

    #[tokio::test]
    #[serial]
    async fn test_provider_router_creation() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        let router = ProviderRouter::new(db);

        let breaker = router.get_or_create_circuit_breaker("claude:test").await;
        assert!(breaker.allow_request().await.allowed);
    }

    #[tokio::test]
    #[serial]
    async fn test_failover_disabled_uses_current_provider() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());

        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        let provider_b =
            Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);

        db.save_provider("claude", &provider_a).unwrap();
        db.save_provider("claude", &provider_b).unwrap();
        db.set_current_provider("claude", "a").unwrap();
        db.add_to_failover_queue("claude", "b").unwrap();

        let router = ProviderRouter::new(db.clone());
        let providers = router.select_providers("claude").await.unwrap();

        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, "a");
    }

    #[tokio::test]
    #[serial]
    async fn test_failover_enabled_uses_queue_order_ignoring_current() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());

        // 设置 sort_index 来控制顺序：b=1, a=2
        let mut provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        provider_a.sort_index = Some(2);
        let mut provider_b =
            Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);
        provider_b.sort_index = Some(1);

        db.save_provider("claude", &provider_a).unwrap();
        db.save_provider("claude", &provider_b).unwrap();
        db.set_current_provider("claude", "a").unwrap();

        db.add_to_failover_queue("claude", "b").unwrap();
        db.add_to_failover_queue("claude", "a").unwrap();

        // 启用自动故障转移（使用新的 proxy_config API）
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();

        let router = ProviderRouter::new(db.clone());
        let providers = router.select_providers("claude").await.unwrap();

        assert_eq!(providers.len(), 2);
        // 故障转移开启时：仅按队列顺序选择（忽略当前供应商）
        assert_eq!(providers[0].id, "b");
        assert_eq!(providers[1].id, "a");
    }

    #[tokio::test]
    #[serial]
    async fn test_failover_enabled_uses_queue_only_even_if_current_not_in_queue() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());

        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        let mut provider_b =
            Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);
        provider_b.sort_index = Some(1);

        db.save_provider("claude", &provider_a).unwrap();
        db.save_provider("claude", &provider_b).unwrap();
        db.set_current_provider("claude", "a").unwrap();

        // 只把 b 加入故障转移队列（模拟“当前供应商不在队列里”的常见配置）
        db.add_to_failover_queue("claude", "b").unwrap();

        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();

        let router = ProviderRouter::new(db.clone());
        let providers = router.select_providers("claude").await.unwrap();

        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, "b");
    }

    #[tokio::test]
    #[serial]
    async fn rate_limit_cooldown_moves_provider_to_back_of_queue() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for id in ["a", "b"] {
            let p = Provider::with_id(id.to_string(), id.to_string(), json!({}), None);
            db.save_provider("claude", &p).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();

        let router = ProviderRouter::new(db.clone());
        router.set_rate_limit_cooldown("a", "claude", std::time::Duration::from_secs(7));
        assert!(router
            .rate_limit_cooldown_remaining("a", "claude")
            .is_some());

        let ids: Vec<_> = router
            .select_providers("claude")
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(ids, vec!["b", "a"]);

        router.set_rate_limit_cooldown("a", "claude", std::time::Duration::ZERO);
        assert!(router
            .rate_limit_cooldown_remaining("a", "claude")
            .is_none());
    }

    #[tokio::test]
    #[serial]
    async fn test_select_providers_does_not_consume_half_open_permit() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());

        db.update_circuit_breaker_config(&CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 0,
            ..Default::default()
        })
        .unwrap();

        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        let provider_b =
            Provider::with_id("b".to_string(), "Provider B".to_string(), json!({}), None);

        db.save_provider("claude", &provider_a).unwrap();
        db.save_provider("claude", &provider_b).unwrap();

        db.add_to_failover_queue("claude", "a").unwrap();
        db.add_to_failover_queue("claude", "b").unwrap();

        // 启用自动故障转移（使用新的 proxy_config API）
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();

        let router = ProviderRouter::new(db.clone());

        router
            .record_result("b", "claude", false, false, Some("fail".to_string()))
            .await
            .unwrap();

        let providers = router.select_providers("claude").await.unwrap();
        assert_eq!(providers.len(), 2);

        assert!(router.allow_provider_request("b", "claude").await.allowed);
    }

    #[tokio::test]
    #[serial]
    async fn test_release_permit_neutral_frees_half_open_slot() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());

        // 配置熔断器：1 次失败即熔断，0 秒超时立即进入 HalfOpen
        db.update_circuit_breaker_config(&CircuitBreakerConfig {
            failure_threshold: 1,
            timeout_seconds: 0,
            ..Default::default()
        })
        .unwrap();

        let provider_a =
            Provider::with_id("a".to_string(), "Provider A".to_string(), json!({}), None);
        db.save_provider("claude", &provider_a).unwrap();
        db.add_to_failover_queue("claude", "a").unwrap();

        // 启用自动故障转移
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();

        let router = ProviderRouter::new(db.clone());

        // 触发熔断：1 次失败
        router
            .record_result("a", "claude", false, false, Some("fail".to_string()))
            .await
            .unwrap();

        // 第一次请求：获取 HalfOpen 探测名额
        let first = router.allow_provider_request("a", "claude").await;
        assert!(first.allowed);
        assert!(first.used_half_open_permit);

        // 第二次请求应被拒绝（名额已被占用）
        let second = router.allow_provider_request("a", "claude").await;
        assert!(!second.allowed);

        // 使用 release_permit_neutral 释放名额（不影响健康统计）
        router
            .release_permit_neutral("a", "claude", first.used_half_open_permit)
            .await;

        // 第三次请求应被允许（名额已释放）
        let third = router.allow_provider_request("a", "claude").await;
        assert!(third.allowed);
        assert!(third.used_half_open_permit);
    }

    #[tokio::test]
    #[serial]
    async fn routing_round_robin_rotates_and_session_sticks() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for id in ["a", "b", "c"] {
            let provider = Provider::with_id(id.into(), id.into(), json!({}), None);
            db.save_provider("claude", &provider).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();
        db.set_setting(&routing_strategy_setting_key("claude"), "round_robin")
            .unwrap();

        let router = ProviderRouter::new(db.clone());
        let mut first = Vec::new();
        for _ in 0..3 {
            let providers = router
                .select_providers_for_session("claude", None)
                .await
                .unwrap();
            first.push(providers[0].id.clone());
        }
        assert_eq!(first, vec!["a", "b", "c"], "round robin rotates the head");

        // 同一会话固定在第一次分到的供应商上
        let s1 = router
            .select_providers_for_session("claude", Some("sess-1"))
            .await
            .unwrap()[0]
            .id
            .clone();
        for _ in 0..4 {
            let again = router
                .select_providers_for_session("claude", Some("sess-1"))
                .await
                .unwrap()[0]
                .id
                .clone();
            assert_eq!(again, s1, "session stays on its provider");
        }
    }

    #[tokio::test]
    #[serial]
    async fn routing_lowest_latency_prefers_fastest_sampled_provider() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for id in ["slow", "fast"] {
            let provider = Provider::with_id(id.into(), id.into(), json!({}), None);
            db.save_provider("claude", &provider).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();
        db.set_setting(&routing_strategy_setting_key("claude"), "lowest_latency")
            .unwrap();

        let router = ProviderRouter::new(db.clone());
        router.record_latency("slow", "claude", std::time::Duration::from_millis(900));
        router.record_latency("fast", "claude", std::time::Duration::from_millis(120));
        let order: Vec<String> = router
            .select_providers_for_session("claude", None)
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(order, vec!["fast", "slow"]);
    }

    #[tokio::test]
    #[serial]
    async fn routing_weighted_prefers_providers_by_weight() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for (id, weight) in [("heavy", 3u32), ("light", 1u32)] {
            let mut provider = Provider::with_id(id.into(), id.into(), json!({}), None);
            provider.meta = Some(crate::provider::ProviderMeta {
                routing_weight: Some(weight),
                ..Default::default()
            });
            db.save_provider("claude", &provider).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();
        db.set_setting(&routing_strategy_setting_key("claude"), "weighted")
            .unwrap();

        let router = ProviderRouter::new(db.clone());
        let mut heavy = 0;
        for _ in 0..8 {
            let first = router
                .select_providers_for_session("claude", None)
                .await
                .unwrap()[0]
                .id
                .clone();
            if first == "heavy" {
                heavy += 1;
            }
        }
        assert_eq!(heavy, 6, "3:1 weights → 6 of 8 picks");
    }

    /// FEAT-08 `cheapest`：按成本倍率升序，缺省/非法倍率按 1，同价保持队列顺序
    #[tokio::test]
    #[serial]
    async fn routing_cheapest_orders_by_cost_multiplier() {
        let _home = TempHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for (id, multiplier) in [
            ("premium", Some("2.5")),
            ("default-a", None),
            ("budget", Some("0.4")),
            ("garbage", Some("abc")),
            ("default-b", Some("1")),
        ] {
            let mut provider = Provider::with_id(id.into(), id.into(), json!({}), None);
            provider.meta = Some(crate::provider::ProviderMeta {
                cost_multiplier: multiplier.map(str::to_string),
                ..Default::default()
            });
            db.save_provider("claude", &provider).unwrap();
            db.add_to_failover_queue("claude", id).unwrap();
        }
        let mut config = db.get_proxy_config_for_app("claude").unwrap();
        config.auto_failover_enabled = true;
        db.update_proxy_config_for_app(config).unwrap();
        db.set_setting(&routing_strategy_setting_key("claude"), "cheapest")
            .unwrap();

        // 基准：priority 策略下的队列顺序
        let router = ProviderRouter::new(db.clone());
        db.set_setting(&routing_strategy_setting_key("claude"), "priority")
            .unwrap();
        let queue: Vec<String> = router
            .select_providers_for_session("claude", None)
            .await
            .unwrap()
            .into_iter()
            .map(|p| p.id)
            .collect();
        let rank = |id: &str| queue.iter().position(|q| q == id).unwrap();
        db.set_setting(&routing_strategy_setting_key("claude"), "cheapest")
            .unwrap();
        // 同价（倍率 1）的三者按队列先后
        let mut ties = vec!["default-a", "garbage", "default-b"];
        ties.sort_by_key(|id| rank(id));
        let mut expected = vec!["budget"];
        expected.extend(ties);
        expected.push("premium");

        for _ in 0..3 {
            let order: Vec<String> = router
                .select_providers_for_session("claude", None)
                .await
                .unwrap()
                .into_iter()
                .map(|p| p.id)
                .collect();
            assert_eq!(
                order, expected,
                "deterministic: cheapest first, ties keep queue order"
            );
        }
        assert_eq!(
            RoutingStrategy::parse("cheapest"),
            RoutingStrategy::Cheapest
        );
        assert_eq!(RoutingStrategy::Cheapest.as_str(), "cheapest");
    }
}
