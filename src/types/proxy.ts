export type { ProxyConfig } from "./generated/ProxyConfig";

export type { ProxyStatus } from "./generated/ProxyStatus";

export type { ActiveTarget } from "./generated/ActiveTarget";

export type { ProxyServerInfo } from "./generated/ProxyServerInfo";

export type { ProxyTakeoverStatus } from "./generated/ProxyTakeoverStatus";

export interface ProviderHealth {
  provider_id: string;
  app_type: string;
  is_healthy: boolean;
  consecutive_failures: number;
  last_success_at: string | null;
  last_failure_at: string | null;
  last_error: string | null;
  updated_at: string;
}

// 熔断器相关类型
export interface CircuitBreakerConfig {
  failureThreshold: number;
  successThreshold: number;
  timeoutSeconds: number;
  errorRateThreshold: number;
  minRequests: number;
}

// Generated from Rust (REF-04): see src/types/generated/
import type { CircuitState } from "./generated/CircuitState";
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
export interface FailoverQueueItem {
  providerId: string;
  providerName: string;
  providerNotes?: string;
  sortIndex?: number;
}

// 全局代理配置（统一字段，三行镜像）
export type { GlobalProxyConfig } from "./generated/GlobalProxyConfig";

export type { AppProxyConfig } from "./generated/AppProxyConfig";
