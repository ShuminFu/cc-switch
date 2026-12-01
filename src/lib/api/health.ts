/**
 * Provider health dashboard (CCS-728): one call returns every provider of
 * every app with breaker state, open reason, 24 h request statistics and
 * its routing state (rate-limit cooldown, quota demotion, budget spend).
 * Mirrors `get_provider_health_dashboard` in src-tauri/src/commands/proxy.rs
 * and src-tauri/src/services/provider_health.rs.
 */
import { typedInvoke } from "./commands";
import type { ProviderHealthDashboard } from "@/types/generated/ipc";
export type {
  DashboardBreakerState,
  LatencySummary,
  ProviderHealthDashboard,
  ProviderHealthRow,
  RowBudget,
  SparkBucket,
} from "@/types/generated/ipc";

export const healthApi = {
  getDashboard(): Promise<ProviderHealthDashboard> {
    return typedInvoke("get_provider_health_dashboard");
  },
};
