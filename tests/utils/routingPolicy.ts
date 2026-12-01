import type { AppPolicy } from "@/types/routing";

/**
 * An app policy as the backend serializes it (every field present, Rust
 * defaults), with `overrides` applied.
 */
export function makeAppPolicy(overrides: Partial<AppPolicy> = {}): AppPolicy {
  return {
    budget: {},
    budgetAction: "warn",
    providerBudgets: {},
    strategy: "priority",
    weights: {},
    rules: [],
    aliases: [],
    retry: {
      sameProviderRetries: 0,
      backoffBaseMs: 250,
      backoffMaxMs: 4000,
      jitter: true,
      retryOn: ["connect_error", 502, 503, 529],
      neverRetry: [],
    },
    ...overrides,
  };
}
