import { describe, expect, it } from "vitest";
import {
  DEFAULT_RETRY_POLICY,
  parseStatuses,
} from "@/components/proxy/routing/RetryPolicyPanel";

describe("RetryPolicyPanel helpers (CCS-706)", () => {
  it("parses status lists and drops invalid entries", () => {
    expect(parseStatuses("502, 503 529")).toEqual([502, 503, 529]);
    expect(parseStatuses("abc, 42, 401")).toEqual([401]);
    expect(parseStatuses("")).toEqual([]);
  });

  it("defaults keep the previous behaviour (no same-provider retries)", () => {
    expect(DEFAULT_RETRY_POLICY.sameProviderRetries).toBe(0);
    expect(DEFAULT_RETRY_POLICY.retryOn).toContain("connect_error");
  });
});
