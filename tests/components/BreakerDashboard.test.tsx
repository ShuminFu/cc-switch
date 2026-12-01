import { describe, expect, it, vi, beforeEach } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const getBreakerDashboard = vi.fn();
const clearRateLimitCooldown = vi.fn();
const probeProviderNow = vi.fn();
vi.mock("@/lib/api/proxyFeatures", () => ({
  proxyFeaturesApi: {
    getBreakerDashboard: (...a: unknown[]) => getBreakerDashboard(...a),
    clearRateLimitCooldown: (...a: unknown[]) => clearRateLimitCooldown(...a),
    probeProviderNow: (...a: unknown[]) => probeProviderNow(...a),
  },
}));
const resetCircuitBreaker = vi.fn();
vi.mock("@/lib/api/failover", () => ({
  failoverApi: {
    resetCircuitBreaker: (...a: unknown[]) => resetCircuitBreaker(...a),
  },
}));

import { BreakerDashboard } from "@/components/proxy/BreakerDashboard";

const snapshot = (state: string, failed: number, total: number) => ({
  state,
  consecutiveFailures: failed,
  consecutiveSuccesses: 0,
  windowTotal: total,
  windowFailed: failed,
  windowErrorRate: total ? failed / total : 0,
  halfOpenInFlight: state === "half_open" ? 1 : 0,
  halfOpenMax: 1,
  openRemainingSecs: state === "open" ? 42 : undefined,
  failureThreshold: 4,
  successThreshold: 2,
  errorRateThreshold: 0.6,
  minRequests: 10,
});

describe("BreakerDashboard (PRX-F4)", () => {
  beforeEach(() => {
    getBreakerDashboard.mockReset().mockResolvedValue({
      running: true,
      entries: [
        {
          providerId: "a",
          providerName: "Alpha",
          inFailoverQueue: true,
          breaker: snapshot("open", 7, 10),
        },
        {
          providerId: "b",
          providerName: "Beta",
          inFailoverQueue: true,
          breaker: snapshot("closed", 0, 3),
          cooldownSecs: 15,
        },
        {
          providerId: "c",
          providerName: "Gamma",
          inFailoverQueue: true,
        },
      ],
    });
    resetCircuitBreaker.mockReset().mockResolvedValue(undefined);
    clearRateLimitCooldown.mockReset().mockResolvedValue(undefined);
  });

  it("shows windowed error rate, half-open slots, cooldown and resets", async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <BreakerDashboard appType="claude" />
      </QueryClientProvider>,
    );
    const rowA = await screen.findByTestId("breaker-row-a");
    expect(rowA.textContent).toContain("70% (7/10)");
    expect(rowA.textContent).toContain("42s");
    expect(screen.getByTestId("breaker-row-b").textContent).toContain("15s");

    // Reset is offered only for tripped / cooling providers.
    const resetButtons = (id: string) =>
      screen
        .getByTestId(`breaker-row-${id}`)
        .querySelectorAll("button")[1] as HTMLButtonElement;
    expect(resetButtons("c").disabled).toBe(true);
    fireEvent.click(resetButtons("a"));
    await waitFor(() =>
      expect(resetCircuitBreaker).toHaveBeenCalledWith("a", "claude"),
    );
    expect(clearRateLimitCooldown).toHaveBeenCalledWith("claude", "a");
  });
});
