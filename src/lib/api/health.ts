/**
 * Provider health dashboard (CCS-728): one call returns every provider of
 * every app with breaker state, open reason, 24 h request statistics and
 * its routing state (rate-limit cooldown, quota demotion, budget spend).
 * Mirrors `get_provider_health_dashboard` in src-tauri/src/commands/proxy.rs
 * and src-tauri/src/services/provider_health.rs.
 */
import { typedInvoke } from "./commands";
import type * as G from "@/types/generated/ipc";
import type { Refine } from "@/types/refine";
import type { AppId } from "./types";
export type {
  DashboardBreakerState,
  LatencySummary,
  RowBudget,
  SparkBucket,
} from "@/types/generated/ipc";

/** One provider of one app; the backend builds rows per app (CCS-1207). */
export type ProviderHealthRow = Refine<G.ProviderHealthRow, { appType: AppId }>;

export type ProviderHealthDashboard = Refine<
  G.ProviderHealthDashboard,
  { rows: ProviderHealthRow[] }
>;

export const healthApi = {
  getDashboard(): Promise<ProviderHealthDashboard> {
    return typedInvoke("get_provider_health_dashboard");
  },
};
