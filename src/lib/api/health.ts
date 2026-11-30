/**
 * Provider health dashboard (CCS-728): one call returns every provider of
 * every app with breaker state, open reason and 24 h request statistics.
 * Mirrors `get_provider_health_dashboard` in src-tauri/src/commands/proxy.rs.
 */
import { typedInvoke } from "./commands";
import type { CircuitOpenReason } from "@/types/proxy";

export type DashboardBreakerState = "closed" | "half_open" | "open" | "unknown";

export interface SparkBucket {
  requests: number;
  errors: number;
  p50LatencyMs: number | null;
}

export interface LatencySummary {
  requests: number;
  errors: number;
  errorRate: number | null;
  p50LatencyMs: number | null;
  p95LatencyMs: number | null;
  ttftP50Ms: number | null;
  ttftP95Ms: number | null;
  /** 24 hourly buckets, oldest first. */
  sparkline: SparkBucket[];
}

export interface ProviderHealthRow {
  appType: string;
  providerId: string;
  providerName: string;
  isCurrent: boolean;
  baseUrl: string | null;
  state: DashboardBreakerState;
  openReason: CircuitOpenReason | null;
  nextRetryInSecs: number | null;
  isHealthy: boolean;
  consecutiveFailures: number;
  lastError: string | null;
  lastFailureAt: string | null;
  stats: LatencySummary;
}

export interface ProviderHealthDashboard {
  proxyRunning: boolean;
  generatedAt: number;
  windowSecs: number;
  rows: ProviderHealthRow[];
}

export const healthApi = {
  getDashboard(): Promise<ProviderHealthDashboard> {
    return typedInvoke("get_provider_health_dashboard");
  },
};
