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
