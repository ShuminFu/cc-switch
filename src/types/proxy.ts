/**
 * Proxy IPC types. The shapes are generated from the Rust serde types
 * (CCS-616, `src/types/generated/ipc.ts`); only frontend-only types are
 * written here.
 */
import type { AppId } from "@/lib/api/types";
import type {
  ProviderHealth,
  CircuitState,
  ProxyTakeoverStatus as GeneratedProxyTakeoverStatus,
} from "./generated/ipc";

export type {
  ActiveTarget,
  AppProxyConfig,
  CapturedMessage,
  CircuitBreakerConfig,
  CircuitBreakerStats,
  CircuitOpenReason,
  CircuitState,
  CreatedInboundKey,
  FailoverQueueItem,
  GlobalProxyConfig,
  InboundKey,
  InboundKeyInput,
  InboundKeyUsage,
  InboundKeyView,
  InspectorEntry,
  InspectorSummary,
  ProviderHealth,
  ProxyConfig,
  ProxyMetricsSnapshot,
  ProxyServerInfo,
  ProxyStatus,
} from "./generated/ipc";

/**
 * Per-app takeover flags. The backend reports the apps it can take over;
 * the others (`hermes`, `claude-desktop`) are absent, so indexing by any
 * `AppId` yields `boolean | undefined`.
 */
export type ProxyTakeoverStatus = GeneratedProxyTakeoverStatus &
  Partial<Record<AppId, boolean>>;

/** `[upper bound in ms, or null for the overflow bucket, count]`. */
export type TtfbBucket = [number | null, number];

/** Provider health as shown in the UI. */
export enum ProviderHealthStatus {
  Healthy = "healthy",
  Degraded = "degraded",
  Failed = "failed",
  Unknown = "unknown",
}

/** `ProviderHealth` plus the status the frontend derives from it. */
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
