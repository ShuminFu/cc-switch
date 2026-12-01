export type { ProxyConfig } from "./generated/ProxyConfig";

export type { ProxyStatus } from "./generated/ProxyStatus";

export type { ActiveTarget } from "./generated/ActiveTarget";

export type { ProxyServerInfo } from "./generated/ProxyServerInfo";

export type { ProxyTakeoverStatus } from "./generated/ProxyTakeoverStatus";

// 熔断器相关类型
// Generated from Rust (REF-04): see src/types/generated/
import type { CircuitState } from "./generated/CircuitState";
import type { FailoverQueueItem } from "@/types/generated/FailoverQueueItem";
import type { ProviderHealth } from "@/types/generated/ProviderHealth";
import type { CircuitBreakerConfig } from "@/types/generated/CircuitBreakerConfig";
export type { ProviderHealth, CircuitBreakerConfig };
export type { FailoverQueueItem };
export type { CircuitState };

export type { CircuitBreakerStats } from "./generated/CircuitBreakerStats";

// 供应商健康状态枚举
export enum ProviderHealthStatus {
  Healthy = "healthy",
  Degraded = "degraded",
  Failed = "failed",
  Unknown = "unknown",
}

// 扩展 ProviderHealth 以包含前端计算的状态
export interface ProviderHealthWithStatus extends ProviderHealth {
  status: ProviderHealthStatus;
  circuitState?: CircuitState;
}

export interface ProxyUsageRecord {
  provider_id: string;
  app_type: string;
  endpoint: string;
  request_tokens: number | null;
  response_tokens: number | null;
  status_code: number;
  latency_ms: number;
  error: string | null;
  timestamp: string;
}

// 故障转移队列条目
// 全局代理配置（统一字段，三行镜像）
export type { GlobalProxyConfig } from "./generated/GlobalProxyConfig";

export type { AppProxyConfig } from "./generated/AppProxyConfig";
