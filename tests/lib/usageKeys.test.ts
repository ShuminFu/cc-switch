import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it } from "vitest";
import {
  invalidateUsageStats,
  isUsageStatsQueryKey,
  usageKeys,
} from "@/lib/query/usage";

describe("usageKeys", () => {
  it("usage script and limits keys are outside usageKeys.all", async () => {
    const scriptKey = usageKeys.script("p1", "claude");
    const limitsKey = usageKeys.limits("p1", "claude");
    expect(scriptKey[0]).not.toBe(usageKeys.all[0]);
    expect(limitsKey[0]).not.toBe(usageKeys.all[0]);
    expect(scriptKey[0]).not.toBe(limitsKey[0]);

    const queryClient = new QueryClient();
    const summaryKey = usageKeys.summary("today", undefined, undefined);
    for (const key of [scriptKey, limitsKey, summaryKey]) {
      queryClient.setQueryData(key, { seeded: true });
    }

    await queryClient.invalidateQueries({ queryKey: usageKeys.all });

    expect(queryClient.getQueryState(scriptKey)?.isInvalidated).toBe(false);
    expect(queryClient.getQueryState(limitsKey)?.isInvalidated).toBe(false);
    expect(queryClient.getQueryState(summaryKey)?.isInvalidated).toBe(true);
  });

  it("classifies stats keys with an exclusion list", () => {
    expect(isUsageStatsQueryKey(usageKeys.summary("today", 0, 0))).toBe(true);
    expect(isUsageStatsQueryKey(usageKeys.trends("today", 0, 0))).toBe(true);
    expect(
      isUsageStatsQueryKey(usageKeys.logs({ preset: "today" }, 0, 20)),
    ).toBe(true);
    // A future stats family is refreshed by default.
    expect(isUsageStatsQueryKey([...usageKeys.all, "future-family"])).toBe(
      true,
    );

    expect(isUsageStatsQueryKey(usageKeys.pricing())).toBe(false);
    expect(isUsageStatsQueryKey(usageKeys.detail("r1"))).toBe(false);
    expect(isUsageStatsQueryKey(usageKeys.script("p1", "claude"))).toBe(false);
    expect(isUsageStatsQueryKey(usageKeys.limits("p1", "claude"))).toBe(false);
    expect(isUsageStatsQueryKey(["providers", "claude"])).toBe(false);
  });

  it("invalidateUsageStats leaves pricing, detail and scripts untouched", async () => {
    const queryClient = new QueryClient();
    const statsKey = usageKeys.modelStats("today", 0, 0);
    const untouched = [
      usageKeys.pricing(),
      usageKeys.detail("r1"),
      usageKeys.script("p1", "claude"),
    ];
    for (const key of [statsKey, ...untouched]) {
      queryClient.setQueryData(key, { seeded: true });
    }

    await invalidateUsageStats(queryClient);

    expect(queryClient.getQueryState(statsKey)?.isInvalidated).toBe(true);
    for (const key of untouched) {
      expect(queryClient.getQueryState(key)?.isInvalidated).toBe(false);
    }
  });
});
