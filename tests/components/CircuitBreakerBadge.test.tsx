import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CircuitBreakerBadge } from "@/components/proxy/CircuitBreakerBadge";
import type { CircuitBreakerStats } from "@/types/generated/CircuitBreakerStats";

const stats = vi.hoisted(() => ({
  current: null as CircuitBreakerStats | null,
}));

vi.mock("@/lib/query/failover", () => ({
  useCircuitBreakerStats: () => ({ data: stats.current }),
  useResetCircuitBreaker: () => ({ isPending: false, mutate: vi.fn() }),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts?.time ? `${key}|${String(opts.time)}` : key,
  }),
}));

const base: CircuitBreakerStats = {
  state: "closed",
  consecutiveFailures: 0,
  consecutiveSuccesses: 0,
  totalRequests: 0,
  failedRequests: 0,
  errorRate: 0,
  openedSecondsAgo: null,
  secondsUntilProbe: null,
  rateLimitedUntil: null,
};

describe("CircuitBreakerBadge", () => {
  beforeEach(() => {
    stats.current = null;
  });

  it("shows the rate-limit reset time while a provider is parked (PX-01)", () => {
    const until = Date.now() + 30_000;
    stats.current = { ...base, rateLimitedUntil: until };
    render(<CircuitBreakerBadge providerId="p1" appType="claude" />);

    const expected = new Date(until).toLocaleTimeString([], {
      hour: "2-digit",
      minute: "2-digit",
    });
    expect(screen.getByTestId("rate-limited-until")).toHaveTextContent(
      `proxy.circuitBreaker.rateLimitedUntil|${expected}`,
    );
    // A parked provider can be released manually.
    expect(
      screen.getByRole("button", { name: "proxy.circuitBreaker.reset" }),
    ).toBeInTheDocument();
  });

  it("hides an expired rate limit", () => {
    stats.current = { ...base, rateLimitedUntil: Date.now() - 1000 };
    render(<CircuitBreakerBadge providerId="p1" appType="claude" />);
    expect(screen.queryByTestId("rate-limited-until")).toBeNull();
    expect(
      screen.queryByRole("button", { name: "proxy.circuitBreaker.reset" }),
    ).toBeNull();
  });
});
