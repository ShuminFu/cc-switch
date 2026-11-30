import { commands as proxyCommands } from "./bindings/proxy";
import { commands as failoverCommands } from "./bindings/failover";
import { unwrap, unwrapAs, denseRecord } from "@/lib/api/invoke";

export type RoutingStrategy =
  | "priority"
  | "round_robin"
  | "lowest_latency"
  | "weighted";
import type {
  ProviderHealth,
  CircuitBreakerConfig,
  CircuitBreakerStats,
  FailoverQueueItem,
} from "@/types/proxy";

export interface Provider {
  id: string;
  name: string;
  settingsConfig: unknown;
  websiteUrl?: string;
  category?: string;
  createdAt?: number;
  sortIndex?: number;
  notes?: string;
  meta?: unknown;
  icon?: string;
  iconColor?: string;
}

export const failoverApi = {
  // ========== 熔断器 API ==========

  // 获取供应商健康状态
  /** 故障转移路由策略（FEAT-08） */
  async getRoutingStrategy(appType: string): Promise<RoutingStrategy> {
    return unwrapAs(failoverCommands.getRoutingStrategy(appType));
  },

  async setRoutingStrategy(
    appType: string,
    strategy: RoutingStrategy,
  ): Promise<RoutingStrategy> {
    return unwrapAs(failoverCommands.setRoutingStrategy(appType, strategy));
  },

  /** 设置加权路由下的供应商权重（FEAT-08） */
  async setProviderRoutingWeight(
    appType: string,
    providerId: string,
    weight: number,
  ): Promise<number> {
    return unwrap(
      failoverCommands.setProviderRoutingWeight(appType, providerId, weight),
    );
  },

  /** 因上游 429 冷却中的供应商：id → 剩余秒数（PRX-F4） */
  async getRateLimitCooldowns(
    appType: string,
  ): Promise<Record<string, number>> {
    return denseRecord(
      await unwrap(failoverCommands.getRateLimitCooldowns(appType)),
    );
  },

  async getProviderHealth(
    providerId: string,
    appType: string,
  ): Promise<ProviderHealth> {
    return unwrap(proxyCommands.getProviderHealth(providerId, appType));
  },

  // 重置熔断器
  async resetCircuitBreaker(
    providerId: string,
    appType: string,
  ): Promise<void> {
    return unwrap(proxyCommands.resetCircuitBreaker(providerId, appType));
  },

  // 获取熔断器配置
  async getCircuitBreakerConfig(): Promise<CircuitBreakerConfig> {
    return unwrap(proxyCommands.getCircuitBreakerConfig());
  },

  // 更新熔断器配置
  async updateCircuitBreakerConfig(
    config: CircuitBreakerConfig,
  ): Promise<void> {
    return unwrap(proxyCommands.updateCircuitBreakerConfig(config));
  },

  // 获取熔断器统计信息
  async getCircuitBreakerStats(
    providerId: string,
    appType: string,
  ): Promise<CircuitBreakerStats | null> {
    return unwrap(proxyCommands.getCircuitBreakerStats(providerId, appType));
  },

  // ========== 故障转移队列 API（新） ==========

  // 获取故障转移队列
  async getFailoverQueue(appType: string): Promise<FailoverQueueItem[]> {
    return unwrapAs(failoverCommands.getFailoverQueue(appType));
  },

  // 获取可添加到队列的供应商（不在队列中的）
  async getAvailableProvidersForFailover(appType: string): Promise<Provider[]> {
    return unwrapAs(failoverCommands.getAvailableProvidersForFailover(appType));
  },

  // 添加供应商到故障转移队列
  async addToFailoverQueue(appType: string, providerId: string): Promise<void> {
    return unwrap(failoverCommands.addToFailoverQueue(appType, providerId));
  },

  // 从故障转移队列移除供应商
  async removeFromFailoverQueue(
    appType: string,
    providerId: string,
  ): Promise<void> {
    return unwrap(
      failoverCommands.removeFromFailoverQueue(appType, providerId),
    );
  },

  // 获取指定应用的自动故障转移开关状态
  async getAutoFailoverEnabled(appType: string): Promise<boolean> {
    return unwrap(failoverCommands.getAutoFailoverEnabled(appType));
  },

  // 设置指定应用的自动故障转移开关状态
  async setAutoFailoverEnabled(
    appType: string,
    enabled: boolean,
  ): Promise<void> {
    return unwrap(failoverCommands.setAutoFailoverEnabled(appType, enabled));
  },
};
