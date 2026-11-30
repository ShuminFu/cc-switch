export interface ProxyConfig {
  listen_address: string;
  listen_port: number;
  max_retries: number;
  request_timeout: number;
  enable_logging: boolean;
  live_takeover_active?: boolean;
  // 超时配置
  streaming_first_byte_timeout: number;
  streaming_idle_timeout: number;
  non_streaming_timeout: number;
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
  /** Error rate over the recent window (0.0 – 1.0). */
  windowErrorRate?: number;
  /** While open: seconds until the next half-open probe. */
  nextRetryInSecs?: number;
  /** While open: why the breaker opened (CCS-501). */
  openReason?: CircuitOpenReason;
}

export type CircuitOpenReason =
  | "auth"
  | "rate_limited"
  | "server"
  | "network"
  | "timeout";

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

// ─── Proxy metrics & request inspector (CCS-308 / CCS-309) ───────────

/** `[upper bound in ms, or null for the overflow bucket, count]`. */
export type TtfbBucket = [number | null, number];

export interface ProxyMetricsSnapshot {
  requests: number;
  attempts: number;
  failovers: number;
  breakerOpened: number;
  streamFailures: number;
  upstreamErrors: number;
  ttfbHistogram: TtfbBucket[];
}

export interface InspectorSummary {
  traceId: string;
  /** Unix time in milliseconds. */
  startedAt: number;
  method?: string | null;
  path?: string | null;
  upstreamUrl?: string | null;
  status?: number | null;
}

export interface CapturedMessage {
  method?: string;
  url?: string;
  status?: number;
  headers: [string, string][];
  body: string;
  truncated: boolean;
}

export interface InspectorEntry {
  traceId: string;
  startedAt: number;
  clientRequest?: CapturedMessage | null;
  upstreamRequest?: CapturedMessage | null;
  upstreamStream?: CapturedMessage | null;
  clientResponse?: CapturedMessage | null;
  /** Why the request was routed where it went. */
  routing?: string | null;
}

// ─── Inbound API keys (CCS-711) ─────────────────────────────────────

export interface InboundKey {
  id: string;
  name: string;
  /** First characters of the secret, for recognising it. */
  keyPrefix: string;
  enabled: boolean;
  dailyBudgetUsd?: number | null;
  monthlyBudgetUsd?: number | null;
  /** Model patterns (`*` wildcards); empty = any model. */
  allowedModels: string[];
  /** Unix seconds. */
  createdAt: number;
}

export interface InboundKeyUsage {
  requestsToday: number;
  costTodayUsd: number;
  requestsMonth: number;
  costMonthUsd: number;
  /** Unix seconds of the last attributed request. */
  lastUsedAt?: number | null;
}

export interface InboundKeyView {
  key: InboundKey;
  usage: InboundKeyUsage;
}

export interface InboundKeyInput {
  name: string;
  dailyBudgetUsd?: number | null;
  monthlyBudgetUsd?: number | null;
  allowedModels: string[];
  enabled?: boolean;
}

export interface CreatedInboundKey {
  key: InboundKey;
  /** Shown once; only a hash is stored. */
  secret: string;
}
