import { describe, expect, it } from "vitest";
import { queryKeys } from "@/lib/query/keys";
import { usageKeys } from "@/lib/query/usage";
import { subscriptionKeys } from "@/lib/query/subscription";

// REF-18: the factory must produce exactly the arrays the literals used to
// spell, otherwise invalidation between producers and consumers breaks.
describe("query key factory", () => {
  it("matches the legacy literal keys", () => {
    expect(queryKeys.failover.providerHealth("p", "claude")).toEqual([
      "providerHealth",
      "p",
      "claude",
    ]);
    expect(queryKeys.failover.queue("codex")).toEqual([
      "failoverQueue",
      "codex",
    ]);
    expect(queryKeys.failover.autoEnabled("codex")).toEqual([
      "autoFailoverEnabled",
      "codex",
    ]);
    expect(queryKeys.quota.copilot(undefined)).toEqual([
      "copilot",
      "quota",
      "default",
    ]);
    expect(queryKeys.quota.codexOauth("acc")).toEqual([
      "codex_oauth",
      "quota",
      "acc",
    ]);
    expect(queryKeys.sessionMessages("p", "/x")).toEqual([
      "sessionMessages",
      "p",
      "/x",
    ]);
    expect(queryKeys.skillsSh("q", 10, 0)).toEqual([
      "skills",
      "skillssh",
      "q",
      10,
      0,
    ]);
    expect(subscriptionKeys.quota("claude")).toEqual([
      "subscription",
      "quota",
      "claude",
    ]);
    expect(usageKeys.script("p", "claude")).toEqual(["usage", "p", "claude"]);
    expect(usageKeys.dataSources).toEqual(["usage", "data-sources"]);
  });

  it("parent keys prefix their children (partial-match invalidation)", () => {
    const child = queryKeys.failover.circuitBreakerStats("p", "claude");
    expect(child.slice(0, 1)).toEqual([
      ...queryKeys.failover.circuitBreakerStatsAll,
    ]);
    expect(queryKeys.skillsSh("q", 1, 0).slice(0, 1)).toEqual([
      ...queryKeys.skills.all,
    ]);
  });
});
