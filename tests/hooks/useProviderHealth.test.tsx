import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { type QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { failoverApi } from "@/lib/api/failover";
import {
  useCircuitBreakerStats,
  useProviderHealth,
} from "@/lib/query/failover";
import { createTestQueryClient } from "../utils/testQueryClient";

vi.mock("@/lib/api/failover", () => ({
  failoverApi: {
    getProviderHealth: vi.fn(),
    getCircuitBreakerStats: vi.fn(),
  },
}));

const getProviderHealthMock = vi.mocked(failoverApi.getProviderHealth);
const getCircuitBreakerStatsMock = vi.mocked(
  failoverApi.getCircuitBreakerStats,
);

function createWrapper() {
  const queryClient = createTestQueryClient();
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  );
  return { wrapper, queryClient };
}

// Query.options is typed as the base QueryOptions; the observer options it
// actually holds include refetchInterval.
const refetchIntervalOf = (
  queryClient: QueryClient,
  queryKey: readonly unknown[] = ["providerHealth", "p1", "claude"],
) =>
  (
    queryClient.getQueryCache().find({ queryKey })?.options as
      | { refetchInterval?: unknown }
      | undefined
  )?.refetchInterval;

const flushPromises = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });

describe("useProviderHealth", () => {
  beforeEach(() => {
    getProviderHealthMock.mockReset();
    getProviderHealthMock.mockResolvedValue({
      provider_id: "p1",
      app_type: "claude",
      is_healthy: true,
      consecutive_failures: 0,
      last_success_at: null,
      last_failure_at: null,
      last_error: null,
      updated_at: "2026-01-01T00:00:00Z",
    });
  });

  it("does not fetch or poll while disabled, then polls every 5s once enabled", async () => {
    const { wrapper, queryClient } = createWrapper();

    const { rerender } = renderHook(
      ({ enabled }: { enabled: boolean }) =>
        useProviderHealth("p1", "claude", { enabled }),
      { wrapper, initialProps: { enabled: false } },
    );

    await flushPromises();
    expect(getProviderHealthMock).not.toHaveBeenCalled();
    expect(refetchIntervalOf(queryClient)).toBe(false);

    rerender({ enabled: true });

    await waitFor(() => expect(getProviderHealthMock).toHaveBeenCalledTimes(1));
    expect(getProviderHealthMock).toHaveBeenCalledWith("p1", "claude");
    expect(refetchIntervalOf(queryClient)).toBe(5000);
  });

  it("stays enabled by default when no options are passed", async () => {
    const { wrapper } = createWrapper();

    renderHook(() => useProviderHealth("p1", "claude"), { wrapper });

    await waitFor(() => expect(getProviderHealthMock).toHaveBeenCalledTimes(1));
  });

  it("does not fetch without a provider id even when enabled", async () => {
    const { wrapper } = createWrapper();

    renderHook(() => useProviderHealth("", "claude", { enabled: true }), {
      wrapper,
    });

    await flushPromises();
    expect(getProviderHealthMock).not.toHaveBeenCalled();
  });
});

describe("useCircuitBreakerStats", () => {
  const statsKey = ["circuitBreakerStats", "p1", "claude"];

  beforeEach(() => {
    getCircuitBreakerStatsMock.mockReset();
    getCircuitBreakerStatsMock.mockResolvedValue({
      state: "open",
      consecutiveFailures: 4,
      consecutiveSuccesses: 0,
      totalRequests: 9,
      failedRequests: 5,
    });
  });

  it("does not fetch or poll while disabled, then polls every 10s once enabled", async () => {
    const { wrapper, queryClient } = createWrapper();

    const { rerender, result } = renderHook(
      ({ enabled }: { enabled: boolean }) =>
        useCircuitBreakerStats("p1", "claude", enabled),
      { wrapper, initialProps: { enabled: false } },
    );

    await flushPromises();
    expect(getCircuitBreakerStatsMock).not.toHaveBeenCalled();
    expect(refetchIntervalOf(queryClient, statsKey)).toBe(false);

    rerender({ enabled: true });

    await waitFor(() => expect(result.current.data?.state).toBe("open"));
    expect(getCircuitBreakerStatsMock).toHaveBeenCalledTimes(1);
    expect(getCircuitBreakerStatsMock).toHaveBeenCalledWith("p1", "claude");
    expect(refetchIntervalOf(queryClient, statsKey)).toBe(10000);
  });
});
