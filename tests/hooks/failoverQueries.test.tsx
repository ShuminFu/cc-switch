import type { ReactNode } from "react";
import { act, renderHook, waitFor } from "@testing-library/react";
import { QueryClientProvider, type QueryClient } from "@tanstack/react-query";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  useAddToFailoverQueue,
  useAppProvidersHealth,
  useAutoFailoverEnabled,
  useAvailableProvidersForFailover,
  useCircuitBreakerConfig,
  useCircuitBreakerStats,
  useFailoverQueue,
  useProviderHealth,
  useRemoveFromFailoverQueue,
  useResetCircuitBreaker,
  useSetAutoFailoverEnabled,
  useUpdateCircuitBreakerConfig,
} from "@/lib/query/failover";
import { queryKeys } from "@/lib/query/keys";
import type { ProviderHealth } from "@/types/proxy";
import { createTestQueryClient } from "../utils/testQueryClient";

const { failoverApiMock, toastMock } = vi.hoisted(() => ({
  failoverApiMock: {
    getProviderHealth: vi.fn(),
    getProvidersHealth: vi.fn(),
    resetCircuitBreaker: vi.fn(),
    getCircuitBreakerConfig: vi.fn(),
    updateCircuitBreakerConfig: vi.fn(),
    getCircuitBreakerStats: vi.fn(),
    getFailoverQueue: vi.fn(),
    getAvailableProvidersForFailover: vi.fn(),
    addToFailoverQueue: vi.fn(),
    removeFromFailoverQueue: vi.fn(),
    getAutoFailoverEnabled: vi.fn(),
    setAutoFailoverEnabled: vi.fn(),
  },
  toastMock: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("@/lib/api/failover", () => ({ failoverApi: failoverApiMock }));
vi.mock("sonner", () => ({ toast: toastMock }));

const health = (id: string, healthy: boolean): ProviderHealth => ({
  provider_id: id,
  app_type: "claude",
  is_healthy: healthy,
  consecutive_failures: healthy ? 0 : 3,
  last_success_at: null,
  last_failure_at: null,
  last_error: null,
  updated_at: "",
});

let client: QueryClient;
const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={client}>{children}</QueryClientProvider>
);

const invalidatedKeys = (spy: { mock: { calls: unknown[][] } }) =>
  spy.mock.calls.map((call) => (call[0] as { queryKey: unknown }).queryKey);

describe("failover query hooks (QA-09)", () => {
  beforeEach(() => {
    client = createTestQueryClient();
    for (const fn of Object.values(failoverApiMock)) fn.mockReset();
  });

  it("reads one provider's health, and skips the query without ids", async () => {
    failoverApiMock.getProviderHealth.mockResolvedValue(health("a", true));
    const { result } = renderHook(() => useProviderHealth("a", "claude"), {
      wrapper,
    });
    await waitFor(() => expect(result.current.data?.is_healthy).toBe(true));
    expect(failoverApiMock.getProviderHealth).toHaveBeenCalledWith(
      "a",
      "claude",
    );

    renderHook(() => useProviderHealth("", "claude"), { wrapper });
    expect(failoverApiMock.getProviderHealth).toHaveBeenCalledTimes(1);
  });

  it("indexes app-wide health by provider id, only while enabled (PERF-11)", async () => {
    failoverApiMock.getProvidersHealth.mockResolvedValue([
      health("a", true),
      health("b", false),
    ]);
    const disabled = renderHook(() => useAppProvidersHealth("claude", false), {
      wrapper,
    });
    expect(disabled.result.current.fetchStatus).toBe("idle");
    expect(failoverApiMock.getProvidersHealth).not.toHaveBeenCalled();

    const { result } = renderHook(() => useAppProvidersHealth("claude", true), {
      wrapper,
    });
    await waitFor(() => expect(result.current.data).toBeDefined());
    expect(Object.keys(result.current.data!)).toEqual(["a", "b"]);
    expect(result.current.data!.b.consecutive_failures).toBe(3);
  });

  it("resets a breaker and refreshes health, providers and proxy status", async () => {
    failoverApiMock.resetCircuitBreaker.mockResolvedValue(undefined);
    const spy = vi.spyOn(client, "invalidateQueries");
    const { result } = renderHook(() => useResetCircuitBreaker(), { wrapper });

    await act(() =>
      result.current.mutateAsync({ providerId: "a", appType: "codex" }),
    );
    expect(failoverApiMock.resetCircuitBreaker).toHaveBeenCalledWith(
      "a",
      "codex",
    );
    expect(invalidatedKeys(spy)).toEqual([
      queryKeys.failover.providerHealth("a", "codex"),
      queryKeys.providers.byApp("codex"),
      queryKeys.proxy.status,
    ]);
  });

  it("reads and updates the breaker config", async () => {
    const config = { failureThreshold: 5 };
    failoverApiMock.getCircuitBreakerConfig.mockResolvedValue(config);
    failoverApiMock.updateCircuitBreakerConfig.mockResolvedValue(undefined);
    const spy = vi.spyOn(client, "invalidateQueries");

    const query = renderHook(() => useCircuitBreakerConfig(), { wrapper });
    await waitFor(() => expect(query.result.current.data).toEqual(config));

    const mutation = renderHook(() => useUpdateCircuitBreakerConfig(), {
      wrapper,
    });
    await act(() =>
      mutation.result.current.mutateAsync({ failureThreshold: 7 } as never),
    );
    expect(failoverApiMock.updateCircuitBreakerConfig).toHaveBeenCalled();
    expect(invalidatedKeys(spy)).toContainEqual(
      queryKeys.proxy.circuitBreakerConfig,
    );
  });

  it("reads breaker stats, the queue and the available providers", async () => {
    failoverApiMock.getCircuitBreakerStats.mockResolvedValue({ state: "open" });
    failoverApiMock.getFailoverQueue.mockResolvedValue([
      { providerId: "a", providerName: "A" },
    ]);
    failoverApiMock.getAvailableProvidersForFailover.mockResolvedValue([
      { id: "b", name: "B", settingsConfig: {} },
    ]);

    const stats = renderHook(() => useCircuitBreakerStats("a", "claude"), {
      wrapper,
    });
    const queue = renderHook(() => useFailoverQueue("claude"), { wrapper });
    const available = renderHook(
      () => useAvailableProvidersForFailover("claude"),
      { wrapper },
    );

    await waitFor(() => {
      expect(stats.result.current.data).toEqual({ state: "open" });
      expect(queue.result.current.data).toHaveLength(1);
      expect(available.result.current.data?.[0].id).toBe("b");
    });
  });

  it("adds to the queue and refreshes queue, candidates and providers", async () => {
    failoverApiMock.addToFailoverQueue.mockResolvedValue(undefined);
    const spy = vi.spyOn(client, "invalidateQueries");
    const { result } = renderHook(() => useAddToFailoverQueue(), { wrapper });

    await act(() =>
      result.current.mutateAsync({ appType: "claude", providerId: "a" }),
    );
    expect(failoverApiMock.addToFailoverQueue).toHaveBeenCalledWith(
      "claude",
      "a",
    );
    expect(invalidatedKeys(spy)).toEqual([
      queryKeys.failover.queue("claude"),
      queryKeys.failover.availableProviders("claude"),
      queryKeys.providers.byApp("claude"),
    ]);
  });

  it("removes from the queue and drops that provider's health and stats", async () => {
    failoverApiMock.removeFromFailoverQueue.mockResolvedValue(undefined);
    const spy = vi.spyOn(client, "invalidateQueries");
    const { result } = renderHook(() => useRemoveFromFailoverQueue(), {
      wrapper,
    });

    await act(() =>
      result.current.mutateAsync({ appType: "claude", providerId: "a" }),
    );
    expect(failoverApiMock.removeFromFailoverQueue).toHaveBeenCalledWith(
      "claude",
      "a",
    );
    expect(invalidatedKeys(spy)).toContainEqual(
      queryKeys.failover.providerHealth("a", "claude"),
    );
    expect(invalidatedKeys(spy)).toContainEqual(
      queryKeys.failover.circuitBreakerStats("a", "claude"),
    );
  });

  describe("auto failover switch", () => {
    it("defaults to off until the backend answers", async () => {
      let resolve!: (v: boolean) => void;
      failoverApiMock.getAutoFailoverEnabled.mockReturnValue(
        new Promise((r) => (resolve = r)),
      );
      const { result } = renderHook(() => useAutoFailoverEnabled("claude"), {
        wrapper,
      });
      expect(result.current.data).toBe(false);
      await act(async () => resolve(true));
      await waitFor(() => expect(result.current.data).toBe(true));
    });

    it("updates optimistically and confirms with a toast", async () => {
      failoverApiMock.getAutoFailoverEnabled.mockResolvedValue(true);
      failoverApiMock.setAutoFailoverEnabled.mockResolvedValue(undefined);
      client.setQueryData(queryKeys.failover.autoEnabled("codex"), false);
      const spy = vi.spyOn(client, "invalidateQueries");
      const { result } = renderHook(() => useSetAutoFailoverEnabled(), {
        wrapper,
      });

      act(() => result.current.mutate({ appType: "codex", enabled: true }));
      await waitFor(() =>
        expect(
          client.getQueryData(queryKeys.failover.autoEnabled("codex")),
        ).toBe(true),
      );
      await waitFor(() =>
        expect(toastMock.success).toHaveBeenCalledWith("failover.enabled", {
          closeButton: true,
        }),
      );
      expect(invalidatedKeys(spy)).toEqual(
        expect.arrayContaining([
          queryKeys.failover.autoEnabled("codex"),
          queryKeys.failover.queue("codex"),
          queryKeys.proxy.status,
        ]),
      );
    });

    it("toasts when turned off", async () => {
      failoverApiMock.getAutoFailoverEnabled.mockResolvedValue(false);
      failoverApiMock.setAutoFailoverEnabled.mockResolvedValue(undefined);
      const { result } = renderHook(() => useSetAutoFailoverEnabled(), {
        wrapper,
      });
      await act(() =>
        result.current.mutateAsync({ appType: "codex", enabled: false }),
      );
      expect(toastMock.success).toHaveBeenCalledWith("failover.disabled", {
        closeButton: true,
      });
    });

    it("rolls back the optimistic value and reports the error", async () => {
      // Keep the refetch after settle from overwriting the rolled-back value.
      failoverApiMock.getAutoFailoverEnabled.mockReturnValue(
        new Promise(() => {}),
      );
      failoverApiMock.setAutoFailoverEnabled.mockRejectedValue(
        new Error("queue empty"),
      );
      client.setQueryData(queryKeys.failover.autoEnabled("claude"), false);
      const { result } = renderHook(() => useSetAutoFailoverEnabled(), {
        wrapper,
      });

      await act(async () => {
        await result.current
          .mutateAsync({ appType: "claude", enabled: true })
          .catch(() => undefined);
      });
      expect(
        client.getQueryData(queryKeys.failover.autoEnabled("claude")),
      ).toBe(false);
      expect(toastMock.error).toHaveBeenCalledWith("failover.toggleFailed");
    });
  });
});
