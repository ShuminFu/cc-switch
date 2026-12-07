import { QueryObserver, type QueryKey } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { invalidateUsageDashboard, usageKeys } from "@/lib/query/usage";
import { invalidateAfterProfileApplied } from "@/lib/query/profiles";
import { createTestQueryClient } from "../utils/testQueryClient";

const trendsKey = usageKeys.trends("today", undefined, undefined, {
  appType: "claude",
});
const logsKey = usageKeys.logs({ preset: "today" }, 0, 20);
const pricingKey = usageKeys.pricing();
const scriptKey = usageKeys.script("p1", "claude");

describe("usageKeys.script", () => {
  it("lives in its own namespace so provider ids cannot collide with dashboard segments", () => {
    expect(scriptKey).toEqual(["usage", "script", "p1", "claude"]);
    expect(usageKeys.script("trends", "claude")[1]).toBe("script");
  });
});

describe("invalidateUsageDashboard", () => {
  it("invalidates dashboard queries but keeps provider usage-script results valid", async () => {
    const queryClient = createTestQueryClient();
    const keys: QueryKey[] = [trendsKey, logsKey, pricingKey, scriptKey];
    keys.forEach((key) => queryClient.setQueryData(key, { seeded: true }));
    queryClient.setQueryData(["providers", "claude"], { seeded: true });

    await invalidateUsageDashboard(queryClient);

    const isInvalidated = (key: QueryKey) =>
      queryClient.getQueryState(key)?.isInvalidated;
    expect(isInvalidated(trendsKey)).toBe(true);
    expect(isInvalidated(logsKey)).toBe(true);
    expect(isInvalidated(pricingKey)).toBe(true);
    expect(isInvalidated(scriptKey)).toBe(false);
    expect(isInvalidated(["providers", "claude"])).toBe(false);
  });

  it("does not cancel an in-flight dashboard fetch", async () => {
    const queryClient = createTestQueryClient();
    queryClient.setQueryData(trendsKey, ["cached"]);

    const signals: AbortSignal[] = [];
    const resolvers: Array<(value: string[]) => void> = [];
    const queryFn = vi.fn(
      ({ signal }: { signal: AbortSignal }) =>
        new Promise<string[]>((resolve) => {
          signals.push(signal);
          resolvers.push(resolve);
        }),
    );
    const observer = new QueryObserver(queryClient, {
      queryKey: trendsKey,
      queryFn,
    });
    const unsubscribe = observer.subscribe(() => {});
    await vi.waitFor(() => expect(queryFn).toHaveBeenCalledTimes(1));

    const pending = invalidateUsageDashboard(queryClient);

    expect(queryFn).toHaveBeenCalledTimes(1);
    expect(signals[0].aborted).toBe(false);

    resolvers[0](["fresh"]);
    await pending;
    expect(queryClient.getQueryData(trendsKey)).toEqual(["fresh"]);
    unsubscribe();
  });
});

describe("invalidateAfterProfileApplied", () => {
  it("refreshes local skill state without refetching remote skill sources", async () => {
    const queryClient = createTestQueryClient();
    const keys: QueryKey[] = [
      ["profiles"],
      ["mcp", "all"],
      ["skills", "installed"],
      ["skills", "unmanaged"],
      ["skills", "discoverable"],
      ["skills", "skillssh", "query", 20, 0],
      ["providers", "claude-desktop"],
      ["proxyStatus"],
      ["proxyTakeoverStatus"],
    ];
    keys.forEach((key) => queryClient.setQueryData(key, { seeded: true }));

    await invalidateAfterProfileApplied(queryClient);

    const isInvalidated = (key: QueryKey) =>
      queryClient.getQueryState(key)?.isInvalidated;
    expect(isInvalidated(["skills", "discoverable"])).toBe(false);
    expect(isInvalidated(["skills", "skillssh", "query", 20, 0])).toBe(false);
    for (const key of [
      ["profiles"],
      ["mcp", "all"],
      ["skills", "installed"],
      ["skills", "unmanaged"],
      ["providers", "claude-desktop"],
      ["proxyStatus"],
      ["proxyTakeoverStatus"],
    ]) {
      expect(isInvalidated(key)).toBe(true);
    }
  });
});
