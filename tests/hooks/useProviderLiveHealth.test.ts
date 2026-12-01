import { describe, expect, it } from "vitest";
import {
  computeLiveHealth,
  sortByHealth,
  type LiveHealth,
} from "@/hooks/useProviderLiveHealth";
import type { ReachabilityResult } from "@/lib/api/connectivity-check";
import type { BreakerDashboardEntry } from "@/lib/api/proxyFeatures";

const reach = (
  status: ReachabilityResult["status"],
  responseTimeMs = 100,
): ReachabilityResult =>
  ({
    status,
    success: status !== "failed",
    message: "",
    responseTimeMs,
    testedAt: 1_700_000_000,
    retryCount: 0,
  }) as ReachabilityResult;

const breaker = (
  state: "closed" | "open" | "half_open",
  extra: Partial<BreakerDashboardEntry> = {},
): BreakerDashboardEntry => ({
  providerId: "p",
  providerName: "P",
  inFailoverQueue: true,
  breaker: {
    state,
    consecutiveFailures: 0,
    consecutiveSuccesses: 0,
    windowTotal: 0,
    windowFailed: 0,
    windowErrorRate: 0,
    halfOpenInFlight: 0,
    halfOpenMax: 1,
    failureThreshold: 4,
    successThreshold: 2,
    errorRateThreshold: 0.6,
    minRequests: 10,
  },
  ...extra,
});

describe("computeLiveHealth (UX-F3)", () => {
  it("is unknown without any signal", () => {
    expect(computeLiveHealth(null, undefined)).toEqual({
      level: "unknown",
      reason: "untested",
    });
  });

  it("maps reachability results", () => {
    expect(computeLiveHealth(reach("operational"), undefined).level).toBe("ok");
    expect(computeLiveHealth(reach("degraded"), undefined).level).toBe("slow");
    expect(computeLiveHealth(reach("failed"), undefined).level).toBe("down");
  });

  it("lets live breaker state override a passing check", () => {
    expect(
      computeLiveHealth(reach("operational"), breaker("open")),
    ).toMatchObject({ level: "down", reason: "circuitOpen" });
    expect(
      computeLiveHealth(reach("operational"), breaker("half_open")).reason,
    ).toBe("halfOpen");
    expect(
      computeLiveHealth(null, breaker("closed", { cooldownSecs: 30 })).reason,
    ).toBe("rateLimited");
  });

  it("prefers traffic latency and marks its source", () => {
    const h = computeLiveHealth(
      reach("operational", 900),
      breaker("closed", { latencyMs: 120 }),
    );
    expect(h).toMatchObject({ level: "ok", latencyMs: 120 });
    expect(h.latencyFromTraffic).toBe(true);
    expect(
      computeLiveHealth(reach("operational", 900), undefined)
        .latencyFromTraffic,
    ).toBeUndefined();
  });
});

describe("sortByHealth (UX-F3)", () => {
  it("orders healthy < slow < unknown < down, then by latency, stably", () => {
    const health: Record<string, LiveHealth> = {
      a: { level: "down", reason: "unreachable" },
      b: { level: "ok", reason: "operational", latencyMs: 300 },
      c: { level: "unknown", reason: "untested" },
      d: { level: "ok", reason: "operational", latencyMs: 100 },
      e: { level: "slow", reason: "degraded" },
      f: { level: "unknown", reason: "untested" },
    };
    const items = ["a", "b", "c", "d", "e", "f"].map((id) => ({ id }));
    expect(sortByHealth(items, (id) => health[id]).map((x) => x.id)).toEqual([
      "d",
      "b",
      "e",
      "c",
      "f",
      "a",
    ]);
  });
});
