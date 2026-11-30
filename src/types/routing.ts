/**
 * Routing policy types (CCS-701…706, CCS-714): mirrors
 * src-tauri/src/proxy/routing/*.rs (camelCase serde).
 */

export type CooldownKind = "rate_limited" | "quota_exhausted";

/** A provider's active cooldown (CCS-704) or exhausted quota (CCS-714). */
export interface CooldownView {
  providerId: string;
  kind: CooldownKind;
  remainingSecs: number;
  untilEpochMs: number;
  /** What set it, e.g. `retry-after: 30`. */
  source: string;
}

/** Rate-limit headers last seen on a provider's response (CCS-714). */
export interface RateLimitSnapshot {
  providerId: string;
  observedAt: number;
  headers: [string, string][];
}

export type NoteAction = "skipped" | "demoted" | "noted";

export interface CandidateNote {
  providerId: string;
  providerName: string;
  action: NoteAction;
  reason: string;
}

export interface RoutingDecision {
  app: string;
  rule?: string | null;
  strategy?: string | null;
  modelRewrite?: string | null;
  order: string[];
  notes: CandidateNote[];
  attempts: string[];
}

/** One rendered routing decision ("routed to B because …"). */
export interface RoutingJournalEntry {
  traceId?: string | null;
  at: number;
  app: string;
  providerId?: string | null;
  explanation: string;
  decision: RoutingDecision;
}

// ---------------------------------------------------------------------------
// Budgets (CCS-701)
// ---------------------------------------------------------------------------

/** What the router does with a provider whose budget is used up. */
export type BudgetAction = "block" | "failover" | "warn";

export interface BudgetLimits {
  dailyUsd?: number | null;
  monthlyUsd?: number | null;
}

export interface ProviderBudget extends BudgetLimits {
  action: BudgetAction;
}

/** Load-balancing strategy (CCS-703). */
export type Strategy =
  | "priority"
  | "weighted_round_robin"
  | "least_latency"
  | "least_cost"
  | "sticky_session";

export interface AppPolicy {
  budget: BudgetLimits;
  /** `block` rejects requests once the app budget is used up; else alerts only. */
  budgetAction: BudgetAction;
  providerBudgets: Record<string, ProviderBudget>;
  strategy?: Strategy;
  /** Weights for weighted round robin, by provider id (default 1). */
  weights?: Record<string, number>;
  /** Ordered rules; the first match wins (CCS-702). */
  rules?: RoutingRule[];
  /** Client model aliases (CCS-702). */
  aliases?: ModelAlias[];
  /** Retry policy (CCS-706). */
  retry?: RetryPolicy;
  /** Concurrency and RPM / TPM limits, by provider id (CCS-705). */
  providerLimits?: Record<string, ProviderLimits>;
  /** Shares of non-streaming requests mirrored to candidates (CCS-712). */
  shadow?: TrafficShare[];
  /** Shares of live traffic routed to a candidate first (CCS-712). */
  split?: TrafficShare[];
}

// ---------------------------------------------------------------------------
// Shadow / A-B routing (CCS-712)
// ---------------------------------------------------------------------------

export interface TrafficShare {
  providerId: string;
  /** 0–100; the shares of a list add up to at most 100. */
  percent: number;
}

export interface ShadowSample {
  at: number;
  primaryProviderId: string;
  primaryLatencyMs: number;
  shadowLatencyMs: number;
  status?: number | null;
  error?: string | null;
  primaryCostUsd?: number | null;
  shadowCostUsd?: number | null;
  /** 0–1 word-overlap similarity of the two answers. */
  similarity?: number | null;
}

/** Comparison report of one shadow candidate. */
export interface ShadowCandidateReport {
  providerId: string;
  samples: number;
  errors: number;
  skipped: number;
  avgPrimaryLatencyMs?: number | null;
  avgShadowLatencyMs?: number | null;
  primaryCostUsd: number;
  shadowCostUsd: number;
  costedSamples: number;
  avgSimilarity?: number | null;
  recent: ShadowSample[];
}

// ---------------------------------------------------------------------------
// Provider limits (CCS-705)
// ---------------------------------------------------------------------------

