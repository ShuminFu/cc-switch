/**
 * Routing policy types (CCS-701…706, CCS-714), generated from
 * src-tauri/src/proxy/routing/*.rs (CCS-616).
 */
import type { BudgetAlert as GeneratedBudgetAlert } from "./generated/ipc";
import type { Refine } from "./refine";

export type {
  CooldownKind,
  CooldownView,
  RateLimitSnapshot,
  NoteAction,
  CandidateNote,
  RoutingDecision,
  RoutingJournalEntry,
  BudgetAction,
  BudgetLimits,
  ProviderBudget,
  Strategy,
  AppPolicy,
  TrafficShare,
  ShadowSample,
  ShadowCandidateReport,
  LimitAction,
  ProviderLimits,
  LimitUsage,
  RetryKind,
  RetryOn,
  RetryPolicy,
  RoutingPolicy,
  BudgetScope,
  BudgetPeriod,
  BudgetUsage,
  ProviderBudgetStatus,
  BudgetStatus,
  UpstreamApiFormat,
  TimeWindow,
  RuleMatch,
  RoutingRule,
  ModelAlias,
  RoutingPreviewRequest,
  PreviewCandidate,
  RoutingPreview,
  BalanceAction,
  BalanceThreshold,
  RequestPriority,
} from "./generated/ipc";

/** Payload of the `budget-alert` event; `threshold` is 80 or 100. */
export type BudgetAlert = Refine<GeneratedBudgetAlert, { threshold: 80 | 100 }>;
