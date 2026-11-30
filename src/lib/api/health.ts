/**
 * Provider health dashboard (CCS-728): one call returns every provider of
 * every app with breaker state, open reason, 24 h request statistics and
 * its routing state (rate-limit cooldown, quota demotion, budget spend).
 * Mirrors `get_provider_health_dashboard` in src-tauri/src/commands/proxy.rs
 * and src-tauri/src/services/provider_health.rs.
 */
import { typedInvoke } from "./commands";
import type { CircuitOpenReason } from "@/types/proxy";
import type { BudgetAction, BudgetUsage, CooldownView } from "@/types/routing";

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
  /** Rate-limit cooldown: skipped until it ends (CCS-704). */
  cooldown: CooldownView | null;
  /** Exhausted quota: tried last until the reset (CCS-714). */
  quotaDemotion: CooldownView | null;
  /** The provider's own budget, when it has a limit (CCS-701). */
  budget: RowBudget | null;
}

export interface RowBudget {
  action: BudgetAction;
  usage: BudgetUsage[];
}

export interface ProviderHealthDashboard {
  proxyRunning: boolean;
  generatedAt: number;
  windowSecs: number;
  rows: ProviderHealthRow[];
  /** App and global budgets with a limit (apply to every provider). */
  sharedBudgets: BudgetUsage[];
}

export const healthApi = {
  getDashboard(): Promise<ProviderHealthDashboard> {
    return typedInvoke("get_provider_health_dashboard");
  },
};
