import { typedInvoke } from "./commands";
import type { AppId } from "./types";
import type {
  AppPolicy,
  BudgetStatus,
  CooldownView,
  LimitUsage,
  RoutingJournalEntry,
  RateLimitSnapshot,
  RoutingPolicy,
  RoutingPreview,
  RoutingPreviewRequest,
  ShadowCandidateReport,
} from "@/types/routing";

/** Routing policy IPC (mirrors src-tauri/src/commands/routing.rs). */
export const routingApi = {
  /** Active cooldowns of an app's providers (empty while the proxy is off). */
  async getCooldowns(appType: AppId): Promise<CooldownView[]> {
    return typedInvoke("get_provider_cooldowns", { appType });
  },

  /** Upstream rate-limit headers last seen per provider (CCS-714). */
  async getRateLimitHeaders(appType: AppId): Promise<RateLimitSnapshot[]> {
    return typedInvoke("get_rate_limit_headers", { appType });
  },

  /** Live concurrency / RPM / TPM usage of limited providers (CCS-705). */
  async getLimitUsage(appType: AppId): Promise<LimitUsage[]> {
    return typedInvoke("get_provider_limit_usage", { appType });
  },

  /** Shadow-routing comparison per candidate (CCS-712), from the stored
   * samples (CCS-1310). */
  async getShadowReport(appType: AppId): Promise<ShadowCandidateReport[]> {
    return typedInvoke("get_shadow_report", { appType });
  },

  async clearShadowReport(appType: AppId): Promise<void> {
    await typedInvoke("clear_shadow_report", { appType });
  },

  /** Saves the stored shadow samples as CSV (CCS-1310); the path, or null
   * when the save dialog was cancelled. */
  async exportShadowSamples(appType: AppId): Promise<string | null> {
    return typedInvoke("export_shadow_samples", { appType });
  },

  async clearCooldown(appType: AppId, providerId: string): Promise<void> {
    await typedInvoke("clear_provider_cooldown", { appType, providerId });
  },

  /** The stored routing policy (budgets, strategies, rules, retry). */
  async getPolicy(): Promise<RoutingPolicy> {
    return typedInvoke("get_routing_policy");
  },

  async setPolicy(policy: RoutingPolicy): Promise<void> {
    await typedInvoke("set_routing_policy", { policy });
  },

  /** Replaces one app's policy, keeping the rest as stored (CCS-1026). */
  async setAppPolicy(appType: AppId, policy: AppPolicy): Promise<void> {
    await typedInvoke("set_app_routing_policy", { appType, policy });
  },

  /** Spend against every configured budget of an app (CCS-701). */
  async getBudgetStatus(appType: AppId): Promise<BudgetStatus> {
    return typedInvoke("get_budget_status", { appType });
  },

  /** Runs the router on a sample request (CCS-702 "test a request"). */
  async preview(
    appType: AppId,
    request: RoutingPreviewRequest,
  ): Promise<RoutingPreview> {
    return typedInvoke("preview_routing", { appType, request });
  },

  /** Recent routing decisions, newest first. */
  async getJournal(
    appType?: AppId,
    limit = 20,
  ): Promise<RoutingJournalEntry[]> {
    return typedInvoke("get_routing_journal", {
      appType: appType ?? null,
      traceId: null,
      limit,
    });
  },
};
