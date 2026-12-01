/**
 * Routing policy, budgets, cooldowns, shadow traffic and the journal.
 *
 * Part of the typed command map (src/lib/api/commands/index.ts); keep the
 * entries in alphabetical order.
 */
import type { AppId } from "../types";
import type {
  AppPolicy,
  BudgetStatus,
  CooldownView,
  LimitUsage,
  RateLimitSnapshot,
  RoutingJournalEntry,
  RoutingPolicy,
  RoutingPreview,
  RoutingPreviewRequest,
  ShadowCandidateReport,
} from "@/types/routing";

export interface RoutingCommands {
  clear_provider_cooldown: {
    args: { appType: AppId; providerId: string };
    result: void;
  };
  clear_shadow_report: {
    args: { appType: AppId };
    result: void;
  };
  export_shadow_samples: {
    args: { appType: AppId };
    result: string | null;
  };
  get_budget_status: {
    args: { appType: AppId };
    result: BudgetStatus;
  };
  get_provider_cooldowns: {
    args: { appType: AppId };
    result: CooldownView[];
  };
  get_provider_limit_usage: {
    args: { appType: AppId };
    result: LimitUsage[];
  };
  get_rate_limit_headers: {
    args: { appType: AppId };
    result: RateLimitSnapshot[];
  };
  get_routing_journal: {
    args: {
      appType: AppId | null;
      traceId: string | null;
      limit: number | null;
    };
    result: RoutingJournalEntry[];
  };
  get_routing_policy: {
    args: void;
    result: RoutingPolicy;
  };
  get_shadow_report: {
    args: { appType: AppId };
    result: ShadowCandidateReport[];
  };
  preview_routing: {
    args: { appType: AppId; request: RoutingPreviewRequest };
    result: RoutingPreview;
  };
  set_app_routing_policy: {
    args: { appType: AppId; policy: AppPolicy };
    result: void;
  };
  set_routing_policy: {
    args: { policy: RoutingPolicy };
    result: void;
  };
}
