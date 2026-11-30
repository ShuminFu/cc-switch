import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CircuitBreakerStats } from "@/types/proxy";
import { useZhLocale } from "../utils/zhLocale";

const statsMock = vi.hoisted(() => ({
  useCircuitBreakerStats: vi.fn(),
}));

vi.mock("@/lib/query/failover", () => ({
  useCircuitBreakerStats: (...args: unknown[]) =>
    statsMock.useCircuitBreakerStats(...args),
}));

import {
  CircuitBreakerStatus,
  remainingRetrySeconds,
} from "@/components/proxy/CircuitBreakerStatus";

const base: CircuitBreakerStats = {
  state: "closed",
  consecutiveFailures: 0,
  consecutiveSuccesses: 3,
  totalRequests: 10,
  failedRequests: 1,
  windowErrorRate: 0.1,
};

describe("CircuitBreakerStatus (CCS-307)", () => {
  useZhLocale(["proxy.circuitState.retryIn"]);

  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date("2026-01-01T00:00:00Z"));
    statsMock.useCircuitBreakerStats.mockReset();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("only polls while the proxy is running", () => {
    statsMock.useCircuitBreakerStats.mockReturnValue({
      data: undefined,
      dataUpdatedAt: 0,
    });
    const { container } = render(
      <CircuitBreakerStatus
        providerId="p"
        appType="claude"
        proxyRunning={false}
      />,
    );
    expect(statsMock.useCircuitBreakerStats).toHaveBeenCalledWith(
      "p",
      "claude",
      { enabled: false },
    );
    expect(container).toBeEmptyDOMElement();
  });

  it("shows the closed badge and error rate", () => {
    statsMock.useCircuitBreakerStats.mockReturnValue({
      data: base,
      dataUpdatedAt: Date.now(),
    });
    render(
      <CircuitBreakerStatus providerId="p" appType="claude" proxyRunning />,
    );
    expect(statsMock.useCircuitBreakerStats).toHaveBeenCalledWith(
      "p",
      "claude",
      { enabled: true },
    );
    expect(screen.getByText("proxy.circuitState.closed")).toBeInTheDocument();
    expect(
      screen.getByText("proxy.circuitState.errorRate"),
    ).toBeInTheDocument();
    expect(screen.queryByText(/秒后重试/)).toBeNull();
  });

  it("counts down while open", () => {
    statsMock.useCircuitBreakerStats.mockReturnValue({
      data: { ...base, state: "open", nextRetryInSecs: 30 },
      dataUpdatedAt: Date.now(),
    });
    render(
      <CircuitBreakerStatus providerId="p" appType="claude" proxyRunning />,
    );
    expect(screen.getByText("proxy.circuitState.open")).toBeInTheDocument();
    expect(screen.getByText("30 秒后重试")).toBeInTheDocument();
    act(() => {
      vi.advanceTimersByTime(5000);
    });
    expect(screen.getByText("25 秒后重试")).toBeInTheDocument();
  });

  it("shows why an open breaker opened (CCS-501)", () => {
    statsMock.useCircuitBreakerStats.mockReturnValue({
      data: { ...base, state: "open", openReason: "auth" },
      dataUpdatedAt: Date.now(),
    });
    render(
      <CircuitBreakerStatus providerId="p" appType="claude" proxyRunning />,
    );
    const reason = screen.getByTestId("circuit-breaker-reason-p");
    expect(reason).toHaveTextContent("proxy.circuitState.reason.auth");
    expect(reason).toHaveAttribute(
      "title",
      "proxy.circuitState.reasonAuthHint",
    );
  });

  it("hides the reason once the breaker is no longer open", () => {
    statsMock.useCircuitBreakerStats.mockReturnValue({
      data: { ...base, state: "half_open", openReason: "server" },
      dataUpdatedAt: Date.now(),
    });
    render(
      <CircuitBreakerStatus providerId="p" appType="claude" proxyRunning />,
    );
    expect(screen.queryByTestId("circuit-breaker-reason-p")).toBeNull();
  });

  it("computes the remaining seconds from the last poll", () => {
    expect(remainingRetrySeconds(30, 1_000, 6_000)).toBe(25);
    expect(remainingRetrySeconds(30, 1_000, 60_000)).toBe(0);
    expect(remainingRetrySeconds(undefined, 0, 0)).toBeNull();
  });
});
