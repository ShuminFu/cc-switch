/**
 * Global proxy settings. Retries and timeouts are per app (`AppProxyConfig`);
 * the vestigial copies that used to live here were removed (PROXY-29).
 */
export interface ProxyConfig {
  listen_address: string;
  listen_port: number;
  enable_logging: boolean;
  live_takeover_active?: boolean;
}

export interface ProxyStatus {
  running: boolean;
  address: string;
  port: number;
  active_connections: number;
  total_requests: number;
  success_requests: number;
  failed_requests: number;
  success_rate: number;
  uptime_seconds: number;
  current_provider: string | null;
  current_provider_id: string | null;
  last_request_at: string | null;
  last_error: string | null;
  failover_count: number;
  active_targets?: ActiveTarget[];
}

export interface ActiveTarget {
  app_type: string;
  provider_name: string;
  provider_id: string;
}

export interface ProxyServerInfo {
  address: string;
  port: number;
  started_at: string;
}

export interface ProxyTakeoverStatus {
  claude: boolean;
  "claude-desktop"?: boolean;
  codex: boolean;
  gemini: boolean;
  grokbuild: boolean;
  opencode: boolean;
  openclaw: boolean;
  hermes: boolean;
}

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

export type CircuitState = "closed" | "open" | "half_open";

export interface CircuitBreakerStats {
  state: CircuitState;
  consecutiveFailures: number;
  consecutiveSuccesses: number;
  totalRequests: number;
  failedRequests: number;
}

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
export interface GlobalProxyConfig {
  proxyEnabled: boolean;
  listenAddress: string;
  listenPort: number;
  enableLogging: boolean;
  /** Read-only: the listener's access token. */
  accessToken?: string;
  /** Read-only here (set with setProxyRequireLocalToken): strict mode, CCS-048. */
  requireLocalToken?: boolean;
}

// 应用级代理配置（每个 app 独立）
export interface AppProxyConfig {
  appType: string;
  enabled: boolean;
  autoFailoverEnabled: boolean;
  maxRetries: number;
  streamingFirstByteTimeout: number;
  streamingIdleTimeout: number;
  nonStreamingTimeout: number;
  circuitFailureThreshold: number;
  circuitSuccessThreshold: number;
  circuitTimeoutSeconds: number;
  circuitErrorRateThreshold: number;
  circuitMinRequests: number;
}

// Generated from the Rust `proxy::routing` types (CCS-099): strategies and
// model rules the backend added stay in step with the frontend.
export type {
  ModelRoutingRule,
  RoutingConfig,
  RoutingStrategy,
} from "@/lib/bindings";

/** One provider attempt inside a flight-recorder request (PROXY-21). */
export interface ProxyAttemptRecord {
  providerId: string;
  providerName: string;
  result: "served" | "failover" | "aborted" | "skipped";
  status: number | null;
  error: string | null;
  durationMs: number;
}

/** A request remembered by the in-memory flight recorder (no bodies). */
export interface ProxyRequestRecord {
  id: number;
  appType: string;
  method: string;
  endpoint: string;
  /** Unix milliseconds. */
  startedAt: number;
  durationMs: number;
  success: boolean;
  attempts: ProxyAttemptRecord[];
  /** Model rule, key rotation, rectifiers and bridges applied (PRODUCT-57). */
  trace?: ProxyTraceEntry[];
}

/** One request-trace entry; `detail` never carries a key or a body. */
export interface ProxyTraceEntry {
  /** `routingRule`, `keyRotation`, `rectifier`, `mediaFallback` or `bridge`. */
  kind: string;
  detail: string;
  providerId?: string | null;
}