/** What an attempt does when its provider is at a limit. */
export type LimitAction = "queue" | "failover";

export interface ProviderLimits {
  maxConcurrency?: number | null;
  /** Requests per minute. */
  rpm?: number | null;
  /** Tokens per minute (estimated, corrected from reported usage). */
  tpm?: number | null;
  whenExhausted: LimitAction;
  /** Longest wait in the queue (ms, at most 120000). */
  maxWaitMs: number;
}

/** Live usage of one provider's limits. */
export interface LimitUsage {
  providerId: string;
  inFlight: number;
  peakInFlight: number;
  requestsLastMinute: number;
  tokensLastMinute: number;
  queued: number;
  rejected: number;
  estimateRatio: number;
}

// ---------------------------------------------------------------------------
// Retry policy (CCS-706)
// ---------------------------------------------------------------------------

export type RetryKind = "connect_error" | "timeout";
/** A failure kind or an HTTP status. */
export type RetryOn = RetryKind | number;

export interface RetryPolicy {
  /** Retries on the same provider before failover (0–5). */
  sameProviderRetries: number;
  backoffBaseMs: number;
  backoffMaxMs: number;
  jitter: boolean;
  retryOn: RetryOn[];
  /** Statuses that end the request without retry or failover. */
  neverRetry: number[];
}

/** Stored routing policy (settings key `routing_policy`). */
export interface RoutingPolicy {
  globalBudget: BudgetLimits;
  globalBudgetAction: BudgetAction;
  apps: Record<string, AppPolicy>;
}

export type BudgetScope =
  | { kind: "provider"; app: string; providerId: string }
  | { kind: "app"; app: string }
  | { kind: "global" };

export type BudgetPeriod = "daily" | "monthly";

export interface BudgetUsage {
  scope: BudgetScope;
  period: BudgetPeriod;
  spentUsd: number;
  limitUsd: number;
  percent: number;
}

export interface ProviderBudgetStatus {
  providerId: string;
  providerName: string;
  limits: BudgetLimits;
  action: BudgetAction;
  fromPolicy: boolean;
  usage: BudgetUsage[];
}

export interface BudgetStatus {
  global: BudgetUsage[];
  app: BudgetUsage[];
  providers: ProviderBudgetStatus[];
}

/** Payload of the `budget-alert` event. */
export interface BudgetAlert {
  usage: BudgetUsage;
  threshold: 80 | 100;
}

// ---------------------------------------------------------------------------
// Routing rules & aliases (CCS-702)
// ---------------------------------------------------------------------------

export type UpstreamApiFormat =
  | "anthropic"
  | "openai_chat"
  | "openai_responses"
  | "gemini_native";

export interface TimeWindow {
  /** `HH:MM`, inclusive. */
  start: string;
  /** `HH:MM`, exclusive; earlier than `start` wraps past midnight. */
  end: string;
  /** ISO weekdays 1 (Monday) … 7; empty = every day. */
  days: number[];
}

export interface RuleMatch {
  /** Glob (`*-large`) or `/regex/`, case-insensitive. */
  model?: string;
  hasImages?: boolean;
  hasTools?: boolean;
  minContextTokens?: number;
  maxContextTokens?: number;
  timeWindow?: TimeWindow;
}

export interface RoutingRule {
  name: string;
  enabled: boolean;
  when: RuleMatch;
  /** Provider ids in order; empty = the usual candidates. */
  providers: string[];
  /** Outbound model (after provider model mapping). */
  model?: string;
  apiFormat?: UpstreamApiFormat;
  strategy?: Strategy;
}

export interface ModelAlias {
  alias: string;
  model: string;
}

export interface RoutingPreviewRequest {
  model: string;
  hasImages?: boolean;
  hasTools?: boolean;
  contextTokens?: number;
  sessionId?: string;
  /** Local `YYYY-MM-DDTHH:MM`; default now. */
  at?: string | null;
}

export interface PreviewCandidate {
  providerId: string;
  providerName: string;
  outboundModel: string;
}

export interface RoutingPreview {
  candidates: PreviewCandidate[];
  explanation: string;
  decision?: RoutingDecision | null;
  apiFormat?: UpstreamApiFormat | null;
  error?: string | null;
}
